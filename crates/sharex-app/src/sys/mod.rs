//! Platform code for the application (R003 §6 rule 4).

#[cfg(windows)]
mod windows;

/// What the main window's taskbar button shows (`TaskbarProgressBarStatus` and the value `TaskbarManager` sets).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskbarProgress {
    /// No progress bar (`TaskbarProgressBarStatus.NoProgress`).
    None,
    /// A normal progress bar at this many percent of 100 (`TaskbarManager.SetProgressValue`).
    Value(u64),
}

/// Sets the progress on the taskbar button of the window with this native handle (`TaskbarManager`, which calls
/// `ITaskbarList3` on Windows 7 and later). macOS and Linux do nothing: the Avalonia app's `TaskbarManager` needs
/// the main window's `HWND`, which .NET only has on Windows, so neither the Dock nor a Linux launcher shows
/// ShareX's progress there.
pub fn set_taskbar_progress(native_handle: isize, progress: TaskbarProgress) {
    #[cfg(windows)]
    {
        windows::set_taskbar_progress(native_handle, progress);
    }
    #[cfg(not(windows))]
    {
        let _ = (native_handle, progress);
    }
}
