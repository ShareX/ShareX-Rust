//! The clipboard (`ClipboardHelpers`).
//!
//! One clipboard handle lives for the whole process. On Linux the copying process owns the clipboard contents and
//! serves them to other apps while its handle lives: a handle dropped right after `set` loses them, or hands them to
//! a clipboard manager that may not exist. On Wayland arboard uses the data-control protocol (wlr/ext), so Wayland
//! apps see the contents; without it they go through XWayland, which Wayland apps do not read.

use std::path::Path;
use std::sync::{Mutex, OnceLock};

fn with_clipboard<T>(f: impl FnOnce(&mut arboard::Clipboard) -> Result<T, arboard::Error>) -> anyhow::Result<T> {
    static CLIPBOARD: OnceLock<Mutex<Option<arboard::Clipboard>>> = OnceLock::new();
    let mut guard = CLIPBOARD.get_or_init(|| Mutex::new(None)).lock().unwrap_or_else(|e| e.into_inner());
    if guard.is_none() {
        *guard = Some(arboard::Clipboard::new()?);
    }
    let clipboard = guard.as_mut().expect("clipboard was just created");
    match f(clipboard) {
        Ok(v) => Ok(v),
        Err(e) => {
            // A broken connection (the display server restarted) is not retried here; the next call reconnects.
            *guard = None;
            Err(e.into())
        }
    }
}

pub fn copy_image(image: &image::RgbaImage) -> anyhow::Result<()> {
    with_clipboard(|c| {
        c.set_image(arboard::ImageData {
            width: image.width() as usize,
            height: image.height() as usize,
            bytes: image.as_raw().into(),
        })
    })
}

pub fn copy_text(text: &str) -> anyhow::Result<()> {
    with_clipboard(|c| c.set_text(text.to_string()))
}

/// `ClipboardHelpers.Clear`.
pub fn clear() -> anyhow::Result<()> {
    with_clipboard(|c| c.clear())
}

pub fn copy_files(paths: &[&Path]) -> anyhow::Result<()> {
    with_clipboard(|c| c.set().file_list(paths))
}

pub fn copy_file(path: &Path) -> anyhow::Result<()> {
    copy_files(&[path])
}

/// `CopyImageFromFile`: the image is loaded as `SkiaImageHelpers.LoadImage` does (turned by its EXIF orientation when
/// that setting is on).
pub fn copy_image_from_file(path: &Path) -> anyhow::Result<()> {
    copy_image(&sharex_imaging::load_image(path)?)
}

/// `CopyTextFromFile`.
pub fn copy_text_from_file(path: &Path) -> anyhow::Result<()> {
    copy_text(&std::fs::read_to_string(path)?)
}

/// The image formats the clipboard is read in by MIME type, best first: arboard reads only PNG, so a JPEG or WebP
/// offer needs its own read.
const IMAGE_MIME_TYPES: [&str; 3] = ["image/png", "image/jpeg", "image/webp"];

/// The MIME type to read an image from among the `offered` ones: PNG, else JPEG, else WebP; `None` when the offer has
/// no image in one of those (matched without regard to case, as MIME types are).
pub fn pick_image_mime<I, S>(offered: I) -> Option<&'static str>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let offered: Vec<String> = offered.into_iter().map(|m| m.as_ref().trim().to_ascii_lowercase()).collect();
    IMAGE_MIME_TYPES.into_iter().find(|wanted| offered.iter().any(|m| m == wanted))
}

/// The clipboard's image, read by its image MIME type where the platform's clipboard offers one arboard cannot read
/// (a JPEG or WebP beside text, with no PNG or file list). Wayland only, through the data-control protocol; `None`
/// elsewhere, without the protocol, or without such an image. It blocks while the clipboard's owner writes the data,
/// so call it through [`crate::clipboard_read::read_bounded`], off the UI thread.
pub fn read_image_by_mime() -> Option<image::RgbaImage> {
    let bytes = crate::sys::read_clipboard_image_bytes()?;
    crate::clipboard_read::decode_limited(&bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_image_mime_is_png_then_jpeg_then_webp() {
        assert_eq!(pick_image_mime(["text/plain;charset=utf-8", "image/webp", "image/jpeg", "image/png"]), Some("image/png"));
        assert_eq!(pick_image_mime(["text/plain", "image/webp", "image/jpeg"]), Some("image/jpeg"));
        assert_eq!(pick_image_mime(["UTF8_STRING", "image/webp"]), Some("image/webp"));
        assert_eq!(pick_image_mime(["IMAGE/JPEG "]), Some("image/jpeg"));
    }

    #[test]
    fn an_offer_without_those_images_has_none() {
        assert_eq!(pick_image_mime(Vec::<String>::new()), None);
        assert_eq!(pick_image_mime(["text/plain", "text/uri-list", "image/gif", "image/bmp"]), None);
    }
}
