//! Where a window opens.

use gpui::{App, Bounds, DisplayId, Pixels, Size};

/// A display's work area and frame, in device pixels, for placing a window on it ([`centered`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct DisplayMetrics {
    /// The work area: left, top, width, height.
    pub area: (i32, i32, i32, i32),
    /// Device pixels a pixel.
    pub scale: f32,
    /// What a titled, resizable window's frame adds to its client area: width, height (`GetWindowRect` against
    /// `GetClientRect`, invisible resize borders included).
    pub frame: (i32, i32),
}

/// Bounds for a window of client `size` centred on the display `display_id` (the primary display when `None`), where
/// Avalonia's `WindowStartupLocation.CenterScreen` puts a window of that client size: GPUI's `Bounds::centered` centres
/// the client area and rounds it to device pixels, which on Windows leaves the window 1px lower (#975 row 8) and, for
/// an odd difference in width, 1px further right than the reference.
///
/// Where the frame can't be known before the window opens (Linux, macOS), this is `Bounds::centered`.
pub fn centered(display_id: Option<DisplayId>, size: Size<Pixels>, cx: &App) -> Bounds<Pixels> {
    let bounds = Bounds::centered(display_id, size, cx);
    let Some(display) = display_id.and_then(|id| cx.find_display(id)).or_else(|| cx.primary_display()) else { return bounds };
    let Some(metrics) = crate::sys::display_metrics(display.id(), display.visible_bounds()) else { return bounds };
    let client = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    let (x, y) = centred_origin(metrics, client);
    Bounds::new(gpui::point(gpui::px(x), gpui::px(y)), bounds.size)
}

/// The origin to give GPUI for a window whose client area is `client` pixels, so that the window lands where Avalonia
/// centres it in `metrics`' work area:
/// - Avalonia (`Window.SetWindowStartupLocation`) takes the window's frame size in device pixels (the client size
///   rounded up, `PixelSize.FromSize`, plus the frame) and centres it with `PixelRect.CenterRect`, an integer division
///   that drops the half pixel: `area + (area_size - frame_size) / 2`.
/// - GPUI's Windows backend puts the window's outer rectangle half the frame (rounded down) before the client origin it
///   is given (`calculate_window_rect`), so that origin is the frame's position plus half the frame.
fn centred_origin(metrics: DisplayMetrics, client: (f32, f32)) -> (f32, f32) {
    let DisplayMetrics { area: (ax, ay, aw, ah), scale, frame: (fw, fh) } = metrics;
    let width = (client.0 * scale).ceil() as i32 + fw;
    let height = (client.1 * scale).ceil() as i32 + fh;
    let left = ax + (aw - width) / 2;
    let top = ay + (ah - height) / 2;
    ((left + fw / 2) as f32 / scale, (top + fh / 2) as f32 / scale)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// CUBE-WIN-01: a 1920x1080 display at 100% with a 48px taskbar; a resizable window's frame is 16x39.
    const HD: DisplayMetrics = DisplayMetrics { area: (0, 0, 1920, 1032), scale: 1.0, frame: (16, 39) };

    /// Where GPUI's Windows backend then puts the window's outer rectangle (`calculate_window_rect`).
    fn window_rect_origin(metrics: DisplayMetrics, origin: (f32, f32)) -> (i32, i32) {
        let device = |v: f32| (v * metrics.scale).round() as i32;
        (device(origin.0) - metrics.frame.0 / 2, device(origin.1) - metrics.frame.1 / 2)
    }

    #[test]
    fn a_centred_window_drops_the_half_pixel_as_avalonia_does() {
        // Measured on the reference (`GetWindowRect`): Task settings (950x720 client) at 477,136, Destination settings
        // (1100x760) at 402,116; GPUI's `Bounds::centered` put them at 477,137 and 402,117.
        assert_eq!(window_rect_origin(HD, centred_origin(HD, (950.0, 720.0))), (477, 136));
        assert_eq!(window_rect_origin(HD, centred_origin(HD, (1100.0, 760.0))), (402, 116));
        // The Clipboard viewer (900x580): 502,206 in the reference.
        assert_eq!(window_rect_origin(HD, centred_origin(HD, (900.0, 580.0))), (502, 206));
        // An odd difference in width drops the half pixel on the left too: (1920 - 917) / 2 = 501.5.
        assert_eq!(window_rect_origin(HD, centred_origin(HD, (901.0, 580.0))), (501, 206));
    }

    #[test]
    fn a_centred_window_uses_the_work_area_and_scale_of_its_display() {
        // A second display to the right at 150%, work area 2560x1392 from 1920,0, frame 22x53 (illustrative).
        let m = DisplayMetrics { area: (1920, 0, 2560, 1392), scale: 1.5, frame: (22, 53) };
        // 950x720 is 1425x1080 device pixels, a 1447x1133 frame: 1920 + 556 = 2476 (556.5 dropped), 0 + 129 (129.5).
        assert_eq!(window_rect_origin(m, centred_origin(m, (950.0, 720.0))), (2476, 129));
    }
}
