//! The tray menu (`MainWindow.ShowTrayMenu`): ShareX's compact menu opened at the pointer, above it when there is
//! no room below (`PlacementMode.BottomEdgeAlignedLeft`). Like a native menu, each level is its own small popup
//! window sized to the menu (with room for its shadow); submenus open beside their item. The menu closes when an
//! item is chosen, when Escape is pressed, or when another window becomes active.

use gpui::{
    div, point, px, size, AnyWindowHandle, App, AppContext, Bounds, Context, Entity, Global, InteractiveElement, IntoElement,
    KeyDownEvent, ParentElement, Pixels, Point, Render, Styled, Window, WindowBackgroundAppearance, WindowBounds, WindowKind,
    WindowOptions,
};
use sharex_ui::flyout::{measure, Builder, FlyoutMenu, SubmenuHost, SubmenuRequest};
use std::rc::Rc;
use std::time::Duration;

/// Room around the menu inside its window for the drop shadow.
const MARGIN: f32 = 16.0;

struct MenuWindow {
    menu: Entity<FlyoutMenu>,
    focus: gpui::FocusHandle,
    _activation: gpui::Subscription,
}

/// The open menu windows, root first.
#[derive(Default)]
struct TrayMenus(Vec<AnyWindowHandle>);
impl Global for TrayMenus {}

impl Render for MenuWindow {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("tray-menu-window")
            .track_focus(&self.focus)
            .size_full()
            .p(px(MARGIN))
            .on_key_down(|e: &KeyDownEvent, _, cx| {
                if e.keystroke.key == "escape" {
                    close_all(cx);
                }
            })
            // Clicking the transparent margin closes the menu like clicking anywhere else.
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| close_all(cx))
            .child(self.menu.clone())
    }
}

/// Closes every menu window (after the current event, since the click may come from one of them).
pub fn close_all(cx: &mut App) {
    cx.defer(|cx| {
        let windows = std::mem::take(&mut cx.default_global::<TrayMenus>().0);
        for handle in windows {
            let _ = handle.update(cx, |_, window, _| window.remove_window());
        }
    });
}

/// Closes the menu windows deeper than `level`.
fn close_from(level: usize, cx: &mut App) {
    cx.defer(move |cx| {
        let list = &mut cx.default_global::<TrayMenus>().0;
        let closing: Vec<AnyWindowHandle> = if list.len() > level { list.drain(level..).collect() } else { Vec::new() };
        for handle in closing {
            let _ = handle.update(cx, |_, window, _| window.remove_window());
        }
    });
}

/// The display that holds a point in global logical coordinates, and its usable area.
fn display_at(p: Point<Pixels>, cx: &App) -> Option<(gpui::DisplayId, Bounds<Pixels>)> {
    let displays = cx.displays();
    let display = displays.iter().find(|d| d.bounds().contains(&p)).or(displays.first())?;
    Some((display.id(), display.visible_bounds()))
}

/// Opens one menu level with its menu's top-left corner at `origin`, moved to stay on the display.
fn open_level(level: usize, builder: Builder, origin: Point<Pixels>, flip_above: Option<Pixels>, cx: &mut App) {
    let entries = builder(cx);
    let menu_size = measure(&entries, false, true, cx);
    let Some((display_id, area)) = display_at(origin, cx) else { return };
    let mut x = origin.x;
    let mut y = origin.y;
    // The root opens above the pointer when it does not fit below it.
    if let Some(pointer_y) = flip_above {
        if y + menu_size.height > area.origin.y + area.size.height {
            y = pointer_y - menu_size.height;
        }
    }
    x = x.min(area.origin.x + area.size.width - menu_size.width).max(area.origin.x);
    y = y.min(area.origin.y + area.size.height - menu_size.height).max(area.origin.y);
    let margin = px(MARGIN);
    let bounds = Bounds::new(point(x - margin, y - margin), size(menu_size.width + margin * 2.0, menu_size.height + margin * 2.0));
    let menu_origin = point(x, y);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: None,
        // Only the root takes the focus, so hovering into a submenu does not move it.
        focus: level == 0,
        show: true,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        display_id: Some(display_id),
        window_background: WindowBackgroundAppearance::Transparent,
        app_id: Some("ShareX".into()),
        ..Default::default()
    };
    let result = cx.open_window(options, move |window, cx| {
        crate::platform::make_menu_popup(window, level == 0);
        let width = menu_size.width;
        let host: SubmenuHost = Rc::new(move |request: Option<SubmenuRequest>, _window: &mut Window, cx: &mut App| {
            close_from(level + 1, cx);
            if let Some(r) = request {
                // The submenu's first item lines up with the hovered item, just right of the menu.
                let origin = point(menu_origin.x + width - px(1.0), menu_origin.y + px(r.row_top - 7.0));
                let builder = r.builder.clone();
                cx.defer(move |cx| open_submenu(level + 1, builder, origin, width, cx));
            }
        });
        let menu = cx.new(|_| FlyoutMenu::new(format!("tray-menu-{level}"), move |cx| builder(cx), |_, cx| close_all(cx)).with_submenu_host(host).trim_toggle_column());
        let view = cx.new(|cx| {
            let activation = cx.observe_window_activation(window, |_, window, cx| {
                if !window.is_window_active() {
                    close_if_inactive(cx);
                }
            });
            MenuWindow { menu, focus: cx.focus_handle(), _activation: activation }
        });
        if level == 0 {
            let focus = view.read(cx).focus.clone();
            window.focus(&focus, cx);
        }
        view
    });
    match result {
        Ok(handle) => {
            let list = &mut cx.default_global::<TrayMenus>().0;
            list.truncate(level);
            list.push(handle.into());
        }
        Err(e) => log::error!("opening the tray menu failed: {e:#}"),
    }
}

/// Opens a submenu right of its item, or left of the parent menu when there is no room on the right.
fn open_submenu(level: usize, builder: Builder, origin: Point<Pixels>, parent_width: Pixels, cx: &mut App) {
    if cx.default_global::<TrayMenus>().0.len() < level {
        return;
    }
    let width = measure(&builder(cx), false, true, cx).width;
    let mut origin = origin;
    if let Some((_, area)) = display_at(origin, cx) {
        if origin.x + width > area.origin.x + area.size.width {
            origin.x = origin.x - parent_width - width + px(2.0);
        }
    }
    open_level(level, builder, origin, None, cx);
}

/// Closes the menu when none of its windows is active any more (clicking a submenu activates it briefly).
fn close_if_inactive(cx: &mut App) {
    cx.spawn(async move |cx| {
        cx.background_executor().timer(Duration::from_millis(60)).await;
        let _ = cx.update(|cx| {
            let active = cx.active_window();
            let ours = cx.default_global::<TrayMenus>().0.clone();
            if !ours.is_empty() && !active.is_some_and(|a| ours.contains(&a)) {
                close_all(cx);
            }
        });
    })
    .detach();
}

/// Opens the tray menu at a desktop pixel position, or closes it when it is open (`ToggleTrayMenu`).
pub fn show(physical: (i32, i32), cx: &mut App) {
    if !cx.default_global::<TrayMenus>().0.is_empty() {
        close_all(cx);
        return;
    }
    let Some(pointer) = to_logical(physical) else { return };
    let builder: Builder = Rc::new(crate::menus::tray_menu);
    open_level(0, builder, pointer, Some(pointer.y), cx);
    watch_outside_clicks(cx);
}

/// Desktop pixels to global logical coordinates through the monitor under the point.
fn to_logical(physical: (i32, i32)) -> Option<Point<Pixels>> {
    let monitors = sharex_capture::monitors().unwrap_or_default();
    let monitor = monitors.iter().find(|m| m.bounds.contains(physical.0, physical.1)).or(monitors.first())?;
    let (lx, ly, _, _) = monitor.logical;
    let scale = monitor.scale_factor.max(0.1);
    Some(point(px(lx + (physical.0 - monitor.bounds.x) as f32 / scale), px(ly + (physical.1 - monitor.bounds.y) as f32 / scale)))
}

/// Closes the menu when a mouse button goes down outside its windows (the menu windows may not be active, so
/// activation alone does not catch every click elsewhere).
fn watch_outside_clicks(cx: &mut App) {
    cx.spawn(async move |cx| {
        let mut was_down = mouse_button_down();
        loop {
            cx.background_executor().timer(Duration::from_millis(15)).await;
            let open = cx.update(|cx| !cx.default_global::<TrayMenus>().0.is_empty());
            if !open {
                break;
            }
            let down = mouse_button_down();
            if down && !was_down {
                let inside = cx.update(|cx| {
                    let Some(pointer) = sharex_capture::cursor_position().and_then(to_logical) else { return true };
                    let windows = cx.default_global::<TrayMenus>().0.clone();
                    windows.iter().any(|h| {
                        h.update(cx, |_, w, _| {
                            // The menu inside its window, without the transparent shadow margin.
                            let b = w.bounds();
                            let m = px(MARGIN);
                            Bounds::new(point(b.origin.x + m, b.origin.y + m), size(b.size.width - m * 2.0, b.size.height - m * 2.0)).contains(&pointer)
                        })
                        .unwrap_or(false)
                    })
                });
                if !inside {
                    cx.update(close_all);
                    break;
                }
            }
            was_down = down;
        }
    })
    .detach();
}

fn mouse_button_down() -> bool {
    crate::platform::any_mouse_button_down()
}
