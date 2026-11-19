//! The tray icon (`TrayIconService`). Left click runs `TrayLeftClickAction` (or `TrayLeftDoubleClickAction` on a
//! double click), middle click `TrayMiddleClickAction`, right click opens the tray menu.
//!
//! On Windows the tray menu is ShareX's own compact menu in a popup window at the pointer, as in ShareX. On macOS
//! and Linux, like ShareX's Avalonia `TrayIcon`, it is a native menu built from the same entries.

use crate::state::AppState;
use gpui::{App, Global};
use sharex_core::HotkeyType;
use std::time::{Duration, Instant};

#[cfg(any(windows, target_os = "macos"))]
use tray_icon::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

struct Tray {
    #[cfg(any(windows, target_os = "macos"))]
    _icon: TrayIcon,
    #[cfg(all(unix, not(target_os = "macos")))]
    _handle: ksni::blocking::Handle<linux::ShareXTray>,
    /// A left click waiting for a possible second click.
    pending_click: Option<Instant>,
    /// The button-up of a double click's second click arrives as one more click; it is ignored until then.
    ignore_clicks_until: Option<Instant>,
}

impl Global for Tray {}

/// The tray icon image: the ShareX icon at 32px.
fn icon_rgba() -> Option<(Vec<u8>, u32, u32)> {
    static ICO: &[u8] = include_bytes!("../../../legacy/ShareX.HelpersLib/Resources/ShareX_Icon.ico");
    let image = image::load_from_memory_with_format(ICO, image::ImageFormat::Ico).ok()?.into_rgba8();
    let image = image::imageops::resize(&image, 32, 32, image::imageops::FilterType::Lanczos3);
    let (w, h) = image.dimensions();
    Some((image.into_raw(), w, h))
}

/// Whether the tray icon is shown (closing the main window then hides it instead of exiting).
pub fn is_active(cx: &App) -> bool {
    cx.has_global::<Tray>()
}

/// Creates the tray icon when `ShowTray` is on.
pub fn init(cx: &mut App) {
    if !AppState::get(cx).config.show_tray {
        return;
    }
    let title = crate::main_window::title(cx);
    #[cfg(any(windows, target_os = "macos"))]
    {
        let Some((rgba, w, h)) = icon_rgba() else { return };
        let icon = match tray_icon::Icon::from_rgba(rgba, w, h) {
            Ok(i) => i,
            Err(e) => {
                log::error!("tray icon: {e}");
                return;
            }
        };
        let tray = TrayIconBuilder::new().with_icon(icon).with_tooltip(&title).with_menu_on_left_click(false).build();
        match tray {
            Ok(tray) => cx.set_global(Tray { _icon: tray, pending_click: None, ignore_clicks_until: None }),
            Err(e) => {
                log::error!("creating the tray icon failed: {e}");
                return;
            }
        }
        // The tray menu window is created now, hidden, so right clicks only have to show it.
        cx.defer(crate::tray_menu::prepare);
        // Events arrive through a channel the moment they happen, instead of being polled.
        let (sender, receiver) = async_channel::unbounded();
        TrayIconEvent::set_event_handler(Some(move |event| {
            let _ = sender.try_send(event);
        }));
        cx.spawn(async move |cx| {
            while let Ok(event) = receiver.recv().await {
                let _ = cx.update(|cx| on_event(event, cx));
            }
        })
        .detach();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        linux::init(title, cx);
    }
}

#[cfg(any(windows, target_os = "macos"))]
fn on_event(event: TrayIconEvent, cx: &mut App) {
    match event {
        TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } => left_click(cx),
        TrayIconEvent::DoubleClick { button: MouseButton::Left, .. } => left_double_click(cx),
        TrayIconEvent::Click { button: MouseButton::Middle, button_state: MouseButtonState::Up, .. } => {
            let job = AppState::get(cx).config.tray_middle_click_action;
            crate::jobs::execute_job(job, None, cx);
        }
        TrayIconEvent::Click { button: MouseButton::Right, button_state: MouseButtonState::Up, position, .. } => {
            crate::tray_menu::show((position.x as i32, position.y as i32), cx);
        }
        _ => {}
    }
}

fn left_click(cx: &mut App) {
    if cx.has_global::<Tray>() && cx.global::<Tray>().ignore_clicks_until.is_some_and(|t| Instant::now() < t) {
        cx.global_mut::<Tray>().ignore_clicks_until = None;
        return;
    }
    let config = &AppState::get(cx).config;
    if config.tray_left_double_click_action == HotkeyType::None {
        let job = config.tray_left_click_action;
        crate::jobs::execute_job(job, None, cx);
    } else if cx.has_global::<Tray>() {
        // Wait for the double click time to tell a single click from a double click.
        let at = Instant::now();
        cx.global_mut::<Tray>().pending_click = Some(at);
        cx.spawn(async move |cx| {
            cx.background_executor().timer(double_click_time()).await;
            let _ = cx.update(|cx| check_single_click(at, cx));
        })
        .detach();
    }
}

fn left_double_click(cx: &mut App) {
    if cx.has_global::<Tray>() {
        let tray = cx.global_mut::<Tray>();
        tray.pending_click = None;
        tray.ignore_clicks_until = Some(Instant::now() + double_click_time());
    }
    let job = AppState::get(cx).config.tray_left_double_click_action;
    crate::jobs::execute_job(job, None, cx);
}

fn check_single_click(at: Instant, cx: &mut App) {
    if !cx.has_global::<Tray>() {
        return;
    }
    // A double click or a newer click took it over.
    if cx.global::<Tray>().pending_click == Some(at) {
        cx.global_mut::<Tray>().pending_click = None;
        let job = AppState::get(cx).config.tray_left_click_action;
        crate::jobs::execute_job(job, None, cx);
    }
}

fn double_click_time() -> Duration {
    #[cfg(windows)]
    {
        unsafe extern "system" {
            fn GetDoubleClickTime() -> u32;
        }
        Duration::from_millis(unsafe { GetDoubleClickTime() } as u64)
    }
    #[cfg(not(windows))]
    {
        Duration::from_millis(500)
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
mod linux {
    //! StatusNotifierItem tray through `ksni`, with a native D-Bus menu built from the tray menu entries.

    use super::*;
    use sharex_ui::flyout::{FlyoutEntry, Toggle};
    use std::sync::mpsc;

    /// A menu entry without closures, so the tray thread can hold it.
    #[derive(Clone)]
    pub struct Node {
        label: String,
        enabled: bool,
        checked: Option<bool>,
        id: usize,
        children: Vec<Node>,
        separator: bool,
    }

    pub struct ShareXTray {
        title: String,
        icon: Option<ksni::Icon>,
        menu: Vec<Node>,
        events: mpsc::Sender<TrayMessage>,
    }

    pub enum TrayMessage {
        Activate,
        SecondaryActivate,
        Menu(usize),
    }

    struct Actions(Vec<sharex_ui::flyout::Action>);
    impl Global for Actions {}

    fn convert(entries: Vec<FlyoutEntry>, actions: &mut Vec<sharex_ui::flyout::Action>, cx: &App) -> Vec<Node> {
        entries
            .into_iter()
            .map(|e| match e {
                FlyoutEntry::Separator => Node { label: String::new(), enabled: false, checked: None, id: 0, children: Vec::new(), separator: true },
                FlyoutEntry::Item(item) => {
                    let id = actions.len();
                    if let Some(a) = item.action.clone() {
                        actions.push(a);
                    } else {
                        actions.push(std::rc::Rc::new(|_| {}));
                    }
                    let children = match &item.children {
                        Some(sharex_ui::flyout::SubmenuSource::Menu(b)) => convert(b(cx), actions, cx),
                        Some(sharex_ui::flyout::SubmenuSource::Grid(g)) => convert(sharex_ui::tool_grid::as_menu(g, cx), actions, cx),
                        None => Vec::new(),
                    };
                    let checked = match item.toggle {
                        Toggle::CheckBox(c) | Toggle::Radio(c) => Some(c),
                        Toggle::None => None,
                    };
                    Node { label: item.label.to_string(), enabled: item.enabled, checked, id, children, separator: false }
                }
            })
            .collect()
    }

    fn to_ksni(nodes: &[Node]) -> Vec<ksni::MenuItem<ShareXTray>> {
        nodes
            .iter()
            .map(|n| {
                if n.separator {
                    return ksni::MenuItem::Separator;
                }
                if !n.children.is_empty() {
                    return ksni::menu::SubMenu { label: n.label.clone(), enabled: n.enabled, submenu: to_ksni(&n.children), ..Default::default() }.into();
                }
                let id = n.id;
                match n.checked {
                    Some(checked) => ksni::menu::CheckmarkItem {
                        label: n.label.clone(),
                        enabled: n.enabled,
                        checked,
                        activate: Box::new(move |t: &mut ShareXTray| {
                            let _ = t.events.send(TrayMessage::Menu(id));
                        }),
                        ..Default::default()
                    }
                    .into(),
                    None => ksni::menu::StandardItem {
                        label: n.label.clone(),
                        enabled: n.enabled,
                        activate: Box::new(move |t: &mut ShareXTray| {
                            let _ = t.events.send(TrayMessage::Menu(id));
                        }),
                        ..Default::default()
                    }
                    .into(),
                }
            })
            .collect()
    }

    impl ksni::Tray for ShareXTray {
        fn id(&self) -> String {
            "ShareX".into()
        }

        fn title(&self) -> String {
            self.title.clone()
        }

        fn icon_pixmap(&self) -> Vec<ksni::Icon> {
            self.icon.clone().into_iter().collect()
        }

        fn activate(&mut self, _x: i32, _y: i32) {
            let _ = self.events.send(TrayMessage::Activate);
        }

        fn secondary_activate(&mut self, _x: i32, _y: i32) {
            let _ = self.events.send(TrayMessage::SecondaryActivate);
        }

        fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
            to_ksni(&self.menu)
        }
    }

    fn build_menu(cx: &mut App) -> Vec<Node> {
        let mut actions = Vec::new();
        let entries = crate::menus::tray_menu(cx);
        let nodes = convert(entries, &mut actions, cx);
        cx.set_global(Actions(actions));
        nodes
    }

    pub fn init(title: String, cx: &mut App) {
        use ksni::blocking::TrayMethods;
        let icon = icon_rgba().map(|(rgba, w, h)| {
            // ARGB32 in network byte order.
            let data = rgba.chunks(4).flat_map(|p| [p[3], p[0], p[1], p[2]]).collect();
            ksni::Icon { width: w as i32, height: h as i32, data }
        });
        let (tx, rx) = mpsc::channel();
        let menu = build_menu(cx);
        let tray = ShareXTray { title, icon, menu, events: tx };
        let handle = match tray.spawn() {
            Ok(h) => h,
            Err(e) => {
                log::error!("creating the tray icon failed: {e}");
                return;
            }
        };
        cx.set_global(Tray { _handle: handle.clone(), pending_click: None, ignore_clicks_until: None });
        cx.spawn(async move |cx| loop {
            cx.background_executor().timer(Duration::from_millis(30)).await;
            while let Ok(message) = rx.try_recv() {
                let _ = cx.update(|cx| {
                    match message {
                        TrayMessage::Activate => left_click(cx),
                        TrayMessage::SecondaryActivate => {
                            let job = AppState::get(cx).config.tray_middle_click_action;
                            crate::jobs::execute_job(job, None, cx);
                        }
                        TrayMessage::Menu(id) => {
                            let action = cx.try_global::<Actions>().and_then(|a| a.0.get(id).cloned());
                            if let Some(action) = action {
                                cx.defer(move |cx| action(cx));
                            }
                        }
                    }
                    // Rebuild the menu so check marks and names follow the settings.
                    let nodes = build_menu(cx);
                    handle.update(move |t: &mut ShareXTray| t.menu = nodes);
                });
            }
        })
        .detach();
    }
}
