//! The Application settings window's Integration page (`integration` in `ApplicationSettingsWindow.axaml`): start with
//! the system (AS-02, on every system), the Windows card's Explorer context menu and Send To options
//! (`WindowsIntegrationVisible`), and on Linux the file manager entries (#399, D007).
//!
//! The states are read once when the window opens (`RefreshIntegrations`) and kept here; a click sets the state and
//! then writes the entries, and the box keeps the new state even if writing failed, as in the C# app.

use crate::integration::{self, ShellMenu};
use gpui::App;
use sharex_icons::app as i;
use sharex_l10n::{helpers as h, main as m, tr};
use sharex_ui::settings::{Card, Page, Row};

/// The options' states, as `RefreshIntegrations` read them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct States {
    upload: bool,
    image_editor: bool,
    photo_editor: bool,
    send_to: bool,
    #[cfg_attr(windows, allow(dead_code))]
    fm_upload: bool,
    #[cfg_attr(windows, allow(dead_code))]
    fm_edit_image: bool,
}

impl gpui::Global for States {}

/// Reads the states from the system (`RefreshIntegrations`); called when the window opens.
pub(super) fn refresh(cx: &mut App) {
    #[cfg(not(windows))]
    if crate::sys::shell::FILE_MANAGER_AVAILABLE {
        use crate::sys::shell::file_manager::Action;
        cx.set_global(States {
            fm_upload: integration::file_manager::enabled(Action::Upload),
            fm_edit_image: integration::file_manager::enabled(Action::EditImage),
            ..States::default()
        });
        return;
    }
    if !crate::sys::shell::AVAILABLE {
        return;
    }
    cx.set_global(States {
        upload: integration::shell_menu_enabled(ShellMenu::Upload),
        image_editor: integration::shell_menu_enabled(ShellMenu::ImageEditor),
        photo_editor: integration::shell_menu_enabled(ShellMenu::PhotoEditor),
        send_to: integration::send_to_enabled(),
        ..States::default()
    });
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
        )
        // The Photo editor is not ported yet (PE-02), so the entry would only say so; it can still be turned off.
        .enabled_when(|cx| state(cx).photo_editor),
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
    let Some(handle) = window else { return };
    let _ = handle.update(cx, |_, window, cx| {
        let answer = window.prompt(gpui::PromptLevel::Critical, &format!("ShareX - {}", tr(h::Error)), Some(&message), &[tr(h::MyMessageBox_MyMessageBox_OK)], cx);
        // Dropping the answer would close the box at once.
        cx.spawn(async move |_| {
            let _ = answer.await;
        })
        .detach();
    });
}

/// The Integration page. Its first card holds start with the system: "Windows" on Windows, with the shell options
/// after it as in the C# page, and "System" elsewhere. Linux adds its file managers' card.
pub(super) fn page(cx: &App) -> Page {
    let mut first = vec![startup_row(cx)];
    if crate::sys::shell::AVAILABLE {
        first.extend(windows_rows());
    }
    #[allow(unused_mut)]
    let mut cards = vec![Card::new(crate::startup::section_title(), first)];
    #[cfg(not(windows))]
    if crate::sys::shell::FILE_MANAGER_AVAILABLE {
        cards.push(Card::new("File managers", linux_rows()));
    }
    Page { id: "integration", level: 0, icon: i::PLUG, title: tr(m::ApplicationSettingsWindow_Integration).into(), cards }
}
