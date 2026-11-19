//! Platform code (R003 §6 rule 4). `cfg(target_os)` picks which of these exist; on Linux the backend is chosen at run
//! time from the plan in `sharex-session`, because one binary has to work on X11 and on every Wayland compositor.

#[cfg(target_os = "linux")]
pub(crate) mod linux;
#[cfg(target_os = "macos")]
pub(crate) mod macos;
#[cfg(target_os = "windows")]
pub(crate) mod windows;
