//! Windows: the system's wheel settings, which GPUI multiplies a wheel notch by.

use windows_sys::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETWHEELSCROLLCHARS, SPI_GETWHEELSCROLLLINES};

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
