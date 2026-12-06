//! Platform code (R003 §6 rule 4). `cfg(target_os)` and `cfg(target_vendor)` pick which of these exist.

#[cfg(target_os = "windows")]
mod windows;

/// Whether the family list leaves out the families whose names start with a dot: CoreText's list on Apple systems
/// does, as those are the system's private families (`.SF NS`, `.ADT Slab Numeric`), which can't be asked for by name.
pub(crate) const HIDES_DOT_FAMILIES: bool = cfg!(target_vendor = "apple");

/// Proportional sans-serif families tried in order when the requested family is empty or not installed in the font
/// database (for example, `"Segoe UI"` off Windows).
#[cfg(target_os = "windows")]
pub(crate) const SANS_SERIF_FAMILIES: &[&str] = &["Segoe UI", "Arial"];

#[cfg(target_vendor = "apple")]
pub(crate) const SANS_SERIF_FAMILIES: &[&str] = &["Helvetica Neue", "Helvetica", "Arial", "Geneva"];

#[cfg(not(any(target_os = "windows", target_vendor = "apple")))]
pub(crate) const SANS_SERIF_FAMILIES: &[&str] = &[
    "Noto Sans",
    "DejaVu Sans",
    "Liberation Sans",
    "Ubuntu",
    "Cantarell",
    "Adwaita Sans",
    "FreeSans",
    "Arial",
];

/// `glyph` drawn with the system's own color emoji renderer at `font_size`, with room around it, or `None` where
/// there is none and the text engine draws it.
pub(crate) fn draw_emoji(glyph: &str, font_size: f32) -> Option<tiny_skia::Pixmap> {
    #[cfg(target_os = "windows")]
    return windows::draw_emoji(glyph, font_size);
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (glyph, font_size);
        None
    }
}
