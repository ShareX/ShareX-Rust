//! The system's own font manager, where C#'s `SKFontManager.Default` uses one the font database (`fontdb`) can't stand
//! in for: DirectWrite on Windows (the family list, and the face a family name and style give) and fontconfig on Linux
//! (the default face for a family that isn't installed). Elsewhere, and when these aren't there, `crate::font` uses
//! the font database alone. macOS, where C# uses CoreText's names, keeps the font database's (#878).

use std::path::PathBuf;

#[cfg(windows)]
mod directwrite;
#[cfg(all(unix, not(target_vendor = "apple"), not(target_os = "android")))]
mod fontconfig;

/// A face as the system font manager names it: its file, the face in a collection, and a variable font's axis values
/// for a named instance (OpenType tag bytes, value).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SystemFace {
    pub path: PathBuf,
    pub index: u32,
    pub axes: Vec<([u8; 4], f32)>,
}

/// The families `SKFontManager.Default.FontFamilies` lists, in the font manager's order; `None` where the font
/// database's list stands in.
pub(crate) fn font_families() -> Option<Vec<String>> {
    #[cfg(windows)]
    return directwrite::families();
    #[cfg(not(windows))]
    None
}

/// Font files the system font manager uses that the font folders the font database reads may not hold: fonts installed
/// by app packages on Windows, and fontconfig's default faces on Linux (its configuration can point anywhere).
pub(crate) fn font_files() -> Vec<PathBuf> {
    #[cfg(windows)]
    return directwrite::font_files();
    #[cfg(all(unix, not(target_vendor = "apple"), not(target_os = "android")))]
    return [(false, false), (true, false), (false, true), (true, true)].into_iter().filter_map(|(b, i)| fontconfig::default_face(b, i)).map(|f| f.path).collect();
    #[cfg(not(any(windows, all(unix, not(target_vendor = "apple"), not(target_os = "android")))))]
    Vec::new()
}

/// A font file's path as the system compares paths: ignoring case on Windows.
pub(crate) fn path_key(path: &std::path::Path) -> String {
    let text = path.to_string_lossy();
    if cfg!(windows) { text.to_lowercase() } else { text.into_owned() }
}

/// The face the system font manager takes for a family in a style (`SKTypeface.FromFamilyName`): `Some(None)` when it
/// has no such family, `None` where the font database matches families instead.
pub(crate) fn match_face(family: &str, bold: bool, italic: bool) -> Option<Option<SystemFace>> {
    #[cfg(windows)]
    return Some(directwrite::match_face(family, bold, italic));
    #[cfg(not(windows))]
    {
        let _ = (family, bold, italic);
        None
    }
}

/// The face Skia falls back to for a family that isn't installed, where the system decides it (fontconfig's match for
/// no family on Linux); `None` elsewhere or without fontconfig.
pub(crate) fn default_face(bold: bool, italic: bool) -> Option<SystemFace> {
    #[cfg(all(unix, not(target_vendor = "apple"), not(target_os = "android")))]
    return fontconfig::default_face(bold, italic);
    #[cfg(not(all(unix, not(target_vendor = "apple"), not(target_os = "android"))))]
    {
        let _ = (bold, italic);
        None
    }
}
