//! Form controls in ShareX's style (`ShareX.Avalonia/Theming/ControlStyles.axaml`): check box, combo box, text box,
//! numeric up-down and buttons.

use crate::controls::{text_button_frame, ButtonContent, StateText};
use crate::{accent_gradient, content_text, hsla, icon, Theme};
use gpui::{
    div, prelude::FluentBuilder, px, AnyElement, App, ElementId, FontWeight, InteractiveElement, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, Window,
};
use sharex_theme::{Palette, Rgba8, ThemeKind};

/// The label of a `CheckBox`. ShareX's style sets `ShareX.Brush.Text`, which is all an unticked box at rest shows;
/// Fluent's template sets the label's own colour in every other state, over ShareX's: `CheckBoxForegroundChecked`
/// and the `PointerOver` and `Pressed` ones are [`Palette::text_strong`], the `Disabled` ones
/// [`Palette::text_disabled`] (over the `ShareX.Brush.Text.Secondary` ShareX's style sets). A disabled check box
/// takes no pointer.
fn check_box_text(checked: bool, enabled: bool, p: &Palette) -> StateText {
    match (enabled, checked) {
        (false, _) => StateText { rest: p.text_disabled, hover: p.text_disabled },
        (true, true) => StateText { rest: p.text_strong, hover: p.text_strong },
        (true, false) => StateText { rest: p.text, hover: p.text_strong },
    }
}

/// A `CheckBox` (Fluent): a 20px box with radius 4 (`Control.Background` and a 1px border, the accent with a white
/// check mark when checked) and an 8px gap to the label. `min_height` is 32 in settings (`CheckBox.setting`).
/// The label's colour follows the state ([`check_box_text`]).
pub fn check_box(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    checked: bool,
    enabled: bool,
    p: &Palette,
    on_toggle: impl Fn(bool, &mut Window, &mut App) + 'static,
) -> gpui::Stateful<gpui::Div> {
    let label: SharedString = label.into();
    // The label names the check box.
    crate::a11y::name(check_box_with(id, label.clone(), checked, enabled, p, on_toggle), label)
}

/// [`check_box`] with any element as its label (an `AccessText` whose access key is underlined while Alt is held).
/// It is a `CheckBox` for screen readers with its checked state; name it after its text ([`crate::a11y::name`]).
pub fn check_box_with(
    id: impl Into<ElementId>,
    label: impl IntoElement,
    checked: bool,
    enabled: bool,
    p: &Palette,
    on_toggle: impl Fn(bool, &mut Window, &mut App) + 'static,
) -> gpui::Stateful<gpui::Div> {
    let hover = hsla(p.control_background_hover);
    let text = check_box_text(checked, enabled, p);
    let mut boxed = div().size(px(20.0)).flex_none().rounded(px(4.0)).border_1().flex().items_center().justify_center();
    boxed = if checked && enabled {
        boxed.bg(accent_gradient(p)).border_color(hsla(p.accent_border)).child(icon(sharex_icons::app::CHECK, 14.0, p.accent_foreground))
    } else if checked {
        // `^:disabled /template/ Border#NormalRectangle`: the disabled background, with the check still shown in
        // Fluent's `TextOnAccentFillColorDisabled` (ShareX's style leaves the glyph alone).
        let glyph = match p.kind {
            ThemeKind::Dark => Rgba8::argb(0x87FFFFFF),
            ThemeKind::Light => Rgba8::argb(0xFFFFFFFF),
        };
        boxed.bg(hsla(p.control_background_disabled)).border_color(hsla(p.border)).child(icon(sharex_icons::app::CHECK, 14.0, glyph))
    } else {
        boxed.bg(hsla(if enabled { p.control_background } else { p.control_background_disabled })).border_color(hsla(p.border))
    };
    // The label is the `CheckBox`'s string content, drawn by its `ContentPresenter` in Inter.
    content_text(crate::a11y::check_box(div().id(id), "", checked))
        .group("check")
        .min_h(px(32.0))
        .my(px(1.0))
        .flex()
        .items_center()
        .gap(px(8.0))
        // `CheckBox` asks for SemiBold, which the reference draws with Inter Regular's widths (`fonts::INTER`).
        .font_weight(FontWeight::NORMAL)
        .text_color(hsla(text.rest))
        .when(enabled, |d| d.hover(move |s| s.text_color(hsla(text.hover))))
        .child(boxed.when(!checked && enabled, |b| b.group_hover("check", move |s| s.bg(hover))))
        .child(label)
        .when(enabled, |d| d.cursor_pointer().on_click(move |_, w, cx| on_toggle(!checked, w, cx)))
        .map(|d| crate::focus::tab_stop(d, enabled, p))
}

/// A `Button.compact` (settings): height 32, padding 10,4. Its content is a string, so its text takes the colour of
/// each state from Fluent's template ([`crate::controls::button_text`]), and pressing it puts the hover background back.
pub fn compact_button(id: impl Into<ElementId>, label: impl Into<SharedString>, enabled: bool, p: &Palette, on_click: impl Fn(&mut Window, &mut App) + 'static) -> gpui::Stateful<gpui::Div> {
    let label: SharedString = label.into();
    content_text(crate::a11y::name(text_button_frame(id, ButtonContent::Text, enabled, p), label.clone()))
        .h(px(32.0))
        .px(px(10.0))
        .py(px(4.0))
        .flex()
        .items_center()
        .justify_center()
        .child(label)
        .when(enabled, |d| d.on_click(move |_, w, cx| on_click(w, cx)))
}

/// What a `RadioButton` holds, which decides the colour of its text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RadioContent {
    /// A string (`Content="..."`): ShareX doesn't style a radio button's foreground, so Fluent's `RadioButtonForeground`
    /// and its `PointerOver` and `Pressed` ([`Palette::text_strong`]) apply, and `…Disabled`
    /// ([`Palette::text_disabled`]) when disabled. Measured on the reference's Color picker (#504): 255 dark, 0 light,
    /// where a label beside it is 216 / 78.
    Text,
    /// An explicit `TextBlock`: the global `TextBlock` style sets `ShareX.Brush.Text.Secondary` in every state.
    TextBlock,
}

/// The text colours of a radio button holding `content`.
pub fn radio_text(content: RadioContent, enabled: bool, p: &Palette) -> StateText {
    match (content, enabled) {
        (RadioContent::Text, true) => StateText::same(p.text_strong),
        (RadioContent::Text, false) => StateText::same(p.text_disabled),
        (RadioContent::TextBlock, _) => StateText::same(p.text_secondary),
    }
}

/// The circle of a Fluent `RadioButton`: 20px with a 1px `SystemBaseMediumColor` ring, the accent border while the
/// element named `group` is hovered (ShareX's `RadioButton:pointerover`); filled with the accent and an 8px
/// `Accent.Foreground` dot when checked.
pub fn radio_glyph(checked: bool, group: &'static str, p: &Palette) -> gpui::Div {
    let ring = div().size(px(20.0)).flex_none().rounded_full().flex().items_center().justify_center();
    if checked {
        return ring.bg(hsla(p.accent_start)).child(div().size(px(8.0)).rounded_full().bg(hsla(p.accent_foreground)));
    }
    let ring_color = if p.is_dark() { Rgba8::argb(0x99FFFFFF) } else { Rgba8::argb(0x99000000) };
    let hover_border = hsla(p.accent_border);
    ring.border_1().border_color(hsla(ring_color)).group_hover(group, move |s| s.border_color(hover_border))
}

/// A Fluent `RadioButton` (`MinHeight` 32): the circle ([`radio_glyph`]) 8px from its content, whose text takes the
/// colour of `content` ([`radio_text`]). It is a `RadioButton` for screen readers named `name`, and a tab stop.
pub fn radio_button(
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    content: RadioContent,
    label: impl IntoElement,
    checked: bool,
    p: &Palette,
    on_select: impl Fn(&mut Window, &mut App) + 'static,
) -> gpui::Stateful<gpui::Div> {
    let text = radio_text(content, true, p);
    crate::a11y::radio_button(div().id(id), name, checked)
        .group("radio")
        .min_h(px(32.0))
        .flex()
        .items_center()
        .gap(px(8.0))
        .text_color(hsla(text.rest))
        .cursor_pointer()
        .child(radio_glyph(checked, "radio", p))
        .child(label)
        .on_click(move |_, window, cx| on_select(window, cx))
        .map(|d| crate::focus::tab_stop(d, true, p))
}

/// The closed part of a `ComboBox.form-control`: min width 250, height 32, padding 8,4, the selected item in
/// SemiBold and a chevron on the right.
pub fn combo_box(id: impl Into<ElementId>, text: impl Into<SharedString>, min_width: f32, enabled: bool, open: bool, p: &Palette) -> gpui::Stateful<gpui::Div> {
    let hover = hsla(p.control_background_hover);
    div()
        .id(id)
        .min_w(px(min_width))
        .h(px(32.0))
        .px(px(8.0))
        .py(px(4.0))
        .flex()
        .items_center()
        .gap(px(8.0))
        .rounded(px(4.0))
        .border_1()
        .border_color(hsla(p.border))
        .bg(hsla(if enabled { p.control_background } else { p.control_background_disabled }))
        .when(enabled && !open, |d| d.hover(move |s| s.bg(hover)))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(hsla(if enabled { p.text } else { p.text_secondary }))
        .child(div().flex_1().whitespace_nowrap().overflow_hidden().child(text.into()))
        .child(div().ml(px(16.0)).mr(px(4.0)).child(icon(sharex_icons::app::CHEVRON_DOWN, 14.0, p.text)))
}

/// The drop-down list of a combo box (`ComboBoxItem`: padding 10,8, radius 4, the selected item in the accent).
/// `keys` is the keyboard highlight from [`crate::combo::ComboState::list`]: the highlighted item gets Fluent's focus
/// rectangle once the keyboard has moved it, and is scrolled into view.
///
/// Screen readers see a `ListBox` of options named after the items, the selected one selected (Avalonia's
/// `ComboBoxItem` peers). The highlighted item claims the focus, which counts where an element inside the same
/// drop-down holds it (an editable combo's list); a plain combo reports it as its value instead
/// ([`crate::a11y::combo_box`]).
pub fn combo_list(
    id: impl Into<ElementId>,
    items: Vec<SharedString>,
    selected: usize,
    min_width: f32,
    keys: crate::combo::ListKeys,
    p: &Palette,
    on_select: impl Fn(usize, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let on_select = std::rc::Rc::new(on_select);
    let hover = hsla(p.control_background_hover);
    let count = items.len();
    // The items are the scrolling element's own children, so `ScrollHandle::scroll_to_item` finds them.
    let mut list = crate::a11y::list_box(div().id(id), count)
        .occlude()
        .track_scroll(&keys.scroll)
        .flex()
        .flex_col();
    for (i, item) in items.into_iter().enumerate() {
        let f = on_select.clone();
        let is_selected = i == selected;
        let ring = keys.ring && keys.highlight == Some(i);
        let a11y = crate::a11y::OptionA11y::new(item.clone(), i, is_selected, keys.highlight == Some(i));
        list = list.child(
            a11y.apply(div().id(i))
                .relative()
                // Items keep their height in the scrolling column instead of shrinking to fit it.
                .flex_none()
                .px(px(10.0))
                .py(px(8.0))
                .mx(px(4.0))
                .my(px(1.0))
                .rounded(px(4.0))
                .whitespace_nowrap()
                .font_weight(FontWeight::NORMAL)
                .text_color(hsla(if is_selected { p.accent_foreground } else { p.text }))
                .when(is_selected, |d| d.bg(accent_gradient(p)))
                .when(!is_selected, |d| d.hover(move |s| s.bg(hover)))
                .child(item)
                .when(ring, |d| d.child(crate::combo::focus_ring(p)))
                .on_click(move |_, w, cx| f(i, w, cx)),
        );
    }
    list.child(crate::scroll_bar::vertical(&keys.scroll).inside_border(1.0))
        .min_w(px(min_width))
        .max_h(px(400.0))
        .overflow_y_scroll()
        .py(px(4.0))
        .bg(hsla(p.background_menu))
        .border_1()
        .border_color(hsla(p.border))
        .rounded(px(6.0))
        .shadow(vec![gpui::BoxShadow {
            color: hsla(sharex_theme::Rgba8::argb(0x40000000)),
            offset: gpui::point(px(0.0), px(8.0)),
            blur_radius: px(16.0),
            spread_radius: px(0.0),
            inset: false,
        }])
        .into_any_element()
}

/// The frame of a `TextBox` around a text input: `Control.Background`, 1px border, radius 4, padding 8,4,
/// height 32 in settings.
pub fn text_box_frame(enabled: bool, p: &Palette) -> gpui::Div {
    let hover = hsla(p.control_background_hover);
    content_text(div())
        .h(px(32.0))
        .px(px(8.0))
        .flex()
        .items_center()
        .rounded(px(4.0))
        .border_1()
        .border_color(hsla(p.border))
        .bg(hsla(if enabled { p.control_background } else { p.control_background_disabled }))
        .when(enabled, |d| d.hover(move |s| s.bg(hover)))
        .text_color(hsla(if enabled { p.text } else { p.text_secondary }))
}

/// The text input inside a text box frame. The frame's padding places the text, so the input adds none of its own
/// (`TextBox.form-control`: the text starts 1px border + 8px padding in, not GPUI's own 10px more). Name it after its
/// label with [`crate::a11y::text_input`].
pub fn frame_input(state: &gpui::Entity<gpui::component::input::InputState>) -> gpui::component::input::Input {
    gpui::component::input::Input::new(state).appearance(false).px_0().py_0()
}

/// A `TextBox.form-control` in a settings window: [`text_box_frame`] with the settings window spacing
/// (`ShareX.Density.Settings.ControlMinHeight` and `ControlPadding`).
pub fn settings_text_box(enabled: bool, p: &Palette, d: &sharex_theme::Density) -> gpui::Div {
    text_box_frame(enabled, p)
        .h(px(d.settings_control_min_height))
        .pl(px(d.settings_control_padding.left))
        .pr(px(d.settings_control_padding.right))
}

/// A section title in a settings card (`TextBlock.section-title`: 15px SemiBold, margin 0,4,0,3).
pub fn section_title(text: impl Into<SharedString>, p: &Palette) -> gpui::Div {
    div().mt(px(4.0)).mb(px(3.0)).text_size(px(15.0)).font_weight(FontWeight::SEMIBOLD).text_color(hsla(p.text)).child(text.into())
}

/// A hint line (`TextBlock.hint`: 12px, secondary text, wrapping).
pub fn hint(text: impl Into<SharedString>, p: &Palette) -> gpui::Div {
    div().text_size(px(12.0)).text_color(hsla(p.text_secondary)).child(text.into())
}

/// The theme's palette.
pub fn palette(cx: &App) -> Palette {
    Theme::get(cx).palette.clone()
}

/// The switch of a `ToggleSwitch` alone: a 40x20 pill (1px border when off, the accent when on) with a 10px knob.
pub fn switch_pill(on: bool, p: &Palette) -> gpui::Div {
    div()
        .flex_none()
        .w(px(40.0))
        .h(px(20.0))
        .rounded(px(10.0))
        .flex()
        .items_center()
        .px(px(4.0))
        .when(on, |d| d.bg(accent_gradient(p)).justify_end())
        .when(!on, |d| d.border_1().border_color(hsla(p.text_secondary)).bg(hsla(p.control_background)))
        .child(div().size(px(10.0)).rounded_full().bg(hsla(if on { p.accent_foreground } else { p.text })))
}

/// A `ToggleSwitch` (Fluent) with its header above: a 40x20 pill (1px border when off, the accent when on) with
/// a 10px knob, in a 32px tall row.
pub fn toggle_switch(
    id: impl Into<ElementId>,
    header: impl Into<SharedString>,
    on: bool,
    p: &Palette,
    on_toggle: impl Fn(bool, &mut Window, &mut App) + 'static,
) -> gpui::Stateful<gpui::Div> {
    let pill = switch_pill(on, p);
    let header: SharedString = header.into();
    crate::a11y::switch(div().id(id), header.clone(), on)
        .flex()
        .flex_col()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(hsla(p.text))
        .child(div().mb(px(4.0)).child(header))
        .child(div().h(px(32.0)).flex().items_center().child(pill))
        .cursor_pointer()
        .on_click(move |_, w, cx| on_toggle(!on, w, cx))
        .map(|d| crate::focus::tab_stop(d, true, p))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ticked_check_box_draws_its_label_in_fluents_checked_foreground() {
        let p = Palette::dark();
        // Measured on the reference's Integration page (#499): 216,218,219 unticked, white ticked.
        assert_eq!(check_box_text(false, true, &p), StateText { rest: Rgba8::rgb(0xD8DADB), hover: Rgba8::WHITE });
        assert_eq!(check_box_text(true, true, &p), StateText { rest: Rgba8::WHITE, hover: Rgba8::WHITE });
        let light = Palette::light();
        assert_eq!(check_box_text(false, true, &light), StateText { rest: Rgba8::rgb(0x4E4E4E), hover: Rgba8::BLACK });
        assert_eq!(check_box_text(true, true, &light), StateText { rest: Rgba8::BLACK, hover: Rgba8::BLACK });
    }

    #[test]
    fn a_disabled_check_box_keeps_fluents_disabled_foreground_ticked_or_not() {
        for p in [Palette::dark(), Palette::light()] {
            let disabled = StateText { rest: p.text_disabled, hover: p.text_disabled };
            assert_eq!(check_box_text(false, false, &p), disabled);
            assert_eq!(check_box_text(true, false, &p), disabled);
        }
        assert_eq!(Palette::dark().text_disabled, Rgba8::argb(0x66FFFFFF));
        assert_eq!(Palette::light().text_disabled, Rgba8::argb(0x66000000));
    }

    #[test]
    fn a_radio_button_with_a_string_draws_fluents_radio_foreground_and_a_text_block_keeps_the_secondary_text() {
        // Measured on the reference's Color picker (#504): "Recent colors" is 255 dark and 0 light.
        assert_eq!(radio_text(RadioContent::Text, true, &Palette::dark()), StateText::same(Rgba8::WHITE));
        assert_eq!(radio_text(RadioContent::Text, true, &Palette::light()), StateText::same(Rgba8::BLACK));
        assert_eq!(radio_text(RadioContent::Text, false, &Palette::dark()), StateText::same(Rgba8::argb(0x66FFFFFF)));
        for p in [Palette::dark(), Palette::light()] {
            assert_eq!(radio_text(RadioContent::TextBlock, true, &p), StateText::same(p.text_secondary));
            assert_eq!(radio_text(RadioContent::TextBlock, false, &p), StateText::same(p.text_secondary));
        }
    }
}
