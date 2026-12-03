//! The Image Editor effects' text (`sharex_imaging::effects::skia::TextBackend`) drawn with this crate's glyph pipeline,
//! as C#'s effects draw it through SkiaSharp: `SKTypeface.FromFamilyName`, `SKFont.Metrics`, `SKFont.MeasureText`,
//! `SKFont.GetTextPath` and `SKCanvas.DrawText` with a solid anti-aliased paint (#1114).
//!
//! `sharex-imaging` can't depend on this crate, which depends on it, so the app calls [`install`] at startup.

use sharex_imaging::effects::skia::{FontMetrics, FontSpec, TextBackend, set_text_backend};
use tiny_skia::{PathBuilder, PixmapMut, Transform};

use crate::color::Color;
use crate::font::Font;
use crate::geometry::{Matrix, Point};

struct EffectText;

static BACKEND: EffectText = EffectText;

/// Makes every effect draw and measure its text with the system's glyph masks, as Skia does.
pub fn install() {
    set_text_backend(&BACKEND);
}

/// `new SKFont(SKTypeface.FromFamilyName(family, weight, Normal, slant) ?? SKTypeface.Default, size)`, with SkFont's
/// defaults: no subpixel positioning.
fn font(spec: &FontSpec) -> Font {
    let mut font = Font::with_weight(spec.family, spec.weight, spec.italic, spec.size);
    font.subpixel = false;
    font
}

/// `SKCanvas`'s matrix as `SKMatrix` holds it.
fn matrix(t: Transform) -> Matrix {
    Matrix::new([t.sx, t.kx, t.tx, t.ky, t.sy, t.ty, 0.0, 0.0, 1.0])
}

impl TextBackend for EffectText {
    fn metrics(&self, spec: &FontSpec) -> FontMetrics {
        let font = font(spec);
        let m = font.metrics();
        FontMetrics { ascent: m.ascent, descent: m.descent, leading: font.leading() }
    }

    fn measure(&self, spec: &FontSpec, text: &str) -> f32 {
        font(spec).measure_text(text)
    }

    fn path(&self, spec: &FontSpec, text: &str, x: f32, y: f32) -> Option<tiny_skia::Path> {
        let mut pb = PathBuilder::new();
        font(spec).append_text_path_as_path(&mut pb, text, Point::new(x, y));
        pb.finish()
    }

    fn draw(&self, target: &mut PixmapMut<'_>, spec: &FontSpec, text: &str, x: f32, y: f32, color: [u8; 4], transform: Transform) {
        let color = Color::rgba(color[0], color[1], color[2], color[3]);
        crate::glyphs::draw_run(target, &font(spec), text, Point::new(x, y), None, color, &matrix(transform));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPEC: FontSpec = FontSpec { family: "Arial", size: 24.0, weight: 400, italic: false };

    #[test]
    fn the_matrix_keeps_skias_order() {
        let t = Transform::from_row(1.0, 2.0, 3.0, 4.0, 5.0, 6.0);
        assert_eq!(matrix(t).to_transform(), Some(t));
    }

    #[test]
    fn measures_and_draws_as_the_font_does() {
        let font = font(&SPEC);
        assert_eq!(BACKEND.measure(&SPEC, "Text"), font.measure_text("Text"));
        let m = BACKEND.metrics(&SPEC);
        assert!(m.ascent < 0.0 && m.descent > 0.0 && m.leading >= 0.0);
        let mut pixmap = tiny_skia::Pixmap::new(80, 40).unwrap();
        BACKEND.draw(&mut pixmap.as_mut(), &SPEC, "Text", 4.0, 28.0, [255, 0, 0, 255], Transform::identity());
        assert!(pixmap.pixels().iter().any(|p| p.alpha() > 0), "the text was drawn");
        assert!(BACKEND.path(&SPEC, "Text", 0.0, 0.0).is_some());
        assert!(BACKEND.path(&SPEC, " ", 0.0, 0.0).is_none());
    }
}
