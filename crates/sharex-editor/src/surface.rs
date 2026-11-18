//! GPU-side pieces of the editor canvas: the base image split into tiles, and the CPU-rendered annotation
//! layer uploaded as an image.

use gpui::{Bounds, Pixels, RenderImage, Window};
use image::RgbaImage;
use std::sync::Arc;

/// Tile size for the base image. Tiles keep each texture well under GPU limits and atlas-friendly.
pub const TILE: u32 = 2048;

pub struct ImageTile {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    pub image: Arc<RenderImage>,
}

/// Converts a straight RGBA image region to a GPUI image (BGRA).
pub fn render_image(rgba: &RgbaImage, x: u32, y: u32, w: u32, h: u32) -> Arc<RenderImage> {
    let mut data = Vec::with_capacity((w * h * 4) as usize);
    let stride = rgba.width() as usize * 4;
    let raw = rgba.as_raw();
    for row in y..y + h {
        let start = row as usize * stride + x as usize * 4;
        for px in raw[start..start + w as usize * 4].chunks_exact(4) {
            data.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
        }
    }
    let buffer = RgbaImage::from_raw(w, h, data).unwrap();
    Arc::new(RenderImage::new([image::Frame::new(buffer)]))
}

/// Splits an image into GPU tiles.
pub fn tiles(image: &RgbaImage) -> Vec<ImageTile> {
    let mut out = Vec::new();
    let mut y = 0;
    while y < image.height() {
        let h = TILE.min(image.height() - y);
        let mut x = 0;
        while x < image.width() {
            let w = TILE.min(image.width() - x);
            out.push(ImageTile { x, y, width: w, height: h, image: render_image(image, x, y, w, h) });
            x += w;
        }
        y += h;
    }
    out
}

/// A premultiplied tiny-skia pixmap to a GPUI image (straight BGRA).
pub fn pixmap_image(pixmap: &tiny_skia::Pixmap) -> Arc<RenderImage> {
    let mut data = Vec::with_capacity(pixmap.data().len());
    for p in pixmap.pixels() {
        let c = p.demultiply();
        data.extend_from_slice(&[c.blue(), c.green(), c.red(), c.alpha()]);
    }
    let buffer = RgbaImage::from_raw(pixmap.width(), pixmap.height(), data).unwrap();
    Arc::new(RenderImage::new([image::Frame::new(buffer)]))
}

/// Frees GPU memory of images that are no longer painted.
pub fn drop_images(window: &mut Window, images: impl IntoIterator<Item = Arc<RenderImage>>) {
    for image in images {
        let _ = window.drop_image(image);
    }
}

/// The annotation layer: an image covering `bounds` (window pixels).
#[derive(Clone)]
pub struct Layer {
    pub image: Arc<RenderImage>,
    pub bounds: Bounds<Pixels>,
}
