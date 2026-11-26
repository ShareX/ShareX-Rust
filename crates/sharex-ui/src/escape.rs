//! Escape in a window that closes on it. The C# windows each do it in `OnWindowKeyDown`, a bubbling `KeyDown`
//! handler with no modifier check: a control that uses Escape itself (an open combo box, a menu) handles it first,
//! then Escape closes what the window shows over its content (an editor, a question), and then the window
//! (`Close()`). A window with a dialog over it takes no keys at all (`ShowDialog` disables its owner).
//!
//! Put the window's handler on its root with `on_key_down`, not `capture_key_down`, so a control that takes Escape
//! (an open combo box, a focused menu, an editor's own handler) sees it first and stops it there, as in the C# app.

use gpui::{App, Window};

/// What Escape does in a window that closes on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Escape {
    /// Not Escape, or the window takes no keys now: the key is left alone.
    Ignore,
    /// Closes the open popup (a combo box's list, a menu), which takes Escape before the window.
    ClosePopup,
    /// Closes the editor or question shown over the window's content.
    CloseModal,
    /// Closes the window, as its caption's close button does.
    CloseWindow,
}

/// Where a key goes in a window that closes on Escape: `blocked` when a dialog over the window or a menu has the
/// keyboard ([`blocked`]), `popup_open` while the window has a popup open, `modal_open` while it shows an editor or
/// a question over its content.
pub fn route(key: &str, blocked: bool, popup_open: bool, modal_open: bool) -> Escape {
    if key != "escape" || blocked {
        Escape::Ignore
    } else if popup_open {
        Escape::ClosePopup
    } else if modal_open {
        Escape::CloseModal
    } else {
        Escape::CloseWindow
    }
}

/// Whether the window must leave Escape alone: a native prompt or a message box is open over it, or a menu has the
/// keyboard (a menu drawn deferred still sends its keys through the view that made it).
pub fn blocked(window: &Window, cx: &App) -> bool {
    window.has_active_prompt() || crate::message_box::blocks(window.window_handle(), cx) || crate::flyout::has_focus(window)
}

/// Closes the window as its caption's close button does: `closing` is what its `on_window_should_close` runs (it
/// saves, or asks first), and the window goes only when that returns true. It runs once the current event is done,
/// so it may update the view whose key handler called this.
pub fn close_window(window: &mut Window, cx: &mut App, closing: impl FnOnce(&mut Window, &mut App) -> bool + 'static) {
    window.defer(cx, move |window, cx| {
        if closing(window, cx) {
            window.remove_window();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escape_closes_the_window_whatever_has_the_focus() {
        assert_eq!(route("escape", false, false, false), Escape::CloseWindow);
    }

    #[test]
    fn other_keys_are_left_alone() {
        for key in ["enter", "space", "tab", "a", "f4", "backspace"] {
            assert_eq!(route(key, false, false, false), Escape::Ignore, "{key}");
            assert_eq!(route(key, false, true, true), Escape::Ignore, "{key}");
        }
    }

    #[test]
    fn a_popup_takes_escape_before_an_editor_and_the_window() {
        assert_eq!(route("escape", false, true, false), Escape::ClosePopup);
        // A menu open on an editor (the clipboard format's variable menu) closes before the editor.
        assert_eq!(route("escape", false, true, true), Escape::ClosePopup);
    }

    #[test]
    fn an_editor_or_question_takes_escape_before_the_window() {
        assert_eq!(route("escape", false, false, true), Escape::CloseModal);
    }

    #[test]
    fn a_dialog_or_a_focused_menu_keeps_escape_from_the_window() {
        assert_eq!(route("escape", true, false, false), Escape::Ignore);
        assert_eq!(route("escape", true, true, true), Escape::Ignore);
    }
}
