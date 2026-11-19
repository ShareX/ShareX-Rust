//! The tray menu (`MainWindow.ShowTrayMenu`): ShareX's compact menu opened at the pointer, below it
//! (`PlacementMode.BottomEdgeAlignedLeft`) or above it when there is no room, in one transparent popup window over
//! the monitor, so submenus open inside the same window as smoothly as in the main window. The menu closes when an
//! item is chosen, on Escape, on a click outside it (also on another monitor) or when another window becomes active.

use gpui::{
    div, point, px, size, App, AppContext, Bounds, Context, Entity, Global, InteractiveElement, IntoElement, KeyDownEvent,
    ParentElement, Pixels, Point, Render, Styled, Window, WindowBackgroundAppearance, WindowBounds, WindowHandle, WindowKind,
    WindowOptions,
};
use sharex_ui::flyout::{dismiss_layer, FlyoutMenu};
use std::time::Duration;

struct TrayMenuWindow {
    menu: Entity<FlyoutMenu>,
    /// The pointer, in the window's coordinates.
    position: Point<Pixels>,
    focus: gpui::FocusHandle,
    _activation: gpui::Subscription,
}

#[derive(Default)]
struct TrayMenuGlobal(Option<WindowHandle<TrayMenuWindow>>);
impl Global for TrayMenuGlobal {}

impl Render for TrayMenuWindow {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("tray-menu-window")
            .track_focus(&self.focus)
            .size_full()
            .relative()
            .on_key_down(|e: &KeyDownEvent, _, cx| {
                if e.keystroke.key == "escape" {
                    close(cx);
                }
            })
            .child(dismiss_layer(|_, cx| close(cx)))
            .child(
                // The default fit mode flips the menu above the pointer when it does not fit below.
                gpui::deferred(gpui::anchored().position(self.position).child(self.menu.clone())).with_priority(3),
            )
    }
}

/// Closes the menu window (after the current event, since the click may come from the menu itself).
pub fn close(cx: &mut App) {
    cx.defer(|cx| {
        if let Some(handle) = cx.default_global::<TrayMenuGlobal>().0.take() {
            let _ = handle.update(cx, |_, window, _| window.remove_window());
        }
    });
}

fn is_open(cx: &mut App) -> bool {
    cx.default_global::<TrayMenuGlobal>().0.is_some()
}

/// Opens the tray menu at a desktop pixel position, or closes it when it is open (`ToggleTrayMenu`).
pub fn show(physical: (i32, i32), cx: &mut App) {
    if is_open(cx) {
        close(cx);
        return;
    }
    // Desktop pixels to the logical coordinates of the display under the pointer.
    let monitors = sharex_capture::monitors().unwrap_or_default();
    let Some(monitor) = monitors.iter().find(|m| m.bounds.contains(physical.0, physical.1)).or(monitors.first()) else { return };
    let (lx, ly, lw, lh) = monitor.logical;
    let physical_rect = (monitor.bounds.x, monitor.bounds.y, monitor.bounds.width as i32, monitor.bounds.height as i32);
    let scale = monitor.scale_factor.max(0.1);
    let local = point(px((physical.0 - monitor.bounds.x) as f32 / scale), px((physical.1 - monitor.bounds.y) as f32 / scale));
    let display = cx.displays().into_iter().find(|d| {
        let b = d.bounds();
        (f32::from(b.origin.x) - lx).abs() < 2.0 && (f32::from(b.origin.y) - ly).abs() < 2.0
    });
    let bounds = display.as_ref().map(|d| d.bounds()).unwrap_or_else(|| Bounds::new(point(px(lx), px(ly)), size(px(lw), px(lh))));
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: None,
        focus: true,
        show: true,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        display_id: display.map(|d| d.id()),
        window_background: WindowBackgroundAppearance::Transparent,
        app_id: Some("ShareX".into()),
        ..Default::default()
    };
    let result = cx.open_window(options, move |window, cx| {
        // A plain popup: no Windows frame or border around the transparent window.
        crate::platform::make_menu_popup(window, true, Some(physical_rect));
        let menu = cx.new(|_| FlyoutMenu::new("tray-menu", crate::menus::tray_menu, |_, cx| close(cx)));
        let view = cx.new(|cx| {
            let activation = cx.observe_window_activation(window, |_, window, cx| {
                if !window.is_window_active() {
                    close(cx);
                }
            });
            TrayMenuWindow { menu, position: local, focus: cx.focus_handle(), _activation: activation }
        });
        let focus = view.read(cx).focus.clone();
        window.focus(&focus, cx);
        view
    });
    match result {
        Ok(handle) => {
            cx.set_global(TrayMenuGlobal(Some(handle)));
            watch_outside_clicks(bounds, cx);
        }
        Err(e) => log::error!("opening the tray menu failed: {e:#}"),
    }
}

/// Closes the menu when a mouse button goes down outside its window, on another monitor (the window covers the
/// monitor it opened on, where its own dismiss layer takes the click).
fn watch_outside_clicks(bounds: Bounds<Pixels>, cx: &mut App) {
    cx.spawn(async move |cx| {
        let mut was_down = crate::platform::any_mouse_button_down();
        loop {
            cx.background_executor().timer(Duration::from_millis(15)).await;
            if !cx.update(is_open) {
                break;
            }
            let down = crate::platform::any_mouse_button_down();
            if down && !was_down {
                let inside = sharex_capture::cursor_position().and_then(to_logical).is_none_or(|p| bounds.contains(&p));
                if !inside {
                    cx.update(close);
                    break;
                }
            }
            was_down = down;
        }
    })
    .detach();
}

/// Desktop pixels to global logical coordinates through the monitor under the point.
fn to_logical(physical: (i32, i32)) -> Option<Point<Pixels>> {
    let monitors = sharex_capture::monitors().unwrap_or_default();
    let monitor = monitors.iter().find(|m| m.bounds.contains(physical.0, physical.1)).or(monitors.first())?;
    let (lx, ly, _, _) = monitor.logical;
    let scale = monitor.scale_factor.max(0.1);
    Some(point(px(lx + (physical.0 - monitor.bounds.x) as f32 / scale), px(ly + (physical.1 - monitor.bounds.y) as f32 / scale)))
}
