//! Skia's fontconfig font manager (`SkFontMgr_fontconfig`, which `SKFontManager.Default` is on Linux), as of the
//! Skia SkiaSharp 3.119 builds:
//! - the family list (`GetFamilyNames`): every `FC_FAMILY` value of every font in the system and application font sets;
//! - a family in a style (`onMatchFamilyStyle`, `SKTypeface.FromFamilyName`): `FcFontMatch`'s font, kept when its file
//!   can be read (`FontAccessible`) and it has one of the family names asked for;
//! - the default typeface (`matchFamilyStyle(nullptr, style)`): the same match for a pattern with only the style.

use std::collections::HashSet;
use std::ffi::{CStr, CString, c_char, c_int};
use std::path::PathBuf;
use std::sync::OnceLock;

use fontconfig_sys::constants::{
    FC_EMBOLDEN, FC_FAMILY, FC_FILE, FC_INDEX, FC_MATRIX, FC_OUTLINE, FC_SLANT, FC_SLANT_ITALIC, FC_SLANT_ROMAN, FC_WEIGHT, FC_WIDTH,
    FC_WIDTH_NORMAL,
};
use fontconfig_sys::{
    FcChar8, FcConfigGetFonts, FcConfigSubstitute, FcDefaultSubstitute, FcFontMatch, FcFontRenderPrepare, FcFontSetDestroy, FcFontSort,
    FcMatchPattern, FcPattern, FcPatternAddInteger, FcPatternAddString, FcPatternCreate, FcPatternDestroy, FcPatternGetBool, FcPatternGetInteger,
    FcPatternGetMatrix, FcPatternGetString, FcResult, FcResultMatch, FcResultNoId, FcResultNoMatch, FcSetApplication, FcSetSystem, FcStrCmpIgnoreCase,
};

use super::SystemFace;

/// `FcValue`: a type tag and a union (strings are `FcChar8*`; a double is its largest member). The binding declares the
/// union as `c_void`, which has the wrong size, so it is declared here.
#[repr(C)]
struct Value {
    kind: c_int,
    u: ValueUnion,
}

#[repr(C)]
union ValueUnion {
    s: *const FcChar8,
    /// Never read: it gives the union `FcValue`'s size and alignment.
    #[allow(dead_code)]
    d: f64,
}

/// `FcTypeString`.
const TYPE_STRING: c_int = 3;
/// `FcValueBindingStrong` (weak is 0; `same` is resolved to one of them when a configuration edits a pattern).
const BINDING_STRONG: c_int = 1;
/// `AnyMatching`'s limit on the values it compares on each side (Skia's `maxId`, 16 outside Tizen).
const MAX_ID: c_int = 16;

unsafe extern "C" {
    /// fontconfig's system root (2.11 and later), which the binding doesn't declare. The library is linked by the
    /// binding's build script.
    fn FcConfigGetSysRoot(config: *const fontconfig_sys::FcConfig) -> *const FcChar8;
    /// A pattern value with its binding (2.12.91 and later), which the binding doesn't declare.
    fn FcPatternGetWithBinding(pattern: *const FcPattern, object: *const c_char, id: c_int, value: *mut Value, binding: *mut c_int) -> FcResult;
}

/// The file to read for fontconfig's `FC_FILE`, as Skia's `FontAccessible` finds it: under the configuration's system
/// root first, then as given; `None` when neither can be read.
fn accessible(file: PathBuf) -> Option<PathBuf> {
    let root = unsafe { FcConfigGetSysRoot(std::ptr::null()) };
    if !root.is_null() {
        let root = unsafe { CStr::from_ptr(root as *const c_char) }.to_string_lossy().into_owned();
        if !root.is_empty() {
            let rooted = PathBuf::from(format!("{root}{}", file.to_string_lossy()));
            if std::fs::File::open(&rooted).is_ok() {
                return Some(rooted);
            }
        }
    }
    std::fs::File::open(&file).ok().map(|_| file)
}

/// Each font of the configuration's system font set, then of its application font set (a set that's missing is
/// skipped), in fontconfig's order. Whether fontconfig has either set (it has none when it couldn't load a
/// configuration).
fn for_each_font(mut f: impl FnMut(*mut FcPattern)) -> bool {
    let mut any = false;
    for set in [FcSetSystem, FcSetApplication] {
        // The sets belong to the configuration: never destroyed here.
        let fonts = unsafe { FcConfigGetFonts(std::ptr::null_mut(), set) };
        if fonts.is_null() {
            continue;
        }
        any = true;
        let (count, patterns) = unsafe { ((*fonts).nfont.max(0) as usize, (*fonts).fonts) };
        for i in 0..count {
            let font = unsafe { *patterns.add(i) };
            if !font.is_null() {
                f(font);
            }
        }
    }
    any
}

/// Whether fontconfig loaded a configuration with a font set, even an empty one; without one the font database
/// stands in. Asked once.
pub(crate) fn available() -> bool {
    static AVAILABLE: OnceLock<bool> = OnceLock::new();
    *AVAILABLE.get_or_init(|| for_each_font(|_| {}))
}

/// A pattern's string values for an object, ids 0 up to `limit` (an id holding another type is skipped, as Skia
/// skips it). A pattern without the object at all answers `NoMatch` for every id, which ends the list too.
fn strings(pattern: *mut FcPattern, object: &CStr, limit: c_int) -> Vec<CString> {
    let mut values = Vec::new();
    for id in 0..limit {
        let mut value = std::ptr::null_mut();
        let result = unsafe { FcPatternGetString(pattern, object.as_ptr(), id, &mut value) };
        if result == FcResultNoId || result == FcResultNoMatch {
            break;
        }
        if result == FcResultMatch && !value.is_null() {
            values.push(unsafe { CStr::from_ptr(value as *const c_char) }.to_owned());
        }
    }
    values
}

/// `GetFamilyNames`: every `FC_FAMILY` value of every font in the system then the application font set, each spelling
/// once (compared exactly, as `strcmp` does, so names that differ only in case both stay), in the order they first
/// come. Skia checks no file or format here. `None` when fontconfig has no configuration (the font database's list
/// stands in); a configuration without fonts lists none, as Skia does.
pub(crate) fn families() -> Option<Vec<String>> {
    let mut seen: HashSet<CString> = HashSet::new();
    let mut names = Vec::new();
    let loaded = for_each_font(|font| {
        for name in strings(font, FC_FAMILY, c_int::MAX) {
            if !seen.contains(&name) {
                // SkiaSharp turns the UTF-8 into a .NET string, which replaces invalid bytes as this does.
                names.push(name.to_string_lossy().into_owned());
                seen.insert(name);
            }
        }
    });
    loaded.then_some(names)
}

/// The font files fontconfig's sets hold that can be read, each once, so the font database has every face a match can
/// give (fontconfig's configuration can point anywhere).
pub(crate) fn font_files() -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    let mut files = Vec::new();
    for_each_font(|font| {
        if let Some(file) = strings(font, FC_FILE, 1).into_iter().next() {
            let path = PathBuf::from(file.to_string_lossy().into_owned());
            if seen.insert(path.clone())
                && let Some(path) = accessible(path)
            {
                files.push(path);
            }
        }
    });
    files
}

/// `SkFontStyle`'s weight as fontconfig's (`skweight_to_fcweight`: `map_range` over Skia's table, linear between the
/// named weights; 400 is regular and 700 bold).
fn fc_weight(weight: u16) -> c_int {
    const RANGES: [(c_int, c_int); 12] =
        [(100, 0), (200, 40), (300, 50), (350, 55), (380, 75), (400, 80), (500, 100), (600, 180), (700, 200), (800, 205), (900, 210), (1000, 215)];
    let w = c_int::from(weight);
    if w <= RANGES[0].0 {
        return RANGES[0].1;
    }
    for pair in RANGES.windows(2) {
        let ((old0, new0), (old1, new1)) = (pair[0], pair[1]);
        if w <= old1 {
            return new0 + (new1 - new0) * (w - old0) / (old1 - old0);
        }
    }
    RANGES[RANGES.len() - 1].1
}

/// Skia's style for the text layer: the weight, normal width, upright or italic.
fn add_style(pattern: *mut FcPattern, weight: u16, italic: bool) {
    unsafe {
        FcPatternAddInteger(pattern, FC_WEIGHT.as_ptr(), fc_weight(weight));
        FcPatternAddInteger(pattern, FC_WIDTH.as_ptr(), FC_WIDTH_NORMAL);
        FcPatternAddInteger(pattern, FC_SLANT.as_ptr(), if italic { FC_SLANT_ITALIC } else { FC_SLANT_ROMAN });
    }
}

/// The family values a match must have one of (`remove_weak`): the pattern's family values up to its last strongly
/// bound one, or all of them when none is strong; `AnyMatching` reads at most 16.
fn strong_families(pattern: *mut FcPattern) -> Vec<CString> {
    let mut values = Vec::new();
    let mut last_strong = None;
    for id in 0.. {
        let mut value = Value { kind: 0, u: ValueUnion { s: std::ptr::null() } };
        let mut binding = 0;
        let result = unsafe { FcPatternGetWithBinding(pattern, FC_FAMILY.as_ptr(), id, &mut value, &mut binding) };
        // `NoMatch`: the pattern has no family at all (a configuration rule can delete it).
        if result == FcResultNoId || result == FcResultNoMatch {
            break;
        }
        if result != FcResultMatch {
            continue;
        }
        if binding == BINDING_STRONG {
            last_strong = Some(values.len());
        }
        let string = unsafe { value.u.s };
        values.push((value.kind == TYPE_STRING && !string.is_null()).then(|| unsafe { CStr::from_ptr(string as *const c_char) }.to_owned()));
    }
    if let Some(last) = last_strong {
        values.truncate(last + 1);
    }
    values.into_iter().take(MAX_ID as usize).flatten().collect()
}

/// `FcFontMatch` for a pattern after the configuration's substitutions and the defaults: the face, when `keep` accepts
/// the match and its file can be read. `None` otherwise.
fn match_pattern(pattern: *mut FcPattern, keep: impl FnOnce(*mut FcPattern) -> bool) -> Option<SystemFace> {
    unsafe {
        let mut result = FcResultMatch;
        let font = FcFontMatch(std::ptr::null_mut(), pattern, &mut result);
        if font.is_null() {
            return None;
        }
        let face = if keep(font) { system_face(font) } else { None };
        FcPatternDestroy(font);
        face
    }
}

/// The fonts `FcFontSort` ranks for a pattern, each prepared as `FcFontMatch` prepares its match
/// (`FcFontRenderPrepare`, which applies the configuration's font rules), until `pick` takes one.
fn sorted_find(pattern: *mut FcPattern, mut pick: impl FnMut(*mut FcPattern) -> Option<SystemFace>) -> Option<SystemFace> {
    unsafe {
        let mut result = FcResultMatch;
        let sorted = FcFontSort(std::ptr::null_mut(), pattern, 0, std::ptr::null_mut(), &mut result);
        if sorted.is_null() {
            return None;
        }
        let (count, fonts) = ((*sorted).nfont.max(0) as usize, (*sorted).fonts);
        let mut found = None;
        for i in 0..count {
            let candidate = *fonts.add(i);
            if candidate.is_null() {
                continue;
            }
            let prepared = FcFontRenderPrepare(std::ptr::null_mut(), pattern, candidate);
            if prepared.is_null() {
                continue;
            }
            found = pick(prepared);
            FcPatternDestroy(prepared);
            if found.is_some() {
                break;
            }
        }
        FcFontSetDestroy(sorted);
        found
    }
}

/// The file, face and named instance of a matched pattern, and its FreeType face for drawing glyphs with fontconfig's
/// synthetic oblique matrix and bold, as Skia's fontconfig typeface draws it (`onFilterRec`); `None` when its file
/// can't be read.
fn system_face(font: *mut FcPattern) -> Option<SystemFace> {
    let file = strings(font, FC_FILE, 1).into_iter().next()?;
    let mut index = 0;
    if unsafe { FcPatternGetInteger(font, FC_INDEX.as_ptr(), 0, &mut index) } != FcResultMatch {
        index = 0;
    }
    // Skia skips a font fontconfig lists but cannot read.
    let path = accessible(PathBuf::from(file.to_string_lossy().into_owned()))?;
    // The low 16 bits are the face in a collection, the high ones a variable font's named instance (counted from 1),
    // which Skia draws at that instance's coordinates.
    let face = (index & 0xFFFF) as u32;
    let instance = (index >> 16) as usize;
    let axes = if instance > 0 { named_instance(&path, face, instance - 1).unwrap_or_default() } else { Vec::new() };
    // `onFilterRec` takes the matrix of outline fonts only: for a bitmap font it is `10-scale-bitmap-fonts.conf`'s
    // inverse pixel size (12.5 / 109 for Noto Color Emoji), which Skia leaves out. A pattern without `FC_OUTLINE`
    // counts as an outline font.
    let mut outline = 0;
    let outline = unsafe { FcPatternGetBool(font, FC_OUTLINE.as_ptr(), 0, &mut outline) } != FcResultMatch || outline != 0;
    let mut matrix = std::ptr::null_mut();
    let matrix = (outline && unsafe { FcPatternGetMatrix(font, FC_MATRIX.as_ptr(), 0, &mut matrix) } == FcResultMatch && !matrix.is_null())
        .then(|| unsafe { [(*matrix).xx, (*matrix).xy, (*matrix).yx, (*matrix).yy] });
    let mut embolden = 0;
    let embolden = unsafe { FcPatternGetBool(font, FC_EMBOLDEN.as_ptr(), 0, &mut embolden) } == FcResultMatch && embolden != 0;
    let glyphs = super::freetype::register(&path, i64::from(index), matrix, embolden);
    Some(SystemFace { path, index: face, axes, glyphs })
}

/// The font fontconfig gives for no family in a weight, normal width and upright or italic slant.
pub(crate) fn default_face(weight: u16, italic: bool) -> Option<SystemFace> {
    unsafe {
        let pattern = FcPatternCreate();
        if pattern.is_null() {
            return None;
        }
        add_style(pattern, weight, italic);
        FcConfigSubstitute(std::ptr::null_mut(), pattern, FcMatchPattern);
        FcDefaultSubstitute(pattern);
        let face = match_pattern(pattern, |_| true);
        FcPatternDestroy(pattern);
        face
    }
}

/// `onMatchFamilyStyle`: fontconfig's match for the family in the style, kept when its file can be read and one of
/// its first 16 family names equals, ignoring case (`FcStrCmpIgnoreCase`), one the pattern asks for up to its last
/// strongly bound one. `None` when there's no such face (Skia's `FromFamilyName` gives null, and C# the default).
///
/// Skia reads every format FreeType does; the font database reads TrueType and OpenType only. When Skia would take
/// the match but `usable` turns it down (a Type 1 or bitmap font), this takes the next font fontconfig ranks for the
/// same pattern (`FcFontSort`) that passes the same checks and is usable: on Ubuntu, Nimbus Sans Narrow's OpenType file
/// instead of its Type 1 one. `None` when Skia wouldn't take the match, or nothing usable follows it.
pub(crate) fn match_face(family: &str, weight: u16, italic: bool, usable: &dyn Fn(&SystemFace) -> bool) -> Option<SystemFace> {
    let name = CString::new(family).ok()?;
    unsafe {
        let pattern = FcPatternCreate();
        if pattern.is_null() {
            return None;
        }
        FcPatternAddString(pattern, FC_FAMILY.as_ptr(), name.as_ptr() as *const FcChar8);
        add_style(pattern, weight, italic);
        FcConfigSubstitute(std::ptr::null_mut(), pattern, FcMatchPattern);
        FcDefaultSubstitute(pattern);
        let wanted = strong_families(pattern);
        let has_family = |font: *mut FcPattern| {
            strings(font, FC_FAMILY, MAX_ID)
                .iter()
                .any(|have| wanted.iter().any(|want| FcStrCmpIgnoreCase(have.as_ptr() as *const FcChar8, want.as_ptr() as *const FcChar8) == 0))
        };
        let face = match match_pattern(pattern, has_family) {
            Some(face) if !usable(&face) => sorted_find(pattern, |font| if has_family(font) { system_face(font).filter(|f| usable(f)) } else { None }),
            face => face,
        };
        FcPatternDestroy(pattern);
        face
    }
}

/// A named instance's coordinates from the font's `fvar` table: each axis tag and its value.
fn named_instance(path: &std::path::Path, face: u32, instance: usize) -> Option<Vec<([u8; 4], f32)>> {
    let data = std::fs::read(path).ok()?;
    let raw = cosmic_text::ttf_parser::RawFace::parse(&data, face).ok()?;
    let fvar = raw.table(cosmic_text::ttf_parser::Tag::from_bytes(b"fvar"))?;
    let u16_at = |i: usize| fvar.get(i..i + 2).map(|b| u16::from_be_bytes([b[0], b[1]]) as usize);
    let (axes_at, axis_count, axis_size, instance_count, instance_size) = (u16_at(4)?, u16_at(8)?, u16_at(10)?, u16_at(12)?, u16_at(14)?);
    if instance >= instance_count {
        return None;
    }
    let record = axes_at + axis_count * axis_size + instance * instance_size;
    (0..axis_count)
        .map(|a| {
            let tag = fvar.get(axes_at + a * axis_size..axes_at + a * axis_size + 4)?;
            let value = fvar.get(record + 4 + a * 4..record + 8 + a * 4)?;
            Some(([tag[0], tag[1], tag[2], tag[3]], i32::from_be_bytes([value[0], value[1], value[2], value[3]]) as f32 / 65536.0))
        })
        .collect()
}
