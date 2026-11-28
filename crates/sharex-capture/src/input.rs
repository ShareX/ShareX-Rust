//! Sending input to other windows (`InputHelpers`, `WindowInfo.Activate`), for Scrolling capture.
//!
//! Windows sends input with `SendInput` and `WM_VSCROLL`, as ShareX does. The other platforms return `false` for now:
//! the C# app sends input on Windows only.

/// The keys Scrolling capture presses (`VirtualKeyCode`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Home,
    Down,
    PageDown,
}

/// The `WM_VSCROLL` commands Scrolling capture sends (`ScrollBarCommands`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScrollCommand {
    Top,
    LineDown,
}

/// Brings a window to the front (`SetForegroundWindow`). Returns whether it worked.
pub fn activate_window(handle: u64) -> bool {
    #[cfg(target_os = "windows")]
    {
        crate::sys::windows::input::activate_window(handle)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = handle;
        false
    }
}

/// Presses and releases a key in the focused window.
pub fn send_key_press(key: Key) -> bool {
    #[cfg(target_os = "windows")]
    {
        crate::sys::windows::input::send_key_press(key)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = key;
        false
    }
}

/// Turns the mouse wheel under the pointer by `delta` (120 per notch, negative scrolls down).
pub fn send_mouse_wheel(delta: i32) -> bool {
    #[cfg(target_os = "windows")]
    {
        crate::sys::windows::input::send_mouse_wheel(delta)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = delta;
        false
    }
}

/// Sends a vertical scroll bar command to a window (`WM_VSCROLL`).
pub fn send_scroll_message(handle: u64, command: ScrollCommand) -> bool {
    #[cfg(target_os = "windows")]
    {
        crate::sys::windows::input::send_scroll_message(handle, command)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (handle, command);
        false
    }
}

/// Whether this platform can send input to other windows, which Scrolling capture needs.
pub fn supported() -> bool {
    cfg!(target_os = "windows")
}
