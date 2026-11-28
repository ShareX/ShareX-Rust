//! The canvas's picture of the sprite (`CanvasView.Render`'s checker and `DrawImage` with
//! `BitmapInterpolationMode.None` and aliased edges): the visible part of the sprite at the window's device resolution,
//! each device pixel the sprite pixel under its centre drawn over the transparency checker. GPUI samples images with
//! filtering, so the square pixels are made here, on the CPU, only when the view or the pixels change.

use sharex_pixel_editor::{PixelBuffer, argb};

/// Where the picture goes on the canvas (logical pixels from the canvas's top left) and its pixels, BGRA, opaque.
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub device_width: u32,
    pub device_height: u32,
    pub bgra: Vec<u8>,
}

/// How the sprite is shown: zoom, the sprite's top left on the canvas (logical pixels), the canvas's size (logical)
/// and the display's scale factor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub zoom: f64,
    pub pan: (f64, f64),
    pub viewport: (f64, f64),
    pub scale: f64,
}

/// The transparency checker: two colours in cells `size` screen pixels wide, anchored at the sprite's top left
/// (`Ui.Checker(color1, color2, CheckerSize / zoom)` drawn through the view's transform).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Checker {
    pub color1: u32,
    pub color2: u32,
    pub size: i32,
}

/// The device pixels a span of document coordinates covers on one axis, clipped to the canvas: the first device pixel
/// and, for each device pixel, the document pixel under its centre.
fn axis(len: i32, zoom: f64, pan: f64, viewport: f64, scale: f64) -> Option<(i64, Vec<i32>)> {
    // Aliased edges: the sprite covers the device pixels whose centres fall inside it.
    let start = ((pan * scale) - 0.5).ceil().max(0.0) as i64;
    let end = (((pan + len as f64 * zoom) * scale) - 0.5).ceil().min((viewport * scale).ceil()) as i64;
    if end <= start {
        return None;
    }
    let map = (start..end)
        .map(|d| {
            let doc = ((d as f64 + 0.5) / scale - pan) / zoom;
            (doc.floor() as i32).clamp(0, len - 1)
        })
        .collect();
    Some((start, map))
}

/// For each device pixel on one axis, whether its checker cell is odd (the cells counted from the sprite's origin).
fn checker_axis(start: i64, count: usize, pan: f64, scale: f64, cell: f64) -> Vec<bool> {
    (0..count)
        .map(|i| {
            let screen = (start as f64 + i as f64 + 0.5) / scale - pan;
            ((screen / cell).floor() as i64).rem_euclid(2) == 1
        })
        .collect()
}

/// Which document pixel each device pixel shows, and the checker's parity, for one placement.
struct Map {
    x0: i64,
    y0: i64,
    columns: Vec<i32>,
    rows: Vec<i32>,
    odd_columns: Vec<bool>,
    odd_rows: Vec<bool>,
}

impl Map {
    fn new(display: &PixelBuffer, place: Placement, checker: Checker) -> Option<Map> {
        let Placement { zoom, pan, viewport, scale } = place;
        let (x0, columns) = axis(display.width(), zoom, pan.0, viewport.0, scale)?;
        let (y0, rows) = axis(display.height(), zoom, pan.1, viewport.1, scale)?;
        let cell = checker.size.max(1) as f64;
        let odd_columns = checker_axis(x0, columns.len(), pan.0, scale, cell);
        let odd_rows = checker_axis(y0, rows.len(), pan.1, scale, cell);
        Some(Map { x0, y0, columns, rows, odd_columns, odd_rows })
    }

    /// Draws the device pixels whose document pixel lies in columns `doc_x` and rows `doc_y` into `bgra`.
    fn paint(&self, display: &PixelBuffer, checker: Checker, doc_x: (i32, i32), doc_y: (i32, i32), bgra: &mut [u8]) {
        let (c1, c2) = (argb::opaque(checker.color1), argb::opaque(checker.color2));
        let pixels = display.pixels();
        let width = display.width() as usize;
        let stride = self.columns.len();
        // The maps rise with the device pixel, so each range is one run.
        let span = |map: &[i32], (lo, hi): (i32, i32)| {
            let start = map.partition_point(|&d| d < lo);
            let end = map.partition_point(|&d| d < hi);
            start..end
        };
        let (cols, rows) = (span(&self.columns, doc_x), span(&self.rows, doc_y));
        for ry in rows {
            let doc_row = &pixels[self.rows[ry] as usize * width..][..width];
            for rx in cols.clone() {
                let under = if self.odd_columns[rx] ^ self.odd_rows[ry] { c2 } else { c1 };
                let c = argb::over(under, doc_row[self.columns[rx] as usize], 255);
                let i = (ry * stride + rx) * 4;
                bgra[i..i + 4].copy_from_slice(&[c as u8, (c >> 8) as u8, (c >> 16) as u8, 0xFF]);
            }
        }
    }
}

/// Brings `picture` up to date after the pixels in `area` (document coordinates: left, top, right, bottom) changed.
/// The placement and checker must be the ones `picture` was made with; returns false (nothing done) when the picture
/// doesn't match them, so the caller makes a new one.
pub fn update(picture: &mut Picture, display: &PixelBuffer, place: Placement, checker: Checker, area: (i32, i32, i32, i32)) -> bool {
    let Some(map) = Map::new(display, place, checker) else { return false };
    if map.columns.len() as u32 != picture.device_width || map.rows.len() as u32 != picture.device_height {
        return false;
    }
    map.paint(display, checker, (area.0, area.2), (area.1, area.3), &mut picture.bgra);
    true
}

/// The picture of `display` (the composited sprite) as placed, or `None` when none of it is on the canvas.
pub fn visible(display: &PixelBuffer, place: Placement, checker: Checker) -> Option<Picture> {
    let Placement { scale, .. } = place;
    let map = Map::new(display, place, checker)?;
    let (x0, y0) = (map.x0, map.y0);
    let (w, h) = (map.columns.len(), map.rows.len());
    let mut bgra = vec![0u8; w * h * 4];
    map.paint(display, checker, (0, display.width()), (0, display.height()), &mut bgra);
    Some(Picture {
        x: (x0 as f64 / scale) as f32,
        y: (y0 as f64 / scale) as f32,
        width: (w as f64 / scale) as f32,
        height: (h as f64 / scale) as f32,
        device_width: w as u32,
        device_height: h as u32,
        bgra,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const GREY: Checker = Checker { color1: 0xFF8C_8C8C, color2: 0xFFA6_A6A6, size: 8 };

    fn pixel(p: &Picture, x: u32, y: u32) -> u32 {
        let i = ((y * p.device_width + x) * 4) as usize;
        let b = &p.bgra[i..i + 4];
        0xFF00_0000 | (b[2] as u32) << 16 | (b[1] as u32) << 8 | b[0] as u32
    }

    #[test]
    fn each_sprite_pixel_is_a_square_of_device_pixels() {
        let mut sprite = PixelBuffer::new(2, 2);
        sprite.set(0, 0, 0xFFFF_0000);
        sprite.set(1, 1, 0xFF00_00FF);
        let place = Placement { zoom: 4.0, pan: (10.0, 20.0), viewport: (100.0, 100.0), scale: 1.0 };
        let p = visible(&sprite, place, GREY).unwrap();
        assert_eq!((p.x, p.y, p.device_width, p.device_height), (10.0, 20.0, 8, 8));
        assert_eq!(pixel(&p, 0, 0), 0xFFFF_0000);
        assert_eq!(pixel(&p, 3, 3), 0xFFFF_0000);
        assert_eq!(pixel(&p, 4, 4), 0xFF00_00FF);
        // Transparent pixels show the checker; at 4x with 8px cells the first cell is the light one.
        assert_eq!(pixel(&p, 4, 0), 0xFF8C_8C8C);
        // At 150% each sprite pixel covers 6 device pixels at 4x zoom.
        let hi = visible(&sprite, Placement { scale: 1.5, ..place }, GREY).unwrap();
        assert_eq!((hi.device_width, hi.device_height), (12, 12));
        assert_eq!(pixel(&hi, 5, 5), 0xFFFF_0000);
        assert_eq!(pixel(&hi, 6, 6), 0xFF00_00FF);
    }

    #[test]
    fn the_checker_keeps_its_screen_size_and_follows_the_sprite() {
        let sprite = PixelBuffer::new(4, 1);
        let place = Placement { zoom: 8.0, pan: (0.0, 0.0), viewport: (100.0, 100.0), scale: 1.0 };
        let p = visible(&sprite, place, GREY).unwrap();
        assert_eq!(pixel(&p, 7, 0), 0xFF8C_8C8C);
        assert_eq!(pixel(&p, 8, 0), 0xFFA6_A6A6);
        assert_eq!(pixel(&p, 16, 0), 0xFF8C_8C8C);
        // Translucent pixels are drawn over it.
        let mut half = PixelBuffer::new(1, 1);
        half.set(0, 0, 0x80FF_FFFF);
        let p = visible(&half, Placement { zoom: 1.0, ..place }, GREY).unwrap();
        assert_eq!(pixel(&p, 0, 0), argb::over(0xFF8C_8C8C, 0x80FF_FFFF, 255) | 0xFF00_0000);
    }

    #[test]
    fn a_changed_area_updates_only_its_device_pixels() {
        let mut sprite = PixelBuffer::new(8, 8);
        let place = Placement { zoom: 3.0, pan: (1.5, 2.0), viewport: (100.0, 100.0), scale: 1.25 };
        let mut p = visible(&sprite, place, GREY).unwrap();
        sprite.set(3, 4, 0xFF12_3456);
        sprite.set(7, 7, 0xFF65_4321);
        assert!(update(&mut p, &sprite, place, GREY, (3, 4, 4, 5)));
        let mut fresh = visible(&sprite, place, GREY).unwrap();
        // Only (3, 4) was said to change: everything else still shows the old pixels.
        assert_ne!(p, fresh);
        assert!(update(&mut p, &sprite, place, GREY, (7, 7, 8, 8)));
        assert_eq!(p, fresh);
        // A different placement can't be updated in place.
        assert!(!update(&mut fresh, &sprite, Placement { zoom: 4.0, ..place }, GREY, (0, 0, 8, 8)));
    }

    #[test]
    fn only_the_part_on_the_canvas_is_made() {
        let sprite = PixelBuffer::new(100, 100);
        let place = Placement { zoom: 10.0, pan: (-205.0, -5.0), viewport: (300.0, 200.0), scale: 1.0 };
        let p = visible(&sprite, place, GREY).unwrap();
        assert_eq!((p.x, p.y, p.device_width, p.device_height), (0.0, 0.0, 300, 200));
        assert!(visible(&sprite, Placement { pan: (400.0, 0.0), ..place }, GREY).is_none());
    }
}
