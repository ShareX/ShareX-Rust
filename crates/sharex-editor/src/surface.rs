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
    let mut data = vec![0u8; w as usize * h as usize * 4];
    to_bgra_rows(rgba, x, y, w, &mut data);
    bgra_image(w, h, data)
}

fn bgra_image(w: u32, h: u32, data: Vec<u8>) -> Arc<RenderImage> {
    let buffer = RgbaImage::from_raw(w, h, data).unwrap();
    Arc::new(RenderImage::new([image::Frame::new(buffer)]))
}

/// Writes the BGRA pixels of the `w` pixels wide rectangle of `rgba` whose top-left is `(x, y)` into `out`, as many
/// rows as `out` holds.
fn to_bgra_rows(rgba: &RgbaImage, x: u32, y: u32, w: u32, out: &mut [u8]) {
    if w == 0 || out.is_empty() {
        return;
    }
    let stride = rgba.width() as usize * 4;
    let raw = rgba.as_raw();
    let row_len = w as usize * 4;
    for (row, out) in (y as usize..).zip(out.chunks_exact_mut(row_len)) {
        let start = row * stride + x as usize * 4;
        for (src, dst) in raw[start..start + row_len].chunks_exact(4).zip(out.chunks_exact_mut(4)) {
            dst[0] = src[2];
            dst[1] = src[1];
            dst[2] = src[0];
            dst[3] = src[3];
        }
    }
}

/// Rows converted by one piece of work in [`tiles`].
const BAND_ROWS: u32 = 128;

/// Splits an image into GPU tiles. The conversion to BGRA runs in bands of rows on several threads.
pub fn tiles(image: &RgbaImage) -> Vec<ImageTile> {
    tiles_of(image, TILE)
}

fn tiles_of(image: &RgbaImage, tile: u32) -> Vec<ImageTile> {
    let mut rects = Vec::new();
    let mut y = 0;
    while y < image.height() {
        let h = tile.min(image.height() - y);
        let mut x = 0;
        while x < image.width() {
            let w = tile.min(image.width() - x);
            rects.push((x, y, w, h));
            x += w;
        }
        y += h;
    }
    let mut buffers: Vec<Vec<u8>> = rects.iter().map(|&(_, _, w, h)| vec![0u8; w as usize * h as usize * 4]).collect();
    // Every band of every tile is one piece of work: (source x, source y, width, the band's bytes).
    let mut work: Vec<(u32, u32, u32, &mut [u8])> = Vec::new();
    for (&(x, y, w, _), buffer) in rects.iter().zip(buffers.iter_mut()) {
        for (i, band) in buffer.chunks_mut(w as usize * 4 * BAND_ROWS as usize).enumerate() {
            work.push((x, y + i as u32 * BAND_ROWS, w, band));
        }
    }
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).clamp(1, 8).min(work.len().max(1));
    if threads <= 1 {
        for (x, y, w, band) in work {
            to_bgra_rows(image, x, y, w, band);
        }
    } else {
        let per_thread = work.len().div_ceil(threads);
        std::thread::scope(|s| {
            for chunk in work.chunks_mut(per_thread) {
                s.spawn(move || {
                    for (x, y, w, band) in chunk.iter_mut() {
                        to_bgra_rows(image, *x, *y, *w, band);
                    }
                });
            }
        });
    }
    rects.into_iter().zip(buffers).map(|((x, y, w, h), data)| ImageTile { x, y, width: w, height: h, image: bgra_image(w, h, data) }).collect()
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

/// Part of a premultiplied pixmap to a GPUI image (straight BGRA), in bands of rows on the render thread pool.
/// Transparent and opaque pixels are copied; the others are divided by their alpha through a table, as a spotlight's
/// layer is all half-transparent (a 1920 x 1080 one took 4.4 ms dividing).
pub fn pixmap_region_image(pixmap: &tiny_skia::Pixmap, r: PixelRect) -> Arc<RenderImage> {
    let (w, h) = (r.width.max(1) as usize, r.height.max(1) as usize);
    let mut data = vec![0u8; w * h * 4];
    let stride = pixmap.width() as usize * 4;
    let src = pixmap.data();
    let table = unpremultiply_table();
    sharex_render::effects::par_bands(&mut data, w * 4, h, w * h, |first, rows| {
        for (y, out) in (r.y as usize + first..).zip(rows.chunks_exact_mut(w * 4)) {
            let start = y * stride + r.x as usize * 4;
            for (p, d) in src[start..start + w * 4].chunks_exact(4).zip(out.chunks_exact_mut(4)) {
                match p[3] {
                    0 => {}
                    255 => d.copy_from_slice(&[p[2], p[1], p[0], 255]),
                    a => {
                        let un = &table[a as usize];
                        d.copy_from_slice(&[un[p[2] as usize], un[p[1] as usize], un[p[0] as usize], a]);
                    }
                }
            }
        }
    });
    let buffer = RgbaImage::from_raw(w as u32, h as u32, data).unwrap();
    Arc::new(RenderImage::new([image::Frame::new(buffer)]))
}

/// `table[a][c]`: premultiplied channel `c` of alpha `a` made straight, rounded (`(c * 255 + a / 2) / a`, at most 255).
fn unpremultiply_table() -> &'static [[u8; 256]; 256] {
    static TABLE: std::sync::OnceLock<Box<[[u8; 256]; 256]>> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| {
        let mut t = Box::new([[0u8; 256]; 256]);
        for (a, row) in t.iter_mut().enumerate().skip(1) {
            for (c, v) in row.iter_mut().enumerate() {
                *v = ((c * 255 + a / 2) / a).min(255) as u8;
            }
        }
        t
    })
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
    fn tiles_cover_the_image_in_bgra() {
        let image = RgbaImage::from_fn(300, 290, |x, y| image::Rgba([x as u8, y as u8, (x * 7 + y) as u8, (x ^ y) as u8]));
        let tiles = tiles_of(&image, 256);
        let rects: Vec<_> = tiles.iter().map(|t| (t.x, t.y, t.width, t.height)).collect();
        assert_eq!(rects, [(0, 0, 256, 256), (256, 0, 44, 256), (0, 256, 256, 34), (256, 256, 44, 34)]);
        for t in &tiles {
            let bytes = t.image.as_bytes(0).unwrap();
            assert_eq!(bytes.len(), t.width as usize * t.height as usize * 4);
            for (i, px) in bytes.chunks_exact(4).enumerate() {
                let (x, y) = (t.x + i as u32 % t.width, t.y + i as u32 / t.width);
                let [r, g, b, a] = image.get_pixel(x, y).0;
                assert_eq!(px, [b, g, r, a], "pixel ({x}, {y})");
            }
            assert_eq!(bytes, render_image(&image, t.x, t.y, t.width, t.height).as_bytes(0).unwrap());
        }
        assert!(tiles_of(&RgbaImage::new(0, 0), 256).is_empty());
    }

    #[test]
    fn render_image_handles_zero_width_and_zero_height_without_panicking() {
        let image = RgbaImage::from_pixel(4, 4, image::Rgba([10, 20, 30, 255]));
        assert!(render_image(&image, 0, 0, 0, 4).as_bytes(0).unwrap().is_empty());
        assert!(render_image(&image, 0, 0, 4, 0).as_bytes(0).unwrap().is_empty());
        assert!(render_image(&RgbaImage::new(0, 0), 0, 0, 0, 0).as_bytes(0).unwrap().is_empty());
    }

    #[test]
    fn unpremultiply_table_matches_dividing() {
        for (a, row) in unpremultiply_table().iter().enumerate().skip(1) {
            for (c, &v) in row.iter().enumerate().take(a + 1) {
                assert_eq!(v as usize, ((c * 255 + a / 2) / a).min(255), "{c} of {a}");
            }
        }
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
