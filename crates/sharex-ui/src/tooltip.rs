//! Tooltips as ShareX's C# app shows them: Avalonia's `ToolTip` in the Fluent theme, its text in the window's font at
//! `ShareX.FontSize.Default`, Regular, in `Text.Secondary` (measured: see [`TooltipStyle::theme`]).
//!
//! Give an element its tooltip with [`TooltipExt::tip`]: the tooltip shows by the pointer after Avalonia's
//! [`SHOW_DELAY`] and the text reaches screen readers as the element's description ([`crate::a11y::help_text`]), as
//! ShareX's C# app gives `ToolTip.Tip` to UI Automation. `.tooltip(|w, cx| Tooltip::view(..))` gives the same look and
//! placement, with GPUI's own 500 ms delay and no description.
//!
//! What GPUI decides differs from Avalonia (DIFFERENCES.md): the tooltip is drawn inside its window, where Avalonia
//! opens a popup window of its own that can reach past the window's edges; the wheel closes it; and moving straight
//! from one control to the next waits the full delay again, where Avalonia shows the next tooltip at once
//! (`BetweenShowDelay`): GPUI fixes an element's delay when it is drawn and tells it nothing about other tooltips.

use crate::{hsla, Theme};
use gpui::{
    div, prelude::FluentBuilder, px, AnyView, App, AppContext, Context, FontWeight, IntoElement, ParentElement, Render, SharedString,
    StatefulInteractiveElement, Styled, Window,
};
use sharex_theme::{Palette, Rgba8};
use std::time::Duration;

/// `ToolTip.ShowDelay`'s default: how long the pointer rests on a control before its tooltip opens.
pub const SHOW_DELAY: Duration = Duration::from_millis(400);
/// `ToolTip.VerticalOffset`'s default: the tooltip opens this far below the pointer (`Placement="Pointer"`), or as far
/// above it where it doesn't fit below.
pub const POINTER_OFFSET: f32 = 20.0;
/// GPUI puts a tooltip 1px right of and below the pointer (`Window::prepaint_tooltip`); [`Tooltip::view`] takes that
/// back so the box starts at the pointer's x, as Avalonia's does.
const GPUI_POINTER_GAP: f32 = 1.0;

/// Where Avalonia puts a tooltip of `size` for the pointer at `pointer` in `area` (`Placement="Pointer"`): its top
/// left at the pointer's x and [`POINTER_OFFSET`] below it; where that would pass the bottom of `area`, above the
/// pointer by the same offset; where it would pass the right, ending at the pointer. It isn't pushed back inside
/// `area` beyond that.
pub fn pointer_placement(pointer: (f32, f32), size: (f32, f32), area: (f32, f32, f32, f32)) -> (f32, f32) {
    let (left, top, width, height) = area;
    let x = if pointer.0 + size.0 > left + width { pointer.0 - size.0 } else { pointer.0 };
    let below = pointer.1 + POINTER_OFFSET;
    let y = if below + size.1 > top + height { pointer.1 - POINTER_OFFSET - size.1 } else { below };
    (x, y)
}

/// Where [`Tooltip::view`]'s box lands when GPUI places it for the pointer at `pointer` in a window of `viewport`
/// (`Window::prepaint_tooltip`: the element 1px right of and below the pointer, flipped left or up past the window's
/// right or bottom edge, else pushed in). The view pads its box with [`POINTER_OFFSET`] less GPUI's gap above and below
/// and draws it a pixel left, so this is [`pointer_placement`] wherever the box fits in the window, except that it
/// goes above the pointer once it comes within [`POINTER_OFFSET`] of the window's bottom rather than at the bottom.
pub fn gpui_placement(pointer: (f32, f32), size: (f32, f32), viewport: (f32, f32)) -> (f32, f32) {
    let pad = POINTER_OFFSET - GPUI_POINTER_GAP;
    let (w, h) = (size.0, size.1 + 2.0 * pad);
    let flip = |p: f32, extent: f32, room: f32| {
        let start = p + GPUI_POINTER_GAP;
        if start + extent <= room {
            start
        } else if p - extent - GPUI_POINTER_GAP >= 0.0 {
            p - extent - GPUI_POINTER_GAP
        } else {
            // GPUI's `max(0, origin - right - window right)`, which is always 0.
            0.0
        }
    };
    (flip(pointer.0, w, viewport.0) - GPUI_POINTER_GAP, flip(pointer.1, h, viewport.1) + pad)
}

/// The size of [`Tooltip::content`]'s box for one line of `text` in the theme's style, for a caller that sizes a window
/// of its own around it: the text's width plus the padding and border, at most the style's `max_width`, and one line
/// high.
pub fn measure(text: &SharedString, window: &mut Window, cx: &App) -> (f32, f32) {
    let theme = Theme::get(cx);
    let style = TooltipStyle::theme(theme);
    let font = gpui::Font { weight: style.weight, ..gpui::font(theme.font_family) };
    let run = gpui::TextRun { len: text.len(), font, color: hsla(style.foreground), background_color: None, underline: None, strikethrough: None };
    let width = f32::from(window.text_system().shape_line(text.clone(), px(style.text_size), &[run], None).width).ceil();
    let (pad_x, pad_y) = (style.padding[0] + style.padding[2] + 2.0, style.padding[1] + style.padding[3] + 2.0);
    ((width + pad_x).min(style.max_width), (style.text_size * theme.line_height).ceil() + pad_y)
}

pub struct Tooltip {
    text: SharedString,
    style: Option<TooltipStyle>,
    /// Pads the box for GPUI's pointer placement ([`gpui_placement`]); off for a box its caller places.
    at_pointer: bool,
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
    /// The whole box's width at most (`MaxWidth`); longer text wraps inside it.
    pub max_width: f32,
    /// The text's size and weight: the window's `TextBlock` style.
    pub text_size: f32,
    pub weight: FontWeight,
}

impl TooltipStyle {
    /// Fluent's `ToolTip` (`ToolTipBackground` = `SystemChromeMediumLowColor`, `ToolTipBorderBrush` =
    /// `SystemControlTransientBorderBrush`, `OverlayCornerRadius` 5, `ToolTipBorderThemePadding` 8,5,8,7,
    /// `ToolTipContentMaxWidth` 320) around the window's text. Measured on the C# app, dark and light: #2B2B2B and
    /// #F2F2F2, the text 216 and 78 (`Text.Secondary`), 13px Segoe UI (a 9px cap height in an 18px line, the box 32
    /// high for one line) and Regular: "Edit task settings..." and "Ellipse (E, NumPad2)" are 104 and 115px of ink,
    /// as wide as GPUI draws them Regular, where GPUI's SemiBold, which matches C#'s elsewhere, is 5px wider.
    pub fn theme(theme: &Theme) -> Self {
        let p = &theme.palette;
        Self {
            background: tooltip_background(p),
            foreground: p.text_secondary,
            border: tooltip_border(p),
            radius: 5.0,
            padding: [8.0, 5.0, 8.0, 7.0],
            max_width: 320.0,
            text_size: theme.font_size,
            weight: FontWeight::NORMAL,
        }
    }
}

/// `SystemChromeMediumLowColor`.
fn tooltip_background(p: &Palette) -> Rgba8 {
    if p.is_dark() { Rgba8::rgb(0x2B2B2B) } else { Rgba8::rgb(0xF2F2F2) }
}

/// `SystemControlTransientBorderBrush` (black at 36% dark, 14% light) over the tooltip's own background, which it
/// covers: 28 and 208 (measured on screen over the C# app's popups: 27 and 210).
fn tooltip_border(p: &Palette) -> Rgba8 {
    let (bg, alpha): (u8, f32) = if p.is_dark() { (0x2B, 0.36) } else { (0xF2, 0.14) };
    let v = (f32::from(bg) * (1.0 - alpha)).round() as u8;
    Rgba8 { r: v, g: v, b: v, a: 0xFF }
}

impl Tooltip {
    /// The tooltip GPUI shows by the pointer (`.tooltip(|w, cx| Tooltip::view(..))`), placed as Avalonia places it.
    pub fn view(text: SharedString, _window: &mut Window, cx: &mut App) -> AnyView {
        cx.new(|_| Tooltip { text, style: None, at_pointer: true }).into()
    }

    /// [`Tooltip::view`] drawn in `style` instead of the theme's.
    pub fn view_styled(text: SharedString, style: TooltipStyle, _window: &mut Window, cx: &mut App) -> AnyView {
        cx.new(|_| Tooltip { text, style: Some(style), at_pointer: true }).into()
    }

    /// The tooltip's box alone, for a caller that places it itself (a tooltip window of its own, a chart's hover).
    pub fn content(text: SharedString, _window: &mut Window, cx: &mut App) -> AnyView {
        cx.new(|_| Tooltip { text, style: None, at_pointer: false }).into()
    }
}

impl Render for Tooltip {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::get(cx);
        let style = self.style.clone().unwrap_or_else(|| TooltipStyle::theme(theme));
        // Avalonia rounds a `TextBlock`'s line up to whole pixels.
        let line = (style.text_size * theme.line_height).ceil();
        let boxed = div()
            .font_family(theme.font_family)
            .text_size(px(style.text_size))
            .line_height(px(line))
            .font_weight(style.weight)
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
            .child(self.text.clone());
        let pad = POINTER_OFFSET - GPUI_POINTER_GAP;
        div().when(self.at_pointer, |d| d.py(px(pad))).child(boxed.when(self.at_pointer, |b| b.relative().left(px(-GPUI_POINTER_GAP))))
    }
}

/// Tooltips on any element with an id.
pub trait TooltipExt: StatefulInteractiveElement + Sized {
    /// `ToolTip.Tip = text`: the tooltip in the theme's style after [`SHOW_DELAY`], and `text` as the element's
    /// description for screen readers ([`crate::a11y::help_text`]).
    fn tip(self, text: impl Into<SharedString>) -> Self {
        attach(self, text.into(), None)
    }

    /// [`TooltipExt::tip`] in a window's own tooltip style.
    fn tip_styled(self, text: impl Into<SharedString>, style: TooltipStyle) -> Self {
        attach(self, text.into(), Some(style))
    }
}

impl<E: StatefulInteractiveElement + Sized> TooltipExt for E {}

fn attach<E: StatefulInteractiveElement>(element: E, text: SharedString, style: Option<TooltipStyle>) -> E {
    let tip = text.clone();
    let element = element
        .tooltip(move |window, cx| match &style {
            Some(style) => Tooltip::view_styled(tip.clone(), style.clone(), window, cx),
            None => Tooltip::view(tip.clone(), window, cx),
        })
        .tooltip_show_delay(SHOW_DELAY);
    crate::a11y::help_text(element, text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tooltip_opens_20px_below_the_pointer_or_above_it_near_the_bottom() {
        let area = (0.0, 0.0, 950.0, 720.0);
        // Measured on the C# app: Hotkey settings' Edit task settings button, 124 x 32, at the pointer's x and 20 below.
        assert_eq!(pointer_placement((533.0, 160.0), (124.0, 32.0), area), (533.0, 180.0));
        assert_eq!(pointer_placement((533.0, 700.0), (124.0, 32.0), area), (533.0, 648.0));
        assert_eq!(pointer_placement((900.0, 160.0), (124.0, 32.0), area), (776.0, 180.0));
    }

    #[test]
    fn gpuis_placement_of_the_padded_view_lands_where_avalonia_puts_the_tooltip() {
        let viewport = (950.0, 720.0);
        let area = (0.0, 0.0, viewport.0, viewport.1);
        for (pointer, size) in [((533.0, 160.0), (124.0, 32.0)), ((10.0, 10.0), (300.0, 50.0)), ((400.0, 640.0), (200.0, 32.0)), ((400.0, 700.0), (124.0, 32.0))] {
            assert_eq!(gpui_placement(pointer, size, viewport), pointer_placement(pointer, size, area), "{pointer:?} {size:?}");
        }
        // Within 20px of the bottom the padding below sends it above the pointer, where Avalonia's still fits below.
        assert_eq!(gpui_placement((400.0, 660.0), (200.0, 32.0), viewport), (400.0, 608.0));
        assert_eq!(pointer_placement((400.0, 660.0), (200.0, 32.0), area), (400.0, 680.0));
        // Flipped left at the right edge GPUI keeps a gap of its own: 2px left of Avalonia's.
        assert_eq!(gpui_placement((900.0, 160.0), (124.0, 32.0), viewport), (774.0, 180.0));
    }

    #[test]
    fn the_theme_style_is_fluents_tooltip_around_sharexs_text_block() {
        let dark = TooltipStyle::theme(&Theme::new(sharex_theme::ThemeKind::Dark));
        assert_eq!((dark.background, dark.border, dark.radius, dark.padding, dark.max_width), (Rgba8::rgb(0x2B2B2B), Rgba8::rgb(0x1C1C1C), 5.0, [8.0, 5.0, 8.0, 7.0], 320.0));
        assert_eq!((dark.text_size, dark.weight), (13.0, FontWeight::NORMAL));
        let light = TooltipStyle::theme(&Theme::new(sharex_theme::ThemeKind::Light));
        assert_eq!((light.background, light.border), (Rgba8::rgb(0xF2F2F2), Rgba8::rgb(0xD0D0D0)));
    }
}
