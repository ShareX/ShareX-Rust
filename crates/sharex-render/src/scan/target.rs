//! The A8 bitmap the scan converters blit into, with what Skia's raster pipeline blitter does there for an opaque
//! white paint in Source Over (an A8 device is not a legacy blitter in m119), every write clipped to the bitmap
//! (`SkRectClipBlitter` on the device bounds).

use tiny_skia::{IntRect, Rect};

pub struct Target {
    pub width: i32,
    pub height: i32,
    pub data: Vec<u8>,
}

impl Target {
    pub fn new(width: i32, height: i32) -> Self {
        Target { width, height, data: vec![0; width.max(0) as usize * height.max(0) as usize] }
    }

    /// One pixel at coverage `c`: the opaque white source scaled to `c`, then Source Over in the 8-bit pipeline,
    /// `d = c + (d * (255 - c) + 255) >> 8` (its `div255`).
    #[inline]
    fn over(&mut self, x: i32, y: i32, c: u8) {
        if c == 0 || x < 0 || y < 0 || x >= self.width || y >= self.height {
            return;
        }
        let d = &mut self.data[y as usize * self.width as usize + x as usize];
        // The 8-bit pipeline: coverage scales the opaque source to `c`, then `srcover` with `(v + 255) >> 8`.
        *d = (c as u32 + ((*d as u32 * (255 - c as u32) + 255) >> 8)) as u8;
    }

    pub fn blit_h(&mut self, x: i32, y: i32, width: i32) {
        for i in 0..width {
            self.over(x + i, y, 255);
        }
    }

    /// `blitAntiH` with its runs expanded: one alpha a pixel from `x`.
    pub fn blit_anti_h(&mut self, x: i32, y: i32, alphas: &[u8]) {
        for (i, &a) in alphas.iter().enumerate() {
            self.over(x + i as i32, y, a);
        }
    }

    pub fn blit_v(&mut self, x: i32, y: i32, height: i32, alpha: u8) {
        if alpha == 255 {
            self.blit_rect(x, y, 1, height);
        } else {
            for i in 0..height {
                self.over(x, y + i, alpha);
            }
        }
    }

    pub fn blit_rect(&mut self, x: i32, y: i32, width: i32, height: i32) {
        for j in 0..height {
            self.blit_h(x, y + j, width);
        }
    }

    /// `SkBlitter::blitAntiRect`.
    pub fn blit_anti_rect(&mut self, mut x: i32, y: i32, width: i32, height: i32, left_alpha: u8, right_alpha: u8) {
        if left_alpha > 0 {
            self.blit_v(x, y, height, left_alpha);
        }
        x += 1;
        if width > 0 {
            self.blit_rect(x, y, width, height);
            x += width;
        }
        if right_alpha > 0 {
            self.blit_v(x, y, height, right_alpha);
        }
    }

    /// `blitMask` of an A8 mask whose top-left pixel is at (`left`, `top`), cut to `clip`.
    pub fn blit_mask(&mut self, mask: &[u8], left: i32, top: i32, width: i32, height: i32, clip: IntRect) {
        for y in clip.top().max(top)..clip.bottom().min(top + height) {
            for x in clip.left().max(left)..clip.right().min(left + width) {
                self.over(x, y, mask[((y - top) * width + (x - left)) as usize]);
            }
        }
    }

    /// `SkBlitter::blitFatAntiRect`.
    pub fn blit_fat_anti_rect(&mut self, rect: Rect) {
        let to_alpha = |a: f32| {
            let alpha = (a * 255.0) as u8;
            if alpha > 247 { 0xFF } else if alpha < 8 { 0 } else { alpha }
        };
        let (bl, bt) = (rect.left().floor() as i32, rect.top().floor() as i32);
        let (br, bb) = (rect.right().ceil() as i32, rect.bottom().ceil() as i32);
        let (bw, bh) = (br - bl, bb - bt);
        if bh == 0 {
            return;
        }
        let partial_l = (bl + 1) as f32 - rect.left();
        let partial_r = rect.right() - (br - 1) as f32;
        let mut partial_t = (bt + 1) as f32 - rect.top();
        let partial_b = rect.bottom() - (bb - 1) as f32;
        if bh == 1 {
            partial_t = rect.bottom() - rect.top();
        }
        let row = |l: u8, m: u8, r: u8| {
            let mut v = vec![m; bw as usize];
            v[0] = l;
            v[bw as usize - 1] = r;
            v
        };
        self.blit_anti_h(bl, bt, &row(to_alpha(partial_l * partial_t), to_alpha(partial_t), to_alpha(partial_r * partial_t)));
        if bh > 2 {
            self.blit_anti_rect(bl, bt + 1, bw - 2, bh - 2, to_alpha(partial_l), to_alpha(partial_r));
        }
        if bh > 1 {
            self.blit_anti_h(bl, bb - 1, &row(to_alpha(partial_l * partial_b), to_alpha(partial_b), to_alpha(partial_r * partial_b)));
        }
    }
}
