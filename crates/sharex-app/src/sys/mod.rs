//! Platform code of the app (R003 §6 rule 4): one module per system, picked at build time.
//!
//! The system's light or dark preference comes from GPUI on every system (`App::window_appearance`): `UISettings` on
//! Windows, `NSApp.effectiveAppearance` on macOS, and the XDG desktop portal's `color-scheme` on Linux X11 and
//! Wayland. This module adds what GPUI does not report: the system accent color and the event that reports accent
//! changes (Windows' `UISettings`, the XDG desktop portal on Linux X11 and Wayland), and the upload progress on the
//! main window's taskbar button.

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::*;

#[cfg(not(windows))]
mod other;
#[cfg(all(unix, not(target_os = "macos")))]
mod xdg_desktop_portal;
#[cfg(not(windows))]
pub use other::*;

pub mod startup;

/// Desktop notifications with the app's own icon: the Linux sender; Windows and macOS show the notification window.
#[cfg(all(unix, not(target_os = "macos")))]
#[path = "notify_linux.rs"]
pub mod notify;
#[cfg(not(all(unix, not(target_os = "macos"))))]
#[path = "notify_other.rs"]
pub mod notify;

/// The notification card as a layer-shell surface: Linux only (GPUI has the window kind there only).
#[cfg(target_os = "linux")]
#[path = "layer_toast_linux.rs"]
pub mod layer_toast;
#[cfg(not(target_os = "linux"))]
#[path = "layer_toast_other.rs"]
pub mod layer_toast;

#[cfg(windows)]
mod display_windows;
#[cfg(not(windows))]
mod display_other;

/// Shell integration: the registry, the Send To shortcut and the association change notice (`IntegrationHelpers`).
#[cfg(windows)]
#[path = "shell_windows.rs"]
pub mod shell;
#[cfg(not(windows))]
#[path = "shell_other.rs"]
pub mod shell;

/// Sending a file to the Recycle Bin or the trash (`FileHelpers.DeleteFile` with `sendToRecycleBin`).
#[cfg(windows)]
#[path = "recycle_windows.rs"]
pub mod recycle;
#[cfg(not(windows))]
#[path = "recycle_other.rs"]
pub mod recycle;

/// A rectangle in desktop pixels: x, y, width, height.
pub type DesktopRect = (i32, i32, i32, i32);

/// What the main window's taskbar button shows (`TaskbarProgressBarStatus` and the value `TaskbarManager` sets).
/// [`set_taskbar_progress`] sets it on Windows (`ITaskbarList3`); macOS and Linux do nothing: the Avalonia app's
/// `TaskbarManager` needs the main window's `HWND`, which .NET only has on Windows, so neither the Dock nor a Linux
/// launcher shows ShareX's progress there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskbarProgress {
    /// No progress bar (`TaskbarProgressBarStatus.NoProgress`).
    None,
    /// A normal progress bar at this many percent of 100 (`TaskbarManager.SetProgressValue`).
    Value(u64),
}

/// Display diagnostics: reads what the system knows about the monitors.
pub mod display {
    use crate::display_diagnostics::{CaptureSettings, GpuiDisplay, OtherMonitor, Rect};

    #[cfg(not(windows))]
    pub use super::display_other::{collect, is_elevated};
    #[cfg(windows)]
    pub use super::display_windows::{collect, is_elevated};

    /// What the window passes in: what GPUI and ShareX's capture code know.
    pub struct Inputs {
        /// The diagnostics window's native handle (`HWND` on Windows), 0 when unknown.
        pub window: isize,
        /// The window's GPUI scale factor.
        pub scale_factor: f32,
        pub gpui_displays: Vec<GpuiDisplay>,
        /// The index in `gpui_displays` of GPUI's primary display.
        pub gpui_primary: Option<usize>,
        /// The monitors ShareX captures (`sharex_capture::monitors`), as the report lists them on other systems.
        pub capture_monitors: Vec<OtherMonitor>,
        /// The union of the captured monitors.
        pub capture_bounds: Rect,
        pub capture: Option<CaptureSettings>,
    }
}
