//! Platform code (R003 §6 rule 4). `cfg(target_os)` picks which of these exist; on Linux the backend is chosen at run
//! time from the plan in `sharex-session`, because one binary has to work on X11 and on every Wayland compositor.

#[cfg(target_os = "linux")]
pub(crate) mod linux;
#[cfg(target_os = "macos")]
pub(crate) mod macos;
#[cfg(target_os = "windows")]
pub(crate) mod windows;

/// Running a desktop's settings tools, for the wallpaper lookups.
#[cfg(any(target_os = "linux", target_os = "macos", test))]
pub(crate) mod process;
/// The wallpaper lookups for Linux and macOS. Their parsers are plain text handling, so they are also built for the
/// tests on every system.
#[cfg(any(target_os = "linux", test))]
#[path = "linux/wallpaper.rs"]
pub(crate) mod linux_wallpaper;
#[cfg(any(target_os = "macos", test))]
#[path = "macos/wallpaper.rs"]
pub(crate) mod macos_wallpaper;

/// The desktop wallpaper's file and layout (`IDesktopWallpaperService.TryGetDesktopWallpaper`). Windows lays it out
/// as Fill, as ShareX does there.
#[cfg(target_os = "windows")]
pub(crate) fn desktop_wallpaper() -> Option<crate::DesktopWallpaper> {
    windows::desktop_wallpaper().map(|path| crate::DesktopWallpaper { path, layout: crate::WallpaperLayout::Fill })
}

#[cfg(target_os = "linux")]
pub(crate) use linux_wallpaper::lookup as desktop_wallpaper;

#[cfg(target_os = "macos")]
pub(crate) use macos_wallpaper::lookup as desktop_wallpaper;

#[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
pub(crate) fn desktop_wallpaper() -> Option<crate::DesktopWallpaper> {
    None
}

/// Whether the wallpaper can be looked up here (`IsSupported`): always on Windows and macOS, on Linux when one of the
/// desktops' settings can be read.
#[cfg(target_os = "linux")]
pub(crate) use linux_wallpaper::supported as desktop_wallpaper_supported;

#[cfg(not(target_os = "linux"))]
pub(crate) fn desktop_wallpaper_supported() -> bool {
    cfg!(any(target_os = "windows", target_os = "macos"))
}

/// Starts the wallpaper lookup ahead of time where it is slow (`RequiresDesktopWallpaperPrewarm`): Linux only.
#[cfg(target_os = "linux")]
pub(crate) use linux_wallpaper::prewarm as prewarm_desktop_wallpaper;

#[cfg(not(target_os = "linux"))]
pub(crate) fn prewarm_desktop_wallpaper() {}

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
