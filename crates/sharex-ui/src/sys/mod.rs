//! Platform code for the UI layer (R003 §6 rule 4).

#[cfg(windows)]
mod windows;
#[cfg(windows)]
mod windows_thumbnail;
#[cfg(windows)]
mod windows_drag;

/// Whether GPUI itself hands a drag that leaves the window to the system as a file drag, copy only
/// ([`crate::file_drag::native_source`]): on macOS (`NSDraggingSession`). GPUI also does it on Wayland, but offers the
/// move action there too, which the C# app never does; X11 has none.
pub(crate) const GPUI_FILE_DRAG: bool = cfg!(target_os = "macos");

/// The system's drag rectangle in pixels, as Avalonia's `GetTapSize(PointerType.Mouse)` gives it: `SM_CXDRAG` and
/// `SM_CYDRAG` on Windows, 4 x 4 elsewhere.
pub(crate) fn drag_rectangle() -> (f32, f32) {
    #[cfg(windows)]
    {
        windows_drag::drag_rectangle()
    }
    #[cfg(not(windows))]
    {
        (4.0, 4.0)
    }
}

/// Starts dragging `files` out of `window` (copy only). Windows has ShareX's own drag; elsewhere this does nothing.
pub(crate) fn start_file_drag(window: &gpui::Window, cx: &mut gpui::App, files: Vec<std::path::PathBuf>) {
    #[cfg(windows)]
    {
        windows_drag::start_file_drag(window, cx, files);
    }
    #[cfg(not(windows))]
    {
        let _ = (window, cx);
        log::debug!("dragging {} file(s) out of a window is not supported on this system", files.len());
    }
}

/// The window a drag that [`start_file_drag`] began is coming from, while it lasts.
pub(crate) fn file_drag_source() -> Option<gpui::WindowId> {
    #[cfg(windows)]
    {
        windows_drag::file_drag_source()
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// The system's thumbnail of a file, asked for at `width` x `height` pixels, keeping its aspect ratio
/// (`NativeMethods.GetFileThumbnail`). The shell may return it larger than asked (a portrait video asked for at
/// 200 x 150 comes back 113 x 200), so fit the result to the box, as `CreatePreview` does after it. On Windows this is the shell's thumbnail, the picture Explorer shows for the
/// file, or the file type's icon when it has none; its transparent parts come out black, as `FromHBitmap` makes it
/// opaque. macOS, X11 and Wayland have none (the C# call is Windows-only), so this is `None` there.
///
/// It blocks while the shell makes the thumbnail, which for a video it has not seen before means reading the file:
/// call it off the UI thread.
pub fn file_thumbnail(path: &std::path::Path, width: u32, height: u32) -> Option<image::RgbaImage> {
    #[cfg(windows)]
    {
        windows_thumbnail::file_thumbnail(path, width, height)
    }
    #[cfg(not(windows))]
    {
        let _ = (path, width, height);
        None
    }
}

/// Top-down 32-bit BGRA pixels as an opaque RGBA image: `WindowsImageInterop.FromHBitmap` without `preserveAlpha`
/// keeps the colour channels as they are and sets every alpha to 255.
#[cfg_attr(not(windows), allow(dead_code))]
fn opaque_rgba(mut bgra: Vec<u8>, width: u32, height: u32) -> Option<image::RgbaImage> {
    if bgra.len() as u64 != width as u64 * height as u64 * 4 {
        return None;
    }
    for px in bgra.chunks_exact_mut(4) {
        px.swap(0, 2);
        px[3] = 255;
    }
    image::RgbaImage::from_raw(width, height, bgra)
}

/// The GPUI application. On Windows its platform draws ShareX's crosshair and hand cursors
/// ([`crate::cursor::CustomCursor`]) where views ask for `CursorStyle::Crosshair`, `OpenHand` or `ClosedHand`: GPUI
/// draws the system cross there and the arrow for both hands. macOS, X11 and Wayland keep GPUI's themed cursors of
/// those names; GPUI has no custom cursor images there.
pub fn application() -> gpui::Application {
    #[cfg(windows)]
    {
        windows::application()
    }
    #[cfg(not(windows))]
    {
        gpui::application()
    }
}

/// The system crosshair (`StandardCursorType.Cross`), for the views that do not use ShareX's: the Ruler and the
/// Inspect window picker.
pub fn system_crosshair() -> gpui::CursorStyle {
    #[cfg(windows)]
    {
        windows::SYSTEM_CROSSHAIR
    }
    #[cfg(not(windows))]
    {
        gpui::CursorStyle::Crosshair
    }
}

/// The four-way move cursor (`StandardCursorType.SizeAll`) of the toolbar drag handles. GPUI cannot name it; outside
/// Windows the open hand stands in for it.
pub fn size_all() -> gpui::CursorStyle {
    #[cfg(windows)]
    {
        windows::SIZE_ALL
    }
    #[cfg(not(windows))]
    {
        gpui::CursorStyle::OpenHand
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bgra_becomes_opaque_rgba() {
        // A transparent pixel with no colour turns black, as `SetOpaque` makes it.
        let image = opaque_rgba(vec![10, 20, 30, 128, 0, 0, 0, 0], 2, 1).unwrap();
        assert_eq!(image.get_pixel(0, 0).0, [30, 20, 10, 255]);
        assert_eq!(image.get_pixel(1, 0).0, [0, 0, 0, 255]);
    }

    #[test]
    fn bgra_of_the_wrong_length_is_rejected() {
        assert!(opaque_rgba(vec![0; 7], 2, 1).is_none());
        assert!(opaque_rgba(vec![0; 8], 2, 2).is_none());
    }

    #[test]
    fn no_thumbnail_for_an_empty_size_or_a_missing_file() {
        let dir = std::env::temp_dir().join("sharex-ui-no-such-thumbnail.mp4");
        assert!(file_thumbnail(&dir, 0, 100).is_none());
        assert!(file_thumbnail(&dir, 100, 0).is_none());
        assert!(file_thumbnail(&dir, 100, 100).is_none());
    }

    /// Measures the shell call on the file in `SHAREX_THUMBNAIL_FILE` (`cargo test -p sharex-ui -- --ignored
    /// --nocapture shell_thumbnail_timing`).
    #[test]
    #[ignore]
    fn shell_thumbnail_timing() {
        let path = std::path::PathBuf::from(std::env::var("SHAREX_THUMBNAIL_FILE").expect("SHAREX_THUMBNAIL_FILE"));
        for run in 0..3 {
            let start = std::time::Instant::now();
            let image = file_thumbnail(&path, 200, 150);
            println!("run {run}: {:?} in {:?}", image.as_ref().map(|i| i.dimensions()), start.elapsed());
        }
    }
}
