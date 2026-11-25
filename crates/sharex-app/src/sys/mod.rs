//! Platform code of the app (R003 §6 rule 4): one module per system, picked at build time.
//!
//! The system's light or dark preference comes from GPUI on every system (`App::window_appearance`): `UISettings` on
//! Windows, `NSApp.effectiveAppearance` on macOS, and the XDG desktop portal's `color-scheme` on Linux X11 and
//! Wayland. This module adds what GPUI does not report: the system accent color and, on Windows, the event that
//! reports accent changes, and the upload progress on the main window's taskbar button.

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::*;

#[cfg(not(windows))]
mod other;
#[cfg(not(windows))]
pub use other::*;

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
