//! Skia's default typeface through fontconfig (`SkFontMgr_fontconfig`, which `SKFontManager.Default` is on Linux):
//! `matchFamilyStyle(nullptr, style)` builds a pattern with only the weight, width and slant, applies the
//! configuration's substitutions and the defaults, and takes `FcFontMatch`'s font when its file is readable
//! (`FontAccessible`).

use std::ffi::CStr;
use std::path::PathBuf;

use fontconfig_sys::constants::{
    FC_FILE, FC_INDEX, FC_SLANT, FC_SLANT_ITALIC, FC_SLANT_ROMAN, FC_WEIGHT, FC_WEIGHT_BOLD, FC_WEIGHT_REGULAR, FC_WIDTH, FC_WIDTH_NORMAL,
};
use fontconfig_sys::{
    FcConfigSubstitute, FcDefaultSubstitute, FcFontMatch, FcMatchPattern, FcPatternAddInteger, FcPatternCreate, FcPatternDestroy, FcPatternGetInteger,
    FcPatternGetString, FcResultMatch,
};

use super::SystemFace;

unsafe extern "C" {
    /// fontconfig's system root (2.11 and later), which the binding doesn't declare. The library is linked by the
    /// binding's build script.
    fn FcConfigGetSysRoot(config: *const fontconfig_sys::FcConfig) -> *const fontconfig_sys::FcChar8;
}

/// The file to read for fontconfig's `FC_FILE`, as Skia's `FontAccessible` finds it: under the configuration's system
/// root first, then as given; `None` when neither can be read.
fn accessible(file: PathBuf) -> Option<PathBuf> {
    let root = unsafe { FcConfigGetSysRoot(std::ptr::null()) };
    if !root.is_null() {
        let root = unsafe { CStr::from_ptr(root as *const std::ffi::c_char) }.to_string_lossy().into_owned();
        if !root.is_empty() {
            let rooted = PathBuf::from(format!("{root}{}", file.to_string_lossy()));
            if std::fs::File::open(&rooted).is_ok() {
                return Some(rooted);
            }
        }
    }
    std::fs::File::open(&file).ok().map(|_| file)
}

/// The font fontconfig gives for no family in Skia's normal or bold weight, normal width and upright or italic slant.
pub(crate) fn default_face(bold: bool, italic: bool) -> Option<SystemFace> {
    unsafe {
        let pattern = FcPatternCreate();
        if pattern.is_null() {
            return None;
        }
        FcPatternAddInteger(pattern, FC_WEIGHT.as_ptr(), if bold { FC_WEIGHT_BOLD } else { FC_WEIGHT_REGULAR });
        FcPatternAddInteger(pattern, FC_WIDTH.as_ptr(), FC_WIDTH_NORMAL);
        FcPatternAddInteger(pattern, FC_SLANT.as_ptr(), if italic { FC_SLANT_ITALIC } else { FC_SLANT_ROMAN });
        FcConfigSubstitute(std::ptr::null_mut(), pattern, FcMatchPattern);
        FcDefaultSubstitute(pattern);
        let mut result = FcResultMatch;
        let font = FcFontMatch(std::ptr::null_mut(), pattern, &mut result);
        FcPatternDestroy(pattern);
        if font.is_null() {
            return None;
        }
        let mut file = std::ptr::null_mut();
        let path = (FcPatternGetString(font, FC_FILE.as_ptr(), 0, &mut file) == FcResultMatch && !file.is_null())
            .then(|| PathBuf::from(CStr::from_ptr(file as *const std::ffi::c_char).to_string_lossy().into_owned()));
        let mut index = 0;
        if FcPatternGetInteger(font, FC_INDEX.as_ptr(), 0, &mut index) != FcResultMatch {
            index = 0;
        }
        FcPatternDestroy(font);
        // Skia skips a font fontconfig lists but cannot read.
        let path = accessible(path?)?;
        // The low 16 bits are the face in a collection, the high ones a variable font's named instance (counted from
        // 1), which Skia draws at that instance's coordinates.
        let face = (index & 0xFFFF) as u32;
        let instance = (index >> 16) as usize;
        let axes = if instance > 0 { named_instance(&path, face, instance - 1).unwrap_or_default() } else { Vec::new() };
        Some(SystemFace { path, index: face, axes, glyphs: None })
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
