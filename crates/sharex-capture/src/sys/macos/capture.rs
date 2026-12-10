//! A monitor's pixels on macOS without the pointer (#1510). xcap draws a display with `CGWindowListCreateImage` over
//! every window (`kCGWindowListOptionAll`), and the Window Server's pointer window is one of them, so the arrow was in
//! every capture whether Show cursor was on or not. This draws the windows below the pointer's window instead.
//! The pointer's window is the Window Server's window at the cursor level (`kCGCursorWindowLevel`); with none listed (or no
//! list, as over SSH) every window is drawn, as xcap does.
//!
//! A window's own pixels (#1789, #1794): the Window Server keeps each window's image, so a window is drawn alone, with
//! nothing that covers it, its rounded corners transparent and, when asked, its shadow.

use crate::PixelRect;
use image::RgbaImage;

/// The display `display_id` (xcap's monitor id) as an upright RGBA image at the display's pixel size, without the
/// pointer. `None` when the image can't be made, so the caller can fall back to xcap's.
///
/// `CGWindowListCreateImage` is deprecated in favour of ScreenCaptureKit; xcap's capture uses it too, and the move to
/// ScreenCaptureKit is planned (`sys/macos/mod.rs`).
#[cfg(target_os = "macos")]
#[allow(deprecated)]
pub(crate) fn display_image(display_id: u32) -> Option<RgbaImage> {
    use crate::sys::macos_windows::{list, pointer_window};
    use objc2_core_graphics::{CGDataProvider, CGDisplayBounds, CGImage, CGWindowImageOption, CGWindowListCreateImage, CGWindowListOption};

    let rect = CGDisplayBounds(display_id);
    // Everything below the pointer's window; with no pointer window listed (or no list, as over SSH), xcap's own
    // options: every window.
    let pointer = list().and_then(|rows| pointer_window(&rows));
    let (option, below) = match pointer {
        Some(id) => (CGWindowListOption::OptionOnScreenBelowWindow, id),
        None => (CGWindowListOption::OptionAll, 0),
    };
    let cg_image = CGWindowListCreateImage(rect, option, below, CGWindowImageOption::Default);
    let (width, height) = (CGImage::width(cg_image.as_deref()), CGImage::height(cg_image.as_deref()));
    let provider = CGImage::data_provider(cg_image.as_deref());
    let data = CGDataProvider::data(provider.as_deref())?.to_vec();
    let bytes_per_row = CGImage::bytes_per_row(cg_image.as_deref());
    to_rgba(&data, width, height, bytes_per_row)
}

/// The window `window_id` (a `CGWindowID`) with its sheets, popovers and menus ([`window_with_attached`]) and nothing
/// else, as it shows in `rect` (desktop pixels, `scale` per point), at that size with straight alpha. With `shadow`
/// the window's shadow is drawn around it, else only the window. `None` when the image can't be made: the window is
/// gone, or Screen Recording isn't allowed (the Window Server then gives only the desktop's own windows, so no image of
/// this window).
///
/// [`window_with_attached`]: crate::sys::macos_windows::window_with_attached
#[cfg(target_os = "macos")]
#[allow(deprecated)]
pub(crate) fn window_image(window_id: u32, rect: PixelRect, scale: f32, shadow: bool) -> Option<RgbaImage> {
    use crate::sys::macos_windows::{list, window_with_attached};
    use objc2_core_foundation::{CFArray, CGPoint, CGRect, CGSize};
    use objc2_core_graphics::{CGDataProvider, CGImage, CGImageAlphaInfo, CGWindowImageOption, CGWindowListCreateImageFromArray};

    if rect.width == 0 || rect.height == 0 {
        return None;
    }
    let rows = list()?;
    // Not on screen: nothing of it to draw (and without Screen Recording no app window is listed).
    if !rows.iter().any(|r| r.id == window_id) {
        return None;
    }
    let ids = window_with_attached(&rows, window_id);
    let mut values: Vec<*const std::ffi::c_void> = ids.iter().map(|&id| id as usize as *const std::ffi::c_void).collect();
    // SAFETY: the window list function takes an array of `CGWindowID`s stored as the values themselves, so no
    // callbacks; `values` outlives the call that copies them.
    let array = unsafe { CFArray::new(None, values.as_mut_ptr(), values.len() as isize, std::ptr::null()) }?;
    let (x, y, w, h) = to_points(rect, scale);
    let bounds = CGRect { origin: CGPoint { x, y }, size: CGSize { width: w, height: h } };
    let mut option = CGWindowImageOption::BestResolution;
    if !shadow {
        option |= CGWindowImageOption::BoundsIgnoreFraming;
    }
    // SAFETY: `array` holds window ids, as the function expects.
    let cg_image = unsafe { CGWindowListCreateImageFromArray(bounds, &array, option) }?;
    let (width, height) = (CGImage::width(Some(&cg_image)), CGImage::height(Some(&cg_image)));
    let provider = CGImage::data_provider(Some(&cg_image));
    let data = CGDataProvider::data(provider.as_deref())?.to_vec();
    let mut image = to_rgba(&data, width, height, CGImage::bytes_per_row(Some(&cg_image)))?;
    let alpha = CGImage::alpha_info(Some(&cg_image));
    if alpha == CGImageAlphaInfo::PremultipliedFirst || alpha == CGImageAlphaInfo::PremultipliedLast {
        unpremultiply(&mut image);
    }
    if image.dimensions() != (rect.width, rect.height) {
        // A window on a monitor of a lower scale than the largest comes at that monitor's resolution.
        image = image::imageops::resize(&image, rect.width, rect.height, image::imageops::FilterType::Triangle);
    }
    Some(image)
}

/// How far a window's shadow may reach past its bounds, in points: estimated, not measured (an active window's
/// shadow, the largest, is blurred over a few tens of points and offset downwards). Too much costs only transparent
/// pixels, which [`crate::transparent::auto_crop`] cuts away; too little cuts the shadow off straight.
const SHADOW_MARGIN_POINTS: f32 = 64.0;

/// [`SHADOW_MARGIN_POINTS`] in desktop pixels at `scale`, the space a capture with the shadow takes around the window.
pub(crate) fn shadow_margin(scale: f32) -> i32 {
    let scale = if scale.is_finite() && scale > 0.0 { scale } else { 1.0 };
    (SHADOW_MARGIN_POINTS * scale).ceil() as i32
}

/// A rectangle in desktop pixels as global points `(x, y, width, height)`: desktop pixels are points times the largest
/// monitor scale on macOS.
fn to_points(rect: PixelRect, scale: f32) -> (f64, f64, f64, f64) {
    let scale = if scale.is_finite() && scale > 0.0 { f64::from(scale) } else { 1.0 };
    (f64::from(rect.x) / scale, f64::from(rect.y) / scale, f64::from(rect.width) / scale, f64::from(rect.height) / scale)
}

/// Premultiplied colours (the Window Server's) to straight ones, rounded to the nearest; transparent pixels become
/// transparent black.
fn unpremultiply(image: &mut RgbaImage) {
    for p in image.pixels_mut() {
        let a = u32::from(p[3]);
        match a {
            255 => {}
            0 => p.0 = [0; 4],
            _ => {
                for c in &mut p.0[..3] {
                    *c = ((u32::from(*c) * 255 + a / 2) / a).min(255) as u8;
                }
            }
        }
    }
}

/// BGRA rows of `bytes_per_row` bytes (the Window Server may pad them) as RGBA of `width` x `height`.
fn to_rgba(data: &[u8], width: usize, height: usize, bytes_per_row: usize) -> Option<RgbaImage> {
    if width == 0 || height == 0 || bytes_per_row < width * 4 || data.len() < bytes_per_row * (height - 1) + width * 4 {
        return None;
    }
    let mut buffer = Vec::with_capacity(width * height * 4);
    for row in data.chunks(bytes_per_row).take(height) {
        buffer.extend_from_slice(&row[..width * 4]);
    }
    for bgra in buffer.as_chunks_mut::<4>().0 {
        bgra.swap(0, 2);
    }
    RgbaImage::from_raw(width as u32, height as u32, buffer)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn padded_bgra_rows_become_rgba() {
        // 2x2 pixels, rows padded to 12 bytes; the last row may end without its padding.
        let data = [
            1, 2, 3, 255, 4, 5, 6, 255, 0, 0, 0, 0, //
            7, 8, 9, 255, 10, 11, 12, 255,
        ];
        let image = to_rgba(&data, 2, 2, 12).unwrap();
        assert_eq!(image.as_raw(), &[3, 2, 1, 255, 6, 5, 4, 255, 9, 8, 7, 255, 12, 11, 10, 255]);
    }

    #[test]
    fn premultiplied_colours_become_straight() {
        let mut image = RgbaImage::from_raw(4, 1, vec![10, 20, 30, 255, 64, 32, 0, 128, 5, 5, 5, 0, 255, 255, 255, 1]).unwrap();
        unpremultiply(&mut image);
        // Opaque stays; half covered doubles (64 * 255 / 128 = 127.5, rounded up); transparent is transparent black; a
        // colour over its alpha (noise from rounding) is kept at white.
        assert_eq!(image.as_raw(), &[10, 20, 30, 255, 128, 64, 0, 128, 0, 0, 0, 0, 255, 255, 255, 1]);
    }

    #[test]
    fn the_shadow_margin_is_in_desktop_pixels() {
        assert_eq!(shadow_margin(2.0), (SHADOW_MARGIN_POINTS * 2.0) as i32);
        assert_eq!(shadow_margin(f32::NAN), SHADOW_MARGIN_POINTS as i32);
    }

    #[test]
    fn desktop_pixels_are_points_times_the_scale() {
        assert_eq!(to_points(PixelRect { x: 400, y: 200, width: 1206, height: 1010 }, 2.0), (200.0, 100.0, 603.0, 505.0));
        // A monitor left of the main display, and a scale that can't be used.
        assert_eq!(to_points(PixelRect { x: -300, y: 0, width: 30, height: 15 }, 1.5), (-200.0, 0.0, 20.0, 10.0));
        assert_eq!(to_points(PixelRect { x: 10, y: 20, width: 30, height: 40 }, 0.0), (10.0, 20.0, 30.0, 40.0));
    }

    #[test]
    fn an_empty_or_short_image_is_none() {
        assert!(to_rgba(&[], 0, 0, 0).is_none());
        assert!(to_rgba(&[0; 8], 2, 1, 4).is_none());
        // Fewer rows than the height: no image rather than a short one.
        assert!(to_rgba(&[0; 8], 2, 2, 8).is_none());
    }
}
