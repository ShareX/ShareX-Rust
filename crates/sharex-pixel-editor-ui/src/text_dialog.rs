//! The Text tool's dialog (`TextDialog.ShowAsync`): the text, the font (the two built-in pixel fonts, then the
//! installed families), its size, bold, italic and antialiasing, and a preview; OK pastes the text, drawn in the
//! foreground colour, as floating pixels where the tool was pressed.
//!
//! A system font is drawn as `PixelFont.RenderSystem` draws it with Skia: the Photo editor's [`Font`] stands in for
//! `SKFont` (the family's face, metrics, advances and outlines), filled by tiny-skia, then
//! [`pixel_font::finish_system_text`] colours and crops it (`DIFFERENCES.md`).

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use gpui::{Context, IntoElement, ParentElement, RenderImage, SharedString, Styled, Window, div, img, px};
use sharex_l10n::{pixel_editor as s, tr};
use sharex_photo_editor::font::{self, Font};
use sharex_photo_editor::geometry::Point;
use sharex_photo_editor_ui::form::FormView;
use sharex_pixel_editor::{PixelBuffer, pixel_font};
use sharex_theme::Rgba8;
use sharex_ui::hsla;

use crate::window::PixelEditorWindow;

/// `Form.Number`'s box: 124 wide with the spinner.
const NUMBER_WIDTH: f32 = 124.0;
/// The preview's checker (`Ui.Checker(0xFF8C8C8C, 0xFFA6A6A6, 4)`).
const CHECKER: (Rgba8, Rgba8, f32) = (Rgba8::rgb(0x8C8C8C), Rgba8::rgb(0xA6A6A6), 4.0);

/// The fonts the dialog offers: the built-in pixel fonts, then every installed family in order.
pub(crate) fn font_names() -> Vec<String> {
    let mut names = vec![pixel_font::BUILT_IN_NAME.to_owned(), pixel_font::BUILT_IN_MONO_NAME.to_owned()];
    names.extend(font::families().iter().cloned());
    names
}

/// `TextDialog`'s `Render`: nothing for blank text; the built-in font at whole steps of its 7 pixel height (size / 8,
/// at least 1), or a system font.
pub(crate) fn render_text(text: &str, font: &str, size: i32, bold: bool, italic: bool, antialias: bool, color: u32) -> Option<PixelBuffer> {
    if text.trim().is_empty() {
        return None;
    }
    if pixel_font::is_built_in(font) {
        return pixel_font::render_built_in(text, color, (size / 8).max(1), font == pixel_font::BUILT_IN_MONO_NAME);
    }
    render_system(text, font, size, bold, italic, antialias, color)
}

/// `PixelFont.RenderSystem`: each line drawn white from its outlines at the layout's origins, aliased unless
/// `antialias` (with the font's whole-pixel metrics then, as Skia's aliased text has), then coloured and cropped.
pub(crate) fn render_system(text: &str, family: &str, size: i32, bold: bool, italic: bool, antialias: bool, color: u32) -> Option<PixelBuffer> {
    let mut font = Font::new(family, bold, italic, size as f32);
    font.aliased = !antialias;
    let metrics = font.metrics();
    let lines = pixel_font::text_lines(text);
    let widths: Vec<f32> = lines.iter().map(|l| font.measure_text(l)).collect();
    let layout = pixel_font::system_text_layout(&widths, metrics.ascent, metrics.descent, font.leading(), size)?;
    let mut pixmap = tiny_skia::Pixmap::new(layout.width as u32, layout.height as u32)?;
    let mut paint = tiny_skia::Paint::default();
    paint.set_color(tiny_skia::Color::WHITE);
    paint.anti_alias = antialias;
    for (line, &(x, y)) in lines.iter().zip(&layout.origins) {
        font.for_each_glyph_path(line, Point { x, y }, 0.0, None, |path| {
            pixmap.fill_path(&path, &paint, tiny_skia::FillRule::Winding, tiny_skia::Transform::identity(), None);
        });
    }
    let coverage: Vec<u32> = pixmap.pixels().iter().map(|p| (u32::from(p.alpha()) << 24) | 0x00FF_FFFF).collect();
    pixel_font::finish_system_text(&PixelBuffer::from_pixels(layout.width, layout.height, coverage), antialias, color)
}

impl PixelEditorWindow {
    /// The Text tool pressed at (`x`, `y`): `TextDialog.ShowAsync`, then the text pasted there as floating pixels. The
    /// font settings are remembered on OK.
    pub(crate) fn text_dialog(&mut self, x: i32, y: i32, window: &mut Window, cx: &mut Context<Self>) {
        let settings = &self.editor.settings;
        let color = self.editor.foreground();
        let names = font_names();
        let chosen = names.iter().position(|n| *n == settings.text_font).unwrap_or(0);
        let text = Rc::new(RefCell::new(String::new()));
        let font = Rc::new(Cell::new(chosen));
        let size = Rc::new(Cell::new(settings.text_size));
        let (bold, italic, antialias) = (Rc::new(Cell::new(settings.text_bold)), Rc::new(Cell::new(settings.text_italic)), Rc::new(Cell::new(settings.text_antialias)));
        let names = Rc::new(names);
        let render = {
            let (text, font, size, bold, italic, antialias, names) = (text.clone(), font.clone(), size.clone(), bold.clone(), italic.clone(), antialias.clone(), names.clone());
            Rc::new(move || render_text(&text.borrow(), &names[font.get()], size.get(), bold.get(), italic.get(), antialias.get(), color))
        };
        let build = {
            let (text, font, size, bold, italic, antialias, names, render) = (text.clone(), font.clone(), size.clone(), bold.clone(), italic.clone(), antialias.clone(), names.clone(), render.clone());
            move |form: &mut FormView, window: &mut Window, cx: &mut Context<FormView>| {
                form.text_area(tr(s::Text_Text), text, window, cx);
                form.combo(tr(s::Text_Font), names.iter().map(|n| SharedString::from(n.clone())).collect(), font);
                form.number(tr(s::Options_Size), 4, 256, size, 1, NUMBER_WIDTH, true, window, cx);
                form.check(tr(s::Text_Bold), bold);
                form.check(tr(s::Text_Italic), italic);
                form.check(tr(s::Text_Antialias), antialias);
                form.note(tr(s::Text_Note));
                // The preview: shown once something changes, as `Changed` sets it.
                let preview: Rc<RefCell<Option<Arc<RenderImage>>>> = Rc::new(RefCell::new(None));
                let shown = preview.clone();
                form.full(move |_, _, _| preview_box(shown.borrow().clone()));
                form.on_any_change(move |_, window, _| {
                    let image = render().and_then(|b| crate::start_screen::render_image(&b));
                    if let Some(old) = preview.replace(image) {
                        let _ = window.drop_image(old);
                    }
                });
            }
        };
        self.properties_dialog(tr(s::Tool_Text).to_owned(), 440.0, build, move |v, _, cx| {
            let set = &mut v.editor.settings;
            set.text_font = names[font.get()].clone();
            set.text_size = size.get();
            set.text_bold = bold.get();
            set.text_italic = italic.get();
            set.text_antialias = antialias.get();
            if let Some(image) = render()
                && v.editor.sprite().is_some()
            {
                v.tools.paste_floating(&mut v.editor, image, x, y, tr(s::Tool_Text));
            }
            v.after_tool(cx);
        }, |_, _, _| {}, window, cx);
    }
}

/// The preview's box: 96 high over the checker, 6 in, the image at its own size on the left and in the middle, cut
/// at the box (`Border` with `ClipToBounds`, an `Image` with `Stretch.None`).
fn preview_box(image: Option<Arc<RenderImage>>) -> gpui::AnyElement {
    let (light, dark, cell) = CHECKER;
    let checker = gpui::canvas(
        |_, _, _| (),
        move |b, _, window, _| {
            let (w, h) = (f32::from(b.size.width), f32::from(b.size.height));
            for row in 0..(h / cell).ceil() as i32 {
                for col in 0..(w / cell).ceil() as i32 {
                    let color = if (row + col) % 2 == 0 { light } else { dark };
                    let at = gpui::point(b.origin.x + px(col as f32 * cell), b.origin.y + px(row as f32 * cell));
                    let size = gpui::size(px(cell.min(w - col as f32 * cell)), px(cell.min(h - row as f32 * cell)));
                    window.paint_quad(gpui::fill(gpui::Bounds::new(at, size), hsla(color)));
                }
            }
        },
    )
    .absolute()
    .inset_0();
    let picture = image.map(|image| {
        let size = image.size(0);
        img(gpui::ImageSource::Render(image)).w(px(size.width.0 as f32)).h(px(size.height.0 as f32)).flex_none()
    });
    div()
        .w_full()
        .h(px(96.0))
        .relative()
        .overflow_hidden()
        .child(checker)
        .child(div().absolute().inset(px(6.0)).flex().items_center().overflow_hidden().children(picture))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blank_text_draws_nothing_and_the_built_in_font_grows_in_whole_steps() {
        assert!(render_text("  \n ", pixel_font::BUILT_IN_NAME, 12, false, false, false, 0xFF00_0000).is_none());
        let small = render_text("A", pixel_font::BUILT_IN_NAME, 12, false, false, false, 0xFF00_0000).unwrap();
        let big = render_text("A", pixel_font::BUILT_IN_NAME, 16, false, false, false, 0xFF00_0000).unwrap();
        assert_eq!((big.width(), big.height()), (small.width() * 2, small.height() * 2));
        assert_eq!(small.height(), 7);
    }

    #[test]
    fn system_text_is_drawn_in_the_colour_and_cropped() {
        // Any installed family does: an unknown name falls back to the system's default face. A system without fonts
        // has nothing to draw with.
        if font::families().is_empty() {
            return;
        }
        let image = render_system("Hi\nthere", "No Such Family", 24, false, false, false, 0xFF11_2233).expect("text");
        assert!(image.width() > 10 && image.height() > 24);
        // Aliased: every pixel is the colour or nothing.
        assert!(image.pixels().iter().all(|&p| p == 0 || p == 0xFF11_2233));
        let smooth = render_system("Hi", "No Such Family", 24, false, false, true, 0xFF11_2233).expect("text");
        assert!(smooth.pixels().iter().any(|&p| p >> 24 != 0 && p >> 24 != 0xFF));
        // The rows and columns at the edges hold text.
        assert!((0..image.width()).any(|x| image.get(x, 0) != 0));
        assert!((0..image.height()).any(|y| image.get(0, y) != 0));
    }
}
