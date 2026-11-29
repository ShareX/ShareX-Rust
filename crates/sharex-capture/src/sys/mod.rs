//! Platform code (R003 §6 rule 4). `cfg(target_os)` picks which of these exist; on Linux the backend is chosen at run
//! time from the plan in `sharex-session`, because one binary has to work on X11 and on every Wayland compositor.

#[cfg(target_os = "linux")]
pub(crate) mod linux;
#[cfg(target_os = "macos")]
pub(crate) mod macos;
#[cfg(target_os = "windows")]
pub(crate) mod windows;

/// [`linux::direct_capture`]; the other systems always capture through xcap.
#[cfg(not(target_os = "linux"))]
pub(crate) fn direct_capture(_monitors: &[crate::MonitorInfo]) -> Option<crate::DirectCapture> {
    None
}

#[cfg(target_os = "linux")]
pub(crate) use linux::direct_capture;
