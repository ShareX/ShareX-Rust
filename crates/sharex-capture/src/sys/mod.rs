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

/// [`linux::xcap_unsupported`]; on the other systems xcap's monitor calls cannot panic.
#[cfg(not(target_os = "linux"))]
pub(crate) fn xcap_unsupported() -> Option<String> {
    None
}

#[cfg(target_os = "linux")]
pub(crate) use linux::xcap_unsupported;

/// [`linux::fallback_monitors`]; the other systems always list monitors through xcap.
#[cfg(not(target_os = "linux"))]
pub(crate) fn fallback_monitors() -> Option<anyhow::Result<Vec<crate::MonitorInfo>>> {
    None
}

#[cfg(target_os = "linux")]
pub(crate) use linux::fallback_monitors;

/// [`windows::grab_monitors`]; elsewhere xcap grabs one monitor after another.
#[cfg(not(target_os = "windows"))]
pub(crate) fn grab_monitors(list: &[xcap::Monitor], infos: &[crate::MonitorInfo]) -> anyhow::Result<Vec<image::RgbaImage>> {
    crate::grab_monitors_in_turn(list, infos)
}

#[cfg(target_os = "windows")]
pub(crate) use windows::grab_monitors;

/// [`windows::without_open_animation`]; the other systems have no open animation to turn off here.
#[cfg(not(target_os = "windows"))]
pub(crate) fn without_open_animation<R>(open: impl FnOnce() -> R) -> R {
    open()
}

#[cfg(target_os = "windows")]
pub(crate) use windows::without_open_animation;
