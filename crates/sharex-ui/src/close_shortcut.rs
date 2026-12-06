//! The platform's close-window shortcut (#1531): Cmd+W on macOS closes the key window as its close button does.
//! AppKit gives Cmd+W to a Window menu's Close item, and ShareX has no Window menu, so without this Cmd+W did nothing.
//! The C# app on Windows has no such shortcut (Alt+F4 is the system's), so elsewhere nothing is bound.
//!
//! The shortcut is a key binding, which GPUI dispatches before key listeners. A window whose own shortcuts have Cmd+W
//! (the Photo and Pixel editors' Close, Ctrl+W read with Cmd as Ctrl, D161) is left to them ([`leave_to_window`]); a
//! view that takes Cmd+W as an ordinary key for a while (the hotkey settings while they capture a hotkey) handles
//! [`CloseWindow`] itself with `capture_action` and stops it there.

use std::collections::HashSet;

use gpui::{App, Global, Window, WindowId};

gpui::actions!(sharex_window, [CloseWindow]);

struct Bound;
impl Global for Bound {}

/// The windows [`leave_to_window`] named.
#[derive(Default)]
struct LeftToWindow(HashSet<WindowId>);
impl Global for LeftToWindow {}

/// Leaves the close-window shortcut in `window` to the window's own key handling, which has a shortcut of its own on
/// those keys: the key goes on to its key listeners as if nothing were bound.
pub fn leave_to_window(window: &Window, cx: &mut App) {
    cx.default_global::<LeftToWindow>().0.insert(window.window_handle().window_id());
}

/// Binds the close-window shortcut, once, where the platform has one.
pub fn init(cx: &mut App) {
    if cx.has_global::<Bound>() {
        return;
    }
    cx.set_global(Bound);
    let Some(keys) = crate::sys::native::CLOSE_WINDOW_KEYS else { return };
    cx.bind_keys([gpui::KeyBinding::new(keys, CloseWindow, None)]);
    cx.on_action(|_: &CloseWindow, cx| {
        let left = cx.active_window().is_some_and(|w| cx.try_global::<LeftToWindow>().is_some_and(|l| l.0.contains(&w.window_id())));
        if left {
            cx.propagate();
            return;
        }
        // AppKit's key window, not GPUI's: GPUI takes the window it dispatches to out of the app until it is done, so
        // its handle can't be updated from here.
        crate::sys::native::close_key_window_like_close_button();
    });
}

#[cfg(test)]
mod tests {
    /// The shortcut, where there is one, is W with the platform key (Cmd+W from a Window menu's Close item, #1531).
    #[test]
    fn the_close_window_shortcut_is_w() {
        if let Some(keys) = crate::sys::native::CLOSE_WINDOW_KEYS {
            assert_eq!(gpui::Keystroke::parse(keys).unwrap().key, "w");
        }
    }
}
