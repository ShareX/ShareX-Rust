//! Platform code (R003 §6 rule 4). `cfg(target_os)` picks which of these exist.

#[cfg(target_os = "windows")]
mod windows;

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
