//! Emoji rasterization with the system's color emoji font (`WindowsEmojiBitmapRenderer`): the glyph is drawn,
//! trimmed to its visible pixels and fitted into a square with padding.

use crate::text::{engine, TextSpec};
use sharex_annotate::Rgba8;
use std::sync::OnceLock;
use tiny_skia::{FilterQuality, Pixmap, PixmapPaint, Transform};

/// Padding around an emoji sticker on the canvas (`StickerPadding`), in image pixels.
pub const STICKER_PADDING: f32 = 14.0;
/// Padding around an emoji preview in the picker (`PreviewPadding`).
pub const PREVIEW_PADDING: f32 = 6.0;
/// The font size relative to the square, before fitting (`RawFontScale`).
const RAW_FONT_SCALE: f32 = 1.32;
/// The largest square drawn, so a huge or deeply zoomed sticker stays cheap.
const MAX_SIZE: u32 = 2048;

/// Color emoji fonts, the first installed one draws emoji: Windows, macOS, then the common Linux ones.
const EMOJI_FAMILIES: &[&str] = &["Segoe UI Emoji", "Apple Color Emoji", "Noto Color Emoji", "Twemoji", "JoyPixels", "EmojiOne Color"];

/// The text of a code point sequence such as `1f44b 1f3fd` or `1f1fa-1f1f8` (`EmojiCatalogService.ToGlyph`).
/// Parts that are not hex code points are skipped.
pub fn glyph(unicode: &str) -> String {
    unicode
        .split([' ', '-'])
        .filter(|p| !p.trim().is_empty())
        .filter_map(|p| u32::from_str_radix(p.trim(), 16).ok().and_then(char::from_u32))
        .collect()
}

/// The installed emoji font family, or an empty name to let font fallback pick one.
fn emoji_family() -> &'static str {
    static FAMILY: OnceLock<String> = OnceLock::new();
    FAMILY.get_or_init(|| {
        let families = crate::text::font_families();
        EMOJI_FAMILIES.iter().find(|f| families.iter().any(|n| n.eq_ignore_ascii_case(f))).map(|f| f.to_string()).unwrap_or_default()
    })
}

/// The emoji `unicode` fitted into a `size` square with `padding` on each side, or `None` when the sequence has no
/// code points or nothing visible.
pub fn render(unicode: &str, size: u32, padding: f32) -> Option<Pixmap> {
    let glyph = glyph(unicode);
    if glyph.is_empty() || size == 0 {
        return None;
    }
    let size = size.min(MAX_SIZE);
    let available = (size as f32 - padding * 2.0).max(1.0);
    let font_size = (size as f32 * RAW_FONT_SCALE).max(24.0);
    let mut trimmed = draw_trimmed(&glyph, font_size)?;
    // Drawn again at the size it is shown, so it is not resampled more than a little.
    let scale = (available / trimmed.width() as f32).min(available / trimmed.height() as f32);
    if (scale - 1.0).abs() > 0.02 {
        if let Some(again) = draw_trimmed(&glyph, (font_size * scale).max(1.0)) {
            trimmed = again;
        }
    }
    let scale = (available / trimmed.width() as f32).min(available / trimmed.height() as f32);
    let (w, h) = (trimmed.width() as f32 * scale, trimmed.height() as f32 * scale);
    // A transparent pixel around the glyph, so sampling past its edge does not repeat the edge pixels.
    let mut bordered = Pixmap::new(trimmed.width() + 2, trimmed.height() + 2)?;
    bordered.draw_pixmap(1, 1, trimmed.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
    let mut out = Pixmap::new(size, size)?;
    let transform = Transform::from_row(scale, 0.0, 0.0, scale, (size as f32 - w) / 2.0 - scale, (size as f32 - h) / 2.0 - scale);
    let paint = PixmapPaint { quality: FilterQuality::Bicubic, ..Default::default() };
    out.draw_pixmap(0, 0, bordered.as_ref(), &paint, transform, None);
    Some(out)
}

/// The glyph drawn at `font_size`, cropped to its visible pixels (`TrimTransparentBounds`).
fn draw_trimmed(glyph: &str, font_size: f32) -> Option<Pixmap> {
    let spec = TextSpec { text: glyph, family: emoji_family(), size: font_size, bold: false, italic: false };
    let mut engine = engine().lock().unwrap_or_else(|e| e.into_inner());
    let (tw, th) = engine.measure(&spec);
    // Room around the layout box for glyphs that overhang it.
    let margin = (font_size * 0.5).ceil();
    let (w, h) = ((tw.ceil() + margin * 2.0).max(1.0) as u32, (th.ceil() + margin * 2.0).max(1.0) as u32);
    let mut canvas = Pixmap::new(w, h)?;
    engine.draw(&mut canvas, &spec, Rgba8::WHITE, margin, margin, 1.0);
    drop(engine);
    trim(&canvas)
}

/// The smallest part of `pixmap` holding every pixel that is not fully transparent.
fn trim(pixmap: &Pixmap) -> Option<Pixmap> {
    let (w, h) = (pixmap.width() as usize, pixmap.height() as usize);
    let pixels = pixmap.pixels();
    let (mut left, mut top, mut right, mut bottom) = (w, h, 0, 0);
    for y in 0..h {
        for x in 0..w {
            if pixels[y * w + x].alpha() != 0 {
                left = left.min(x);
                top = top.min(y);
                right = right.max(x + 1);
                bottom = bottom.max(y + 1);
            }
        }
    }
    if right <= left || bottom <= top {
        return None;
    }
    let rect = tiny_skia::IntRect::from_xywh(left as i32, top as i32, (right - left) as u32, (bottom - top) as u32)?;
    pixmap.clone_rect(rect)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glyph_reads_code_point_sequences() {
        assert_eq!(glyph("1f600"), "\u{1f600}");
        assert_eq!(glyph("1f44b 1f3fd"), "\u{1f44b}\u{1f3fd}");
        assert_eq!(glyph("1f1fa-1f1f8"), "\u{1f1fa}\u{1f1f8}");
        assert_eq!(glyph(" 2764  fe0f "), "\u{2764}\u{fe0f}");
        assert_eq!(glyph("zz"), "");
        assert_eq!(glyph(""), "");
    }

    #[test]
    fn nothing_to_draw_gives_none() {
        assert!(render("", 48, PREVIEW_PADDING).is_none());
        assert!(render("1f600", 0, PREVIEW_PADDING).is_none());
    }

    #[test]
    fn trim_crops_to_visible_pixels() {
        let mut p = Pixmap::new(10, 8).unwrap();
        p.fill_rect(tiny_skia::Rect::from_xywh(3.0, 2.0, 4.0, 3.0).unwrap(), &crate::solid(Rgba8::WHITE), Transform::identity(), None);
        let t = trim(&p).unwrap();
        assert_eq!((t.width(), t.height()), (4, 3));
        assert!(trim(&Pixmap::new(4, 4).unwrap()).is_none());
    }

    /// A drawn emoji fits inside the padding and is centered. Needs an emoji font, so it passes trivially without one.
    #[test]
    fn emoji_fits_inside_padding() {
        let Some(p) = render("1f600", 160, STICKER_PADDING) else { return };
        assert_eq!((p.width(), p.height()), (160, 160));
        let t = trim(&p).unwrap();
        assert!(t.width() <= 134 && t.height() <= 134, "{}x{}", t.width(), t.height());
        assert!(t.width() >= 120 || t.height() >= 120, "{}x{}", t.width(), t.height());
    }
}
