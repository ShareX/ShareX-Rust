//! Window operations GPUI does not offer, on macOS ([`super::native`]): keeping a window above the others.

use super::macos_dialogs::ns_window;
use objc2::MainThreadMarker;
use objc2_app_kit::{NSFloatingWindowLevel, NSNormalWindowLevel, NSWindowLevel};

/// `Topmost` (Avalonia's `NSWindow.level`): the floating level keeps the window above normal windows without
/// activating it. A popup ShareX shows as a plain window (the Actions toolbar, a pinned image), which GPUI puts at the
/// pop-up menu level, comes down to the floating level too, so a kept-on-top window is at the same level however it
/// got there: opened that way or toggled off and on, as `Topmost` gives on Avalonia. Turning it off brings any window
/// above the normal level back to it, so those popups can go behind other windows (#1508).
pub(super) fn set_topmost(window: &gpui::Window, topmost: bool) -> bool {
    let Some(mtm) = MainThreadMarker::new() else { return false };
    let Some(ns_window) = ns_window(window, mtm) else { return false };
    let level = ns_window.level();
    if let Some(new_level) = topmost_level(level, topmost) {
        ns_window.setLevel(new_level);
    }
    true
}

/// The level a window at `level` moves to for `topmost`, or `None` when it stays where it is.
fn topmost_level(level: NSWindowLevel, topmost: bool) -> Option<NSWindowLevel> {
    if topmost {
        (level != NSFloatingWindowLevel).then_some(NSFloatingWindowLevel)
    } else {
        (level > NSNormalWindowLevel).then_some(NSNormalWindowLevel)
    }
}

#[cfg(test)]
mod tests {
    use super::topmost_level;

    #[test]
    fn topmost_raises_a_normal_window_to_floating_and_back() {
        assert_eq!(topmost_level(0, true), Some(3));
        assert_eq!(topmost_level(3, false), Some(0));
    }

    /// A popup at kCGPopUpMenuWindowLevel (101), where GPUI puts its popups, kept on top comes down to floating, the
    /// level it gets after Stay on top is turned off and on again.
    #[test]
    fn a_popup_kept_on_top_goes_to_the_floating_level() {
        assert_eq!(topmost_level(101, true), Some(3));
        assert_eq!(topmost_level(3, true), None);
        assert_eq!(topmost_level(0, false), None);
    }

    /// The Actions toolbar and a pinned image are popups at the pop-up menu level; without Stay on top they go to the
    /// normal level, so other windows can cover them (#1508).
    #[test]
    fn a_popup_not_kept_on_top_goes_to_the_normal_level() {
        assert_eq!(topmost_level(101, false), Some(0));
    }
}
