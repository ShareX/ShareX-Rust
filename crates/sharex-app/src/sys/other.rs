//! macOS and Linux: no system accent yet, so "Follow system accent color" keeps the configured accent, as the
//! reference does when the system reports none. The light or dark preference still follows the system through GPUI.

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
