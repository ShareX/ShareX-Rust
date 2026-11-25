//! macOS and Linux. The system accent color comes from the XDG desktop portal on Linux X11 and Wayland. macOS has no
//! system accent yet ([#301](https://github.com/ShareX/ShareX-Rust/issues/301)), so "Follow system accent color"
//! keeps the configured accent there. The light or dark preference follows the system through GPUI everywhere. The
//! taskbar progress has no counterpart here.

#[cfg(all(unix, not(target_os = "macos")))]
pub use super::xdg_desktop_portal::{system_accent_color, watch_system_colors, ColorWatch};

#[cfg(not(all(unix, not(target_os = "macos"))))]
mod no_accent {
    use sharex_theme::Rgba8;

    /// The system accent color, where it can be read.
    pub fn system_accent_color() -> Option<Rgba8> {
        None
    }

    /// Keeps a system color watch alive; dropping it stops the notifications.
    pub struct ColorWatch;

    /// Calls `on_change` when the system's colors change. Not available here: theme changes arrive through GPUI's
    /// window appearance observers instead.
    pub fn watch_system_colors(_on_change: impl Fn() + Send + 'static) -> Option<ColorWatch> {
        None
    }
}
#[cfg(not(all(unix, not(target_os = "macos"))))]
pub use no_accent::*;

/// The taskbar button's progress: nothing outside Windows, as in the reference.
pub fn set_taskbar_progress(_native_handle: isize, _progress: super::TaskbarProgress) {}
