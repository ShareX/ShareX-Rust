//! Helpers shared by the tools' unit tests.

use image::{Rgba, RgbaImage};
use std::path::PathBuf;

/// A `width` x `height` image of one colour.
pub(crate) fn solid(width: u32, height: u32, color: Rgba<u8>) -> RgbaImage {
    RgbaImage::from_pixel(width, height, color)
}

/// A fresh, empty folder under the system temp dir for test `name` of `tool`, unique to this process.
pub(crate) fn temp_folder(tool: &str, name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("sharex-tools-{tool}-test-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).expect("create the test folder");
    folder
}
