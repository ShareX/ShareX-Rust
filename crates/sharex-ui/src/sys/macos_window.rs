//! Window operations GPUI does not offer, on macOS ([`super::native`]): keeping a window above the others, closing
//! one as its close button does, and the Edit menu's Undo and Redo in the system's own panels.

use super::macos_dialogs::ns_window;
use objc2::runtime::{AnyClass, AnyObject, NSObjectProtocol};
use objc2::{msg_send, sel, MainThreadMarker};
use objc2_app_kit::{NSApplication, NSFloatingWindowLevel, NSNormalWindowLevel, NSWindow, NSWindowLevel, NSWindowStyleMask};
use objc2_foundation::{NSPoint, NSRect, NSSize};

/// What a titled window's frame adds above its client area, in points: AppKit's frame for a content rectangle with the
/// style of a ShareX dialog (title, close and minimise buttons), less the rectangle. 0 when AppKit isn't asked from the
/// main thread.
pub(super) fn title_bar_height() -> f32 {
    let Some(mtm) = MainThreadMarker::new() else { return 0.0 };
    let content = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(100.0, 100.0));
    let style = NSWindowStyleMask::Titled | NSWindowStyleMask::Closable | NSWindowStyleMask::Miniaturizable;
    let frame = NSWindow::frameRectForContentRect_styleMask(content, style, mtm);
    (frame.size.height - content.size.height).max(0.0) as f32
}

/// Moves the window's frame so its top left corner is at `(x, y)` in the coordinates of `gpui::Window::bounds` (top
/// left origin, y down, relative to the window's display). AppKit's origin is the bottom left of the primary screen
/// with y up, so the window's own frame is the reference: the corner moves by the difference between where GPUI says
/// the window is and where it is asked to be (x the same way, y the other). `setFrameTopLeftPoint:` is what GPUI itself
/// calls to put a new window at its origin. The move is made on the main thread's next turn, not now: AppKit tells GPUI
/// the window moved at once, and GPUI can't take that inside the update that is calling this (it would log "handling
/// move for window" and miss the move), as its own macOS `Window::resize` is spawned for the same reason. A resize asked
/// for after this one runs after it too, and keeps the corner.
pub(super) fn set_frame_origin(window: &gpui::Window, cx: &gpui::App, x: i32, y: i32) -> bool {
    let Some(mtm) = MainThreadMarker::new() else { return false };
    let Some(ns_window) = ns_window(window, mtm) else { return false };
    let now = window.bounds();
    let frame = ns_window.frame();
    let top_left = NSPoint::new(
        frame.origin.x + (f64::from(x) - f64::from(f32::from(now.origin.x))),
        frame.origin.y + frame.size.height - (f64::from(y) - f64::from(f32::from(now.origin.y))),
    );
    cx.foreground_executor()
        .spawn(async move {
            ns_window.setFrameTopLeftPoint(top_left);
        })
        .detach();
    true
}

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

/// Cmd+W (#1531): `performClose:` to the key window, as a Window menu's Close item sends it, which clicks the close
/// button; a window without one (`NSWindowStyleMaskClosable`) is left alone rather than beep. AppKit asks GPUI's
/// `windowShouldClose:`, which runs the window's `on_window_should_close` inside GPUI's app borrow, and this is called
/// from a key binding inside that borrow too, so the close is sent on the run loop's next pass instead of now.
pub(super) fn perform_close_key_window() {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let Some(ns_window) = NSApplication::sharedApplication(mtm).keyWindow() else { return };
    if !ns_window.styleMask().contains(NSWindowStyleMask::Closable) {
        return;
    }
    let sender: Option<&AnyObject> = None;
    // SAFETY: `performSelector:withObject:afterDelay:` is NSObject's, on the main thread (`mtm`); `performClose:`
    // takes a sender object, and nil is a valid one.
    unsafe {
        let _: () = msg_send![&*ns_window, performSelector: sel!(performClose:), withObject: sender, afterDelay: 0.0f64];
    }
}

/// The Edit menu's Undo or Redo (#1521) when the key window is not one of GPUI's but a panel of the system's (a save or
/// open panel): `undo:` or `redo:` down its responder chain, as a menu item with that action sends it, so the panel's
/// text field undoes. GPUI's menu sends both items to ShareX's own text boxes instead. False, doing nothing, when the
/// key window is GPUI's or there is none.
pub(super) fn undo_in_system_key_window(redo: bool) -> bool {
    let Some(mtm) = MainThreadMarker::new() else { return false };
    let app = NSApplication::sharedApplication(mtm);
    let Some(window) = app.keyWindow() else { return false };
    let gpui = [c"GPUIWindow", c"GPUIPanel"].iter().filter_map(|name| AnyClass::get(name)).any(|class| window.isKindOfClass(class));
    if gpui {
        return false;
    }
    let action = if redo { sel!(redo:) } else { sel!(undo:) };
    let nobody: Option<&AnyObject> = None;
    // SAFETY: `sendAction:to:from:` is NSApplication's, on the main thread (`mtm`); a nil target sends the action down
    // the key window's responder chain, and a nil sender is valid.
    let _: bool = unsafe { msg_send![&*app, sendAction: action, to: nobody, from: nobody] };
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
