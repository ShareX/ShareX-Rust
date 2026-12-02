//! The tray menu (`MainWindow.ShowTrayMenu`): ShareX's compact menu opened at the pointer, below it
//! (`PlacementMode.BottomEdgeAlignedLeft`) or above it when there is no room, in one transparent popup window over
//! the monitor's work area (where the system keeps C#'s popups, clear of the taskbar), so submenus open inside the same
//! window as smoothly as in the main window. The menu closes when an
//! item is chosen, on Escape, on a click outside it (also on another monitor) or when another window becomes active.
//!
//! Creating that window is most of the time it takes to open the menu (about 15 ms in a release build and 165 ms in
//! a debug build, measured), so the window is created once, hidden, and moved and shown again each time.

use gpui::{
    div, point, px, size, App, AppContext, Bounds, Context, Entity, Global, InteractiveElement, IntoElement, KeyDownEvent,
    ParentElement, Pixels, Point, Render, Styled, Window, WindowBackgroundAppearance, WindowBounds, WindowHandle, WindowKind,
    WindowOptions,
};
use sharex_ui::flyout::{dismiss_layer, FlyoutEntry, FlyoutMenu};
use std::time::Duration;

struct TrayMenuWindow {
    /// The open menu; none while the window is hidden, so it never shows a stale menu when shown again.
    menu: Option<Entity<FlyoutMenu>>,
    /// The pointer, in the window's coordinates.
    position: Point<Pixels>,
    focus: gpui::FocusHandle,
    _activation: gpui::Subscription,
}

#[derive(Default)]
struct TrayMenuGlobal {
    window: Option<WindowHandle<TrayMenuWindow>>,
    open: bool,
}
impl Global for TrayMenuGlobal {}

impl Render for TrayMenuWindow {
    fn render(&mut self, window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        sharex_ui::border::set_scale(window);
        let Some(menu) = self.menu.clone() else { return div().id("tray-menu-window") };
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
            .child(dismiss_layer(sharex_ui::dismiss::Kind::ContextMenu, |_, cx| close(cx)))
            .child(
                // The default fit mode flips the menu above the pointer when it does not fit below.
                gpui::deferred(gpui::anchored().position(self.position).child(menu)).with_priority(3),
            )
    }
}

/// Hides the menu (after the current event, since the click may come from the menu itself). The window stays for
/// the next time; it draws one empty frame before it is hidden, so it never shows the old menu when shown again.
pub fn close(cx: &mut App) {
    cx.defer(|cx| {
        let global = cx.default_global::<TrayMenuGlobal>();
        if !std::mem::take(&mut global.open) {
            return;
        }
        let Some(handle) = global.window else { return };
        let _ = handle.update(cx, |view, window, cx| {
            view.menu = None;
            cx.notify();
            crate::platform::set_window_visible(window, false, cx);
        });
    });
}

/// Whether the tray menu or a context menu from [`show_context_menu`] is open.
pub(crate) fn is_open(cx: &mut App) -> bool {
    cx.default_global::<TrayMenuGlobal>().open
}

/// Creates the hidden menu window ahead of time, so the first right click on the tray icon is as fast as the others.
pub fn prepare(cx: &mut App) {
    if cx.default_global::<TrayMenuGlobal>().window.is_none() {
        let bounds = cx.primary_display().map(|d| d.bounds()).unwrap_or_else(|| Bounds::new(point(px(0.0), px(0.0)), size(px(800.0), px(600.0))));
        create_window(bounds, cx);
    }
}

fn create_window(bounds: Bounds<Pixels>, cx: &mut App) -> Option<WindowHandle<TrayMenuWindow>> {
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: None,
        focus: false,
        show: false,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        window_background: WindowBackgroundAppearance::Transparent,
        app_id: Some("ShareX".into()),
        ..Default::default()
    };
    let result = cx.open_window(options, |window, cx| {
        // A plain popup: no Windows frame or border around the transparent window.
        crate::platform::make_menu_popup(window, false, None, cx);
        crate::platform::set_window_visible(window, false, cx);
        cx.new(|cx| {
            let activation = cx.observe_window_activation(window, |_, window, cx| {
                if !window.is_window_active() {
                    close(cx);
                }
            });
            TrayMenuWindow { menu: None, position: point(px(0.0), px(0.0)), focus: cx.focus_handle(), _activation: activation }
        })
    });
    match result {
        Ok(handle) => {
            cx.default_global::<TrayMenuGlobal>().window = Some(handle);
            Some(handle)
        }
        Err(e) => {
            log::error!("creating the tray menu window failed: {e:#}");
            None
        }
    }
}

/// Opens the tray menu at a desktop pixel position, or closes it when it is open (`ToggleTrayMenu`).
pub fn show(physical: (i32, i32), cx: &mut App) {
    if is_open(cx) {
        close(cx);
        return;
    }
    let menu = cx.new(|_| FlyoutMenu::new("tray-menu", crate::menus::tray_menu, |_, cx| close(cx)).to_window_edges());
    if let Some(place) = place_at(physical) {
        open_menu(place, menu, cx);
    }
}

/// Opens a `ContextMenu` style menu in the same popup window, for windows too small to hold their own context menu
/// (the Actions toolbar), at a desktop pixel position, or where the monitors cannot be read (Wayland without
/// XWayland) at `fallback`: a GPUI display's bounds and the position in them. It closes like the tray menu.
pub fn show_context_menu(
    physical: Option<(i32, i32)>,
    fallback: Option<(Bounds<Pixels>, Point<Pixels>)>,
    source: impl Fn(&App) -> Vec<FlyoutEntry> + 'static,
    cx: &mut App,
) {
    let place = physical.and_then(place_at).or_else(|| fallback.map(|(bounds, local)| (bounds, local, None)));
    let menu = cx.new(|_| FlyoutMenu::context("context-menu", source, |_, cx| close(cx)).to_window_edges());
    if let Some(place) = place {
        open_menu(place, menu, cx);
    }
}

/// Opens a tray icon's own `NativeMenu` at a desktop pixel position, as Avalonia's Windows tray shows it: a
/// `MenuFlyoutPresenter` ([`FlyoutMenu::menu_flyout`]) in a popup at the pointer. It closes like the tray menu.
#[cfg(any(windows, target_os = "macos"))]
pub fn show_tray_icon_menu(physical: (i32, i32), source: impl Fn(&App) -> Vec<FlyoutEntry> + 'static, cx: &mut App) {
    let menu = cx.new(|_| FlyoutMenu::menu_flyout("tray-icon-menu", source, |_, cx| close(cx)).to_window_edges());
    if let Some(place) = place_at(physical) {
        open_menu(place, menu, cx);
    }
}

/// Draws the open menu again, after what its entries show changed.
#[cfg(any(windows, target_os = "macos"))]
pub fn refresh(cx: &mut App) {
    if !is_open(cx) {
        return;
    }
    if let Some(handle) = cx.default_global::<TrayMenuGlobal>().window {
        let _ = handle.update(cx, |_, _, cx| cx.notify());
    }
}

/// Where the menu window goes: its logical bounds, the menu position in them, and the monitor in desktop pixels.
type MenuPlace = (Bounds<Pixels>, Point<Pixels>, Option<crate::sys::DesktopRect>);

/// The menu window over the work area of the monitor under a desktop pixel position: its logical bounds, the position
/// in them, and the work area in desktop pixels. C#'s tray menus are popups the system keeps inside the work area,
/// clear of the taskbar (#999).
fn place_at(physical: (i32, i32)) -> Option<MenuPlace> {
    let monitors = sharex_capture::monitors().unwrap_or_default();
    let monitor = monitors.iter().find(|m| m.bounds.contains(physical.0, physical.1)).or(monitors.first())?;
    let bounds = (monitor.bounds.x, monitor.bounds.y, monitor.bounds.width as i32, monitor.bounds.height as i32);
    let work = crate::sys::monitor_work_areas().into_iter().find(|(b, _)| *b == bounds).map_or(bounds, |(_, w)| w);
    Some(work_area_place(physical, bounds, monitor.logical, monitor.scale_factor.max(0.1), work))
}

/// [`place_at`] for a monitor at `bounds` in desktop pixels and `logical` in global logical coordinates, `scale` device
/// pixels a logical pixel, whose work area is `work`.
fn work_area_place(physical: (i32, i32), bounds: crate::sys::DesktopRect, logical: (f32, f32, f32, f32), scale: f32, work: crate::sys::DesktopRect) -> MenuPlace {
    let to_logical = |v: i32| v as f32 / scale;
    let origin = point(px(logical.0 + to_logical(work.0 - bounds.0)), px(logical.1 + to_logical(work.1 - bounds.1)));
    let local = point(px(to_logical(physical.0 - work.0)), px(to_logical(physical.1 - work.1)));
    (Bounds::new(origin, size(px(to_logical(work.2)), px(to_logical(work.3)))), local, Some(work))
}

fn open_menu((bounds, local, physical_rect): MenuPlace, menu: Entity<FlyoutMenu>, cx: &mut App) {
    let existing = cx.default_global::<TrayMenuGlobal>().window;
    let Some(handle) = existing.or_else(|| create_window(bounds, cx)) else { return };
    let shown = handle.update(cx, |view, window, cx| {
        view.menu = Some(menu);
        view.position = local;
        cx.notify();
        // Over the monitor under the pointer, in front, with the keyboard focus for Escape; without desktop pixels,
        // where it is. On Windows that happens after this event (below).
        let native = crate::platform::native_handle(window);
        if native == 0 {
            match physical_rect {
                Some(rect) => crate::platform::show_popup(window, rect, cx),
                None => {
                    crate::platform::set_window_visible(window, true, cx);
                    window.activate_window();
                }
            }
        }
        let focus = view.focus.clone();
        window.focus(&focus, cx);
        native
    });
    let Ok(native) = shown else {
        // The window is gone (closed by the system); make a new one next time.
        cx.default_global::<TrayMenuGlobal>().window = None;
        return;
    };
    cx.default_global::<TrayMenuGlobal>().open = true;
    if native != 0 {
        // Moving the window onto another monitor waits until this event is done (`sys::show_popup_at`), and is
        // skipped when the menu was closed meanwhile.
        cx.spawn(async move |cx| {
            if cx.update(is_open) {
                crate::sys::show_popup_at(native, physical_rect, true);
            }
        })
        .detach();
    }
    watch_outside_clicks(bounds, cx);
}

/// Closes the menu when a mouse button goes down outside its window: on another monitor, or on the taskbar of its own
/// (the window covers the work area of the monitor it opened on, where its own dismiss layer takes the click).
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_menu_window_covers_the_work_area_not_the_taskbar() {
        // 1920x1080 at 100% with a 48px taskbar at the bottom, the tray icon on the taskbar (#999).
        let (bounds, local, rect) = work_area_place((1800, 1060), (0, 0, 1920, 1080), (0.0, 0.0, 1920.0, 1080.0), 1.0, (0, 0, 1920, 1032));
        assert_eq!(bounds, Bounds::new(point(px(0.0), px(0.0)), size(px(1920.0), px(1032.0))));
        assert_eq!(local, point(px(1800.0), px(1060.0)));
        assert_eq!(rect, Some((0, 0, 1920, 1032)));
        // A taskbar at the top of a 150% monitor right of the primary: the window starts below it.
        let (bounds, local, _) = work_area_place((2000, 100), (1920, 0, 2880, 1620), (1920.0, 0.0, 1920.0, 1080.0), 1.5, (1920, 72, 2880, 1548));
        assert_eq!(bounds, Bounds::new(point(px(1920.0), px(48.0)), size(px(1920.0), px(1032.0))));
        assert_eq!(local, point(px(80.0 / 1.5), px(28.0 / 1.5)));
    }
}
