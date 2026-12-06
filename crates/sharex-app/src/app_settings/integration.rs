//! The Application settings window's Integration page (`integration` in `ApplicationSettingsWindow.axaml`): start with
//! the system (AS-02, on every system), the Windows card's Explorer context menu and Send To options
//! (`WindowsIntegrationVisible`), the Chrome extension and Firefox addon cards after it (`WindowsIntegrationVisible`
//! in C#, AS-04; on every system here, D074), and on Linux the file manager entries (#399, D007).
//!
//! The states are read once when the window opens (`RefreshIntegrations`) and kept here; a click sets the state and
//! then writes the entries, and the box keeps the new state even if writing failed, as in the C# app.

use crate::integration::{self, Browser, ShellMenu};
use gpui::App;
use sharex_icons::app as i;
use sharex_l10n::{main as m, tr};
use sharex_ui::settings::{Card, Page, Row};

/// The options' states, as `RefreshIntegrations` read them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct States {
    upload: bool,
    image_editor: bool,
    photo_editor: bool,
    send_to: bool,
    chrome: bool,
    firefox: bool,
    #[cfg_attr(windows, allow(dead_code))]
    fm_upload: bool,
    #[cfg_attr(windows, allow(dead_code))]
    fm_edit_image: bool,
}

impl gpui::Global for States {}

/// Reads the states from the system (`RefreshIntegrations`); called when the window opens.
pub(super) fn refresh(cx: &mut App) {
    let mut states = States::default();
    if crate::sys::shell::AVAILABLE {
        states.upload = integration::shell_menu_enabled(ShellMenu::Upload);
        states.image_editor = integration::shell_menu_enabled(ShellMenu::ImageEditor);
        states.photo_editor = integration::shell_menu_enabled(ShellMenu::PhotoEditor);
        states.send_to = integration::send_to_enabled();
    }
    if integration::browsers_available() {
        states.chrome = integration::browser_enabled(Browser::Chrome);
        states.firefox = integration::browser_enabled(Browser::Firefox);
    }
    #[cfg(not(windows))]
    if crate::sys::shell::FILE_MANAGER_AVAILABLE {
        use crate::sys::shell::file_manager::Action;
        states.fm_upload = integration::file_manager::enabled(Action::Upload);
        states.fm_edit_image = integration::file_manager::enabled(Action::EditImage);
    }
    cx.set_global(states);
}

fn state(cx: &App) -> States {
    cx.try_global::<States>().copied().unwrap_or_default()
}

fn menu_row(label: sharex_l10n::Key, menu: ShellMenu, get: fn(&States) -> bool, set: fn(&mut States, bool)) -> Row {
    Row::check(tr(label), move |cx| get(&state(cx)), move |on, cx| {
        set(cx.default_global::<States>(), on);
        integration::set_shell_menu(menu, on);
    })
}

/// `StartWithWindows`: the first row of the first card. Its text says who turned the entry off or on when ShareX
/// does not own it (`StartWithWindowsText`), and the state is read again when the page is picked (`crate::startup`).
fn startup_row(cx: &App) -> Row {
    Row::check(crate::startup::get(cx).text, |cx| crate::startup::get(cx).checked, crate::startup::set).enabled_when(|cx| crate::startup::get(cx).enabled)
}

/// The Windows card's shell options, in the C# page's order after "Run ShareX when Windows starts" (AS-02).
pub(super) fn windows_rows() -> Vec<Row> {
    vec![
        menu_row(m::ApplicationSettingsWindow_ShowUploadWithShareXButtonInWindowsExplorerContextMenu, ShellMenu::Upload, |s| s.upload, |s, v| s.upload = v),
        menu_row(m::ApplicationSettingsWindow_ShowEditWithShareXButtonInWindowsExplorerContextMenu, ShellMenu::ImageEditor, |s| s.image_editor, |s, v| {
            s.image_editor = v
        }),
        menu_row(
            m::ApplicationSettingsWindow_ShowEditWithShareXPhotoEditorButtonInWindowsExplorerContextMenu,
            ShellMenu::PhotoEditor,
            |s| s.photo_editor,
            |s, v| s.photo_editor = v,
        ),
        Row::check(tr(m::ApplicationSettingsWindow_ShowShareXInSendToMenu), |cx| state(cx).send_to, |on, cx| {
            cx.default_global::<States>().send_to = on;
            if let Err(e) = integration::set_send_to(on) {
                // The settings window is busy dispatching this click, so it can only be updated afterwards.
                let window = cx.active_window();
                cx.defer(move |cx| show_error(window, e, cx));
            }
        }),
    ]
}

/// The Chrome extension or Firefox addon card: "Enable ... support" registers the native messaging host, and the
/// install button, enabled while the box is ticked, opens the extension's store page. On Windows, as in the C# app, a
/// failure is only logged and the box keeps its new state; on macOS and Linux (D074) it shows in an error box and a
/// box being ticked goes back to off, as the file manager rows do.
fn browser_card(browser: Browser, get: fn(&States) -> bool, set: fn(&mut States, bool)) -> Card {
    let (title, check, install, id) = match browser {
        Browser::Chrome => (
            m::ApplicationSettingsWindow_ChromeExtension,
            m::ApplicationSettingsWindow_EnableChromeExtensionSupport,
            m::ApplicationSettingsWindow_InstallShareXChromeExtension,
            "integration-install-chrome-extension",
        ),
        Browser::Firefox => (
            m::ApplicationSettingsWindow_FirefoxAddon,
            m::ApplicationSettingsWindow_EnableFirefoxAddonSupport,
            m::ApplicationSettingsWindow_InstallShareXFirefoxAddon,
            "integration-install-firefox-addon",
        ),
    };
    let install = gpui::SharedString::from(tr(install));
    let search = vec![install.clone()];
    Card::new(
        tr(title),
        vec![
            Row::check(tr(check), move |cx| get(&state(cx)), move |on, cx| {
                set(cx.default_global::<States>(), on);
                if let Err(e) = integration::set_browser(browser, on) {
                    // The box goes back to off unless a manifest was written anyway (one browser's folder refused
                    // it), so unticking can still remove what was written (D074).
                    if on && !integration::browser_partly_enabled(browser) {
                        set(cx.default_global::<States>(), false);
                    }
                    let window = cx.active_window();
                    cx.defer(move |cx| {
                        cx.refresh_windows();
                        show_error(window, e, cx);
                    });
                }
            }),
            // `Button.compact` with `IsEnabled` bound to the box (`Row::Buttons` has no enabled state).
            Row::Custom(std::rc::Rc::new(move |_window, cx| {
                use gpui::{px, IntoElement, ParentElement, Styled};
                let theme = sharex_ui::Theme::get(cx);
                let (p, d) = (theme.palette.clone(), theme.density.clone());
                let t = d.settings_button_padding;
                let button = sharex_ui::form::compact_button(id, install.clone(), get(&state(cx)), &p, move |_, _| sharex_core::shell::open_url(browser.store_url()));
                gpui::div().flex().child(button.h(px(d.settings_control_min_height)).pl(px(t.left)).pt(px(t.top)).pr(px(t.right)).pb(px(t.bottom))).into_any_element()
            })),
        ],
    )
    // The C# search also matches the button's text.
    .search_terms(search)
}

/// The Linux card: the file manager entries. Errors (a foreign file in the way, a read-only folder) show in an error box.
#[cfg(not(windows))]
fn linux_rows() -> Vec<Row> {
    use crate::sys::shell::file_manager::Action;
    fn row(label: String, action: Action, get: fn(&States) -> bool, set: fn(&mut States, bool)) -> Row {
        Row::check(label, move |cx| get(&state(cx)), move |on, cx| {
            set(cx.default_global::<States>(), on);
            if let Err(e) = integration::file_manager::set(action, on) {
                // Nothing was turned on (no file manager, a foreign file in the way): the box goes back to off.
                if on {
                    set(cx.default_global::<States>(), false);
                }
                let window = cx.active_window();
                cx.defer(move |cx| {
                    cx.refresh_windows();
                    show_error(window, e, cx);
                });
            }
        })
    }
    let labels = integration::file_manager::labels();
    vec![
        row(labels.upload, Action::Upload, |s| s.fm_upload, |s, v| s.fm_upload = v),
        row(labels.edit_image, Action::EditImage, |s| s.fm_edit_image, |s, v| s.fm_edit_image = v),
    ]
}

/// `Exception.ShowError`, as `ShortcutHelpers.SetShortcut` shows a failure: an error box over the settings window.
fn show_error(window: Option<gpui::AnyWindowHandle>, message: String, cx: &mut App) {
    crate::message_box::show_over(window, crate::message_box::MessageBox::error(message), |_, _, _| {}, cx);
}

/// The Integration page. Its first card holds start with the system: "Windows" on Windows, with the shell options
/// after it as in the C# page, and "System" elsewhere. The browser cards follow on every system; Linux adds its file
/// managers' card.
pub(super) fn page(cx: &App) -> Page {
    let mut first = vec![startup_row(cx)];
    if crate::sys::shell::AVAILABLE {
        first.extend(windows_rows());
    }
    let mut cards = vec![Card::new(crate::startup::section_title(), first)];
    if integration::browsers_available() {
        cards.push(browser_card(Browser::Chrome, |s| s.chrome, |s, v| s.chrome = v));
        cards.push(browser_card(Browser::Firefox, |s| s.firefox, |s, v| s.firefox = v));
    }
    #[cfg(not(windows))]
    if crate::sys::shell::FILE_MANAGER_AVAILABLE {
        cards.push(Card::new(tr(m::ApplicationSettingsWindow_FileManagers), linux_rows()));
    }
    Page { id: "integration", level: 0, icon: i::PLUG, title: tr(m::ApplicationSettingsWindow_Integration).into(), cards }
}
