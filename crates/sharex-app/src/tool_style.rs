//! The styles the tool windows share: their panels, section headings and path lines.

use gpui::{div, px, FontWeight, IntoElement, ParentElement, SharedString, Styled};
use sharex_theme::Palette;
use sharex_ui::border::ScaledBorder;
use sharex_ui::hsla;

/// `Border.tool-panel` without its padding: the panel background, a 1px border and radius 4.
pub(crate) fn panel(p: &Palette) -> gpui::Div {
    div().bg(hsla(p.background_panel)).scaled_border(1.0).border_color(hsla(p.border)).rounded(px(4.0))
}

/// `Border.tool-panel`: a [`panel`] with padding 12.
pub(crate) fn tool_panel(p: &Palette) -> gpui::Div {
    panel(p).p(px(12.0))
}

/// `TextBlock.section-heading`: 15px in the text color.
pub(crate) fn section_heading(text: impl IntoElement, p: &Palette) -> gpui::Div {
    div().text_size(px(15.0)).text_color(hsla(p.text)).child(text)
}

/// `TextBlock.path-text`: normal weight, the secondary text color, trimmed with an ellipsis.
pub(crate) fn path_text(text: impl IntoElement, p: &Palette) -> gpui::Div {
    div().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().font_weight(FontWeight::NORMAL).text_color(hsla(p.text_secondary)).child(text)
}

/// `Border.panel-card`: the panel background, a 1px border and radius 6.
pub(crate) fn panel_card(p: &Palette) -> gpui::Div {
    div().bg(hsla(p.background_panel)).scaled_border(1.0).border_color(hsla(p.border)).rounded(px(6.0))
}

/// A [`panel_card`] with padding 12 that stacks its rows.
pub(crate) fn card(p: &Palette) -> gpui::Div {
    panel_card(p).p(px(12.0)).flex().flex_col()
}

/// A [`card`]'s title: 14px semibold.
pub(crate) fn card_title(text: impl Into<SharedString>, p: &Palette) -> gpui::Div {
    div().text_size(px(14.0)).font_weight(FontWeight::SEMIBOLD).text_color(hsla(p.text)).child(text.into())
}

/// A dialog header's icon: `key` at 20px in the accent icon color, centred in a 40px tile of the panel background with
/// radius 6.
pub(crate) fn header_icon_tile(key: &'static str, p: &Palette) -> gpui::Div {
    div()
        .size(px(40.0))
        .flex_none()
        .rounded(px(6.0))
        .bg(hsla(p.background_panel))
        .flex()
        .items_center()
        .justify_center()
        .child(sharex_ui::icon(key, 20.0, p.accent_icon))
}
