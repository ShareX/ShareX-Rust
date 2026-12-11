//! The styles the tool windows share: their panels, section headings and path lines.

use gpui::{div, px, FontWeight, IntoElement, ParentElement, Styled};
use sharex_theme::Palette;
use sharex_ui::border::ScaledBorder;
use sharex_ui::hsla;

/// A tool window's panel: the panel background, a 1px border and 4px corners, without padding.
pub(crate) fn panel(p: &Palette) -> gpui::Div {
    div().bg(hsla(p.background_panel)).scaled_border(1.0).border_color(hsla(p.border)).rounded(px(4.0))
}

/// A [`panel`] with 12px padding, as most tool windows use.
pub(crate) fn tool_panel(p: &Palette) -> gpui::Div {
    panel(p).p(px(12.0))
}

/// A section's heading: 15px text.
pub(crate) fn section_heading(text: impl IntoElement, p: &Palette) -> gpui::Div {
    div().text_size(px(15.0)).text_color(hsla(p.text)).child(text)
}

/// A file or folder path on one line, cut with an ellipsis when it does not fit.
pub(crate) fn path_text(text: impl IntoElement, p: &Palette) -> gpui::Div {
    div().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().font_weight(FontWeight::NORMAL).text_color(hsla(p.text_secondary)).child(text)
}
