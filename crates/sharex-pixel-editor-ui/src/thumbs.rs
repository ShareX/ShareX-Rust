//! Small pictures of pixel buffers (tiles, layer thumbnails) as GPU images with crisp pixels: scaled nearest to the
//! device size they are drawn at, made once per buffer, size and sprite version, and dropped from the GPU when a frame
//! no longer draws them (GPUI keeps a drawn image until `drop_image`).

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use gpui::{RenderImage, Window};
use sharex_pixel_editor::PixelBuffer;

/// A cache key from the values a picture depends on.
pub(crate) fn key_of(value: &impl std::hash::Hash) -> u64 {
    use std::hash::Hasher;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    value.hash(&mut h);
    h.finish()
}

/// A picture: the buffer, its device size, and the sprite's version (a buffer can change in place).
type Key = (usize, i32, i32, u64);

#[derive(Default)]
pub(crate) struct Thumbs {
    images: HashMap<Key, Arc<RenderImage>>,
    used: HashSet<Key>,
}

impl Thumbs {
    /// `buffer` drawn `width` by `height` (logical) at `scale` device pixels per logical one.
    pub(crate) fn get(&mut self, buffer: &Arc<PixelBuffer>, width: f32, height: f32, scale: f32, version: u64) -> Option<Arc<RenderImage>> {
        let (dw, dh) = (((width * scale).round() as i32).max(1), ((height * scale).round() as i32).max(1));
        let key = (Arc::as_ptr(buffer) as usize, dw, dh, version);
        self.used.insert(key);
        if let Some(image) = self.images.get(&key) {
            return Some(image.clone());
        }
        let scaled = buffer.scale_nearest(dw, dh);
        let mut bgra = Vec::with_capacity((dw * dh * 4) as usize);
        for &p in scaled.pixels() {
            bgra.extend_from_slice(&[p as u8, (p >> 8) as u8, (p >> 16) as u8, (p >> 24) as u8]);
        }
        let image = Arc::new(RenderImage::new([image::Frame::new(image::RgbaImage::from_raw(dw as u32, dh as u32, bgra)?)]));
        self.images.insert(key, image.clone());
        Some(image)
    }

    /// Drops the pictures this frame didn't use.
    pub(crate) fn end_frame(&mut self, window: &mut Window) {
        let used = std::mem::take(&mut self.used);
        self.images.retain(|key, image| {
            let keep = used.contains(key);
            if !keep {
                let _ = window.drop_image(image.clone());
            }
            keep
        });
    }
}
