//! Form pieces of ShareX's tool windows: text boxes, combo boxes, buttons, empty states and the checkered background.

use gpui::{
    div, fill, point, prelude::FluentBuilder, px, size, App, Bounds, ElementId, FontWeight, InteractiveElement, IntoElement,
    ParentElement, SharedString, Styled, Window,
};
use sharex_theme::{Palette, Rgba8};
use crate::controls::{button_frame, button_icon, button_text, disabled_foreground, text_button_frame, ButtonContent};
use crate::{content_text, hsla, icon};

/// `ShareX.Brush.Checkered`: 30px tiles of 15px squares from the element's top-left corner.
pub fn checkered(base: Rgba8, alt: Rgba8) -> impl IntoElement {
    gpui::canvas(
        |_, _, _| (),
        move |bounds: Bounds<gpui::Pixels>, _, window: &mut Window, _: &mut App| {
            window.paint_quad(fill(bounds, hsla(base)));
            let cell = 15.0;
            let cols = (f32::from(bounds.size.width) / cell).ceil() as i32;
            let rows = (f32::from(bounds.size.height) / cell).ceil() as i32;
            for y in 0..rows {
                for x in 0..cols {
                    if (x + y) % 2 == 0 {
                        let b = Bounds::new(point(bounds.origin.x + px(x as f32 * cell), bounds.origin.y + px(y as f32 * cell)), size(px(cell), px(cell)))
                            .intersect(&bounds);
                        window.paint_quad(fill(b, hsla(alt)));
                    }
                }
            }
        },
    )
    .absolute()
    .inset_0()
}

/// A toolbar `Button` with an icon and a `TextBlock` (spacing 8), 40px tall; `active` draws the accent fill. The icon
/// follows the button's state ([`button_icon`]) and the `TextBlock` keeps its colour ([`ButtonContent::TextBlock`]).
pub fn toolbar_button(id: impl Into<ElementId>, icon_key: &'static str, label: impl Into<SharedString>, active: bool, enabled: bool, p: &Palette) -> gpui::Stateful<gpui::Div> {
    let text = if active && enabled { p.accent_foreground } else { button_text(ButtonContent::TextBlock, enabled, p).rest };
    let label: SharedString = label.into();
    crate::a11y::name(button_frame(id, p, active, !enabled), label.clone())
        .h(px(40.0))
        .px(px(10.0))
        .flex()
        .items_center()
        .gap(px(7.0))
        .font_weight(FontWeight::NORMAL)
        .text_color(hsla(text))
        .child(button_icon(icon_key, 14.0, active && enabled, enabled, p))
        .child(label)
}

/// A `Button` with a string label (height 40, padding 10,6), its text in the colour of each state
/// ([`ButtonContent::Text`]).
pub fn text_button(id: impl Into<ElementId>, label: impl Into<SharedString>, enabled: bool, p: &Palette) -> gpui::Stateful<gpui::Div> {
    let label: SharedString = label.into();
    content_text(crate::a11y::name(text_button_frame(id, ButtonContent::Text, enabled, p), label.clone()))
        .h(px(40.0))
        .px(px(10.0))
        .flex()
        .items_center()
        .justify_center()
        .font_weight(FontWeight::NORMAL)
        .child(label)
}

/// A `TextBox` frame (min height 40, padding 8,6) holding a text input.
pub fn text_box(p: &Palette) -> gpui::Div {
    text_box_with(true, p)
}

/// [`text_box`], disabled when `enabled` is false: ShareX's `TextBox:disabled` draws `Control.Background.Disabled` and
/// keeps the text in `ShareX.Brush.Text.Secondary`, with no opacity (measured on the reference's Directory indexer,
/// #504: 216 dark, 78 light), and takes no pointer.
pub fn text_box_with(enabled: bool, p: &Palette) -> gpui::Div {
    let hover = hsla(p.control_background_hover);
    content_text(div())
        .min_h(px(40.0))
        .px(px(8.0))
        .flex()
        .items_center()
        .rounded(px(4.0))
        .border_1()
        .border_color(hsla(p.border))
        .bg(hsla(if enabled { p.control_background } else { p.control_background_disabled }))
        .when(enabled, |d| d.hover(move |s| s.bg(hover)))
        .font_weight(FontWeight::NORMAL)
        .text_color(hsla(if enabled { p.text } else { p.text_secondary }))
}

/// [`text_box_with`] around the text input whose focus handle is `focus`, with a focused `TextBox`'s look
/// ([`crate::form::focused_text_box`]). [`text_box`] and [`text_box_with`] are the frame without it, for a box that
/// holds no input. Add the input and the frame's other children after it.
pub fn text_box_for(focus: &gpui::FocusHandle, enabled: bool, p: &Palette) -> gpui::Div {
    text_box_with(enabled, p).child(crate::form::focused_text_box(focus, enabled, p))
}

/// An editable `ComboBox` (`IsEditable`): a [`text_box`]-sized frame whose fill, hover, border and text part are
/// painted by [`crate::form::edit_combo_frame`] ([`crate::form::edit_combo_look`]), so the text part can cover the
/// border left of the drop-down column while the input whose focus handle is `focus` has the focus or the pointer is
/// over that part. Add the input and an [`crate::form::EDIT_COMBO_DROP_WIDTH`] drop-down column (border included)
/// after it.
pub fn edit_combo_box(focus: &gpui::FocusHandle, p: &Palette) -> gpui::Div {
    content_text(div())
        .min_h(px(40.0))
        .px(px(8.0))
        .flex()
        .items_center()
        .rounded(px(4.0))
        // Laid out as the text box's 1px border; the frame element paints it.
        .border_1()
        .border_color(gpui::transparent_black())
        .font_weight(FontWeight::NORMAL)
        .text_color(hsla(p.text))
        .child(crate::form::edit_combo_frame(focus, p))
}

/// Goes over the input of a disabled [`text_box_with`] to take the pointer, as a disabled control does. GPUI Kit's
/// `Input` draws a disabled input's text at half opacity, where ShareX's `TextBox:disabled` keeps it at full strength,
/// so a disabled text box makes its input read-only (`Input::readonly`) under this instead of disabling it, and skips
/// it in tab navigation ([`crate::focus::skip_input`]). The wheel still reaches the scroll viewer behind it.
pub fn disabled_input_cover() -> gpui::Div {
    div().absolute().inset_0().block_mouse_except_scroll()
}

/// A `ComboBox` (height 40, padding 12,7 with the chevron in a 38px column) showing `text`, or the placeholder in
/// the secondary color.
pub fn combo(id: impl Into<ElementId>, text: Option<SharedString>, placeholder: &'static str, enabled: bool, p: &Palette) -> gpui::Stateful<gpui::Div> {
    let hover = hsla(p.control_background_hover);
    div()
        .id(id)
        .h(px(40.0))
        .pl(px(8.0))
        .flex()
        .items_center()
        .rounded(px(4.0))
        .border_1()
        .border_color(hsla(p.border))
        .bg(hsla(if enabled { p.control_background } else { p.control_background_disabled }))
        .when(enabled, |d| d.hover(move |s| s.bg(hover)).cursor_pointer())
        .font_weight(FontWeight::NORMAL)
        .child(match text {
            Some(t) => div().flex_1().whitespace_nowrap().overflow_hidden().text_color(hsla(p.text)).child(t),
            None => div().flex_1().whitespace_nowrap().overflow_hidden().text_color(hsla(p.text_secondary)).child(placeholder),
        })
        .child(div().w(px(38.0)).flex().justify_center().child(icon(sharex_icons::app::CHEVRON_DOWN, 14.0, p.text)))
}

/// A centered empty state: a large icon above a line of secondary text.
pub fn empty_state(icon_key: &'static str, size: f32, color: Rgba8, text: impl Into<SharedString>, p: &Palette) -> gpui::Div {
    div()
        .absolute()
        .inset_0()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(8.0))
        .child(icon(icon_key, size, color))
        .child(div().font_weight(FontWeight::NORMAL).text_color(hsla(p.text_secondary)).child(text.into()))
}

/// Adapts a view callback to the `Fn(T, &mut Window, &mut App)` callbacks of the form controls.
pub fn by_value<T: 'static, V: 'static>(
    cx: &mut gpui::Context<V>,
    f: impl Fn(&mut V, T, &mut Window, &mut gpui::Context<V>) + 'static,
) -> impl Fn(T, &mut Window, &mut App) + 'static {
    let entity = cx.entity().downgrade();
    move |value, window, cx| {
        let _ = entity.update(cx, |this, cx| f(this, value, window, cx));
    }
}

/// A `TextBox` watermark, shown while the text box is empty: Fluent's `PART_Watermark` is a `TextBlock`, so it is
/// drawn in the TextBlock font (`ShareX.FontFamily.Default` SemiBold) while typed text is Inter.
/// Place it over the input, in a `relative` parent, `inset` pixels left of where the input's text starts. Inputs
/// that use it have no placeholder of their own.
pub fn watermark(state: &gpui::Entity<gpui::component::input::InputState>, text: impl Into<SharedString>, inset: f32, cx: &App) -> Option<gpui::Div> {
    state.read(cx).value().is_empty().then(|| watermark_text(text, cx).absolute().inset_0().pl(px(inset)).flex().items_center())
}

/// The watermark of a multi-line text box, at its top left (`TextareaState` has the same `value`).
pub fn textarea_watermark(state: &gpui::Entity<gpui::component::input::TextareaState>, text: impl Into<SharedString>, left: f32, top: f32, cx: &App) -> Option<gpui::Div> {
    state.read(cx).value().is_empty().then(|| watermark_text(text, cx).absolute().inset_0().pl(px(left)).pt(px(top)))
}

fn watermark_text(text: impl Into<SharedString>, cx: &App) -> gpui::Div {
    let theme = crate::Theme::get(cx);
    div()
        .font_family(theme.font_family)
        .line_height(gpui::relative(theme.line_height))
        .text_size(px(13.0))
        .font_weight(FontWeight::SEMIBOLD)
        // `TextControlPlaceholderForeground`, measured on the reference: Fluent's disabled text color.
        .text_color(hsla(disabled_foreground(&theme.palette)))
        .whitespace_nowrap()
        .overflow_hidden()
        .child(text.into())
}

/// A text input for a `text_box` frame, without its own padding (the frame has the `TextBox` padding). Name it after
/// its label with [`crate::a11y::text_input`].
pub fn input(state: &gpui::Entity<gpui::component::input::InputState>) -> gpui::component::input::Input {
    gpui::component::input::Input::new(state).appearance(false).px_0()
}
