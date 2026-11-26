//! ShareX's own message box lives in `sharex-ui` ([`sharex_ui::message_box`]), so the history windows can use it too;
//! this adds what needs the app: the startup errors.

pub use sharex_ui::message_box::*;

use gpui::App;

/// The errors `PersonalPathManager.Initialize` shows, one message box after the other, then `then`.
pub fn show_startup_errors(errors: Vec<sharex_core::paths::StartupError>, then: impl FnOnce(&mut App) + 'static, cx: &mut App) {
    let mut errors = std::collections::VecDeque::from(errors);
    let Some(error) = errors.pop_front() else {
        then(cx);
        return;
    };
    show_error(error.message(), error.caption(), move |cx| show_startup_errors(errors.into(), then, cx), cx);
}
