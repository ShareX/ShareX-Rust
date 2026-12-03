//! Editing a type layer's text on the canvas (`PhotoEditorWindow.TextEditing.cs`): the core's [`TextEditing`] keeps
//! the document side; the window shows the text box over the canvas, inline in the layer's own font for horizontal
//! text without a transform, else a dark box below the text, and ends the editing on Escape (cancel), Ctrl+Enter
//! (commit), a command, another document or a history change.

use sharex_ui::border::ScaledBorder;
use sharex_ui::fonts::TextFont as _;
use gpui::component::input::{InputEvent, Textarea, TextareaState};
use gpui::prelude::*;
use gpui::{AnyElement, Context, Entity, Subscription, Window, div, px};
use sharex_photo_editor::layer::LayerContent;
use sharex_photo_editor::text::{TextAlignment, TextContent};
use sharex_photo_editor::tools::TextEditing;
use sharex_ui::hsla;

use crate::window::PhotoEditorWindow;

/// The editing the window holds while a text box is open (`_editingText`, `_textEditor`).
pub(crate) struct TextEditor {
    pub(crate) core: TextEditing,
    pub(crate) input: Option<Entity<TextareaState>>,
    _subscription: Option<Subscription>,
}

impl TextEditor {
    pub(crate) fn new(core: TextEditing) -> Self {
        TextEditor { core, input: None, _subscription: None }
    }
}

/// Where and how the box shows (`PositionTextEditor`), in canvas pixels.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct BoxPlacement {
    pub left: f32,
    pub top: f32,
    pub inline: bool,
    pub font_size: f32,
    pub line_height: Option<f32>,
    pub width: Option<f32>,
    pub min_height: f32,
}

/// `PositionTextEditor`'s maths: inline, the box's top left one pixel up and left of the block's (so its 1px border
/// sits outside the text), the font scaled by the zoom (at least 4), the line height the leading's, a paragraph's box
/// its size; otherwise a 260 by 80 box 8 below the block.
pub(crate) fn placement(text: &TextContent, doc_to_screen: impl Fn(f32, f32) -> (f32, f32), zoom: f32) -> BoxPlacement {
    let block = text.block_bounds();
    if TextEditing::is_inline(text) {
        let (x, y) = doc_to_screen(block.left, block.top);
        let paragraph = text.is_paragraph();
        BoxPlacement {
            left: x - 1.0,
            top: y - 1.0,
            inline: true,
            font_size: (text.font_size * zoom).max(4.0),
            line_height: Some(text.font_size * text.leading * zoom),
            width: paragraph.then_some(text.box_size.width * zoom),
            min_height: if paragraph { text.box_size.height * zoom } else { 0.0 },
        }
    } else {
        let (x, y) = doc_to_screen(block.left, block.bottom);
        BoxPlacement { left: x, top: y + 8.0, inline: false, font_size: 14.0, line_height: None, width: Some(260.0), min_height: 80.0 }
    }
}

impl PhotoEditorWindow {
    /// The text layer being edited, as the document has it now.
    /// The layer as the document has it, or as last seen once it has left the document (C#'s box stays).
    fn edited_text(&self) -> Option<&TextContent> {
        let editor = self.text_editing.as_ref()?;
        let doc = &self.docs[self.active?].doc;
        match doc.find_layer(editor.core.layer()).map(|l| &l.content) {
            Some(LayerContent::Text(t)) => Some(t),
            _ => Some(editor.core.live()),
        }
    }

    /// `BeginTextEditing`'s box: made with the layer's text, the keyboard in it with the caret at the end; its changes
    /// go to the layer (`TextChanged`).
    pub(crate) fn open_text_box(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(text) = self.edited_text().map(|t| (t.text.clone(), t.is_paragraph())) else { return };
        let (value, wrap) = text;
        let input = cx.new(|cx| TextareaState::new(window, cx).soft_wrap(wrap).auto_grow(1, 10_000).default_value(value.clone()));
        let subscription = cx.subscribe_in(&input, window, |v: &mut PhotoEditorWindow, input, e: &InputEvent, window, cx| {
            if let InputEvent::Change = e {
                let text = input.read(cx).value().to_string();
                v.text_changed(&text, window, cx);
            }
        });
        let end = value.len();
        input.update(cx, |s, cx| s.set_selected_range(end..end, cx));
        // The keyboard goes to the box once the event that opened it is over (`Dispatcher.UIThread.Post(...,
        // Loaded)`): a press that opened it would take it back for the window as it ends.
        let for_focus = input.clone();
        cx.defer_in(window, move |v, window, cx| {
            if v.text_editing.as_ref().and_then(|e| e.input.as_ref()).is_some_and(|i| *i == for_focus) {
                for_focus.update(cx, |s, cx| s.focus(window, cx));
            }
        });
        if let Some(editor) = self.text_editing.as_mut() {
            editor.input = Some(input);
            editor._subscription = Some(subscription);
        }
        cx.notify();
    }

    /// The box's `TextChanged`: the layer takes the text and the canvas redraws.
    fn text_changed(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mut editor) = self.text_editing.take() else { return };
        self.with_tools(window, cx, |_, h| editor.core.set_text(h, text));
        // The editing may have ended meanwhile (it can't from setting text); keep this one.
        if self.text_editing.is_none() {
            self.text_editing = Some(editor);
        }
        if let Some(i) = self.active {
            let bounds = self.docs[i].doc.bounds();
            self.docs[i].display.mark_dirty(None, bounds);
        }
        cx.notify();
    }

    /// `EndTextEditing`'s box: gone, and the keyboard back on the canvas (`Canvas.Focus()`).
    pub(crate) fn close_text_box(&mut self, window: Option<&mut Window>, cx: &mut Context<Self>) {
        // `RefreshOptions` makes the options bar again, which closes its lists and menus.
        self.close_options_popup();
        if let Some(window) = window {
            window.focus(&self.focus, cx);
        }
        if let Some(i) = self.active {
            let bounds = self.docs[i].doc.bounds();
            self.docs[i].display.mark_dirty(None, bounds);
        }
        cx.notify();
    }

    /// The box over the canvas, while one is open.
    pub(crate) fn text_box_element(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let editor = self.text_editing.as_ref()?;
        let input = editor.input.clone()?;
        let text = self.edited_text()?;
        let view = &self.docs[self.active?].view;
        let zoom = view.zoom as f32;
        let place = placement(text, |x, y| {
            let (sx, sy) = view.doc_to_screen_point((x as f64, y as f64));
            (sx as f32, sy as f32)
        }, zoom);
        let accent = sharex_theme::photo_editor::palette(&sharex_ui::Theme::get(cx).palette).accent_border;
        let (bold, italic, family, align) = (text.bold || text.faux_bold, text.italic || text.faux_italic, text.font_family.clone(), text.alignment);
        // With the keyboard, the box takes the theme's focused `TextBox` look over its own (measured on the reference:
        // the field fill, a 2px accent border); without it, its own: transparent inline or dark below the text, a 1px
        // accent border. The text is the theme's text colour either way: `PhotoEditorTheme` sets the `TextPresenter`'s
        // foreground, so the `Foreground` the editor gives the `TextBox` (the layer's colour, white below the text)
        // reaches only its caret (#1241, measured with a red layer: light grey focused and unfocused).
        let focused = gpui::Focusable::focus_handle(input.read(cx), cx).is_focused(window);
        let foreground = sharex_theme::photo_editor::colors::TEXT;
        let mut boxed = div()
            .absolute()
            .left(px(place.left))
            .top(px(place.top))
            .min_w(px(20.0))
            .min_h(px(place.min_height))
            .rounded(px(if focused { 3.0 } else { 0.0 }))
            .map(|d| if focused { d.scaled_border(2.0).bg(hsla(sharex_theme::photo_editor::colors::FIELD)) } else { d.scaled_border(1.0) })
            .border_color(hsla(accent))
            .text_size(px(place.font_size))
            .text_color(hsla(foreground))
            // The box takes its presses (caret, selection, its menu): the canvas under it sees none.
            .on_any_mouse_down(|_, _, cx| cx.stop_propagation());
        if place.inline {
            boxed = boxed.text_font(family).when(bold, |d| d.font_weight(gpui::FontWeight::BOLD)).when(italic, |d| d.italic());
            if let Some(h) = place.line_height {
                boxed = boxed.line_height(px(h));
            }
            boxed = match align {
                TextAlignment::Center => boxed.text_center(),
                TextAlignment::Right => boxed.text_right(),
                _ => boxed,
            };
        } else if !focused {
            boxed = boxed.bg(gpui::rgba(0x1E1E1EDC));
        }
        // The box's own text, which is ahead of the layer's while a key is handled: sized from the layer's, the box
        // would be a character short and the area would scroll.
        let value = input.read(cx).value().to_string();
        // Unwrapped inline text: the box is as wide as its longest line (`TextBox` sizes to its text), with room for its
        // border and caret (measured: 7 more than the text).
        let width = place.width.unwrap_or_else(|| {
            let font = gpui::Font { weight: if bold { gpui::FontWeight::BOLD } else { gpui::FontWeight::NORMAL }, style: if italic { gpui::FontStyle::Italic } else { gpui::FontStyle::Normal }, ..sharex_ui::fonts::font(text.font_family.clone()) };
            let widest = value
                .split('\n')
                .map(|line| {
                    let run = gpui::TextRun { len: line.len(), font: font.clone(), color: gpui::black(), background_color: None, underline: None, strikethrough: None };
                    f32::from(window.text_system().shape_line(line.to_string().into(), px(place.font_size), &[run], None).width)
                })
                .fold(0.0f32, f32::max);
            (widest + 8.0).max(20.0)
        });
        boxed = boxed.w(px(width)).overflow_hidden();
        let lines = value.split('\n').count().max(1) as f32;
        let line_height = place.line_height.unwrap_or(place.font_size * 1.4);
        let height = (lines * line_height).max(place.min_height - 2.0);
        // The smallest size pads least (4 across, none down), which the area's place takes back so the text sits where
        // the reference's does (measured); its text size is the box's (the area's style comes last).
        // It is wider than the box by a caret and its right padding, clipped by the box, so its text never scrolls.
        // ShareX's text box flyout on a right press, as every text box has it.
        let area = sharex_ui::text_menu::textarea(
            gpui::component::Sizable::with_size(Textarea::new(&input).appearance(false), gpui::component::Size::XSmall)
                .w(px(width + 8.0))
                .ml(px(-4.0))
                .mt(px(2.0))
                .min_h(px(height))
                .text_size(px(place.font_size))
                .when_some(place.line_height, |d, h| d.line_height(px(h))),
            &input,
        );
        Some(boxed.child(area).into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_box_sits_on_the_text_or_below_it() {
        let mut text = TextContent::default();
        text.font_size = 20.0;
        text.leading = 1.2;
        text.position = sharex_photo_editor::geometry::Point::new(10.0, 30.0);
        let to_screen = |x: f32, y: f32| (x * 2.0 + 5.0, y * 2.0 + 7.0);
        let p = placement(&text, to_screen, 2.0);
        assert!(p.inline);
        let block = text.block_bounds();
        assert_eq!((p.left, p.top), (block.left * 2.0 + 5.0 - 1.0, block.top * 2.0 + 7.0 - 1.0));
        assert_eq!((p.font_size, p.line_height, p.width), (40.0, Some(48.0), None));
        // Vertical text is edited in the dark box 8 below the block.
        text.vertical = true;
        let p = placement(&text, to_screen, 2.0);
        let block = text.block_bounds();
        assert!(!p.inline);
        assert_eq!((p.left, p.top, p.width, p.min_height, p.font_size), (block.left * 2.0 + 5.0, block.bottom * 2.0 + 7.0 + 8.0, Some(260.0), 80.0, 14.0));
        // A tiny zoom keeps the inline font at 4 at least.
        text.vertical = false;
        assert_eq!(placement(&text, to_screen, 0.01).font_size, 4.0);
    }
}
