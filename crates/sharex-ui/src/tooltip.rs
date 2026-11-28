//! Tooltips in the Avalonia Fluent tooltip style used by ShareX.

use crate::{hsla, Theme};
use sharex_theme::Rgba8;
use gpui::{div, px, AnyView, App, AppContext, Context, IntoElement, ParentElement, Render, SharedString, Styled, Window};

pub struct Tooltip {
    text: SharedString,
    style: Option<TooltipStyle>,
}

/// A window's own `ToolTip` style, for windows that restyle it (the Photo editor's light tooltips).
#[derive(Clone, Debug, PartialEq)]
pub struct TooltipStyle {
    pub background: Rgba8,
    pub foreground: Rgba8,
    pub border: Rgba8,
    pub radius: f32,
    /// Left, top, right and bottom.
    pub padding: [f32; 4],
    pub max_width: f32,
}

impl Tooltip {
    pub fn view(text: SharedString, _window: &mut Window, cx: &mut App) -> AnyView {
        cx.new(|_| Tooltip { text, style: None }).into()
    }

    /// A tooltip drawn in `style` instead of the theme's.
    pub fn view_styled(text: SharedString, style: TooltipStyle, _window: &mut Window, cx: &mut App) -> AnyView {
        cx.new(|_| Tooltip { text, style: Some(style) }).into()
    }
}

impl Render for Tooltip {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::get(cx);
        let p = &theme.palette;
        // Fluent: ToolTipContentThemeFontSize 12, padding 8,5,8,7, OverlayCornerRadius 4 (ShareX keeps Fluent's).
        let style = self.style.clone().unwrap_or(TooltipStyle {
            background: p.background_popup,
            foreground: p.text,
            border: p.border,
            radius: 4.0,
            padding: [8.0, 5.0, 8.0, 7.0],
            max_width: 320.0,
        });
        div()
            .font_family(theme.font_family)
            .text_size(px(12.0))
            .line_height(gpui::relative(theme.line_height))
            .text_color(hsla(style.foreground))
            .bg(hsla(style.background))
            .border_1()
            .border_color(hsla(style.border))
            .rounded(px(style.radius))
            .pl(px(style.padding[0]))
            .pt(px(style.padding[1]))
            .pr(px(style.padding[2]))
            .pb(px(style.padding[3]))
            .max_w(px(style.max_width))
            .child(self.text.clone())
    }
}
