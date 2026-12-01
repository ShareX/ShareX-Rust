//! Tooltips as ShareX's C# app shows them: Avalonia's `ToolTip` in the Fluent theme, its text in the window's font at
//! `ShareX.FontSize.Default`, Regular, in `Text.Secondary` (measured: see [`TooltipStyle::theme`]).
//!
//! Give an element its tooltip with [`TooltipExt::tip`]: the tooltip shows by the pointer after Avalonia's delays
//! ([`show_delay`]) and the text reaches screen readers as the element's help text, as ShareX's C# app gives
//! `ToolTip.Tip` to UI Automation. `.tooltip(|w, cx| Tooltip::view(..))` gives the same look and placement, with
//! GPUI's own delay and no help text.
//!
//! GPUI draws a tooltip inside its window, where Avalonia opens a popup window of its own that can reach past the
//! window's edges (DIFFERENCES.md).

use crate::{hsla, Theme};
use gpui::{
    div, prelude::FluentBuilder, px, AnyView, App, AppContext, Context, FontWeight, IntoElement, ParentElement, Render, SharedString,
    StatefulInteractiveElement, Styled, Subscription, Window,
};
use sharex_theme::{Palette, Rgba8};
use std::cell::Cell;
use std::time::{Duration, Instant};

/// `ToolTip.ShowDelay`'s default: how long the pointer rests on a control before its tooltip opens.
pub const SHOW_DELAY: Duration = Duration::from_millis(400);
/// `ToolTip.BetweenShowDelay`'s default: within this time of a tooltip closing, the next control's opens at once.
pub const BETWEEN_SHOW_DELAY: Duration = Duration::from_millis(100);
/// `ToolTip.VerticalOffset`'s default: the tooltip opens this far below the pointer (`Placement="Pointer"`), or as far
/// above it where it doesn't fit below.
pub const POINTER_OFFSET: f32 = 20.0;
/// GPUI puts a tooltip 1px right of and below the pointer (`Window::prepaint_tooltip`); [`Tooltip::view`] takes that
/// back so the box starts at the pointer's x, as Avalonia's does.
const GPUI_POINTER_GAP: f32 = 1.0;

/// How long the pointer rests on a control before its tooltip opens (`ToolTipService.OnTipControlChanged`): at once
/// while another tooltip is open or within [`BETWEEN_SHOW_DELAY`] of one closing, so moving along a toolbar shows
/// each button's tooltip in turn, otherwise [`SHOW_DELAY`]. `since_close` is how long ago a tooltip last closed.
pub fn show_delay(open: usize, since_close: Option<Duration>) -> Duration {
    if open > 0 || since_close.is_some_and(|d| d <= BETWEEN_SHOW_DELAY) {
        Duration::ZERO
    } else {
        SHOW_DELAY
    }
}

thread_local! {
    /// The pointer tooltips ([`Tooltip::view`]) shown now, and when one last closed.
    static OPEN: Cell<usize> = const { Cell::new(0) };
    static CLOSED_AT: Cell<Option<Instant>> = const { Cell::new(None) };
}

/// The delay an element drawn now gives its tooltip ([`show_delay`]). GPUI keeps the delay an element had when it was
/// last drawn, so windows are drawn again when a tooltip closes and once [`BETWEEN_SHOW_DELAY`] later.
fn current_delay() -> Duration {
    show_delay(OPEN.with(Cell::get), CLOSED_AT.with(Cell::get).map(|t| t.elapsed()))
}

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

pub struct Tooltip {
    text: SharedString,
    style: Option<TooltipStyle>,
    /// Pads the box for GPUI's pointer placement ([`gpui_placement`]); off for a box its caller places.
    at_pointer: bool,
    _closed: Option<Subscription>,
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
        cx.new(|cx| Tooltip::shown(text, None, cx)).into()
    }

    /// [`Tooltip::view`] drawn in `style` instead of the theme's.
    pub fn view_styled(text: SharedString, style: TooltipStyle, _window: &mut Window, cx: &mut App) -> AnyView {
        cx.new(|cx| Tooltip::shown(text, Some(style), cx)).into()
    }

    /// The tooltip's box alone, for a caller that places it itself (a tooltip window of its own, a chart's hover).
    pub fn content(text: SharedString, _window: &mut Window, cx: &mut App) -> AnyView {
        cx.new(|_| Tooltip { text, style: None, at_pointer: false, _closed: None }).into()
    }

    /// A pointer tooltip, counted as open until GPUI lets it go.
    fn shown(text: SharedString, style: Option<TooltipStyle>, cx: &mut Context<Self>) -> Self {
        OPEN.with(|o| o.set(o.get() + 1));
        let closed = cx.on_release(|_, cx| {
            OPEN.with(|o| o.set(o.get().saturating_sub(1)));
            CLOSED_AT.with(|c| c.set(Some(Instant::now())));
            // The elements drawn while it was open would show the next tooltip at once: draw them again now, and
            // after `BETWEEN_SHOW_DELAY`, when the full delay is back.
            cx.refresh_windows();
            cx.spawn(async move |cx| {
                cx.background_executor().timer(BETWEEN_SHOW_DELAY).await;
                cx.update(|cx| cx.refresh_windows());
            })
            .detach();
        });
        Tooltip { text, style, at_pointer: true, _closed: Some(closed) }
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
    /// `ToolTip.Tip = text`: the tooltip in the theme's style, after [`show_delay`], and `text` as the element's help
    /// text for screen readers ([`crate::a11y::help_text`]).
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
        .tooltip_show_delay(current_delay());
    crate::a11y::help_text(element, text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_next_tooltip_opens_at_once_while_one_is_open_or_just_closed() {
        assert_eq!(show_delay(0, None), Duration::from_millis(400));
        assert_eq!(show_delay(1, None), Duration::ZERO);
        assert_eq!(show_delay(0, Some(Duration::from_millis(80))), Duration::ZERO);
        assert_eq!(show_delay(0, Some(Duration::from_millis(101))), SHOW_DELAY);
    }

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
