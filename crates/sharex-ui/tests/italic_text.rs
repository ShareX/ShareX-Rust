//! Text asked for in italics (`.italic()`: the Photo editor's Background layer and its Paths panel's work path and
//! shape path rows; italic text boxes in the editors) is drawn slanted in the window's font and in Inter, as the C#
//! app draws it. The bundled Inter has no italic face, and the UI font may have none either, so this needs a text
//! system that slants an upright face when no italic exists: GPUI Fast does on macOS and Linux, and DirectWrite on
//! Windows. GPUI Kit 0.12 on `gpui-pre` drew it upright on macOS (#1615).
//!
//! It runs without the test harness: macOS makes the platform only on the main thread.

use gpui::{Font, FontRun, FontStyle, RenderGlyphParams, point, px};
use sharex_ui::fonts::{FILES, INTER, font};
use std::borrow::Cow;

fn main() {
    // The platform stays alive while its text system is used (Windows tears COM down when it drops).
    let platform = gpui::platform::current_platform(false);
    let text_system = platform.text_system();
    text_system.add_fonts(FILES.iter().map(|f| Cow::Borrowed(*f)).collect()).unwrap();
    let ui_font = sharex_ui::Theme::new(sharex_theme::ThemeKind::Dark).font_family;
    let families = if ui_font == INTER { vec![INTER] } else { vec![ui_font, INTER] };
    for family in families {
        // An `l`, a straight upright stem, drawn at 13px and 2x: how far right the ink of its top third sits from the
        // ink of its bottom third. An upright stem doesn't lean; an italic one leans right.
        let stem = |style: FontStyle| {
            let font_id = text_system.font_id(&Font { style, ..font(family) }).unwrap();
            let layout = text_system.layout_line("l", px(13.0), &[FontRun { len: 1, font_id }]);
            let run = &layout.runs[0];
            let params = RenderGlyphParams {
                font_id: run.font_id,
                glyph_id: run.glyphs[0].id,
                font_size: px(13.0),
                subpixel_variant: point(0, 0),
                scale_factor: 2.0,
                is_emoji: false,
                subpixel_rendering: false,
                dilation: 0,
            };
            let bounds = text_system.glyph_raster_bounds(&params).unwrap();
            let (size, pixels) = text_system.rasterize_glyph(&params, bounds).unwrap();
            let (w, h) = (size.width.0 as usize, size.height.0 as usize);
            assert!(w > 0 && h > 2, "{family} {style:?}: no ink");
            let channels = pixels.len() / (w * h);
            // The mean x of the ink in rows `rows`, weighted by coverage: the last channel, which is the only one for
            // greyscale text, or alpha in a 4-byte raster. Subpixel rendering is off above because Windows' subpixel
            // raster leaves alpha 0.
            let centre = |rows: std::ops::Range<usize>| {
                let (mut sum, mut ink) = (0.0, 0.0);
                for y in rows.clone() {
                    for x in 0..w {
                        let a = pixels[(y * w + x) * channels + channels - 1] as f32;
                        sum += a * x as f32;
                        ink += a;
                    }
                }
                assert!(ink > 0.0, "{family} {style:?}: no ink in rows {rows:?} of {h}");
                sum / ink
            };
            (run.font_id, centre(0..h / 3) - centre(h - h / 3..h))
        };
        let (upright, italic) = (stem(FontStyle::Normal), stem(FontStyle::Italic));
        assert_ne!(upright.0, italic.0, "{family}: italic text is drawn with the upright face");
        assert!(
            italic.1 - upright.1 > 1.5,
            "{family}: an italic l leans {:.2}px right, the upright one {:.2}px",
            italic.1,
            upright.1
        );
        println!("{family}: an italic l leans {:.2}px right, the upright one {:.2}px", italic.1, upright.1);
    }
    println!("test italic_text_is_slanted_in_the_ui_fonts ... ok");
}
