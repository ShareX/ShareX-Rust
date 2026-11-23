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
    let mut data = vec![0u8; (w * h * 4) as usize];
    let stride = rgba.width() as usize * 4;
    let raw = rgba.as_raw();
    let row_len = w as usize * 4;
    for (row, out) in (y..y + h).zip(data.chunks_exact_mut(row_len)) {
        let start = row as usize * stride + x as usize * 4;
        for (src, dst) in raw[start..start + row_len].chunks_exact(4).zip(out.chunks_exact_mut(4)) {
            dst.copy_from_slice(&[src[2], src[1], src[0], src[3]]);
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
    pixmap_region_image(pixmap, PixelRect { x: 0, y: 0, width: pixmap.width(), height: pixmap.height() })
}

/// A rectangle of pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PixelRect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// The smallest rectangle holding every pixel of `pixmap` that is not fully transparent, if any. An annotation layer
/// is mostly empty, so only this part is converted and uploaded.
pub fn content_rect(pixmap: &tiny_skia::Pixmap) -> Option<PixelRect> {
    let (w, h) = (pixmap.width() as usize, pixmap.height() as usize);
    let data = pixmap.data();
    let row = |y: usize| &data[y * w * 4..(y + 1) * w * 4];
    let opaque = |px: &[u8]| px[3] != 0;
    let top = (0..h).find(|&y| row(y).chunks_exact(4).any(opaque))?;
    let bottom = (top..h).rev().find(|&y| row(y).chunks_exact(4).any(opaque))?;
    let first = row(top);
    let mut left = first.chunks_exact(4).position(opaque)?;
    let mut right = first.chunks_exact(4).rposition(opaque)?;
    // Each further row only needs to look left of `left` and right of `right`.
    for y in top + 1..=bottom {
        let r = row(y);
        if let Some(l) = r[..left * 4].chunks_exact(4).position(opaque) {
            left = l;
        }
        if let Some(rr) = r[(right + 1) * 4..].chunks_exact(4).rposition(opaque) {
            right += 1 + rr;
        }
    }
    Some(PixelRect { x: left as u32, y: top as u32, width: (right - left + 1) as u32, height: (bottom - top + 1) as u32 })
}

/// Part of a premultiplied pixmap to a GPUI image (straight BGRA). Transparent and opaque pixels skip the division.
pub fn pixmap_region_image(pixmap: &tiny_skia::Pixmap, r: PixelRect) -> Arc<RenderImage> {
    let (w, h) = (r.width.max(1), r.height.max(1));
    let mut data = vec![0u8; (w * h * 4) as usize];
    let stride = pixmap.width() as usize * 4;
    let src = pixmap.data();
    for (y, out) in (r.y..r.y + h).zip(data.chunks_exact_mut(w as usize * 4)) {
        let start = y as usize * stride + r.x as usize * 4;
        for (p, d) in src[start..start + w as usize * 4].chunks_exact(4).zip(out.chunks_exact_mut(4)) {
            match p[3] {
                0 => {}
                255 => d.copy_from_slice(&[p[2], p[1], p[0], 255]),
                a => {
                    let un = |c: u8| ((c as u32 * 255 + a as u32 / 2) / a as u32).min(255) as u8;
                    d.copy_from_slice(&[un(p[2]), un(p[1]), un(p[0]), a]);
                }
            }
        }
    }
    let buffer = RgbaImage::from_raw(w, h, data).unwrap();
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_rect_finds_the_drawn_pixels() {
        let mut p = tiny_skia::Pixmap::new(50, 40).unwrap();
        assert_eq!(content_rect(&p), None);
        let mut paint = tiny_skia::Paint::default();
        paint.set_color_rgba8(255, 0, 0, 255);
        p.fill_rect(tiny_skia::Rect::from_xywh(10.0, 5.0, 3.0, 2.0).unwrap(), &paint, tiny_skia::Transform::identity(), None);
        p.fill_rect(tiny_skia::Rect::from_xywh(30.0, 20.0, 4.0, 4.0).unwrap(), &paint, tiny_skia::Transform::identity(), None);
        assert_eq!(content_rect(&p), Some(PixelRect { x: 10, y: 5, width: 24, height: 19 }));
        // A pixel in the first column.
        p.fill_rect(tiny_skia::Rect::from_xywh(0.0, 39.0, 1.0, 1.0).unwrap(), &paint, tiny_skia::Transform::identity(), None);
        assert_eq!(content_rect(&p), Some(PixelRect { x: 0, y: 5, width: 34, height: 35 }));
    }

    #[test]
    fn region_image_unpremultiplies() {
        let mut p = tiny_skia::Pixmap::new(2, 1).unwrap();
        p.pixels_mut()[1] = tiny_skia::PremultipliedColorU8::from_rgba(64, 32, 0, 128).unwrap();
        let img = pixmap_region_image(&p, PixelRect { x: 1, y: 0, width: 1, height: 1 });
        let bytes = img.as_bytes(0).unwrap();
        assert_eq!(bytes, &[0, 64, 128, 128]);
    }
}
