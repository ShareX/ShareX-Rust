//! The text box over a text annotation or speech balloon being edited, shared by the Image Editor and Region Capture
//! (`CreateCreationTextEditor`, `CreateTextEditor`, `SpeechBalloonAnnotation.CreateTextEditor`,
//! `AnnotationTextEditorHelper`). Enter ends the edit; Shift+Enter and Ctrl+Enter start a new line.

use crate::toolbar::ToolbarHost;
use gpui::component::input::{InputEvent, Textarea, TextareaState};
use gpui::component::Sizable as _;
use gpui::{div, px, AnyElement, AppContext, Context, Entity, InteractiveElement, IntoElement, ParentElement, Pixels, Point, SharedString, Styled, Subscription, Window};
use sharex_annotate::{Annotation, Kind, Rgba8, TextStyle};
use sharex_ui::hsla;
use uuid::Uuid;

/// The text area's own padding at its smallest size, which the box compensates for.
const TEXTAREA_PADDING: f32 = 4.0;

/// An open text box.
pub struct TextBox {
    pub id: Uuid,
    pub state: Entity<TextareaState>,
    /// A new text annotation (white border, grows with the text) rather than an edit of an existing one (gray border,
    /// wraps at the annotation width).
    pub creating: bool,
    _subscription: Subscription,
}

/// A view that shows the text box: it keeps it and reacts after a commit.
pub trait TextBoxHost: ToolbarHost {
    fn text_box(&self) -> Option<&TextBox>;
    fn text_box_mut(&mut self) -> &mut Option<TextBox>;
    /// After the text was committed (the editor grows the canvas and takes the focus back).
    fn text_committed(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {}
    /// After the text being typed changed (the editor grows the canvas for a new text).
    fn text_changed(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {}
}

/// Opens or closes the text box to match the editor's text editing state.
pub fn sync_text_box<H: TextBoxHost>(host: &mut H, window: &mut Window, cx: &mut Context<H>) {
    let editing = host.editor().editing_text();
    if host.text_box().map(|t| t.id) == editing {
        return;
    }
    *host.text_box_mut() = None;
    let Some(id) = editing else { return };
    let (text, balloon) = match host.editor().document.find(id).map(|a| &a.kind) {
        Some(Kind::SpeechBalloon { text, .. }) => (text.clone(), true),
        Some(Kind::Text { text, .. }) => (text.clone(), false),
        _ => (String::new(), false),
    };
    // A new text annotation has no text yet: its box grows with the text instead of wrapping.
    let creating = !balloon && host.editor().creating_text() == Some(id);
    let state = cx.new(|cx| TextareaState::new(window, cx).soft_wrap(!creating).submit_on_enter(true).auto_grow(1, 1000).default_value(text));
    // The box fits its text, so it never shows scroll bars.
    state.update(cx, |s, _| s.set_scrollbar_renderer(Some(std::rc::Rc::new(|_, _, _| gpui::Empty.into_any_element()))));
    let subscription = cx.subscribe_in(&state, window, |host: &mut H, state, event: &InputEvent, window, cx| match event {
        InputEvent::Change => {
            let value = state.read(cx).value().to_string();
            let changes = host.editor_mut().set_editing_text(&value);
            host.apply(changes, window, cx);
            host.text_changed(window, cx);
        }
        // Ctrl+Enter submits in the text area; here it adds a line like Shift+Enter.
        InputEvent::PressEnter { secondary: true, .. } => {
            state.update(cx, |s, cx| s.replace("\n", window, cx));
            let value = state.read(cx).value().to_string();
            let changes = host.editor_mut().set_editing_text(&value);
            host.apply(changes, window, cx);
            host.text_changed(window, cx);
        }
        InputEvent::PressEnter { shift: false, .. } | InputEvent::Blur => commit_text_box(host, window, cx),
        _ => {}
    });
    state.update(cx, |s, cx| s.focus(window, cx));
    *host.text_box_mut() = Some(TextBox { id, state, creating, _subscription: subscription });
}

/// Ends text editing with the text box's text (`TextAnnotation.SetCreatedText`).
pub fn commit_text_box<H: TextBoxHost>(host: &mut H, window: &mut Window, cx: &mut Context<H>) {
    let Some(tb) = host.text_box_mut().take() else { return };
    let value = tb.state.read(cx).value().to_string();
    let changes = host.editor_mut().finish_text_edit(&value, |a| match &a.kind {
        Kind::Text { text, style } => sharex_render::text_natural_size(text, style, a.stroke_width),
        _ => (0.0, 0.0),
    });
    host.apply(changes, window, cx);
    host.text_committed(window, cx);
}

/// The text box over the annotation being edited. `to_window` maps image pixels to window coordinates and `zoom` is
/// window pixels per image pixel.
pub fn text_box_element<H: TextBoxHost>(host: &H, to_window: impl Fn(sharex_annotate::Point) -> Point<Pixels>, zoom: f32) -> Option<AnyElement> {
    let tb = host.text_box()?;
    let a = host.editor().document.find(tb.id)?;
    match &a.kind {
        Kind::Text { style, text } => Some(text_box(a, text, style, &tb.state, tb.creating, &to_window, zoom)),
        Kind::SpeechBalloon { style, .. } => Some(balloon_text_box(a, style, &tb.state, &to_window, zoom)),
        _ => None,
    }
}

/// A text annotation's box: transparent, 1px border, padding 4, in the annotation's font and text color. A new text
/// has a white border and grows with its text (`CreateCreationTextEditor`); an existing one has a gray border and wraps
/// at the annotation's width (`CreateTextEditor`, at least 20 x 20).
fn text_box(a: &Annotation, text: &str, style: &TextStyle, state: &Entity<TextareaState>, creating: bool, to_window: &dyn Fn(sharex_annotate::Point) -> Point<Pixels>, zoom: f32) -> AnyElement {
    let bounds = sharex_render::text_bounds(a);
    let origin = to_window(bounds.top_left());
    let font_size = style.font_size * zoom;
    let line = font_size * sharex_render::text::LINE_HEIGHT;
    let pad = 4.0 * zoom;
    // The text area pads its text 4px a side and keeps 10px for the caret on the right.
    let extra = 2.0 * TEXTAREA_PADDING + 10.0;
    let (inner, min_height) = if creating {
        let (w, _) = sharex_render::text_natural_size(text, style, 0.0);
        let w = (w - 2.0 * sharex_render::TEXT_PADDING).max(0.0) * zoom;
        // Room for the text system measuring the text a little wider than the drawn outlines.
        ((w + font_size * 0.25).max(line), line)
    } else {
        let w = bounds.width().max(20.0) * zoom - 2.0 * pad - 2.0;
        (w.max(1.0), bounds.height().max(20.0) * zoom - 2.0 * pad - 2.0)
    };
    let border = if creating { Rgba8::WHITE } else { Rgba8::argb(0xFF808080) };
    let text = div()
        .id("text-box")
        .occlude()
        .absolute()
        .left(origin.x)
        .top(origin.y)
        .border_1()
        .border_color(hsla(border))
        .p(px(pad))
        .min_h(px(min_height + 2.0 * pad + 2.0))
        .flex()
        .flex_col()
        .justify_center()
        .child(text_font(
            Textarea::new(state)
                .appearance(false)
                .with_size(gpui::component::Size::XSmall)
                .ml(px(-TEXTAREA_PADDING))
                .mr(px(-TEXTAREA_PADDING - 10.0))
                .w(px(inner + extra))
                .flex_none()
                .line_height(px(line)),
            style,
            font_size,
            style.color,
        ));
    text_font(text, style, font_size, style.color).into_any_element()
}

/// A speech balloon's box: over the body, padding 12, the text centered vertically, on the fill color
/// (`SpeechBalloonAnnotation.CreateTextEditor`, `ApplySpeechBalloonTextEditorLayout`).
fn balloon_text_box(a: &Annotation, style: &TextStyle, state: &Entity<TextareaState>, to_window: &dyn Fn(sharex_annotate::Point) -> Point<Pixels>, zoom: f32) -> AnyElement {
    let body = a.rect();
    let origin = to_window(body.top_left());
    let (foreground, background) = balloon_editor_colors(style.color, a.fill_color);
    let font_size = style.font_size * zoom;
    let text = div()
        .id("balloon-text")
        .occlude()
        .absolute()
        .left(origin.x)
        .top(origin.y)
        .w(px(body.width() * zoom))
        .h(px(body.height() * zoom))
        .bg(hsla(background))
        .p(px(sharex_annotate::balloon::TEXT_PADDING * zoom))
        .flex()
        .flex_col()
        .justify_center()
        .overflow_hidden()
        // The text area pads its text (4px a side at the smallest size) and wraps 10px before its right edge (room for
        // the caret), so it reaches out by those amounts: text starts at the balloon's padding and text that fits the
        // balloon (auto size) stays on one line. Its own line height is a fixed 1.25rem, so it is set to follow the font
        // size like the drawn text.
        .child(text_font(
            Textarea::new(state)
                .appearance(false)
                .with_size(gpui::component::Size::XSmall)
                .ml(px(-TEXTAREA_PADDING))
                .w(px((body.width() - 2.0 * sharex_annotate::balloon::TEXT_PADDING).max(0.0) * zoom + 2.0 * TEXTAREA_PADDING + 10.0))
                .flex_none()
                .line_height(px(font_size * sharex_render::text::LINE_HEIGHT)),
            style,
            font_size,
            foreground,
        ));
    text_font(text, style, font_size, foreground).into_any_element()
}

/// The font of a text box.
fn text_font<E: Styled>(e: E, style: &TextStyle, font_size: f32, color: Rgba8) -> E {
    let mut e = e.font_family(SharedString::from(style.font_family.clone())).text_size(px(font_size)).text_color(hsla(color));
    if style.bold {
        e = e.font_weight(gpui::FontWeight::BOLD);
    }
    if style.italic {
        e = e.italic();
    }
    e
}

/// The speech balloon text box's text and background colors (`GetTextEditorColors`): text too close in brightness to
/// the fill turns black or white, and a (nearly) transparent fill gets a translucent backdrop behind the text.
fn balloon_editor_colors(text: Rgba8, fill: Rgba8) -> (Rgba8, Rgba8) {
    let lum = |c: Rgba8| (0.299 * c.r as f32 + 0.587 * c.g as f32 + 0.114 * c.b as f32) / 255.0;
    let mut foreground = text;
    if fill.a as f32 / 255.0 > 0.1 && (lum(text) - lum(fill)).abs() < 0.3 {
        foreground = if lum(fill) > 0.5 { Rgba8::BLACK } else { Rgba8::WHITE };
    }
    let background = if fill.a < 20 {
        if foreground.r > 127 { Rgba8::argb(0xAA000000) } else { Rgba8::argb(0xAAFFFFFF) }
    } else {
        fill
    };
    (foreground, background)
}

#[cfg(test)]
mod tests {
    use super::balloon_editor_colors;
    use sharex_annotate::Rgba8;

    #[test]
    fn balloon_text_stands_out_from_the_fill() {
        // White text on a white balloon turns black.
        assert_eq!(balloon_editor_colors(Rgba8::WHITE, Rgba8::WHITE).0, Rgba8::BLACK);
        // A transparent balloon gets a translucent backdrop.
        assert_eq!(balloon_editor_colors(Rgba8::WHITE, Rgba8::TRANSPARENT).1, Rgba8::argb(0xAA000000));
        assert_eq!(balloon_editor_colors(Rgba8::BLACK, Rgba8::rgb(0x336699)), (Rgba8::BLACK, Rgba8::rgb(0x336699)));
    }
}
