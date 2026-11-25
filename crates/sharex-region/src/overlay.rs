//! The window-system pieces of a full-screen overlay (Region Capture, the Ruler, the Monitor test): which style to
//! open on this OS and session, the layer-shell options, and matching platform monitors to GPUI displays.

#[cfg(any(target_os = "linux", test))]
use gpui::px;
use gpui::{Bounds, Pixels, TitlebarOptions, Window, WindowBounds, WindowKind, WindowOptions};

/// Pairs each monitor (platform logical rectangle `(x, y, width, height)`) with a UI display, each display once.
/// On Wayland the displays' bounds come from `wl_output` (integer scale, mode size), so with a fractional scale they
/// are not the monitor's logical size (3840x2160 at 1.25 is 3072x1728 here but 1920x1080 there). In order:
/// exact match of origin and size; match of origin alone; if the counts are equal, the remaining monitors and
/// displays pair in order; otherwise the display whose size is closest (in ratio) to the monitor's.
pub fn match_displays(monitors: &[(f32, f32, f32, f32)], displays: &[(f32, f32, f32, f32)]) -> Vec<Option<usize>> {
    const TOLERANCE: f32 = 2.0;
    let mut result: Vec<Option<usize>> = vec![None; monitors.len()];
    let mut used = vec![false; displays.len()];
    let same_origin = |m: &(f32, f32, f32, f32), d: &(f32, f32, f32, f32)| (m.0 - d.0).abs() < TOLERANCE && (m.1 - d.1).abs() < TOLERANCE;
    let same_size = |m: &(f32, f32, f32, f32), d: &(f32, f32, f32, f32)| (m.2 - d.2).abs() < TOLERANCE && (m.3 - d.3).abs() < TOLERANCE;
    for pass in 0..2 {
        for (i, m) in monitors.iter().enumerate() {
            if result[i].is_some() {
                continue;
            }
            let found = displays.iter().enumerate().position(|(j, d)| !used[j] && same_origin(m, d) && (pass == 1 || same_size(m, d)));
            if let Some(j) = found {
                result[i] = Some(j);
                used[j] = true;
            }
        }
    }
    if monitors.len() == displays.len() {
        let mut free = (0..displays.len()).filter(|j| !used[*j]).collect::<Vec<_>>().into_iter();
        for slot in result.iter_mut().filter(|r| r.is_none()) {
            if let Some(j) = free.next() {
                *slot = Some(j);
                used[j] = true;
            }
        }
        return result;
    }
    for (i, m) in monitors.iter().enumerate() {
        if result[i].is_some() {
            continue;
        }
        let distance = |d: &(f32, f32, f32, f32)| (d.2.max(1.0) / m.2.max(1.0)).ln().abs() + (d.3.max(1.0) / m.3.max(1.0)).ln().abs();
        let best = displays.iter().enumerate().filter(|(j, _)| !used[*j]).min_by(|a, b| distance(a.1).total_cmp(&distance(b.1))).map(|(j, _)| j);
        if let Some(j) = best {
            result[i] = Some(j);
            used[j] = true;
        }
    }
    result
}

/// How a region overlay window is opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverlayStyle {
    /// Windows: a frameless fullscreen popup covering the monitor exactly.
    Fullscreen,
    /// macOS and X11: a borderless window over the display (a macOS fullscreen window would open a new Space).
    Windowed,
    /// Wayland: a wlr-layer-shell surface on the overlay layer, so the compositor neither tiles nor frames it.
    LayerShell,
}

/// Which style to try for `os` (`std::env::consts::OS`) in a Wayland (`true`) or other session. Whether the
/// compositor offers layer-shell is only known when the window is opened, so the caller falls back to `Windowed`.
pub fn overlay_style(os: &str, wayland: bool) -> OverlayStyle {
    match os {
        "windows" => OverlayStyle::Fullscreen,
        "linux" if wayland => OverlayStyle::LayerShell,
        _ => OverlayStyle::Windowed,
    }
}

/// Whether GPUI will open its windows on Wayland: its Linux backend picks Wayland when `WAYLAND_DISPLAY` is set and
/// not empty, else X11 (`DISPLAY`), and ignores `XDG_SESSION_TYPE`. A layer-shell kind on the X11 backend is not
/// refused but opens a framed window, so this has to agree with GPUI exactly.
pub fn session_is_wayland(wayland_display: Option<&str>) -> bool {
    wayland_display.is_some_and(|d| !d.is_empty())
}

/// Whether `error` (from opening a window) means the compositor has no layer-shell.
#[cfg(target_os = "linux")]
pub fn layer_shell_unsupported(error: &anyhow::Error) -> bool {
    error.is::<gpui::layer_shell::LayerShellNotSupportedError>()
}

#[cfg(not(target_os = "linux"))]
pub fn layer_shell_unsupported(_error: &anyhow::Error) -> bool {
    false
}

/// Layer-shell options for one monitor's overlay: all four edges anchored, overlay layer, over panels. Keyboard
/// focus is exclusive only when there is a single monitor: the cursor position is unknown on Linux, so with several
/// overlays an exclusive one could not be chosen safely and a user on another monitor could not type. Then every
/// surface is `OnDemand` and the compositor moves focus with the pointer or a click.
#[cfg(target_os = "linux")]
pub fn layer_shell_options(exclusive_keyboard: bool) -> gpui::layer_shell::LayerShellOptions {
    use gpui::layer_shell::{Anchor, KeyboardInteractivity, Layer, LayerShellOptions};
    LayerShellOptions {
        namespace: "sharex-region".into(),
        layer: Layer::Overlay,
        anchor: Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT,
        exclusive_zone: Some(px(-1.0)),
        exclusive_edge: None,
        margin: None,
        keyboard_interactivity: if exclusive_keyboard { KeyboardInteractivity::Exclusive } else { KeyboardInteractivity::OnDemand },
    }
}

#[cfg(target_os = "linux")]
pub fn overlay_window_kind(style: OverlayStyle, single_monitor: bool) -> WindowKind {
    if style == OverlayStyle::LayerShell { WindowKind::LayerShell(layer_shell_options(single_monitor)) } else { WindowKind::PopUp }
}

/// `WindowKind::LayerShell` only exists in GPUI on Linux, so everywhere else the overlay is a popup.
#[cfg(not(target_os = "linux"))]
pub fn overlay_window_kind(_style: OverlayStyle, _single_monitor: bool) -> WindowKind {
    WindowKind::PopUp
}

pub fn overlay_window_options(style: OverlayStyle, bounds: Bounds<Pixels>, display_id: Option<gpui::DisplayId>, focus: bool, single_monitor: bool) -> WindowOptions {
    // A layer surface gets a real size: GPUI also sizes its wp_viewport from it, and a 0x0 viewport is a protocol
    // error that drops the Wayland connection. The caller passes the output's logical size for layer surfaces.
    WindowOptions {
        window_bounds: Some(if style == OverlayStyle::Fullscreen { WindowBounds::Fullscreen(bounds) } else { WindowBounds::Windowed(bounds) }),
        titlebar: None::<TitlebarOptions>,
        focus,
        show: true,
        kind: overlay_window_kind(style, single_monitor),
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        display_id,
        app_id: Some("ShareX".into()),
        ..Default::default()
    }
}

/// Image pixels per logical pixel of an overlay window that shows `image_width` pixels of the capture across its
/// width. Usually the window's scale factor; on Wayland with a fractional scale the capture backend returns images
/// in logical size, so the window's scale factor would shrink the frozen screen. Falls back to the scale factor
/// before the window has a size.
pub fn image_scale(window: &Window, image_width: u32) -> f32 {
    let width = f32::from(window.viewport_size().width);
    if width > 0.0 && image_width > 0 { image_width as f32 / width } else { window.scale_factor() }
}

#[cfg(test)]
mod overlay_style_tests {
    use super::*;
    use gpui::{point, size};

    #[test]
    fn style_per_platform_and_session() {
        assert_eq!(overlay_style("windows", false), OverlayStyle::Fullscreen);
        assert_eq!(overlay_style("windows", true), OverlayStyle::Fullscreen);
        assert_eq!(overlay_style("macos", false), OverlayStyle::Windowed);
        assert_eq!(overlay_style("macos", true), OverlayStyle::Windowed);
        assert_eq!(overlay_style("linux", false), OverlayStyle::Windowed);
        assert_eq!(overlay_style("linux", true), OverlayStyle::LayerShell);
        assert_eq!(overlay_style("freebsd", true), OverlayStyle::Windowed);
    }

    #[test]
    fn wayland_detection_follows_gpui() {
        // GPUI: WAYLAND_DISPLAY non-empty means Wayland, whatever XDG_SESSION_TYPE says.
        assert!(session_is_wayland(Some("wayland-1")));
        assert!(session_is_wayland(Some("/run/user/1000/wayland-0")));
        assert!(!session_is_wayland(Some("")));
        assert!(!session_is_wayland(None));
    }

    #[test]
    fn displays_match_exactly() {
        let m = [(0.0, 0.0, 1920.0, 1080.0), (1920.0, 0.0, 1280.0, 1024.0)];
        let d = [(1920.0, 0.0, 1280.0, 1024.0), (0.0, 0.0, 1920.0, 1080.0)];
        assert_eq!(match_displays(&m, &d), vec![Some(1), Some(0)]);
    }

    #[test]
    fn displays_match_by_origin_with_fractional_scale() {
        // 3840x2160 at 1.25 is 3072x1728 logical, but wl_output reports 1920x1080 (integer scale 2).
        let m = [(0.0, 0.0, 3072.0, 1728.0), (3072.0, 0.0, 1920.0, 1080.0)];
        let d = [(0.0, 0.0, 1920.0, 1080.0), (3072.0, 0.0, 1920.0, 1080.0)];
        assert_eq!(match_displays(&m, &d), vec![Some(0), Some(1)]);
    }

    #[test]
    fn displays_match_by_index_when_counts_are_equal() {
        let m = [(0.0, 0.0, 3072.0, 1728.0), (3072.0, 0.0, 2000.0, 1000.0)];
        let d = [(10.0, 10.0, 1920.0, 1080.0), (5000.0, 0.0, 1000.0, 500.0)];
        assert_eq!(match_displays(&m, &d), vec![Some(0), Some(1)]);
    }

    #[test]
    fn displays_match_by_size_ratio_when_counts_differ() {
        let m = [(0.0, 0.0, 3000.0, 1000.0), (3000.0, 0.0, 1000.0, 1000.0)];
        let d = [(50.0, 50.0, 3000.0, 1000.0), (60.0, 60.0, 1000.0, 1000.0), (70.0, 70.0, 500.0, 500.0)];
        assert_eq!(match_displays(&m, &d), vec![Some(0), Some(1)]);
        // Fewer displays than monitors: the extra monitor has none, and no display is used twice.
        assert_eq!(match_displays(&m, &d[..1]), vec![Some(0), None]);
        assert_eq!(match_displays(&m, &[]), vec![None, None]);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn layer_shell_options_cover_output() {
        use gpui::layer_shell::{Anchor, KeyboardInteractivity, Layer};
        let cursor = layer_shell_options(true);
        assert_eq!(cursor.anchor, Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
        assert_eq!(cursor.layer, Layer::Overlay);
        assert_eq!(cursor.namespace, "sharex-region");
        assert_eq!(cursor.exclusive_zone, Some(px(-1.0)));
        assert_eq!(cursor.margin, None);
        assert_eq!(cursor.keyboard_interactivity, KeyboardInteractivity::Exclusive);
        // Several monitors: nobody is exclusive.
        assert_eq!(layer_shell_options(false).keyboard_interactivity, KeyboardInteractivity::OnDemand);
    }

    #[test]
    fn layer_shell_requests_a_real_size() {
        // A 0x0 request becomes a 0x0 wp_viewport, which is a Wayland protocol error.
        let b = Bounds::new(point(px(5.0), px(6.0)), size(px(3072.0), px(1728.0)));
        match overlay_window_options(OverlayStyle::LayerShell, b, None, true, true).window_bounds {
            Some(WindowBounds::Windowed(w)) => assert_eq!((f32::from(w.size.width), f32::from(w.size.height)), (3072.0, 1728.0)),
            _ => panic!("expected windowed bounds"),
        }
        match overlay_window_options(OverlayStyle::Windowed, b, None, true, true).window_bounds {
            Some(WindowBounds::Windowed(w)) => assert_eq!(f32::from(w.size.width), 3072.0),
            _ => panic!("expected windowed bounds"),
        }
    }

    #[test]
    fn window_options_use_matching_kind() {
        let b = Bounds::new(point(px(0.0), px(0.0)), size(px(10.0), px(10.0)));
        #[cfg(target_os = "linux")]
        assert!(matches!(overlay_window_options(OverlayStyle::LayerShell, b, None, true, true).kind, WindowKind::LayerShell(_)));
        #[cfg(not(target_os = "linux"))]
        assert!(matches!(overlay_window_options(OverlayStyle::LayerShell, b, None, true, true).kind, WindowKind::PopUp));
        assert!(matches!(overlay_window_options(OverlayStyle::Windowed, b, None, true, true).kind, WindowKind::PopUp));
        assert!(matches!(overlay_window_options(OverlayStyle::Fullscreen, b, None, true, true).window_bounds, Some(WindowBounds::Fullscreen(_))));
    }
}

