//! Text asked for in italics (`.italic()`: the Photo editor's Background layer and its Paths panel's work path and
//! shape path rows; italic text boxes in the editors) is drawn slanted in the window's font and in Inter, as the C# app draws it. The bundled Inter
//! has no italic face, and the UI font may have none either, so this needs a text system that slants an upright face
//! when no italic exists: GPUI Fast does on macOS and Linux, and DirectWrite on Windows. GPUI Kit 0.12 on `gpui-pre`
//! drew it upright on macOS (#1615).
//!
//! It runs without the test harness: macOS makes the platform only on the main thread.

use gpui::{Font, FontRun, FontStyle, RenderGlyphParams, point, px};
use sharex_ui::fonts::{FILES, INTER, font};
use std::borrow::Cow;

fn main() {
    let text_system = gpui::platform::current_platform(false).text_system();
    text_system.add_fonts(FILES.iter().map(|f| Cow::Borrowed(*f)).collect()).unwrap();
    let ui_font = sharex_ui::Theme::new(sharex_theme::ThemeKind::Dark).font_family;
    for family in [ui_font, INTER] {
        // The ink box of an `l`, a straight upright stem, at 13px and 2x: an italic stem leans, so it is wider.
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
            (run.font_id, text_system.glyph_raster_bounds(&params).unwrap().size.width.0)
        };
        let (upright, italic) = (stem(FontStyle::Normal), stem(FontStyle::Italic));
        assert_ne!(upright.0, italic.0, "{family}: italic text is drawn with the upright face");
        assert!(italic.1 > upright.1, "{family}: an italic l is {}px wide, the upright one {}px", italic.1, upright.1);
        println!("{family}: italic l {}px wide, upright {}px", italic.1, upright.1);
    }
    println!("test italic_text_is_slanted_in_the_ui_fonts ... ok");
}
