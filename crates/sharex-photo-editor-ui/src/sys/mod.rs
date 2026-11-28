//! What differs between systems for the window's own title bar.

/// Whether the window draws its own minimize, maximize and close buttons. macOS keeps its traffic lights, which the
/// title bar leaves room for on the left instead.
pub const DRAWS_CAPTION_BUTTONS: bool = !cfg!(target_os = "macos");

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::{restore, show, wheel_amounts};

/// Gives a maximized window its normal size and place back (`WindowState.Normal`). GPUI's zoom toggles outside
/// Windows.
#[cfg(not(windows))]
pub fn restore(window: &mut gpui::Window) {
    if window.is_maximized() {
        window.zoom_window();
    }
}

/// Shows a minimized window again and brings it to the front.
#[cfg(not(windows))]
pub fn show(window: &mut gpui::Window) {
    window.activate_window();
}

/// How many lines and characters GPUI scrolls per wheel notch. Outside Windows GPUI reports a notch as one line.
#[cfg(not(windows))]
pub fn wheel_amounts() -> (f32, f32) {
    (1.0, 1.0)
}

/// Room on the left of the title bar for the system's window buttons (macOS's traffic lights).
pub const SYSTEM_BUTTONS_INSET: f32 = if cfg!(target_os = "macos") { 70.0 } else { 0.0 };
