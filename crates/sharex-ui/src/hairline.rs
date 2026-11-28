//! Lines a pen one pixel wide draws, for the canvases that draw grids, guides and rulers (the Photo and Pixel
//! editors).

use gpui::{fill, point, px, size, Bounds, Window};
use sharex_theme::Rgba8;

/// A 1px line centred on `center` (window coordinates across the line) from `start` for `length` along it, as
/// Avalonia's `DrawLine` with a 1px pen antialiases it: each device pixel it overlaps gets the color at the part it
/// covers, so a line on a whole coordinate shows as two pixels at half strength.
pub fn line(window: &mut Window, vertical: bool, center: f32, start: f32, length: f32, color: Rgba8) {
    line_width(window, vertical, center, start, length, 1.0, color);
}

/// [`line`] with a pen `width` logical pixels wide.
pub fn line_width(window: &mut Window, vertical: bool, center: f32, start: f32, length: f32, width: f32, color: Rgba8) {
    if length <= 0.0 {
        return;
    }
    let scale = window.scale_factor();
    for (pixel, cover) in coverage_width(center, width, scale) {
        let c = Rgba8 { a: (color.a as f32 * cover).round() as u8, ..color };
        let across = px(pixel / scale);
        let width = px(1.0 / scale);
        let b = if vertical {
            Bounds::new(point(across, px(start)), size(width, px(length)))
        } else {
            Bounds::new(point(px(start), across), size(px(length), width))
        };
        window.paint_quad(fill(b, crate::hsla(c)));
    }
}

/// The device pixels a 1px line centred on `center` (logical) covers across, and how much of each.
#[cfg(test)]
fn coverage(center: f32, scale: f32) -> Vec<(f32, f32)> {
    coverage_width(center, 1.0, scale)
}

/// The device pixels a line `width` logical pixels wide centred on `center` covers across, and how much of each.
fn coverage_width(center: f32, width: f32, scale: f32) -> Vec<(f32, f32)> {
    let (lo, hi) = ((center - width / 2.0) * scale, (center + width / 2.0) * scale);
    let mut out = Vec::new();
    let mut pixel = lo.floor();
    while pixel < hi {
        let cover = (hi.min(pixel + 1.0) - lo.max(pixel)).clamp(0.0, 1.0);
        if cover > 0.0 {
            out.push((pixel, cover));
        }
        pixel += 1.0;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::coverage;

    #[test]
    fn a_line_covers_the_device_pixels_under_it() {
        // On a pixel centre at 100%: one whole pixel.
        assert_eq!(coverage(10.5, 1.0), vec![(10.0, 1.0)]);
        // On a whole coordinate: two halves.
        assert_eq!(coverage(10.0, 1.0), vec![(9.0, 0.5), (10.0, 0.5)]);
        // At 150% a line is a pixel and a half wide.
        assert_eq!(coverage(10.5, 1.5), vec![(15.0, 1.0), (16.0, 0.5)]);
        // A half pixel pen on a whole coordinate: a quarter of each neighbour.
        assert_eq!(super::coverage_width(10.0, 0.5, 1.0), vec![(9.0, 0.25), (10.0, 0.25)]);
    }
}
