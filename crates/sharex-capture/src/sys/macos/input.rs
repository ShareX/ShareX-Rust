//! Scrolling capture's input on macOS: what `InputHelpers` and `WindowInfo.Activate` do on Windows, through Quartz
//! events posted to the HID event tap and `NSRunningApplication`. Posting events needs the Accessibility permission
//! (System Settings, Privacy & Security); without it macOS drops them silently. There is no `WM_VSCROLL`, so the
//! scroll message method sends nothing.

use crate::input::Key;
use objc2_app_kit::{NSApplicationActivationOptions, NSRunningApplication};
use objc2_core_graphics::{CGEvent, CGEventTapLocation, CGKeyCode, CGScrollEventUnit};

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXIsProcessTrusted() -> bool;
}

/// Whether ShareX has the Accessibility permission, without which macOS drops the events it posts.
pub fn trusted() -> bool {
    unsafe { AXIsProcessTrusted() }
}

/// The virtual key codes (`kVK_Home`, `kVK_DownArrow`, `kVK_PageDown`).
fn key_code(key: Key) -> CGKeyCode {
    match key {
        Key::Home => 0x73,
        Key::Down => 0x7D,
        Key::PageDown => 0x79,
    }
}

pub fn send_key_press(key: Key) -> bool {
    let code = key_code(key);
    let (Some(down), Some(up)) = (CGEvent::new_keyboard_event(None, code, true), CGEvent::new_keyboard_event(None, code, false)) else {
        return false;
    };
    CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&down));
    CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&up));
    true
}

/// The wheel under the pointer: Windows' notch of 120 scrolls three lines by default, so each notch is three lines
/// here (a negative delta scrolls down, as on Windows).
pub fn send_mouse_wheel(delta: i32) -> bool {
    let lines = (delta / 120).saturating_mul(3);
    let lines = if lines == 0 { delta.signum() * 3 } else { lines };
    let Some(event) = CGEvent::new_scroll_wheel_event2(None, CGScrollEventUnit::Line, 1, lines, 0, 0) else {
        return false;
    };
    CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&event));
    true
}

/// Brings the app that owns the window forward with all its windows; a window ID alone can't be raised by another
/// app. `pid` is the window's owner from the window list.
pub fn activate_app(pid: u32) -> bool {
    let Ok(pid) = i32::try_from(pid) else { return false };
    if pid <= 0 {
        return false;
    }
    match NSRunningApplication::runningApplicationWithProcessIdentifier(pid) {
        Some(app) => app.activateWithOptions(NSApplicationActivationOptions::ActivateAllWindows),
        None => false,
    }
}

/// `CaptureWindow.Execute`'s activation (#1789): brings the app that owns the window forward, so the window is drawn
/// as the active one, as on Windows. Returns whether the app was active already (no wait needed then); true when it
/// can't be found, so the capture doesn't wait for nothing.
pub fn activate_app_for_capture(pid: u32) -> bool {
    let Ok(pid) = i32::try_from(pid) else { return true };
    if pid <= 0 {
        return true;
    }
    let Some(app) = NSRunningApplication::runningApplicationWithProcessIdentifier(pid) else { return true };
    if app.isActive() {
        return true;
    }
    // Only the app's front window comes forward; the capture draws the window itself, whatever is in front of it.
    !app.activateWithOptions(NSApplicationActivationOptions::empty())
}
