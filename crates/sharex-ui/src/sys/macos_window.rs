//! Window operations GPUI does not offer, on macOS ([`super::native`]): keeping a window above the others.

use super::macos_dialogs::ns_window;
use objc2::MainThreadMarker;
use objc2_app_kit::{NSFloatingWindowLevel, NSNormalWindowLevel, NSWindowLevel};

/// `Topmost` (Avalonia's `NSWindow.level`): the floating level keeps the window above normal windows without
/// activating it. A window GPUI already put higher (a popup, at the pop-up menu level) keeps its level, and turning
/// `Topmost` off only brings a floating window back to the normal level.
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
        (level < NSFloatingWindowLevel).then_some(NSFloatingWindowLevel)
    } else {
        (level == NSFloatingWindowLevel).then_some(NSNormalWindowLevel)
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

    #[test]
    fn a_popup_keeps_its_higher_level() {
        // kCGPopUpMenuWindowLevel, where GPUI puts its popups.
        assert_eq!(topmost_level(101, true), None);
        assert_eq!(topmost_level(101, false), None);
        assert_eq!(topmost_level(3, true), None);
        assert_eq!(topmost_level(0, false), None);
    }
}
