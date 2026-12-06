//! A monitor's pixels on macOS without the pointer (#1510). xcap draws a display with `CGWindowListCreateImage` over
//! every window (`kCGWindowListOptionAll`), and the Window Server's pointer window is one of them, so the arrow was in
//! every capture whether Show cursor was on or not. This draws the windows below the pointer's window instead.
//! The pointer's window is the Window Server's window at the cursor level (`kCGCursorWindowLevel`); with none listed (or no
//! list, as over SSH) every window is drawn, as xcap does.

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
    fn an_empty_or_short_image_is_none() {
        assert!(to_rgba(&[], 0, 0, 0).is_none());
        assert!(to_rgba(&[0; 8], 2, 1, 4).is_none());
        // Fewer rows than the height: no image rather than a short one.
        assert!(to_rgba(&[0; 8], 2, 2, 8).is_none());
    }
}
