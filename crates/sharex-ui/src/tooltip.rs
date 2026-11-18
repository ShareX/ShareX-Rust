//! Tooltips in the Avalonia Fluent tooltip style used by ShareX.

use crate::{hsla, Theme};
use gpui::{div, px, AnyView, App, AppContext, Context, IntoElement, ParentElement, Render, SharedString, Styled, Window};

pub struct Tooltip {
    text: SharedString,
}

impl Tooltip {
    pub fn view(text: SharedString, _window: &mut Window, cx: &mut App) -> AnyView {
        cx.new(|_| Tooltip { text }).into()
    }
}

impl Render for Tooltip {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::get(cx);
        let p = &theme.palette;
        // Fluent: ToolTipContentThemeFontSize 12, padding 8,5,8,7, OverlayCornerRadius 4 (ShareX keeps Fluent's).
        div()
            .font_family(theme.font_family)
            .text_size(px(12.0))
            .line_height(gpui::relative(theme.line_height))
            .text_color(hsla(p.text))
            .bg(hsla(p.background_popup))
            .border_1()
            .border_color(hsla(p.border))
            .rounded(px(4.0))
            .pl(px(8.0))
            .pr(px(8.0))
            .pt(px(5.0))
            .pb(px(7.0))
            .max_w(px(320.0))
            .child(self.text.clone())
    }
}
