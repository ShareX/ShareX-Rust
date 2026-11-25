//! "Run ShareX when Windows starts" (AS-02): the option on the Application settings Integration page and the start
//! screen (`StartWithWindows`, `StartWithWindowsEnabled` and `StartWithWindowsText` in both view models). The state
//! is read from the system when a window shows the option and after each change (`RefreshStartWithWindows`), and kept
//! here between reads. The entry itself is the system's (`crate::sys::startup`).

use crate::sys::startup::{self as sys, StartupState};
use gpui::{App, Global, PromptLevel};
use sharex_l10n::{helpers as h, main as m, tr};

/// The option's label. The reference text names Windows, which is right on Windows only, so elsewhere the option says
/// it runs when the user logs in.
pub fn label() -> String {
    if std::env::consts::OS == "windows" {
        tr(m::ApplicationSettingsForm_cbStartWithWindows_Text).to_string()
    } else {
        tr(m::StartScreen_RunAtLogin).to_string()
    }
}

/// The title of the Integration page's card that holds the option: "Windows" on Windows, as in the C# app, and
/// "System" elsewhere.
pub fn section_title() -> String {
    if std::env::consts::OS == "windows" {
        tr(m::ApplicationSettingsWindow_Windows).to_string()
    } else {
        tr(m::ApplicationSettingsWindow_System).to_string()
    }
}

/// What the option shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartupOption {
    pub checked: bool,
    pub enabled: bool,
    pub text: String,
}

/// `RefreshStartWithWindows`: on for an entry that is on, by ShareX or by policy; the control takes clicks only while
/// ShareX owns the state (enabled or disabled), and names who turned it off or on otherwise. When the state cannot be
/// read the control is disabled and keeps the check it had (`checked_before`).
pub fn option(checked_before: bool, state: Option<StartupState>) -> StartupOption {
    let text = |key| tr(key).to_string();
    match state {
        None => StartupOption { checked: checked_before, enabled: false, text: label() },
        Some(state) => {
            let checked = matches!(state, StartupState::Enabled | StartupState::EnabledByPolicy);
            let (enabled, text) = match state {
                StartupState::DisabledByUser if std::env::consts::OS == "windows" => {
                    (false, text(m::ApplicationSettingsForm_cbStartWithWindows_DisabledByUser_Text))
                }
                StartupState::DisabledByUser => (false, text(m::ApplicationSettingsWindow_StartupDisabledInSystemSettings)),
                StartupState::DisabledByPolicy => (false, text(m::ApplicationSettingsForm_cbStartWithWindows_DisabledByPolicy_Text)),
                StartupState::EnabledByPolicy => (false, text(m::ApplicationSettingsForm_cbStartWithWindows_EnabledByPolicy_Text)),
                StartupState::Enabled | StartupState::Disabled => (true, label()),
            };
            StartupOption { checked, enabled, text }
        }
    }
}

/// The last state read, `None` when it could not be read, and the check shown.
struct Cached {
    state: Option<StartupState>,
    checked: bool,
}

impl Global for Cached {}

/// The option as last read. Before the first read it is off and disabled.
pub fn get(cx: &App) -> StartupOption {
    match cx.try_global::<Cached>() {
        Some(c) => option(c.checked, c.state),
        None => option(false, None),
    }
}

/// Reads the state from the system again.
pub fn refresh(cx: &mut App) {
    let checked_before = get(cx).checked;
    let state = match sys::state() {
        Ok(state) => Some(state),
        Err(e) => {
            log::error!("cannot read whether ShareX starts with the system: {e}");
            None
        }
    };
    let checked = option(checked_before, state).checked;
    cx.set_global(Cached { state, checked });
}

/// The `StartWithWindows` setter: changes the entry while the option takes clicks and the value differs, shows an
/// error box when that fails (`ShortcutHelpers.SetShortcut` shows `ShowError`), and reads the state again.
pub fn set(enable: bool, cx: &mut App) {
    let current = get(cx);
    if !current.enabled || current.checked == enable {
        return;
    }
    if let Err(e) = sys::set(enable) {
        log::error!("cannot {} the startup entry: {e}", if enable { "create" } else { "remove" });
        show_error(e, cx);
    }
    refresh(cx);
}

/// The error box, over the active window once the current update is done.
fn show_error(message: String, cx: &mut App) {
    cx.defer(move |cx| {
        let Some(window) = cx.active_window() else { return };
        let _ = window.update(cx, |_, window, cx| {
            let title = format!("ShareX - {}", tr(m::Error));
            // Dropping the answer would close the box at once.
            let answer = window.prompt(PromptLevel::Critical, &title, Some(&message), &[tr(h::MyMessageBox_MyMessageBox_OK)], cx);
            cx.spawn(async move |_| {
                let _ = answer.await;
            })
            .detach();
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_startup_option_names_windows_only_on_windows() {
        let label = label();
        assert_eq!(label.contains("Windows"), std::env::consts::OS == "windows", "{label}");
        assert!(label.starts_with("Run ShareX when"), "{label}");
        assert_eq!(section_title() == "Windows", std::env::consts::OS == "windows");
    }

    #[test]
    fn the_option_takes_clicks_only_while_sharex_owns_the_state() {
        let on = option(false, Some(StartupState::Enabled));
        assert_eq!(on, StartupOption { checked: true, enabled: true, text: label() });
        let off = option(true, Some(StartupState::Disabled));
        assert_eq!(off, StartupOption { checked: false, enabled: true, text: label() });

        let by_user = option(true, Some(StartupState::DisabledByUser));
        assert!(!by_user.checked && !by_user.enabled);
        let expected = if std::env::consts::OS == "windows" {
            "Startup has been disabled in Task Manager"
        } else {
            "Startup has been disabled in the system settings"
        };
        assert_eq!(by_user.text, expected);

        let policy_off = option(true, Some(StartupState::DisabledByPolicy));
        assert_eq!(policy_off, StartupOption { checked: false, enabled: false, text: "Startup has been disabled by your organization".into() });
        let policy_on = option(false, Some(StartupState::EnabledByPolicy));
        assert_eq!(policy_on, StartupOption { checked: true, enabled: false, text: "Startup has been enabled by your organization".into() });
    }

    #[test]
    fn an_unreadable_state_disables_the_option_and_keeps_its_check() {
        assert_eq!(option(true, None), StartupOption { checked: true, enabled: false, text: label() });
        assert_eq!(option(false, None), StartupOption { checked: false, enabled: false, text: label() });
    }
}
