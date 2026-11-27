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

/// `CopyImageFromFile`.
pub fn copy_image_from_file(path: &Path) -> anyhow::Result<()> {
    copy_image(&image::open(path)?.to_rgba8())
}

/// `CopyTextFromFile`.
pub fn copy_text_from_file(path: &Path) -> anyhow::Result<()> {
    copy_text(&std::fs::read_to_string(path)?)
}
