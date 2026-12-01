//! The A8 bitmap the scan converters blit into, with what Skia's raster pipeline blitter does there for an opaque
//! white paint in Source Over (an A8 device is not a legacy blitter in m119), every write clipped to the bitmap
//! (`SkRectClipBlitter` on the device bounds).
//!
//! It can also record, for [`super::fill_path_coverage`], which pixels the pipeline blitter of a shader would draw
//! through a mask (`blitMask`, `blitV`, `blitAntiH2`) rather than as a run (`blitH`, `blitRect`, and `blitAntiH` at
//! full coverage): the two round differently on an 8-bit colour target. That record never changes the A8 pixels.
//!
//! And it can log every write with the blitter call that made it ([`Op`]), for [`crate::sk_canvas`] to replay onto a
//! colour bitmap with the legacy ARGB32 blitters, whose rounding depends on the call.

use tiny_skia::{IntRect, Rect};

/// The blitter call a write came through, as a solid colour blitter on a 32-bit device tells them apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    /// `blitH`, `blitRect` and `blitAntiH` (a run of one coverage).
    Run,
    /// `blitAntiH2` and `blitAntiV2`.
    Pair,
    /// `blitV`.
    V,
    /// `blitMask` with an A8 mask.
    Mask,
}

/// One write: a pixel, its coverage and the call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Write {
    pub x: i32,
    pub y: i32,
    pub alpha: u8,
    pub op: Op,
}

pub struct Target {
    /// The device: every write outside 0..`width` x 0..`height` is dropped.
    pub width: i32,
    pub height: i32,
    /// The stored pixels: `cols` x `rows` from (`left`, `top`), the whole device unless [`Target::window`] chose a
    /// part of it. Writes outside it are dropped too, so it must hold everything the fill can reach.
    pub left: i32,
    pub top: i32,
    pub cols: i32,
    pub data: Vec<u8>,
    /// For each stored pixel, whether its last write went through `blitMask`; tracked only when `Some`.
    pub masked: Option<Vec<bool>>,
    /// Whether `SkScanClipper` wrapped the blitter in an `SkRectClipBlitter` (the path's bounds cross the clip's
    /// left or right side). That wrapper has no `blitAntiH2`, so a pair goes through its `blitAntiH` as runs, and it
    /// turns a clipped `blitAntiRect`'s cut side to 255. Only the `masked` record depends on it.
    pub rect_clipped: bool,
    /// The clip's bounds, which `SkRectClipBlitter` cuts to: the device unless the draw sets a smaller one.
    pub clip_rect: IntRect,
    /// Every write on the device in order, when `Some`.
    pub log: Option<Vec<Write>>,
}

impl Target {
    pub fn new(width: i32, height: i32) -> Self {
        Self::window(width, height, IntRect::from_xywh(0, 0, width.max(1) as u32, height.max(1) as u32).expect("size"), false)
    }

    /// A `width` x `height` device that stores only `window` (which must lie on it), recording which pixels a
    /// pipeline blitter draws through a mask when `track_masks`.
    pub fn window(width: i32, height: i32, window: IntRect, track_masks: bool) -> Self {
        let (cols, rows) = (window.width() as i32, window.height() as i32);
        let n = cols.max(0) as usize * rows.max(0) as usize;
        let (cols, n) = if width <= 0 || height <= 0 { (0, 0) } else { (cols, n) };
        Target {
            width,
            height,
            left: window.left(),
            top: window.top(),
            cols,
            data: vec![0; n],
            masked: track_masks.then(|| vec![false; n]),
            rect_clipped: false,
            clip_rect: IntRect::from_xywh(0, 0, width.max(1) as u32, height.max(1) as u32).expect("size"),
            log: None,
        }
    }

    /// A `width` x `height` device that stores no pixels and only logs its writes.
    pub fn log_only(width: i32, height: i32) -> Self {
        let mut t = Self::window(width, height, IntRect::from_xywh(0, 0, 1, 1).expect("size"), false);
        t.cols = 0;
        t.data = Vec::new();
        t.log = Some(Vec::new());
        t
    }

    /// One pixel at coverage `c`: the opaque white source scaled to `c`, then Source Over in the 8-bit pipeline,
    /// `d = c + (d * (255 - c) + 255) >> 8` (its `div255`). A shader's pipeline blitter draws a pair, a `blitV` and
    /// a mask through `blitMask`.
    #[inline]
    fn over(&mut self, x: i32, y: i32, c: u8, op: Op) {
        if x < 0 || y < 0 || x >= self.width || y >= self.height {
            return;
        }
        // A pair is blended even where one of its alphas is 0; the other calls skip a zero coverage.
        if let Some(log) = &mut self.log
            && (c != 0 || op == Op::Pair)
        {
            log.push(Write { x, y, alpha: c, op });
        }
        if c == 0 {
            return;
        }
        let via_mask = op != Op::Run;
        let (cx, cy) = (x - self.left, y - self.top);
        if cx < 0 || cy < 0 || cx >= self.cols {
            return;
        }
        let i = cy as usize * self.cols as usize + cx as usize;
        let Some(d) = self.data.get_mut(i) else { return };
        // The 8-bit pipeline: coverage scales the opaque source to `c`, then `srcover` with `(v + 255) >> 8`.
        *d = (c as u32 + ((*d as u32 * (255 - c as u32) + 255) >> 8)) as u8;
        if let Some(m) = &mut self.masked {
            m[i] = via_mask;
        }
    }

    pub fn blit_h(&mut self, x: i32, y: i32, width: i32) {
        for i in 0..width {
            self.over(x + i, y, 255, Op::Run);
        }
    }

    /// `blitAntiH` with its runs expanded: one alpha a pixel from `x`.
    pub fn blit_anti_h(&mut self, x: i32, y: i32, alphas: &[u8]) {
        // The pipeline blitter draws a full run with `blitRect`.
        for (i, &a) in alphas.iter().enumerate() {
            self.over(x + i as i32, y, a, Op::Run);
        }
    }

    /// `blitAntiH2`: two pixels through a mask, or as runs through `SkRectClipBlitter`'s `blitAntiH`.
    pub fn blit_anti_h2(&mut self, x: i32, y: i32, a0: u8, a1: u8) {
        let op = if self.rect_clipped { Op::Run } else { Op::Pair };
        self.over(x, y, a0, op);
        self.over(x + 1, y, a1, op);
    }

    /// `blitAntiV2`: (`x`, `y`) and the pixel below, through a mask, or as runs through `SkRectClipBlitter`.
    pub fn blit_anti_v2(&mut self, x: i32, y: i32, a0: u8, a1: u8) {
        let op = if self.rect_clipped { Op::Run } else { Op::Pair };
        self.over(x, y, a0, op);
        self.over(x, y + 1, a1, op);
    }

    /// `blitAntiH` with one run of `width` pixels at `alpha`.
    pub fn blit_anti_run(&mut self, x: i32, y: i32, width: i32, alpha: u8) {
        for i in 0..width {
            self.over(x + i, y, alpha, Op::Run);
        }
    }

    /// `blitV`, which the pipeline blitter draws through a mask, at full coverage too.
    pub fn blit_v(&mut self, x: i32, y: i32, height: i32, alpha: u8) {
        for i in 0..height {
            self.over(x, y + i, alpha, Op::V);
        }
    }

    pub fn blit_rect(&mut self, x: i32, y: i32, width: i32, height: i32) {
        for j in 0..height {
            self.blit_h(x, y + j, width);
        }
    }

    /// `blitAntiRect`, through `SkRectClipBlitter`'s when the blitter is wrapped in one.
    pub fn blit_anti_rect(&mut self, x: i32, y: i32, width: i32, height: i32, left_alpha: u8, right_alpha: u8) {
        if !self.rect_clipped {
            return self.blit_anti_rect_unclipped(x, y, width, height, left_alpha, right_alpha);
        }
        // `SkRectClipBlitter::blitAntiRect`: the rectangle is `width + 2` wide; a side cut by the clip becomes 255.
        let c = self.clip_rect;
        let (l, t) = (x.max(c.left()), y.max(c.top()));
        let (r, b) = ((x + width + 2).min(c.right()), (y + height).min(c.bottom()));
        if l >= r || t >= b {
            return;
        }
        let la = if l != x { 255 } else { left_alpha };
        let ra = if r != x + width + 2 { 255 } else { right_alpha };
        if la == 255 && ra == 255 {
            self.blit_rect(l, t, r - l, b - t);
        } else if r - l == 1 {
            self.blit_v(l, t, b - t, if l == x { la } else { ra });
        } else {
            self.blit_anti_rect_unclipped(l, t, r - l - 2, b - t, la, ra);
        }
    }

    /// `SkBlitter::blitAntiRect`.
    fn blit_anti_rect_unclipped(&mut self, mut x: i32, y: i32, width: i32, height: i32, left_alpha: u8, right_alpha: u8) {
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
                self.over(x, y, mask[((y - top) * width + (x - left)) as usize], Op::Mask);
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
