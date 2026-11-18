//! Window operations GPUI does not offer: hiding and showing a window, and keeping it on top.

use gpui::Window;

#[cfg(target_os = "windows")]
fn hwnd(window: &Window) -> Option<windows_sys::Win32::Foundation::HWND> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get() as windows_sys::Win32::Foundation::HWND),
        _ => None,
    }
}

/// Shows or hides a window without closing it. Returns whether the window was visible before hiding.
pub fn set_window_visible(window: &mut Window, visible: bool) -> bool {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{IsWindowVisible, ShowWindow, SW_HIDE, SW_SHOW};
        let Some(h) = hwnd(window) else { return false };
        unsafe {
            let was_visible = IsWindowVisible(h) != 0;
            ShowWindow(h, if visible { SW_SHOW } else { SW_HIDE });
            was_visible
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        // Elsewhere the window is minimized instead, which also takes it out of the screenshot.
        if !visible {
            window.minimize_window();
            true
        } else {
            window.activate_window();
            false
        }
    }
}

/// Keeps a window above the others (`Topmost`).
pub fn set_topmost(window: &mut Window, topmost: bool) {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{SetWindowPos, HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOMOVE, SWP_NOSIZE};
        if let Some(h) = hwnd(window) {
            unsafe {
                SetWindowPos(h, if topmost { HWND_TOPMOST } else { HWND_NOTOPMOST }, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (window, topmost);
        log::warn!("always on top is not supported on this platform yet");
    }
}
