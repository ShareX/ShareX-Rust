//! The mouse cursor as an image on macOS (#1570), for Show cursor. Display capture leaves the pointer's window out
//! (#1510), so the cursor is drawn into the capture where Show cursor is on: the system's current cursor
//! (`NSCursor.currentSystemCursor`, the cursor on screen whichever app set it) rendered at desktop pixels (global
//! points times the largest monitor scale, as [`crate::cursor_position`] and the monitors are), placed so its hotspot is
//! on the pointer.
//!
//! The conversions are plain arithmetic and are built for the tests on every system.

use image::RgbaImage;

/// The size in desktop pixels of an image `points` big (the cursor's size in points, which a 2x cursor has half the
/// pixels of) at `scale` desktop pixels per point; at least one pixel each way. `None` for a size that isn't positive
/// and finite.
fn desktop_size(points: (f64, f64), scale: f32) -> Option<(u32, u32)> {
    let scale = f64::from(scale.max(0.1));
    let (w, h) = (points.0 * scale, points.1 * scale);
    // Cursors are a few dozen points; anything bigger than this is not one.
    const LARGEST: f64 = 1024.0;
    if !(w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0 && w <= LARGEST && h <= LARGEST) {
        return None;
    }
    Some(((w.round() as u32).max(1), (h.round() as u32).max(1)))
}

/// The desktop pixel the cursor image's top left goes to: the pointer (desktop pixels) less the hotspot, which is in
/// points from the image's top left, at `scale` desktop pixels per point.
fn top_left(pointer: (i32, i32), hotspot: (f64, f64), scale: f32) -> (i32, i32) {
    let scale = f64::from(scale.max(0.1));
    (pointer.0 - (hotspot.0 * scale).round() as i32, pointer.1 - (hotspot.1 * scale).round() as i32)
}

/// RGBA with alpha already multiplied into the colour, as a bitmap context holds it, as the straight RGBA that
/// [`RgbaImage`] and the overlay drawing use: a colour is divided by its alpha again (and an alpha of 0 is clear).
fn unpremultiplied(width: u32, height: u32, premultiplied: &[u8]) -> Option<RgbaImage> {
    let mut pixels = premultiplied.to_vec();
    for p in pixels.as_chunks_mut::<4>().0 {
        let a = u32::from(p[3]);
        if a == 0 {
            p.fill(0);
        } else if a < 255 {
            for c in &mut p[..3] {
                *c = ((u32::from(*c) * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
    RgbaImage::from_raw(width, height, pixels)
}

/// The cursor on screen as an image of desktop pixels and the desktop pixel its top left goes to. `None` when the
/// system has no current cursor to give (`currentSystemCursor` is nil, as off a graphical session), the pointer can't
/// be read, or the image can't be made.
///
/// `currentSystemCursor` is deprecated (Apple says it may answer nil in a future macOS, and points to ScreenCaptureKit's
/// `showsCursor`); capture here is xcap's, which has no cursor of its own, so it is what there is until ScreenCaptureKit
/// is the backend (`sys/macos/mod.rs`).
#[cfg(target_os = "macos")]
#[allow(deprecated)]
pub(crate) fn cursor_image() -> Option<(RgbaImage, (i32, i32))> {
    use objc2_app_kit::NSCursor;
    use objc2_core_foundation::{CFRetained, CGPoint, CGRect, CGSize};
    use objc2_core_graphics::{CGColorSpace, CGContext, CGInterpolationQuality};
    use std::ffi::c_void;
    use std::ptr::NonNull;

    unsafe extern "C-unwind" {
        // Not in objc2-core-graphics 0.3.2's generated bindings; CoreGraphics is linked by it.
        fn CGBitmapContextCreate(
            data: *mut c_void,
            width: usize,
            height: usize,
            bits_per_component: usize,
            bytes_per_row: usize,
            space: Option<&CGColorSpace>,
            bitmap_info: u32,
        ) -> Option<NonNull<CGContext>>;
    }
    /// `kCGImageAlphaPremultipliedLast`: R, G, B, A in memory, colour multiplied by alpha.
    const PREMULTIPLIED_LAST: u32 = 1;

    let pointer = crate::cursor_position()?;
    let cursor = NSCursor::currentSystemCursor()?;
    let image = cursor.image();
    let (points, hotspot) = (image.size(), cursor.hotSpot());
    let scale = crate::max_monitor_scale();
    let (width, height) = desktop_size((points.width, points.height), scale)?;
    // SAFETY: `CGImageForProposedRect:context:hints:` takes a null rectangle, context and hints (the image's own size,
    // no context, no hints) and answers a `CGImage` or nil.
    let cg_image = unsafe { image.CGImageForProposedRect_context_hints(std::ptr::null_mut(), None, None) }?;
    let space = CGColorSpace::new_device_rgb()?;
    let (w, h) = (width as usize, height as usize);
    let mut buffer = vec![0u8; w * h * 4];
    // SAFETY: the context draws into `buffer`, `w * h * 4` bytes of `w` pixels of 4 bytes a row, which outlives it (it is
    // released before `buffer` is read); the colour space and the bitmap info are a valid pair (8 bits RGBA).
    let context = unsafe { CGBitmapContextCreate(buffer.as_mut_ptr().cast(), w, h, 8, w * 4, Some(&space), PREMULTIPLIED_LAST) }?;
    // SAFETY: `CGBitmapContextCreate` returns a +1 retained context, which `CFRetained` releases.
    let context = unsafe { CFRetained::from_raw(context) };
    CGContext::set_interpolation_quality(Some(&context), CGInterpolationQuality::High);
    CGContext::draw_image(
        Some(&context),
        CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(w as f64, h as f64)),
        Some(&cg_image),
    );
    drop(context);
    let image = unpremultiplied(width, height, &buffer)?;
    Some((image, top_left(pointer, (hotspot.x, hotspot.y), scale)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 2x arrow of 32 x 32 pixels is 16 x 16 points, and on a Mac whose largest monitor is 2x it is 32 x 32 desktop
    /// pixels; on a 1x only Mac, 16 x 16.
    #[test]
    fn the_cursor_is_its_size_in_points_at_the_desktop_scale() {
        assert_eq!(desktop_size((16.0, 16.0), 2.0), Some((32, 32)));
        assert_eq!(desktop_size((16.0, 16.0), 1.0), Some((16, 16)));
        assert_eq!(desktop_size((11.0, 19.0), 1.5), Some((17, 29)));
        assert_eq!(desktop_size((0.2, 0.2), 1.0), Some((1, 1)));
    }

    #[test]
    fn a_size_that_is_not_a_cursor_gives_none() {
        assert_eq!(desktop_size((0.0, 16.0), 2.0), None);
        assert_eq!(desktop_size((16.0, -1.0), 2.0), None);
        assert_eq!(desktop_size((f64::NAN, 16.0), 2.0), None);
        assert_eq!(desktop_size((f64::INFINITY, 16.0), 2.0), None);
        assert_eq!(desktop_size((4000.0, 16.0), 2.0), None);
    }

    /// The hotspot is in points from the image's top left: the arrow's tip at (1, 1) points on a 2x desktop is 2 pixels
    /// from the corner, and the I-beam's at (4, 8) is 8 and 16.
    #[test]
    fn the_hotspot_is_scaled_to_desktop_pixels_and_put_on_the_pointer() {
        assert_eq!(top_left((100, 50), (1.0, 1.0), 2.0), (98, 48));
        assert_eq!(top_left((100, 50), (4.0, 8.0), 2.0), (92, 34));
        assert_eq!(top_left((100, 50), (4.0, 8.0), 1.0), (96, 42));
        // A pointer on a monitor left of the main one has negative coordinates; a hotspot of 0 leaves it where it is.
        assert_eq!(top_left((-30, 10), (0.0, 0.0), 2.0), (-30, 10));
        assert_eq!(top_left((-30, 10), (1.0, 1.0), 2.0), (-32, 8));
        // A fractional hotspot rounds to the nearest pixel.
        assert_eq!(top_left((100, 50), (1.25, 1.25), 2.0), (97, 47));
    }

    /// A bitmap context holds colour multiplied by alpha; the cursor is drawn over the capture as straight RGBA.
    #[test]
    fn premultiplied_pixels_are_made_straight() {
        // Opaque white, half transparent black-edged white (255 * 128 / 255 = 128), a quarter-alpha red, and clear.
        let premultiplied = [255, 255, 255, 255, 128, 128, 128, 128, 64, 0, 0, 64, 7, 7, 7, 0];
        let image = unpremultiplied(4, 1, &premultiplied).unwrap();
        assert_eq!(image.get_pixel(0, 0).0, [255, 255, 255, 255]);
        assert_eq!(image.get_pixel(1, 0).0, [255, 255, 255, 128]);
        assert_eq!(image.get_pixel(2, 0).0, [255, 0, 0, 64]);
        // A pixel with no alpha is clear whatever its colour was.
        assert_eq!(image.get_pixel(3, 0).0, [0, 0, 0, 0]);
    }

    #[test]
    fn a_buffer_of_the_wrong_size_gives_none() {
        assert!(unpremultiplied(2, 2, &[0; 12]).is_none());
    }

    /// The system's own cursor, where there is one: nothing off a graphical session, and when there is, an image of
    /// at least a pixel with its top left near the pointer. (Skipped on any other system, where nothing is built.)
    #[cfg(target_os = "macos")]
    #[test]
    fn the_system_cursor_is_read_or_there_is_none() {
        if let Some((image, (x, y))) = cursor_image() {
            assert!(image.width() >= 1 && image.height() >= 1);
            let (px, py) = crate::cursor_position().unwrap();
            assert!((px - x).abs() < 256 && (py - y).abs() < 256);
        }
    }
}
