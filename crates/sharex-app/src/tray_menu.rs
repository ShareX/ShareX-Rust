//! The tray menu window (`MainWindow.ShowTrayMenu`): ShareX's compact menu opened at the pointer, below it
//! (`PlacementMode.BottomEdgeAlignedLeft`) or above it when there is no room, in a transparent popup window over
//! the monitor. Clicking outside the menu or switching to another window closes it.

use gpui::{
    div, point, px, size, App, AppContext, Bounds, Context, Entity, Global, IntoElement, ParentElement,
    Pixels, Point, Render, Styled, Window, WindowBackgroundAppearance, WindowBounds, WindowHandle, WindowKind, WindowOptions,
};
use sharex_ui::flyout::{dismiss_layer, FlyoutMenu};

struct TrayMenuWindow {
    menu: Entity<FlyoutMenu>,
    position: Point<Pixels>,
    _activation: gpui::Subscription,
}

#[derive(Default)]
struct TrayMenuGlobal(Option<WindowHandle<TrayMenuWindow>>);
impl Global for TrayMenuGlobal {}

impl Render for TrayMenuWindow {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .relative()
            .child(dismiss_layer(|window, _| window.remove_window()))
            .child(
                // The default fit mode flips the menu above the pointer when it does not fit below.
                gpui::deferred(gpui::anchored().position(self.position).child(self.menu.clone()))
                    .with_priority(3),
            )
    }
}

/// Opens the tray menu at a desktop pixel position, or closes it when it is open (`ToggleTrayMenu`).
pub fn show(physical: (i32, i32), cx: &mut App) {
    cx.default_global::<TrayMenuGlobal>();
    if let Some(handle) = cx.global_mut::<TrayMenuGlobal>().0.take() {
        if handle.update(cx, |_, window, _| window.remove_window()).is_ok() {
            return;
        }
    }
    // Desktop pixels to the logical coordinates of the display under the pointer.
    let monitors = sharex_capture::monitors().unwrap_or_default();
    let Some(monitor) = monitors.iter().find(|m| m.bounds.contains(physical.0, physical.1)).or(monitors.first()) else { return };
    let (lx, ly, lw, lh) = monitor.logical;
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
        let menu = cx.new(|_| FlyoutMenu::new("tray-menu", crate::menus::tray_menu, |window, _| window.remove_window()));
        cx.new(|cx| {
            let activation = cx.observe_window_activation(window, |_, window, _| {
                if !window.is_window_active() {
                    window.remove_window();
                }
            });
            TrayMenuWindow { menu, position: local, _activation: activation }
        })
    });
    match result {
        Ok(handle) => cx.global_mut::<TrayMenuGlobal>().0 = Some(handle),
        Err(e) => log::error!("opening the tray menu failed: {e:#}"),
    }
}
