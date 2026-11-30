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
        let path = path?;
        // Skia skips a font fontconfig lists but cannot read.
        std::fs::File::open(&path).ok()?;
        // The low 16 bits are the face in a collection; the high ones a variable font's named instance, which isn't
        // applied here (DejaVu Sans and Noto Sans, the usual answers, are static fonts).
        Some(SystemFace { path, index: (index & 0xFFFF) as u32, axes: Vec::new() })
    }
}
