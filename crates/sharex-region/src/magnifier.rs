//! The magnifier: the pixels around the pointer, enlarged with a grid, drawn at device resolution so every line
//! falls on a physical pixel (`MagnifierPixelGrid`).

use crate::RegionOptions;
use gpui::{px, size, Pixels, RenderImage, Size};
use image::RgbaImage;
use sharex_theme::Rgba8;
use std::sync::Arc;
use tiny_skia::{Color, FillRule, FilterQuality, Mask, Paint, PathBuilder, Pixmap, PixmapPaint, Rect, Transform};

#[derive(Default)]
pub struct Magnifier {
    cache: Option<(Key, Arc<RenderImage>, Size<Pixels>)>,
}

#[derive(Clone, Copy, PartialEq)]
struct Key {
    center: (i32, i32),
    size: u32,
    count: u32,
    square: bool,
    scale_bits: u32,
    image: usize,
}

impl Magnifier {
    /// The magnifier image for `center` (image pixels) and its logical size.
    pub fn render(&mut self, image: &Arc<RgbaImage>, center: (i32, i32), options: &RegionOptions, accent: Rgba8, scale: f32) -> Option<(Arc<RenderImage>, Size<Pixels>)> {
        let count = normalize_count(options.magnifier_pixel_count, options.magnifier_size, scale);
        let key = Key {
            center,
            size: options.magnifier_size,
            count,
            square: options.use_square_magnifier,
            scale_bits: scale.to_bits(),
            image: Arc::as_ptr(image) as usize,
        };
        if let Some((k, img, sz)) = &self.cache {
            if *k == key {
                return Some((img.clone(), *sz));
            }
        }
        let pixmap = draw(image, center, options.magnifier_size as f32, count, options.use_square_magnifier, accent, scale)?;
        let logical = size(px(pixmap.width() as f32 / scale), px(pixmap.height() as f32 / scale));
        let rendered = sharex_editor::surface::pixmap_image(&pixmap);
        self.cache = Some((key, rendered.clone(), logical));
        Some((rendered, logical))
    }
}

/// `NormalizeMagnifierPixelCount`: odd, within 3..35 and leaving at least 3 physical pixels per cell.
fn normalize_count(requested: u32, magnifier_size: u32, scale: f32) -> u32 {
    let size = magnifier_size.clamp(50, 500) as f32;
    let mut maximum = ((size * scale / 3.0).floor() as u32).clamp(3, 35);
    if maximum % 2 == 0 {
        maximum -= 1;
    }
    let mut count = requested.clamp(3, maximum);
    if count % 2 == 0 {
        count = if count < maximum { count + 1 } else { count - 1 };
    }
    count
}

fn snap(v: f32) -> i32 {
    v.round() as i32
}

fn fill_rect(pixmap: &mut Pixmap, l: i32, t: i32, r: i32, b: i32, color: Color, mask: Option<&Mask>) {
    if r <= l || b <= t {
        return;
    }
    if let Some(rect) = Rect::from_ltrb(l as f32, t as f32, r as f32, b as f32) {
        let mut paint = Paint::default();
        paint.set_color(color);
        paint.anti_alias = false;
        pixmap.fill_rect(rect, &paint, Transform::identity(), mask);
    }
}

fn outline(pixmap: &mut Pixmap, l: i32, t: i32, r: i32, b: i32, color: Color, mask: Option<&Mask>) {
    if r <= l || b <= t {
        return;
    }
    fill_rect(pixmap, l, t, r, t + 1, color, mask);
    fill_rect(pixmap, l, b - 1, r, b, color, mask);
    fill_rect(pixmap, l, t + 1, l + 1, b - 1, color, mask);
    fill_rect(pixmap, r - 1, t + 1, r, b - 1, color, mask);
}

fn draw(image: &RgbaImage, center: (i32, i32), magnifier_size: f32, count: u32, square: bool, accent: Rgba8, scale: f32) -> Option<Pixmap> {
    let outer = snap((magnifier_size + 2.0) * scale).max(3) as u32;
    let inner = snap(magnifier_size * scale);
    let offset = snap(scale);
    let mut pixmap = Pixmap::new(outer, outer)?;

    // The source pixels, clamped at the image edges.
    let radius = (count / 2) as i32;
    let mut cells = Pixmap::new(count, count)?;
    for (i, px) in cells.pixels_mut().iter_mut().enumerate() {
        let x = (center.0 + (i as i32 % count as i32) - radius).clamp(0, image.width() as i32 - 1) as u32;
        let y = (center.1 + (i as i32 / count as i32) - radius).clamp(0, image.height() as i32 - 1) as u32;
        let p = image.get_pixel(x, y);
        *px = tiny_skia::ColorU8::from_rgba(p[0], p[1], p[2], p[3]).premultiply();
    }

    // White outer ring (the 1px gap around the content).
    let mut white = Paint::default();
    white.set_color(Color::WHITE);
    white.anti_alias = true;
    let content = Rect::from_xywh(offset as f32, offset as f32, inner as f32, inner as f32)?;
    let mask = if square {
        pixmap.fill_rect(Rect::from_xywh(0.0, 0.0, outer as f32, outer as f32)?, &white, Transform::identity(), None);
        None
    } else {
        let ring = PathBuilder::from_oval(Rect::from_xywh(0.0, 0.0, outer as f32, outer as f32)?)?;
        pixmap.fill_path(&ring, &white, FillRule::Winding, Transform::identity(), None);
        let mut mask = Mask::new(outer, outer)?;
        mask.fill_path(&PathBuilder::from_oval(content)?, FillRule::Winding, true, Transform::identity());
        Some(mask)
    };

    // Enlarged pixels.
    let cell = inner as f32 / count as f32;
    pixmap.draw_pixmap(
        0,
        0,
        cells.as_ref(),
        &PixmapPaint { quality: FilterQuality::Nearest, ..Default::default() },
        Transform::from_row(cell, 0.0, 0.0, cell, offset as f32, offset as f32),
        mask.as_ref(),
    );

    // Grid, center row/column tint and center outlines, on whole device pixels.
    let (o, size_px) = (offset, inner);
    let left = o;
    let top = o;
    let right = o + size_px;
    let bottom = o + size_px;
    let ci = (count / 2) as i32;
    let at = |i: i32| snap(o as f32 + i as f32 * size_px as f32 / count as f32);
    let (center_left, center_top, center_right, center_bottom) = (at(ci), at(ci), at(ci + 1), at(ci + 1));
    let tint = Color::from_rgba8(accent.r, accent.g, accent.b, 75);
    fill_rect(&mut pixmap, left, center_top, center_left, center_bottom - 1, tint, mask.as_ref());
    fill_rect(&mut pixmap, center_right, center_top, right, center_bottom - 1, tint, mask.as_ref());
    fill_rect(&mut pixmap, center_left, top, center_right - 1, center_top, tint, mask.as_ref());
    fill_rect(&mut pixmap, center_left, center_bottom, center_right - 1, bottom, tint, mask.as_ref());
    let grid = Color::from_rgba8(0, 0, 0, 75);
    for index in 1..count as i32 {
        let x = at(index);
        let y = at(index);
        fill_rect(&mut pixmap, x - 1, top, x, bottom, grid, mask.as_ref());
        fill_rect(&mut pixmap, left, y - 1, right, y, grid, mask.as_ref());
    }
    outline(&mut pixmap, center_left - 1, center_top - 1, center_right, center_bottom, Color::BLACK, mask.as_ref());
    outline(&mut pixmap, center_left, center_top, center_right - 1, center_bottom - 1, Color::WHITE, mask.as_ref());

    // Black inner ring: a 1px stroke inside the content bounds.
    let mut black = Paint::default();
    black.set_color(Color::BLACK);
    black.anti_alias = true;
    let stroke = tiny_skia::Stroke { width: scale.max(1.0), ..Default::default() };
    let half = stroke.width / 2.0;
    let ring_rect = Rect::from_xywh(offset as f32 + half, offset as f32 + half, inner as f32 - stroke.width, inner as f32 - stroke.width)?;
    if square {
        let path = PathBuilder::from_rect(ring_rect);
        pixmap.stroke_path(&path, &black, &stroke, Transform::identity(), None);
    } else {
        let path = PathBuilder::from_oval(ring_rect)?;
        pixmap.stroke_path(&path, &black, &stroke, Transform::identity(), None);
    }
    Some(pixmap)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_are_odd_and_bounded() {
        assert_eq!(normalize_count(15, 150, 1.0), 15);
        assert_eq!(normalize_count(16, 150, 1.0), 17);
        assert_eq!(normalize_count(99, 150, 1.0), 35);
        assert_eq!(normalize_count(35, 50, 1.0), 15);
    }

    #[test]
    fn draws_expected_size() {
        let image = RgbaImage::from_pixel(50, 50, image::Rgba([10, 20, 30, 255]));
        let p = draw(&image, (25, 25), 150.0, 15, false, Rgba8::rgb(0x09AAFF), 1.0).unwrap();
        assert_eq!((p.width(), p.height()), (152, 152));
        // The center cell (content offset 1, 10px cells, index 7) has a white outline inside a black one.
        let white = p.pixel(71, 75).unwrap();
        assert_eq!((white.red(), white.green(), white.blue()), (255, 255, 255));
        let black = p.pixel(70, 75).unwrap();
        assert_eq!((black.red(), black.green(), black.blue()), (0, 0, 0));
    }
}
