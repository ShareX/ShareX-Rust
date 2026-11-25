//! Linux X11 and Wayland: the system accent color from the XDG desktop portal's settings
//! (`org.freedesktop.portal.Settings`, `org.freedesktop.appearance` `accent-color`) and its `SettingChanged` signal,
//! read as Avalonia's `DBusPlatformSettings` reads them. The light or dark preference (`color-scheme`) comes from GPUI,
//! which listens to the same portal.

use ashpd::desktop::settings::Settings;
use futures_lite::StreamExt;
use sharex_theme::Rgba8;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

/// `PlatformColorValues.DefaultAccent`: the accent Avalonia reports when the portal reports none (no session bus, no
/// portal, a portal without `accent-color`, or an unset accent), so the C# app follows this color then (#398).
const AVALONIA_DEFAULT_ACCENT: Rgba8 = Rgba8 { r: 0, g: 120, b: 215, a: 255 };

/// How long [`watch_system_colors`] waits for the portal's first answer, so the first windows open in the system's
/// accent instead of switching to it a moment later. A portal that answers later still applies, through `on_change`.
const FIRST_READ_WAIT: Duration = Duration::from_millis(100);

/// The portal's accent as last read; `None` until it is read, or when the portal reports none.
static PORTAL_ACCENT: Mutex<Option<Rgba8>> = Mutex::new(None);

/// `DBusPlatformSettings.ToAccentColor`: the portal's `(ddd)` in sRGB, each in 0..1. A component out of that range
/// means no accent. Each is scaled to 255 and truncated, as C#'s `(byte)(r * 255)` does.
fn accent_from_portal(r: f64, g: f64, b: f64) -> Option<Rgba8> {
    // Written as `r is < 0 or > 1` is: a NaN passes and becomes 0, as `(byte)double.NaN` does.
    let out_of_range = |v: f64| v < 0.0 || v > 1.0;
    if out_of_range(r) || out_of_range(g) || out_of_range(b) {
        return None;
    }
    let byte = |v: f64| (v * 255.0) as u8;
    Some(Rgba8 { r: byte(r), g: byte(g), b: byte(b), a: 255 })
}

/// What the system reports as its accent (`PlatformColorValues.AccentColor1`): the portal's, or Avalonia's default.
fn reported_accent(portal: Option<Rgba8>) -> Rgba8 {
    portal.unwrap_or(AVALONIA_DEFAULT_ACCENT)
}

/// Records the portal's accent; true when what the system reports changed (`UpdateColorValues` raises
/// `ColorValuesChanged` only then).
fn store(accent: Option<Rgba8>) -> bool {
    let mut current = PORTAL_ACCENT.lock().unwrap_or_else(|e| e.into_inner());
    let changed = reported_accent(*current) != reported_accent(accent);
    *current = accent;
    changed
}

/// Records the accent the portal reported and logs it.
fn record(accent: Option<Rgba8>) -> bool {
    match accent {
        Some(c) => log::info!("system accent color from the desktop portal: #{:02X}{:02X}{:02X}", c.r, c.g, c.b),
        None => log::info!("no system accent color from the desktop portal"),
    }
    store(accent)
}

/// The system accent color: the portal's as last read, or Avalonia's default accent while the portal reports none.
/// Never blocks: [`watch_system_colors`] reads the portal on its own thread.
pub fn system_accent_color() -> Option<Rgba8> {
    Some(reported_accent(*PORTAL_ACCENT.lock().unwrap_or_else(|e| e.into_inner())))
}

/// Keeps the portal watch alive; dropping it stops the notifications.
pub struct ColorWatch {
    stopped: Arc<AtomicBool>,
}

impl Drop for ColorWatch {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Relaxed);
    }
}

/// Reads the portal's accent color, then calls `on_change`, on a background thread, each time the accent the system
/// reports changes. Waits up to [`FIRST_READ_WAIT`] for the first read.
pub fn watch_system_colors(on_change: impl Fn() + Send + 'static) -> Option<ColorWatch> {
    let stopped = Arc::new(AtomicBool::new(false));
    let (first_read, first_read_done) = mpsc::channel();
    let thread_stopped = stopped.clone();
    let spawned = std::thread::Builder::new()
        .name("sharex-portal-colors".into())
        .spawn(move || futures_lite::future::block_on(watch(first_read, thread_stopped, on_change)));
    if let Err(e) = spawned {
        log::warn!("cannot watch the system colors: {e}");
        return None;
    }
    let _ = first_read_done.recv_timeout(FIRST_READ_WAIT);
    Some(ColorWatch { stopped })
}

async fn watch(first_read: mpsc::Sender<()>, stopped: Arc<AtomicBool>, on_change: impl Fn()) {
    let settings = match Settings::new().await {
        Ok(settings) => settings,
        Err(e) => {
            // No session bus or no portal: the system reports Avalonia's default accent, as the C# app sees it.
            log::debug!("no desktop portal settings, so no system accent color: {e}");
            let _ = first_read.send(());
            return;
        }
    };
    // Subscribed before the first read, as `DBusPlatformSettings` does, so a change in between is not missed.
    let changes = settings.receive_setting_changed_with_args::<(f64, f64, f64)>("org.freedesktop.appearance", "accent-color").await;
    let accent = match settings.accent_color().await {
        Ok(c) => accent_from_portal(c.red(), c.green(), c.blue()),
        Err(e) => {
            log::debug!("no accent color from the desktop portal: {e}");
            None
        }
    };
    let changed = record(accent);
    let _ = first_read.send(());
    if changed && !stopped.load(Ordering::Relaxed) {
        on_change();
    }
    let mut changes = match changes {
        Ok(changes) => std::pin::pin!(changes),
        Err(e) => {
            log::debug!("cannot follow the desktop portal's accent color: {e}");
            return;
        }
    };
    while let Some(value) = changes.next().await {
        if stopped.load(Ordering::Relaxed) {
            return;
        }
        // A value that is not `(ddd)` is ignored and the last accent kept; Avalonia's handler would throw on it.
        let Ok((r, g, b)) = value else { continue };
        if record(accent_from_portal(r, g, b)) {
            on_change();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn components_scale_to_bytes_by_truncation() {
        assert_eq!(accent_from_portal(0.0, 0.5, 1.0), Some(Rgba8 { r: 0, g: 127, b: 255, a: 255 }));
        // GNOME's blue accent, #3584e4, as the portal reports it.
        assert_eq!(accent_from_portal(0x35 as f64 / 255.0, 0x84 as f64 / 255.0, 0xe4 as f64 / 255.0), Some(Rgba8::rgb(0x3584E4)));
        // 0.999 * 255 = 254.7, truncated.
        assert_eq!(accent_from_portal(0.999, 0.999, 0.999), Some(Rgba8::rgb(0xFEFEFE)));
        assert_eq!(accent_from_portal(-0.0, 0.0, 0.0), Some(Rgba8::rgb(0x000000)));
    }

    #[test]
    fn out_of_range_means_no_accent() {
        assert_eq!(accent_from_portal(-1.0, -1.0, -1.0), None);
        assert_eq!(accent_from_portal(1.0001, 0.5, 0.5), None);
        assert_eq!(accent_from_portal(0.5, -0.0001, 0.5), None);
        assert_eq!(accent_from_portal(0.5, 0.5, 2.0), None);
        assert_eq!(accent_from_portal(f64::INFINITY, 0.5, 0.5), None);
        assert_eq!(accent_from_portal(0.5, f64::NEG_INFINITY, 0.5), None);
    }

    #[test]
    fn nan_passes_the_range_check_as_zero() {
        assert_eq!(accent_from_portal(f64::NAN, 1.0, 1.0), Some(Rgba8 { r: 0, g: 255, b: 255, a: 255 }));
    }

    #[test]
    fn no_portal_accent_reports_avalonias_default() {
        assert_eq!(reported_accent(None), Rgba8::rgb(0x0078D7));
        assert_eq!(reported_accent(Some(Rgba8::rgb(0x3584E4))), Rgba8::rgb(0x3584E4));
    }

    #[test]
    fn a_change_is_reported_only_when_the_reported_accent_changes() {
        // One test owns the static, so the steps run in order.
        let blue = Some(Rgba8::rgb(0x3584E4));
        store(None);
        assert_eq!(system_accent_color(), Some(AVALONIA_DEFAULT_ACCENT));
        assert!(store(blue));
        assert_eq!(system_accent_color(), blue);
        assert!(!store(blue));
        assert!(store(None));
        // A portal accent equal to the default changes nothing the system reports.
        assert!(!store(Some(AVALONIA_DEFAULT_ACCENT)));
        assert!(!store(None));
    }
}
