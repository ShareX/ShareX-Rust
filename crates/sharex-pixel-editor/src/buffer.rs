//! A rectangle of straight ARGB pixels (`Core/PixelBuffer.cs`).
//!
//! The C# buffer has a `Frozen` flag: once a history state refers to a buffer, it is cloned before it is written to.
//! Here a sprite holds its buffers in an `Arc` and writes through `Arc::make_mut`, which clones exactly when a history
//! state (or another cel image) still shares the buffer, so the flag is not needed.

use crate::argb;
use crate::geometry::RectI;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PixelBuffer {
    width: i32,
    height: i32,
    pixels: Vec<u32>,
}

impl PixelBuffer {
    /// A transparent buffer; a size below 1 becomes 1.
    pub fn new(width: i32, height: i32) -> Self {
        let width = width.max(1);
        let height = height.max(1);
        Self { width, height, pixels: vec![0; width as usize * height as usize] }
    }

    /// A buffer over existing pixels, row by row. Panics when the length is not `width * height`.
    pub fn from_pixels(width: i32, height: i32, pixels: Vec<u32>) -> Self {
        assert!(width > 0 && height > 0 && pixels.len() == width as usize * height as usize, "pixel count does not match the size");
        Self { width, height, pixels }
    }

    pub fn width(&self) -> i32 {
        self.width
    }

    pub fn height(&self) -> i32 {
        self.height
    }

    pub fn pixels(&self) -> &[u32] {
        &self.pixels
    }

    pub fn pixels_mut(&mut self) -> &mut [u32] {
        &mut self.pixels
    }

    pub fn into_pixels(self) -> Vec<u32> {
        self.pixels
    }

    pub fn bounds(&self) -> RectI {
        RectI::new(0, 0, self.width, self.height)
    }

    pub fn byte_size(&self) -> i64 {
        self.width as i64 * self.height as i64 * 4
    }

    pub fn contains(&self, x: i32, y: i32) -> bool {
        (x as u32) < self.width as u32 && (y as u32) < self.height as u32
    }

    fn index(&self, x: i32, y: i32) -> usize {
        (y * self.width + x) as usize
    }

    /// The pixel at a position inside the buffer.
    pub fn get(&self, x: i32, y: i32) -> u32 {
        self.pixels[self.index(x, y)]
    }

    pub fn set(&mut self, x: i32, y: i32, color: u32) {
        let i = self.index(x, y);
        self.pixels[i] = color;
    }

    pub fn get_or_default(&self, x: i32, y: i32) -> u32 {
        if self.contains(x, y) { self.pixels[self.index(x, y)] } else { 0 }
    }

    pub fn clear(&mut self) {
        self.pixels.fill(0);
    }

    pub fn fill(&mut self, color: u32) {
        self.pixels.fill(color);
    }

    /// The part of an area inside the buffer, or [`RectI::EMPTY`].
    pub fn clip(&self, area: RectI) -> RectI {
        let l = area.left.max(0);
        let t = area.top.max(0);
        let r = area.right.min(self.width);
        let b = area.bottom.min(self.height);
        if r > l && b > t { RectI::new(l, t, r, b) } else { RectI::EMPTY }
    }

    /// Copies an area from a buffer of the same size.
    pub fn copy_from(&mut self, source: &PixelBuffer, area: RectI) {
        let area = self.clip(area);
        if area.is_empty() {
            return;
        }
        for y in area.top..area.bottom {
            let start = (y * self.width + area.left) as usize;
            let end = start + area.width() as usize;
            self.pixels[start..end].copy_from_slice(&source.pixels[start..end]);
        }
    }

    /// True when every pixel is fully transparent.
    pub fn is_empty(&self) -> bool {
        self.pixels.iter().all(|p| p >> 24 == 0)
    }

    /// The smallest rectangle holding every pixel that is not fully transparent, or `None` when there is none.
    pub fn content_bounds(&self) -> Option<RectI> {
        let (mut min_x, mut min_y, mut max_x, mut max_y) = (self.width, self.height, -1, -1);
        for y in 0..self.height {
            let row = (y * self.width) as usize;
            for x in 0..self.width {
                if self.pixels[row + x as usize] >> 24 == 0 {
                    continue;
                }
                min_x = min_x.min(x);
                max_x = max_x.max(x);
                min_y = min_y.min(y);
                max_y = y;
            }
        }
        if max_x < 0 { None } else { Some(RectI::new(min_x, min_y, max_x + 1, max_y + 1)) }
    }

    /// Copies an area into a new buffer; parts outside this buffer stay transparent.
    pub fn crop(&self, area: RectI) -> PixelBuffer {
        let mut result = PixelBuffer::new(area.width(), area.height());
        result.blit(self, -area.left, -area.top, false, 255);
        result
    }

    /// Draws another buffer at an offset, either replacing pixels or compositing over them.
    pub fn blit(&mut self, source: &PixelBuffer, dx: i32, dy: i32, blend: bool, opacity: i32) {
        let x0 = dx.max(0);
        let y0 = dy.max(0);
        let x1 = self.width.min(dx + source.width);
        let y1 = self.height.min(dy + source.height);
        for y in y0..y1 {
            let src_row = (y - dy) * source.width - dx;
            let dst_row = y * self.width;
            if !blend {
                if x1 > x0 {
                    let (s, d, n) = ((src_row + x0) as usize, (dst_row + x0) as usize, (x1 - x0) as usize);
                    self.pixels[d..d + n].copy_from_slice(&source.pixels[s..s + n]);
                }
                continue;
            }
            for x in x0..x1 {
                let s = source.pixels[(src_row + x) as usize];
                if s >> 24 != 0 {
                    let d = (dst_row + x) as usize;
                    self.pixels[d] = argb::over(self.pixels[d], s, opacity);
                }
            }
        }
    }

    pub fn content_equals(&self, other: &PixelBuffer) -> bool {
        self == other
    }

    /// Scales with nearest neighbour sampling, the only resampling that keeps pixel art crisp.
    pub fn scale_nearest(&self, width: i32, height: i32) -> PixelBuffer {
        let mut result = PixelBuffer::new(width, height);
        let (rw, rh) = (result.width, result.height);
        for y in 0..rh {
            let sy = (self.height - 1).min(((y as f64 + 0.5) * self.height as f64 / rh as f64) as i32);
            for x in 0..rw {
                let sx = (self.width - 1).min(((x as f64 + 0.5) * self.width as f64 / rw as f64) as i32);
                result.pixels[(y * rw + x) as usize] = self.pixels[(sy * self.width + sx) as usize];
            }
        }
        result
    }

    pub fn flip_horizontal(&self) -> PixelBuffer {
        let mut result = PixelBuffer::new(self.width, self.height);
        for y in 0..self.height {
            for x in 0..self.width {
                result.pixels[(y * self.width + (self.width - 1 - x)) as usize] = self.pixels[(y * self.width + x) as usize];
            }
        }
        result
    }

    pub fn flip_vertical(&self) -> PixelBuffer {
        let mut result = PixelBuffer::new(self.width, self.height);
        let w = self.width as usize;
        for y in 0..self.height as usize {
            let dst = (self.height as usize - 1 - y) * w;
            result.pixels[dst..dst + w].copy_from_slice(&self.pixels[y * w..y * w + w]);
        }
        result
    }

    /// Rotates by a multiple of 90 degrees clockwise.
    pub fn rotate90(&self, quarter_turns: i32) -> PixelBuffer {
        let turns = quarter_turns.rem_euclid(4);
        if turns == 0 {
            return self.clone();
        }
        let swap = turns != 2;
        let mut result = if swap { PixelBuffer::new(self.height, self.width) } else { PixelBuffer::new(self.width, self.height) };
        for y in 0..self.height {
            for x in 0..self.width {
                let (nx, ny) = match turns {
                    1 => (self.height - 1 - y, x),
                    2 => (self.width - 1 - x, self.height - 1 - y),
                    _ => (y, self.width - 1 - x),
                };
                result.pixels[(ny * result.width + nx) as usize] = self.pixels[(y * self.width + x) as usize];
            }
        }
        result
    }
}
