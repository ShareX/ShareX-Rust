//! The clipboard (`ClipboardHelpers`).

use std::path::Path;

pub fn copy_image(image: &image::RgbaImage) -> anyhow::Result<()> {
    let mut c = arboard::Clipboard::new()?;
    c.set_image(arboard::ImageData {
        width: image.width() as usize,
        height: image.height() as usize,
        bytes: image.as_raw().into(),
    })?;
    Ok(())
}

pub fn copy_text(text: &str) -> anyhow::Result<()> {
    arboard::Clipboard::new()?.set_text(text.to_string())?;
    Ok(())
}

pub fn copy_files(paths: &[&Path]) -> anyhow::Result<()> {
    arboard::Clipboard::new()?.set().file_list(paths)?;
    Ok(())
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
