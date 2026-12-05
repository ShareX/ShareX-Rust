//! The frame of a window that draws its own title bar (`ExtendClientAreaToDecorationsHint` with
//! `WindowDecorations="BorderOnly"` in C#: the Photo and Pixel editors), on X11 and Wayland (#1461).
//!
//! Avalonia 12.2 draws such a window's frame itself on X11 (`X11Window.NeedsDrawnDecorations`), and asks the window
//! manager for none (`_MOTIF_WM_HINTS` with no decorations), so the window has only its own title bar. Its Fluent
//! `WindowDrawnDecorations` put a ring around the client area, which the X window grows by (an 800 x 500 window is
//! 818 x 518, measured under openbox on 5 Dec 2026):
//! - an 8 px shadow (`DefaultShadowThickness`, the box shadow `0 2 10 2 #80000000`), transparent around it: black where
//!   no compositor blends it;
//! - a 1 px border (`DefaultFrameThickness`) in `SystemControlForegroundBaseMediumBrush`, white at 60% in the editors'
//!   dark theme;
//! - resize grips over the whole ring (`ResizeGripLayer`: frame plus shadow, 9 px), its corners square;
//! - none of it while the window is maximized or full screen (`ComputeDecorationParts`).
//!
//! GPUI draws no frame for client decorations, and on X11 falls back to the window manager's frame where no compositor
//! runs or the window manager doesn't read `_GTK_FRAME_EXTENTS` (openbox, i3): [`decorations`] asks GPUI for client
//! decorations, ShareX's X11 platform takes the window manager's frame away whatever GPUI chose (`sys::linux_platform`),
//! and [`frame`] draws the ring. The window's size takes the ring in ([`outer_size`], [`client_size`]), as Avalonia's
//! does, so the size the editors remember stays the client area's, as C# keeps it; the position stays the X window's.
//! The ring is part of the window for the compositor on Wayland too, as Avalonia's under XWayland.
//!
//! Avalonia moves the window from a press on its title bar (`WindowDecorationsElementRole.TitleBar`); [`drag_area`]
//! does the same once the pointer moves with the button down, and a double click maximizes or restores the window, as
//! Windows does with the C# editors. Windows and macOS keep the system's frame: every function here leaves the window
//! as it is there.

use crate::sys;
use gpui::{
    AnyElement, BoxShadow, CursorStyle, Decorations, Hsla, InteractiveElement, IntoElement, MouseButton, ParentElement, Pixels, ResizeEdge,
    Size, Styled, Window, WindowBackgroundAppearance, WindowControlArea, WindowDecorations, WindowOptions, div,
    point, px,
};
use std::cell::Cell;

/// The shadow's width around the border (`DefaultShadowThickness`).
pub const SHADOW: f32 = 8.0;
/// The border's width (`DefaultFrameThickness`).
pub const BORDER: f32 = 1.0;
/// The ring around the client area: the border and the shadow, which the resize grips cover (`GripThickness`).
pub const RING: f32 = SHADOW + BORDER;

/// Whether windows with their own title bar draw their own frame on this system.
pub fn enabled() -> bool {
    sys::OWN_FRAME
}

/// The decorations to open a window with its own title bar with: client decorations where it draws its own frame,
/// GPUI's default elsewhere.
pub fn decorations() -> Option<WindowDecorations> {
    enabled().then_some(WindowDecorations::Client)
}

/// `options` for a window with its own title bar, given with the minimum size of its client area as C# gives it
/// (`MinWidth`, `MinHeight`): where the window draws its own frame, client decorations on a transparent window (the
/// ring's shadow is blended where a compositor runs), its minimum size grown by the ring on each side. Unchanged
/// elsewhere. The window's bounds are the caller's to grow ([`outer_size`]) before it places them, as the placement
/// notes in `window_place` go by the bounds the window opens with; its position stays (Avalonia keeps the X window's,
/// ring included, at `Position`).
pub fn apply(options: &mut WindowOptions) {
    if !enabled() {
        return;
    }
    options.window_decorations = decorations();
    options.window_background = WindowBackgroundAppearance::Transparent;
    options.window_min_size = options.window_min_size.map(outer_size);
}

/// The window's size for a client area of `client`: the ring added on each side where windows draw their own frame.
pub fn outer_size(client: Size<Pixels>) -> Size<Pixels> {
    grow(client, if enabled() { RING } else { 0.0 })
}

/// The client area's size in a window of `outer` that isn't maximized (the size a window remembers): the ring taken
/// off each side where windows draw their own frame.
pub fn client_size(outer: Size<Pixels>) -> Size<Pixels> {
    grow(outer, if enabled() { -RING } else { 0.0 })
}

fn grow(size: Size<Pixels>, by: f32) -> Size<Pixels> {
    gpui::size((size.width + px(2.0 * by)).max(px(0.0)), (size.height + px(2.0 * by)).max(px(0.0)))
}

/// Whether the window draws its frame now: where windows draw their own, on X11 (the window manager's frame is taken
/// away there whatever GPUI chose) or with client decorations (Wayland), while it isn't maximized, full screen or tiled
/// against an edge of the screen.
fn drawn(window: &Window) -> bool {
    if !enabled() || window.is_maximized() || window.is_fullscreen() {
        return false;
    }
    match window.window_decorations() {
        Decorations::Client { tiling } => !tiling.is_tiled(),
        Decorations::Server => is_x11(window),
    }
}

fn is_x11(window: &Window) -> bool {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    matches!(HasWindowHandle::window_handle(window).ok().map(|h| h.as_raw()), Some(RawWindowHandle::Xlib(_) | RawWindowHandle::Xcb(_)))
}

/// The ring's width around the client area now: [`RING`] while the frame is drawn, 0 otherwise.
pub fn ring(window: &Window) -> f32 {
    if drawn(window) { RING } else { 0.0 }
}

/// The client area's size now: the window's, less the ring while it is drawn.
pub fn content_size(window: &Window) -> Size<Pixels> {
    grow(window.viewport_size(), -ring(window))
}

/// The border's colour: `SystemControlForegroundBaseMediumBrush` in the dark theme, white at 60% (`#99FFFFFF`).
fn border_color() -> Hsla {
    gpui::white().opacity(0.6)
}

/// `WindowDrawnDecorationsWindowBorderBoxShadow`: `0 2 10 2 #80000000`.
fn shadow() -> BoxShadow {
    BoxShadow { color: gpui::black().opacity(0.5), offset: point(px(0.0), px(2.0)), blur_radius: px(10.0), spread_radius: px(2.0), inset: false }
}

/// The resize grips of a window `width` by `height` with a ring `ring` wide, as `ResizeGripLayer.ArrangeOverride`
/// places them: each edge between the corners, each corner `ring` square. Rectangles are (x, y, width, height).
pub fn grips(width: f32, height: f32, ring: f32) -> [(ResizeEdge, (f32, f32, f32, f32)); 8] {
    let (inner_w, inner_h) = ((width - 2.0 * ring).max(0.0), (height - 2.0 * ring).max(0.0));
    [
        (ResizeEdge::Top, (ring, 0.0, inner_w, ring)),
        (ResizeEdge::Bottom, (ring, height - ring, inner_w, ring)),
        (ResizeEdge::Left, (0.0, ring, ring, inner_h)),
        (ResizeEdge::Right, (width - ring, ring, ring, inner_h)),
        (ResizeEdge::TopLeft, (0.0, 0.0, ring, ring)),
        (ResizeEdge::TopRight, (width - ring, 0.0, ring, ring)),
        (ResizeEdge::BottomLeft, (0.0, height - ring, ring, ring)),
        (ResizeEdge::BottomRight, (width - ring, height - ring, ring, ring)),
    ]
}

fn cursor(edge: ResizeEdge) -> CursorStyle {
    match edge {
        ResizeEdge::Top | ResizeEdge::Bottom => CursorStyle::ResizeUpDown,
        ResizeEdge::Left | ResizeEdge::Right => CursorStyle::ResizeLeftRight,
        ResizeEdge::TopLeft | ResizeEdge::BottomRight => CursorStyle::ResizeUpLeftDownRight,
        ResizeEdge::TopRight | ResizeEdge::BottomLeft => CursorStyle::ResizeUpRightDownLeft,
    }
}

/// The window's content in its frame: the ring around it while the frame is drawn ([`ring`]), with the shadow, the
/// border and, while `resizable` (not while a dialog the window owns blocks it, as Avalonia takes no input in a
/// disabled window, its frame's included), the resize grips; just the content otherwise, as it is (no element that
/// keeps state is added, so the content's keeps its own as the frame comes and goes).
pub fn frame(window: &Window, resizable: bool, content: impl IntoElement) -> AnyElement {
    let ring = ring(window);
    if ring == 0.0 {
        return content.into_any_element();
    }
    let viewport = window.viewport_size();
    let grips = grips(f32::from(viewport.width), f32::from(viewport.height), ring).into_iter().filter(|_| resizable).map(|(edge, (x, y, w, h))| {
        div()
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(px(w))
            .h(px(h))
            .cursor(cursor(edge))
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                cx.stop_propagation();
                window.start_window_resize(edge);
            })
    });
    div()
        .size_full()
        .relative()
        .p(px(SHADOW))
        .child(div().size_full().border(px(BORDER)).border_color(border_color()).shadow(vec![shadow()]).child(content))
        .children(grips)
        .into_any_element()
}

thread_local! {
    /// Whether the left button went down on a drag area and the window hasn't started moving yet.
    static MOVE_PENDING: Cell<bool> = const { Cell::new(false) };
}

/// A title bar's area that moves the window (`WindowDecorationsElementRole.TitleBar`): on Windows the system moves it
/// (`WindowControlArea::Drag`). Where the window draws its own frame the window manager moves it once the pointer moves
/// with the left button down, a double click maximizes or restores it, and a right click opens the window manager's
/// window menu where it has one.
pub fn drag_area<E: InteractiveElement + IntoElement>(element: E) -> E {
    let element = element.window_control_area(WindowControlArea::Drag);
    if !enabled() {
        return element;
    }
    element
        .on_mouse_down(MouseButton::Left, |e, window, _| {
            let double = e.click_count >= 2;
            MOVE_PENDING.with(|p| p.set(!double));
            if double {
                window.zoom_window();
            }
        })
        .on_mouse_up(MouseButton::Left, |_, _, _| MOVE_PENDING.with(|p| p.set(false)))
        .on_mouse_move(|e, window, _| {
            if e.pressed_button == Some(MouseButton::Left) && MOVE_PENDING.with(|p| p.replace(false)) {
                window.start_window_move();
            }
        })
        .on_mouse_down(MouseButton::Right, |e, window, _| window.show_window_menu(e.position))
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::WindowBounds;

    #[test]
    fn the_grips_cover_the_ring_as_avalonia_arranges_them() {
        // An 800 x 500 client area in Avalonia's 818 x 518 X window.
        let g = grips(818.0, 518.0, RING);
        let at = |edge: ResizeEdge| g.iter().find(|(e, _)| *e == edge).unwrap().1;
        assert_eq!(at(ResizeEdge::Top), (9.0, 0.0, 800.0, 9.0));
        assert_eq!(at(ResizeEdge::Bottom), (9.0, 509.0, 800.0, 9.0));
        assert_eq!(at(ResizeEdge::Left), (0.0, 9.0, 9.0, 500.0));
        assert_eq!(at(ResizeEdge::Right), (809.0, 9.0, 9.0, 500.0));
        assert_eq!(at(ResizeEdge::TopLeft), (0.0, 0.0, 9.0, 9.0));
        assert_eq!(at(ResizeEdge::BottomRight), (809.0, 509.0, 9.0, 9.0));
        // A window smaller than its ring has no edges left between the corners.
        assert_eq!(grips(10.0, 10.0, RING)[0].1, (9.0, 0.0, 0.0, 9.0));
    }

    #[test]
    fn the_window_grows_by_the_ring_where_it_draws_its_frame() {
        let client = gpui::size(px(800.0), px(500.0));
        let outer = outer_size(client);
        if enabled() {
            assert_eq!(outer, gpui::size(px(818.0), px(518.0)));
        } else {
            assert_eq!(outer, client);
        }
        assert_eq!(client_size(outer), client);
        assert_eq!(client_size(gpui::size(px(4.0), px(4.0))).width, px(if enabled() { 0.0 } else { 4.0 }));
    }

    #[test]
    fn options_ask_for_the_frame_and_grow_the_minimum_size() {
        let bounds = WindowBounds::Maximized(gpui::Bounds::new(point(px(400.0), px(250.0)), gpui::size(px(818.0), px(518.0))));
        let mut options = WindowOptions { window_bounds: Some(bounds), window_min_size: Some(gpui::size(px(640.0), px(400.0))), ..Default::default() };
        apply(&mut options);
        // The bounds were placed already, by the size they were grown to.
        assert_eq!(options.window_bounds, Some(bounds));
        assert_eq!(options.window_min_size, Some(outer_size(gpui::size(px(640.0), px(400.0)))));
        assert_eq!(options.window_decorations, decorations());
        assert_eq!(options.window_background == WindowBackgroundAppearance::Transparent, enabled());
    }
}
