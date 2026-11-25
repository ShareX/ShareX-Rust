//! macOS and Linux: no system accent yet, so "Follow system accent color" keeps the configured accent, as the
//! reference does when the system reports none. The light or dark preference still follows the system through GPUI.
//! The taskbar progress has no counterpart here.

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

/// The taskbar button's progress: nothing outside Windows, as in the reference.
pub fn set_taskbar_progress(_native_handle: isize, _progress: super::TaskbarProgress) {}

/// The monitors' work areas: not read here yet, so callers use the monitor bounds (macOS keeps the menu bar and the
/// Dock in them; Linux desktops their panels).
pub fn monitor_work_areas() -> Vec<(super::DesktopRect, super::DesktopRect)> {
    Vec::new()
}

/// Showing a popup by its native handle is only done on Windows (see the Windows version); elsewhere windows have no
/// native handle here and the caller shows them through GPUI.
pub fn show_popup_at(_native_handle: isize, _rect: Option<super::DesktopRect>, _activate: bool) -> bool {
    false
}

/// Disabling a window for its dialog is Windows only; elsewhere the window ignores input itself.
pub fn set_window_enabled(_native_handle: isize, _enabled: bool) -> bool {
    false
}
