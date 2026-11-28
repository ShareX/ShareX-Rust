//! The Photo editor theme's controls for options bars and dialogs (`PhotoEditorTheme.axaml`), which the Pixel editor
//! uses too (it applies the same theme): the flat `Button` and `Button.icon`, the field frame of `TextBox`,
//! `NumericUpDown` and `ComboBox`, the compact `CheckBox`, and `Border.vsep`.

use gpui::{div, prelude::FluentBuilder, px, App, ElementId, FontWeight, InteractiveElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window};
use sharex_theme::photo_editor::colors as c;
use sharex_theme::Rgba8;
use sharex_ui::{hsla, icon};

/// `Button`'s outline, and when hovered.
const BUTTON_BORDER: Rgba8 = c::BUTTON_BORDER;
const BUTTON_BORDER_HOVER: Rgba8 = c::BUTTON_BORDER_HOVER;
/// A field's outline when hovered (`TextBox`, `ComboBox`), a combo box's fill then, and the check box's outline.
const FIELD_BORDER_HOVER: Rgba8 = Rgba8::rgb(0x5C5C5C);
const COMBO_HOVER: Rgba8 = Rgba8::rgb(0x2C2C2C);
const CHECK_BORDER: Rgba8 = Rgba8::rgb(0x8A8A8A);
const CHECKED: Rgba8 = Rgba8::rgb(0xD9D9D9);
const CHECK_GLYPH: Rgba8 = Rgba8::rgb(0x1E1E1E);

/// `Border.vsep`: a 1px divider 20 high with 6 on each side.
pub fn vsep() -> gpui::Div {
    div().flex_none().w(px(1.0)).h(px(20.0)).mx(px(6.0)).bg(hsla(c::DIVIDER))
}

/// `Button`: flat, a thin outline, radius 4, padding 10,2, at least 24 high, 12px text; the hover fill with a lighter
/// outline, the pressed fill. A primary button's outline is the accent's border colour.
pub fn button(id: impl Into<ElementId>, text: impl Into<SharedString>, accent_border: Option<Rgba8>) -> gpui::Stateful<gpui::Div> {
    let border = accent_border.unwrap_or(BUTTON_BORDER);
    sharex_ui::a11y::button(div().id(id), text.into())
        .flex_none()
        .min_h(px(24.0))
        .px(px(10.0))
        .py(px(2.0))
        .rounded(px(4.0))
        .border_1()
        .border_color(hsla(border))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(12.0))
        .text_color(hsla(c::TEXT))
        .whitespace_nowrap()
        // The hover outline wins over a primary button's accent one (a style trigger beats the template binding).
        .hover(|s| s.bg(hsla(c::HOVER)).border_color(hsla(BUTTON_BORDER_HOVER)))
        .active(|s| s.bg(hsla(c::PRESSED)))
}

/// `Button.icon` sized `width` by `height`: no outline, radius 3, the hover fill and the pressed fill; checked, the
/// selected fill.
pub fn icon_button(id: impl Into<ElementId>, tip: impl Into<SharedString>, key: &'static str, icon_size: f32, (width, height): (f32, f32), checked: bool) -> gpui::Stateful<gpui::Div> {
    sharex_ui::a11y::button(div().id(id), tip.into())
        .flex_none()
        .w(px(width))
        .h(px(height))
        .rounded(px(3.0))
        .flex()
        .items_center()
        .justify_center()
        .when(checked, |d| d.bg(hsla(c::SELECTED)))
        .when(!checked, |d| d.hover(|s| s.bg(hsla(c::HOVER))))
        .active(|s| s.bg(hsla(c::PRESSED)))
        .child(icon(key, icon_size, c::TEXT))
}

/// The frame of a `TextBox`, `NumericUpDown` or `ComboBox`: the field fill, its outline, radius 2, at least 22 high;
/// the outline lighter when hovered.
pub fn field(id: impl Into<ElementId>) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex_none()
        .min_h(px(22.0))
        .rounded(px(2.0))
        .border_1()
        .border_color(hsla(c::FIELD_BORDER))
        .bg(hsla(c::FIELD))
        .text_size(px(12.0))
        .text_color(hsla(c::TEXT))
        .hover(|s| s.border_color(hsla(FIELD_BORDER_HOVER)))
}

/// A `ComboBox` closed: the field with the chosen text (padding 6,0,4,0) and the 8px drop-down glyph in the dim text
/// colour, 6 from the right; hovered, a darker fill.
pub fn combo_box(id: impl Into<ElementId>, text: impl Into<SharedString>, min_width: f32) -> gpui::Stateful<gpui::Div> {
    let text: SharedString = text.into();
    sharex_ui::a11y::name(field(id), text.clone())
        .min_w(px(min_width))
        .h(px(22.0))
        .pl(px(6.0))
        .pr(px(4.0))
        .flex()
        .items_center()
        .gap(px(4.0))
        .hover(|s| s.bg(hsla(COMBO_HOVER)))
        .child(div().flex_1().min_w_0().whitespace_nowrap().overflow_hidden().child(text))
        // Fluent's glyph in an 8px box draws about 10 wide; the icon set's chevron has room round it, so 12.
        .child(div().mr(px(6.0)).child(icon(sharex_icons::app::CHEVRON_DOWN, 12.0, c::TEXT_DIM)))
}

/// `CheckBox`: a 20px box (radius 2, the field fill and a grey outline; checked, light with a dark check) in a 20 high
/// row, 6 before the 12px label. The theme's 14px `NormalRectangle` doesn't take in the C# app: captured, the box is 20
/// square, Fluent's own size.
pub fn check_box(id: impl Into<ElementId>, label: impl Into<SharedString>, checked: bool, on_toggle: impl Fn(bool, &mut Window, &mut App) + 'static) -> gpui::Stateful<gpui::Div> {
    let label: SharedString = label.into();
    let boxed = div().flex_none().size(px(20.0)).rounded(px(2.0)).border_1().flex().items_center().justify_center();
    let boxed = if checked {
        // The glyph draws about 12 wide (`CheckGlyph` 12 in a 16 `Viewbox`); the icon set's check has room round it.
        boxed.bg(hsla(CHECKED)).border_color(hsla(CHECKED)).child(icon(sharex_icons::app::CHECK, 16.0, CHECK_GLYPH))
    } else {
        boxed.bg(hsla(c::FIELD)).border_color(hsla(CHECK_BORDER))
    };
    sharex_ui::a11y::name(sharex_ui::a11y::check_box(div().id(id), "", checked), label.clone())
        .flex_none()
        .min_h(px(20.0))
        .flex()
        .items_center()
        .gap(px(6.0))
        .text_size(px(12.0))
        .font_weight(FontWeight::NORMAL)
        .text_color(hsla(c::TEXT))
        .cursor_pointer()
        .child(boxed)
        .child(div().whitespace_nowrap().child(label))
        .on_click(move |_, window, cx| on_toggle(!checked, window, cx))
}
