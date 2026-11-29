//! Linux. The monitor list comes from xcap, which uses X11 on X11 sessions and the XDG desktop portal on Wayland
//! for the pixels too; on compositors with wlr-screencopy [`wayland::wlr_screencopy`] grabs the pixels directly
//! instead ([`direct_capture`]). The modules below are where the native backends of R002 P3's capability ladder go,
//! one file per rung. `sharex-session` decides the order for the running session (`sharex --diagnose` prints it),
//! and a backend that turns out not to work hands over to the next rung.
//!
//! | Module | Rung | Sessions |
//! |---|---|---|
//! | [`x11`] | `xshm` (plus the EWMH window list), `xgetimage` | X11 |
//! | [`wayland::ext_copy`] | `ext-image-copy-capture-v1` | any compositor that offers it |
//! | [`wayland::wlr_screencopy`] | `wlr-screencopy-unstable-v1` | Sway, Hyprland, river, labwc, Wayfire |
//! | [`wayland::hyprland_ipc`] | Hyprland's IPC socket, for the pointer position only | Hyprland |
//! | [`wayland::kwin`] | `org.kde.KWin.ScreenShot2` | KDE Plasma, outside a sandbox |
//! | [`wayland::portal`] | xdg-desktop-portal ScreenCast and Screenshot | every desktop, the universal fallback |
//!
//! Rule: a module is named after a protocol or an interface, never after a distribution. A compositor gets its own
//! module only when it has an interface nobody else has, as KDE does.

pub(crate) mod wayland;
pub(crate) mod x11;

use crate::{DirectCapture, MonitorInfo};

/// The monitors' pixels without xcap (wlr-screencopy), with the pointer read from Hyprland meanwhile. `None` when
/// this session cannot (not Wayland, no screencopy, the outputs do not fit xcap's monitors, or
/// `SHAREX_CAPTURE_DIRECT=0`), for the caller to capture through xcap.
pub(crate) fn direct_capture(monitors: &[MonitorInfo]) -> Option<DirectCapture> {
    if std::env::var_os("WAYLAND_DISPLAY").is_none() || std::env::var("SHAREX_CAPTURE_DIRECT").is_ok_and(|v| v == "0") {
        return None;
    }
    let pointer = std::thread::Builder::new().name("hyprland-cursorpos".into()).spawn(wayland::hyprland_ipc::cursor_position).ok();
    let frames = match wayland::wlr_screencopy::capture(monitors) {
        Ok(frames) => frames,
        Err(e) => {
            log::debug!("direct Wayland capture unavailable, using xcap: {e:#}");
            return None;
        }
    };
    let bounds: Vec<(i32, i32, u32, u32)> = monitors.iter().zip(&frames.images).map(|(m, i)| (m.bounds.x, m.bounds.y, i.width(), i.height())).collect();
    let pointer = pointer.and_then(|h| h.join().ok()).flatten().and_then(|p| wayland::hyprland_ipc::logical_to_desktop(p, &frames.logical, &bounds));
    Some(DirectCapture { images: frames.images, pointer })
}
