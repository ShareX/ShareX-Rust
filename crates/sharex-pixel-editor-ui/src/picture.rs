//! The canvas's picture of the sprite (`CanvasView.Render`'s checker and `DrawImage` with aliased edges): the visible
//! part of the sprite at the window's device resolution, drawn over the transparency checker. From 100% zoom each
//! device pixel is the sprite pixel under its centre (`BitmapInterpolationMode.None`); below it, the average of the
//! sprite pixels it covers, as the mipmapped `MediumQuality` filter gives at the zoom levels' powers of two. GPUI
//! samples images with filtering, so the square pixels are made here, on the CPU, only when the view or the pixels
//! change, and cut into tiles so a small change re-uploads only the tiles it touches.

use sharex_pixel_editor::{PixelBuffer, argb};

/// The tiles' size, in device pixels.
pub const TILE: u32 = 256;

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

/// A part of a picture in its device pixels: x, y, width, height.
pub type DeviceRect = (u32, u32, u32, u32);

impl Picture {
    /// The tiles across and down.
    pub fn tile_grid(&self) -> (u32, u32) {
        (self.device_width.div_ceil(TILE), self.device_height.div_ceil(TILE))
    }

    /// How many tiles there are.
    pub fn tile_count(&self) -> usize {
        let (c, r) = self.tile_grid();
        (c * r) as usize
    }

    /// The device pixels of tile `index` (row by row).
    pub fn tile_rect(&self, index: usize) -> DeviceRect {
        let columns = self.tile_grid().0.max(1);
        let (tx, ty) = (index as u32 % columns * TILE, index as u32 / columns * TILE);
        (tx, ty, TILE.min(self.device_width - tx), TILE.min(self.device_height - ty))
    }

    /// The tiles `rect` touches.
    pub fn tiles_touching(&self, (x, y, w, h): DeviceRect) -> Vec<usize> {
        if w == 0 || h == 0 {
            return Vec::new();
        }
        let columns = self.tile_grid().0;
        let (c0, c1) = (x / TILE, (x + w - 1) / TILE);
        let (r0, r1) = (y / TILE, (y + h - 1) / TILE);
        (r0..=r1).flat_map(|r| (c0..=c1).map(move |c| (r * columns + c) as usize)).collect()
    }

    /// Tile `index`'s pixels, BGRA.
    pub fn tile_pixels(&self, index: usize) -> Vec<u8> {
        let (x, y, w, h) = self.tile_rect(index);
        let stride = self.device_width as usize * 4;
        let mut out = Vec::with_capacity((w * h * 4) as usize);
        for row in y..y + h {
            let start = row as usize * stride + x as usize * 4;
            out.extend_from_slice(&self.bgra[start..start + w as usize * 4]);
        }
        out
    }
}

/// How the sprite is shown: zoom, the sprite's top left on the canvas (logical pixels), the canvas's size (logical),
/// the display's scale factor, and whether it repeats once on each side across and down (`TiledMode`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub zoom: f64,
    pub pan: (f64, f64),
    pub viewport: (f64, f64),
    pub scale: f64,
    pub repeat: (bool, bool),
}

/// The transparency checker: two colours in cells `size` screen pixels wide, anchored at the sprite's top left
/// (`Ui.Checker(color1, color2, CheckerSize / zoom)` drawn through the view's transform).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Checker {
    pub color1: u32,
    pub color2: u32,
    pub size: i32,
}

/// One axis of a placement: the first device pixel on the canvas, and for each device pixel the sprite pixels it
/// shows (`first..=last`, with the parts of the first and last it covers) and whether its checker cell is odd. When
/// the sprite repeats, the pixels run from `-len` to `2 * len` and wrap when read.
struct Axis {
    start: i64,
    len: i32,
    repeat: bool,
    first: Vec<i32>,
    last: Vec<i32>,
    w_first: Vec<f32>,
    w_last: Vec<f32>,
    odd: Vec<bool>,
}

impl Axis {
    fn new(len: i32, zoom: f64, pan: f64, viewport: f64, scale: f64, cell: f64, repeat: bool) -> Option<Axis> {
        let (lo, hi) = if repeat { (-len, 2 * len) } else { (0, len) };
        // Aliased edges: the sprite covers the device pixels whose centres fall inside it.
        let start = (((pan + lo as f64 * zoom) * scale) - 0.5).ceil().max(0.0) as i64;
        let end = (((pan + hi as f64 * zoom) * scale) - 0.5).ceil().min((viewport * scale).ceil()) as i64;
        if end <= start {
            return None;
        }
        let n = (end - start) as usize;
        let mut axis = Axis {
            start,
            len,
            repeat,
            first: Vec::with_capacity(n),
            last: Vec::with_capacity(n),
            w_first: Vec::with_capacity(n),
            w_last: Vec::with_capacity(n),
            odd: Vec::with_capacity(n),
        };
        let doc = |d: f64| (d / scale - pan) / zoom;
        for d in start..end {
            let d = d as f64;
            if zoom >= 1.0 {
                let at = (doc(d + 0.5).floor() as i32).clamp(lo, hi - 1);
                axis.first.push(at);
                axis.last.push(at);
                axis.w_first.push(1.0);
                axis.w_last.push(1.0);
            } else {
                // The copy under the device pixel's centre: C# draws each repeat as its own aliased image, so a
                // device pixel never mixes two copies.
                let copy = ((doc(d + 0.5) / len as f64).floor() as i32).clamp(lo / len, hi / len - 1) * len;
                let (s, e) = (doc(d).max(copy as f64), doc(d + 1.0).min((copy + len) as f64));
                let first = (s.floor() as i32).clamp(copy, copy + len - 1);
                let last = ((e.ceil() as i32) - 1).clamp(first, copy + len - 1);
                axis.first.push(first);
                axis.last.push(last);
                if first == last {
                    axis.w_first.push((e - s).max(f64::MIN_POSITIVE) as f32);
                    axis.w_last.push(0.0);
                } else {
                    axis.w_first.push((first as f64 + 1.0 - s) as f32);
                    axis.w_last.push((e - last as f64) as f32);
                }
            }
            let screen = (d + 0.5) / scale - pan;
            axis.odd.push(((screen / cell).floor() as i64).rem_euclid(2) == 1);
        }
        Some(axis)
    }

    /// The device pixels showing any of the sprite pixels `lo..hi`, in each repeat (the maps rise with the device
    /// pixel).
    fn spans(&self, (lo, hi): (i32, i32)) -> Vec<std::ops::Range<usize>> {
        let shifts: &[i32] = if self.repeat { &[-1, 0, 1] } else { &[0] };
        shifts
            .iter()
            .map(|k| {
                let (lo, hi) = (lo + k * self.len, hi + k * self.len);
                let start = self.last.partition_point(|&d| d < lo);
                let end = self.first.partition_point(|&d| d < hi);
                start..end.max(start)
            })
            .filter(|r| !r.is_empty())
            .collect()
    }

    /// The sprite pixel a map entry reads.
    fn wrap(&self, at: i32) -> usize {
        at.rem_euclid(self.len) as usize
    }

    fn len(&self) -> usize {
        self.first.len()
    }

    /// How much of sprite pixel `at` device pixel `i` covers.
    fn weight(&self, i: usize, at: i32) -> f32 {
        if at == self.first[i] {
            self.w_first[i]
        } else if at == self.last[i] {
            self.w_last[i]
        } else {
            1.0
        }
    }
}

/// Both axes of a placement.
struct Map {
    columns: Axis,
    rows: Axis,
    nearest: bool,
}

impl Map {
    fn new(display: &PixelBuffer, place: Placement, checker: Checker) -> Option<Map> {
        let Placement { zoom, pan, viewport, scale, repeat } = place;
        let cell = checker.size.max(1) as f64;
        let columns = Axis::new(display.width(), zoom, pan.0, viewport.0, scale, cell, repeat.0)?;
        let rows = Axis::new(display.height(), zoom, pan.1, viewport.1, scale, cell, repeat.1)?;
        Some(Map { columns, rows, nearest: zoom >= 1.0 })
    }

    /// Draws the device pixels showing the sprite pixels in columns `doc_x` and rows `doc_y` into `bgra`, and returns
    /// them, one rectangle for each repeat.
    fn paint(&self, display: &PixelBuffer, checker: Checker, doc_x: (i32, i32), doc_y: (i32, i32), bgra: &mut [u8]) -> Vec<DeviceRect> {
        let (c1, c2) = (argb::opaque(checker.color1), argb::opaque(checker.color2));
        let pixels = display.pixels();
        let width = display.width() as usize;
        let stride = self.columns.len();
        let (col_spans, row_spans) = (self.columns.spans(doc_x), self.rows.spans(doc_y));
        let (cx, cy) = (&self.columns, &self.rows);
        for rows in &row_spans {
            for ry in rows.clone() {
                for cols in &col_spans {
                    for rx in cols.clone() {
                        let under = if cx.odd[rx] ^ cy.odd[ry] { c2 } else { c1 };
                        let c = if self.nearest {
                            argb::over(under, pixels[cy.wrap(cy.first[ry]) * width + cx.wrap(cx.first[rx])], 255)
                        } else {
                            average_over(pixels, width, (cx, rx), (cy, ry), under)
                        };
                        let i = (ry * stride + rx) * 4;
                        bgra[i..i + 4].copy_from_slice(&[c as u8, (c >> 8) as u8, (c >> 16) as u8, 0xFF]);
                    }
                }
            }
        }
        row_spans
            .iter()
            .flat_map(|r| col_spans.iter().map(move |c| (c.start as u32, r.start as u32, c.len() as u32, r.len() as u32)))
            .collect()
    }
}

/// The weighted average of the sprite pixels one device pixel covers, premultiplied as Skia filters, drawn over the
/// checker colour `under`.
fn average_over(pixels: &[u32], width: usize, (cx, rx): (&Axis, usize), (cy, ry): (&Axis, usize), under: u32) -> u32 {
    let (mut sa, mut sr, mut sg, mut sb, mut total) = (0f32, 0f32, 0f32, 0f32, 0f32);
    for y in cy.first[ry]..=cy.last[ry] {
        let wy = cy.weight(ry, y);
        let row = &pixels[cy.wrap(y) * width..];
        for x in cx.first[rx]..=cx.last[rx] {
            let w = wy * cx.weight(rx, x);
            let p = row[cx.wrap(x)];
            let a = (p >> 24) as f32 * w;
            sa += a;
            sr += ((p >> 16) & 0xFF) as f32 * a;
            sg += ((p >> 8) & 0xFF) as f32 * a;
            sb += (p & 0xFF) as f32 * a;
            total += w;
        }
    }
    if total <= 0.0 {
        return under;
    }
    let alpha = sa / total / 255.0;
    let channel = |sum: f32, shift: u32| {
        let premultiplied = sum / total / 255.0;
        let back = ((under >> shift) & 0xFF) as f32;
        (premultiplied + back * (1.0 - alpha)).round().clamp(0.0, 255.0) as u32
    };
    0xFF00_0000 | channel(sr, 16) << 16 | channel(sg, 8) << 8 | channel(sb, 0)
}

/// What [`update`] did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Updated {
    /// These device pixels changed: one rectangle for each repeat it shows in.
    Changed(Vec<DeviceRect>),
    /// The picture was made for another placement or sprite size: make a new one with [`visible`].
    Rebuild,
}

/// Brings `picture` up to date after the pixels in `area` (document coordinates: left, top, right, bottom) changed.
/// The placement and checker must be the ones `picture` was made with.
pub fn update(picture: &mut Picture, display: &PixelBuffer, place: Placement, checker: Checker, area: (i32, i32, i32, i32)) -> Updated {
    let Some(map) = Map::new(display, place, checker) else { return Updated::Rebuild };
    if map.columns.len() as u32 != picture.device_width || map.rows.len() as u32 != picture.device_height {
        return Updated::Rebuild;
    }
    Updated::Changed(map.paint(display, checker, (area.0, area.2), (area.1, area.3), &mut picture.bgra))
}

/// The picture of `display` (the composited sprite) as placed, or `None` when none of it is on the canvas.
pub fn visible(display: &PixelBuffer, place: Placement, checker: Checker) -> Option<Picture> {
    let scale = place.scale;
    let map = Map::new(display, place, checker)?;
    let (x0, y0) = (map.columns.start, map.rows.start);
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
        let place = Placement { zoom: 4.0, pan: (10.0, 20.0), viewport: (100.0, 100.0), scale: 1.0, repeat: (false, false) };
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
        let place = Placement { zoom: 8.0, pan: (0.0, 0.0), viewport: (100.0, 100.0), scale: 1.0, repeat: (false, false) };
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
        let place = Placement { zoom: 3.0, pan: (1.5, 2.0), viewport: (100.0, 100.0), scale: 1.25, repeat: (false, false) };
        let mut p = visible(&sprite, place, GREY).unwrap();
        sprite.set(3, 4, 0xFF12_3456);
        sprite.set(7, 7, 0xFF65_4321);
        // 3.75 device pixels per sprite pixel from 1.875 and 2.5: column 3 covers device centres 13.125 to 16.875,
        // rows 4 from 17.5 to 21.25; the picture starts at device pixel (2, 2).
        assert_eq!(update(&mut p, &sprite, place, GREY, (3, 4, 4, 5)), Updated::Changed(vec![(11, 15, 4, 4)]));
        let mut fresh = visible(&sprite, place, GREY).unwrap();
        // Only (3, 4) was said to change: everything else still shows the old pixels.
        assert_ne!(p, fresh);
        assert!(matches!(update(&mut p, &sprite, place, GREY, (7, 7, 8, 8)), Updated::Changed(_)));
        assert_eq!(p, fresh);
        // A different placement can't be updated in place.
        assert_eq!(update(&mut fresh, &sprite, Placement { zoom: 4.0, ..place }, GREY, (0, 0, 8, 8)), Updated::Rebuild);
    }

    #[test]
    fn below_100_percent_each_device_pixel_averages_what_it_covers() {
        // A 4x2 sprite at 50%: each device pixel covers two sprite pixels across and down.
        let mut sprite = PixelBuffer::new(4, 2);
        for x in 0..2 {
            for y in 0..2 {
                sprite.set(x, y, 0xFFFF_0000);
            }
        }
        // Half of the right block is opaque white, half transparent.
        sprite.set(2, 0, 0xFFFF_FFFF);
        sprite.set(3, 1, 0xFFFF_FFFF);
        let black = Checker { color1: 0xFF00_0000, color2: 0xFF00_0000, size: 8 };
        let place = Placement { zoom: 0.5, pan: (0.0, 0.0), viewport: (100.0, 100.0), scale: 1.0, repeat: (false, false) };
        let p = visible(&sprite, place, black).unwrap();
        assert_eq!((p.device_width, p.device_height), (2, 1));
        assert_eq!(pixel(&p, 0, 0), 0xFFFF_0000);
        // Premultiplied: half white over black is mid grey, not white.
        assert_eq!(pixel(&p, 1, 0), 0xFF80_8080);
        // Uneven cover at 150%: each device pixel covers 4/3 sprite pixels. The top middle one covers 2/3 of columns 1
        // (red) and 2 (white above, clear below) across and rows 0 and 1/3 of 1: red 8/9 and white 6/9 of 16/9.
        let p = visible(&sprite, Placement { scale: 1.5, ..place }, black).unwrap();
        assert_eq!((p.device_width, p.device_height), (3, 1));
        assert_eq!(pixel(&p, 0, 0), 0xFFFF_0000);
        let middle = pixel(&p, 1, 0);
        assert_eq!(((middle >> 16) & 0xFF, (middle >> 8) & 0xFF), (223, 96));
    }

    #[test]
    fn tiles_cover_the_picture_and_a_change_touches_only_its_tiles() {
        let sprite = PixelBuffer::new(100, 100);
        let place = Placement { zoom: 6.0, pan: (0.0, 0.0), viewport: (600.0, 600.0), scale: 1.0, repeat: (false, false) };
        let p = visible(&sprite, place, GREY).unwrap();
        assert_eq!((p.tile_grid(), p.tile_count()), ((3, 3), 9));
        assert_eq!(p.tile_rect(8), (512, 512, 88, 88));
        assert_eq!(p.tiles_touching((250, 10, 10, 10)), vec![0, 1]);
        assert_eq!(p.tiles_touching((0, 0, 0, 0)), Vec::<usize>::new());
        let t = p.tile_pixels(4);
        assert_eq!(t.len(), 256 * 256 * 4);
        let i = ((256 * p.device_width + 256) * 4) as usize;
        assert_eq!(&t[..4], &p.bgra[i..i + 4]);
    }

    #[test]
    fn a_tiled_sprite_repeats_once_on_each_side_and_changes_in_every_repeat() {
        let mut sprite = PixelBuffer::new(2, 1);
        sprite.set(0, 0, 0xFFFF_0000);
        sprite.set(1, 0, 0xFF00_00FF);
        let place = Placement { zoom: 2.0, pan: (10.0, 10.0), viewport: (100.0, 100.0), scale: 1.0, repeat: (true, false) };
        let mut p = visible(&sprite, place, GREY).unwrap();
        // From -2 to 4 across at 2x: 12 device pixels from x = 6; one row only down.
        assert_eq!((p.x, p.device_width, p.device_height), (6.0, 12, 2));
        let row: Vec<u32> = (0..12).step_by(2).map(|x| pixel(&p, x, 0)).collect();
        assert_eq!(row, [0xFFFF_0000, 0xFF00_00FF].repeat(3));
        sprite.set(0, 0, 0xFF00_FF00);
        assert_eq!(update(&mut p, &sprite, place, GREY, (0, 0, 1, 1)), Updated::Changed(vec![(0, 0, 2, 2), (4, 0, 2, 2), (8, 0, 2, 2)]));
        assert_eq!(p, visible(&sprite, place, GREY).unwrap());
    }

    #[test]
    fn below_100_percent_a_tiled_pixel_averages_only_the_copy_under_its_centre() {
        // A red and blue sprite at 50%, repeated: the device pixel at the seam takes the copy under its centre only.
        // Two rows, so one device row shows at 50%.
        let mut sprite = PixelBuffer::new(2, 2);
        for y in 0..2 {
            sprite.set(0, y, 0xFFFF_0000);
            sprite.set(1, y, 0xFF00_00FF);
        }
        let black = Checker { color1: 0xFF00_0000, color2: 0xFF00_0000, size: 8 };
        // Pan 8.25: device pixel 8 covers sprite x -0.5..1.5, its centre in the middle copy at 0.5.
        let place = Placement { zoom: 0.5, pan: (8.25, 0.0), viewport: (100.0, 100.0), scale: 1.0, repeat: (true, false) };
        let p = visible(&sprite, place, black).unwrap();
        let x = (8.0 - p.x) as u32;
        // Sprite x 0..1.5 of the middle copy: 1 red and half a blue, never the previous copy's blue at -0.5.
        let c = pixel(&p, x, 0);
        assert_eq!(((c >> 16) & 0xFF, c & 0xFF), (170, 85));
    }

    #[test]
    fn only_the_part_on_the_canvas_is_made() {
        let sprite = PixelBuffer::new(100, 100);
        let place = Placement { zoom: 10.0, pan: (-205.0, -5.0), viewport: (300.0, 200.0), scale: 1.0, repeat: (false, false) };
        let p = visible(&sprite, place, GREY).unwrap();
        assert_eq!((p.x, p.y, p.device_width, p.device_height), (0.0, 0.0, 300, 200));
        assert!(visible(&sprite, Placement { pan: (400.0, 0.0), ..place }, GREY).is_none());
    }
}
