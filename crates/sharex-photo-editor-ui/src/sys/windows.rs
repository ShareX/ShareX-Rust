//! Windows: the system's wheel settings, which GPUI multiplies a wheel notch by, and the window states GPUI has no
//! call for (its zoom only maximizes).

use windows_sys::Win32::UI::WindowsAndMessaging::{
    IsIconic, IsZoomed, ShowWindow, SystemParametersInfoW, SPI_GETWHEELSCROLLCHARS, SPI_GETWHEELSCROLLLINES, SW_RESTORE,
};

fn hwnd(window: &gpui::Window) -> Option<windows_sys::Win32::Foundation::HWND> {
    let handle = sharex_ui::native::native_handle(window);
    (handle != 0).then_some(handle as windows_sys::Win32::Foundation::HWND)
}

/// Gives a maximized window its normal size and place back (`WindowState.Normal`).
pub fn restore(window: &mut gpui::Window) {
    let Some(h) = hwnd(window) else { return };
    // SAFETY: `h` is this window's own handle.
    unsafe {
        if IsZoomed(h) != 0 {
            ShowWindow(h, SW_RESTORE);
        }
    }
}

/// Shows a minimized window again and brings it to the front.
pub fn show(window: &mut gpui::Window) {
    if let Some(h) = hwnd(window) {
        // SAFETY: `h` is this window's own handle.
        unsafe {
            if IsIconic(h) != 0 {
                ShowWindow(h, SW_RESTORE);
            }
        }
    }
    window.activate_window();
}

fn setting(action: u32) -> Option<f32> {
    let mut value: u32 = 0;
    // SAFETY: the action writes one u32 into `value`.
    let ok = unsafe { SystemParametersInfoW(action, 0, &mut value as *mut u32 as *mut _, 0) } != 0;
    (ok && value != 0).then_some(value as f32)
}

/// How many lines and characters GPUI scrolls per wheel notch (vertical, and Shift or horizontal), as it reads them.
pub fn wheel_amounts() -> (f32, f32) {
    (setting(SPI_GETWHEELSCROLLLINES).unwrap_or(3.0), setting(SPI_GETWHEELSCROLLCHARS).unwrap_or(3.0))
}
