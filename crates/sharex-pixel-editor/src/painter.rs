//! Paints on a cel buffer (`Core/Painter.cs`). Every pixel is computed from the buffer as it was before the stroke,
//! so overlapping parts of one stroke never build up and a shape preview can be undone by restoring an area.
//!
//! The C# painter holds the target buffer; here each call takes it, so the window can paint straight into
//! `Sprite::get_writable` while the stroke runs. `original` is the cel as it was when the stroke began (an `Arc` clone
//! of `Sprite::get_buffer`, or an empty buffer for a new cel).

use std::collections::HashMap;
use std::sync::Arc;

use crate::argb;
use crate::buffer::PixelBuffer;
use crate::geometry::{PointI, RectI};
use crate::palettes;
use crate::raster;
use crate::selection::SelectionMask;

/// How a painted colour is combined with the pixel under it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Ink {
    /// Composites the colour over the pixel.
    #[default]
    Normal,
    /// Writes the colour and its alpha as they are.
    Replace,
    /// Recolours existing pixels and keeps their alpha; transparent pixels stay transparent.
    LockAlpha,
    /// Paints only where the layer is still transparent or translucent.
    Behind,
    Erase,
    /// Moves a pixel to the next lighter colour of the palette.
    Lighten,
    /// Moves a pixel to the next darker colour of the palette.
    Darken,
    /// Replaces only pixels of the secondary colour.
    ReplaceColor,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum BrushPattern {
    #[default]
    Solid,
    Checker,
    Sparse,
    Dense,
    HorizontalLines,
    VerticalLines,
    Diagonal,
    Dots,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum SymmetryMode {
    #[default]
    None,
    Horizontal,
    Vertical,
    Both,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum DitherMode {
    #[default]
    None,
    Bayer4,
    Bayer8,
}

/// Whether a brush pattern paints a pixel.
pub fn pattern_hit(pattern: BrushPattern, x: i32, y: i32) -> bool {
    match pattern {
        BrushPattern::Checker => ((x + y) & 1) == 0,
        BrushPattern::Sparse => (x & 1) == 0 && (y & 1) == 0,
        BrushPattern::Dense => (x & 1) == 0 || (y & 1) == 0,
        BrushPattern::HorizontalLines => (y & 1) == 0,
        BrushPattern::VerticalLines => (x & 1) == 0,
        BrushPattern::Diagonal => ((x + y) & 3) == 0,
        BrushPattern::Dots => ((x & 3) == 0 && (y & 3) == 0) || ((x & 3) == 2 && (y & 3) == 2),
        BrushPattern::Solid => true,
    }
}

fn grow(rect: &mut RectI, x: i32, y: i32) {
    if rect.is_empty() {
        *rect = RectI::new(x, y, x + 1, y + 1);
        return;
    }
    if x < rect.left {
        rect.left = x;
    }
    if x >= rect.right {
        rect.right = x + 1;
    }
    if y < rect.top {
        rect.top = y;
    }
    if y >= rect.bottom {
        rect.bottom = y + 1;
    }
}

pub struct Painter {
    original: Arc<PixelBuffer>,
    width: i32,
    height: i32,
    dirty: RectI,
    total: RectI,
    snapped: HashMap<u32, u32>,
    pub color: u32,
    /// The colour the `ReplaceColor` ink looks for.
    pub secondary_color: u32,
    pub ink: Ink,
    pub opacity: i32,
    pub tip: Vec<PointI>,
    pub pattern: BrushPattern,
    pub clip: Option<Arc<SelectionMask>>,
    pub symmetry: SymmetryMode,
    /// Twice the position of the mirror axes, so an axis can sit on a pixel edge or through a pixel centre.
    pub axis_x2: i32,
    pub axis_y2: i32,
    pub tiled_x: bool,
    pub tiled_y: bool,
    pub palette: Option<Vec<u32>>,
    pub tolerance: i32,
    /// When set, every painted colour is replaced by the nearest of these colours, so the sprite keeps to its palette.
    pub snap_palette: Option<Vec<u32>>,
}

impl Painter {
    /// A painter for a cel whose pixels were `original` when the stroke began; the target passed to each call must be
    /// the same size.
    pub fn new(original: Arc<PixelBuffer>) -> Self {
        let (width, height) = (original.width(), original.height());
        Self {
            original,
            width,
            height,
            dirty: RectI::EMPTY,
            total: RectI::EMPTY,
            snapped: HashMap::new(),
            color: argb::BLACK,
            secondary_color: 0,
            ink: Ink::Normal,
            opacity: 255,
            tip: vec![PointI::new(0, 0)],
            pattern: BrushPattern::Solid,
            clip: None,
            symmetry: SymmetryMode::None,
            axis_x2: 0,
            axis_y2: 0,
            tiled_x: false,
            tiled_y: false,
            palette: None,
            tolerance: 0,
            snap_palette: None,
        }
    }

    pub fn original(&self) -> &Arc<PixelBuffer> {
        &self.original
    }

    /// Returns the area changed since the last call and starts a new one.
    pub fn take_dirty(&mut self) -> RectI {
        std::mem::replace(&mut self.dirty, RectI::EMPTY)
    }

    /// Everything this painter has touched.
    pub fn total_dirty(&self) -> RectI {
        self.total
    }

    fn mark_dirty(&mut self, x: i32, y: i32) {
        grow(&mut self.dirty, x, y);
        grow(&mut self.total, x, y);
    }

    /// Paints one pixel and its mirror images.
    pub fn pixel(&mut self, target: &mut PixelBuffer, x: i32, y: i32) {
        self.plot(target, x, y);
        if self.symmetry == SymmetryMode::None {
            return;
        }
        let (mx, my) = (self.axis_x2 - 1 - x, self.axis_y2 - 1 - y);
        if matches!(self.symmetry, SymmetryMode::Horizontal | SymmetryMode::Both) {
            self.plot(target, mx, y);
        }
        if matches!(self.symmetry, SymmetryMode::Vertical | SymmetryMode::Both) {
            self.plot(target, x, my);
        }
        if self.symmetry == SymmetryMode::Both {
            self.plot(target, mx, my);
        }
    }

    fn plot(&mut self, target: &mut PixelBuffer, mut x: i32, mut y: i32) {
        if self.tiled_x {
            x = x.rem_euclid(self.width);
        }
        if self.tiled_y {
            y = y.rem_euclid(self.height);
        }
        if (x as u32) >= self.width as u32 || (y as u32) >= self.height as u32 {
            return;
        }
        let i = (y * self.width + x) as usize;
        if self.clip.as_ref().is_some_and(|c| !c.data()[i]) {
            return;
        }
        if self.pattern != BrushPattern::Solid && !pattern_hit(self.pattern, x, y) {
            return;
        }
        let before = self.original.pixels()[i];
        let mut after = self.apply(before);
        if after >> 24 == 0 {
            after = 0;
        } else if self.snap_palette.as_ref().is_some_and(|p| !p.is_empty()) && after != before {
            after = self.snap(after);
        }
        if target.pixels()[i] == after {
            return;
        }
        target.pixels_mut()[i] = after;
        self.mark_dirty(x, y);
    }

    /// The nearest opaque palette colour, keeping full transparency out of the palette's way.
    fn snap(&mut self, color: u32) -> u32 {
        if let Some(&snapped) = self.snapped.get(&color) {
            return snapped;
        }
        let palette = self.snap_palette.as_deref().unwrap_or(&[]);
        // Translucent results become opaque or transparent, as an indexed image would hold them.
        let snapped = if argb::a(color) < 128 { 0 } else { argb::opaque(palette[palettes::nearest(palette, argb::opaque(color))]) };
        self.snapped.insert(color, snapped);
        snapped
    }

    fn apply(&self, before: u32) -> u32 {
        let scaled_alpha = || (argb::a(self.color) * self.opacity + 127) / 255;
        match self.ink {
            Ink::Replace => argb::with_alpha(self.color, scaled_alpha()),
            Ink::LockAlpha => {
                if before >> 24 == 0 {
                    0
                } else {
                    argb::with_alpha(argb::over(argb::opaque(before), argb::opaque(self.color), scaled_alpha()), argb::a(before))
                }
            }
            Ink::Behind => argb::over(argb::with_alpha(self.color, scaled_alpha()), before, 255),
            Ink::Erase => {
                if self.opacity >= 255 {
                    0
                } else {
                    argb::with_alpha(before, argb::a(before) * (255 - self.opacity) / 255)
                }
            }
            Ink::Lighten => self.shade(before, 1),
            Ink::Darken => self.shade(before, -1),
            Ink::ReplaceColor => {
                let limit = self.tolerance as i64 * self.tolerance as i64 * 12;
                if argb::distance(before, self.secondary_color) as i64 <= limit { argb::over(before, self.color, self.opacity) } else { before }
            }
            Ink::Normal => argb::over(before, self.color, self.opacity),
        }
    }

    /// Steps a colour along the palette by brightness, or shifts its lightness when it is not a palette colour.
    fn shade(&self, color: u32, direction: i32) -> u32 {
        if color >> 24 == 0 {
            return color;
        }
        if let Some(palette) = &self.palette
            && let Some(index) = palette.iter().position(|&p| (p & 0xFF_FFFF) == (color & 0xFF_FFFF))
        {
            // The neighbour in the palette that is next in brightness, preferring colours of a similar hue.
            let luma = argb::luma(color);
            let mut best = color;
            let mut best_score = i64::MAX;
            for (i, &p) in palette.iter().enumerate() {
                let delta = (argb::luma(p) - luma) * direction;
                if delta <= 0 || p >> 24 == 0 {
                    continue;
                }
                let score = argb::distance(argb::opaque(p), argb::opaque(color)) as i64 + (i as i64 - index as i64).abs() * 64;
                if score < best_score {
                    best_score = score;
                    best = p;
                }
            }
            return argb::with_alpha(best, argb::a(color));
        }
        let (h, s, l) = argb::to_hsl(color);
        argb::from_hsl(h, s, l + direction as f32 * 0.08, argb::a(color))
    }

    /// Stamps the brush tip at a position.
    pub fn stamp(&mut self, target: &mut PixelBuffer, x: i32, y: i32) {
        for k in 0..self.tip.len() {
            let p = self.tip[k];
            self.pixel(target, x + p.x, y + p.y);
        }
    }

    pub fn line(&mut self, target: &mut PixelBuffer, x0: i32, y0: i32, x1: i32, y1: i32) {
        raster::line(x0, y0, x1, y1, &mut |x, y| self.stamp(target, x, y));
    }

    pub fn rect(&mut self, target: &mut PixelBuffer, x0: i32, y0: i32, x1: i32, y1: i32, filled: bool) {
        if filled {
            raster::rect(x0, y0, x1, y1, true, &mut |x, y| self.pixel(target, x, y));
        } else {
            raster::rect(x0, y0, x1, y1, false, &mut |x, y| self.stamp(target, x, y));
        }
    }

    pub fn ellipse(&mut self, target: &mut PixelBuffer, x0: i32, y0: i32, x1: i32, y1: i32, filled: bool) {
        if filled {
            raster::ellipse(x0, y0, x1, y1, true, &mut |x, y| self.pixel(target, x, y));
        } else {
            raster::ellipse(x0, y0, x1, y1, false, &mut |x, y| self.stamp(target, x, y));
        }
    }

    pub fn polygon(&mut self, target: &mut PixelBuffer, points: &[PointI], filled: bool) {
        if filled {
            raster::fill_polygon(points, &mut |x, y| self.pixel(target, x, y));
        } else {
            for i in 0..points.len() {
                let (p, q) = (points[i], points[(i + 1) % points.len()]);
                self.line(target, p.x, p.y, q.x, q.y);
            }
        }
    }

    pub fn fill_region(&mut self, target: &mut PixelBuffer, region: &[bool]) {
        for y in 0..self.height {
            for x in 0..self.width {
                if region[(y * self.width + x) as usize] {
                    self.pixel(target, x, y);
                }
            }
        }
    }

    /// Fills the clip area (or everything, or `region`) with a gradient between two colours.
    #[allow(clippy::too_many_arguments)]
    pub fn gradient(
        &mut self,
        target: &mut PixelBuffer,
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        from: u32,
        to: u32,
        radial: bool,
        dither: DitherMode,
        region: Option<&[bool]>,
    ) {
        let (dx, dy) = (x1 - x0, y1 - y0);
        let length_squared = dx * dx + dy * dy;
        let length = length_squared.sqrt();
        let (ink, color) = (self.ink, self.color);
        self.ink = if self.ink == Ink::LockAlpha { Ink::LockAlpha } else { Ink::Normal };
        for y in 0..self.height {
            for x in 0..self.width {
                if region.is_some_and(|r| !r[(y * self.width + x) as usize]) {
                    continue;
                }
                let (px, py) = (x as f32 + 0.5 - x0, y as f32 + 0.5 - y0);
                let t = if length_squared <= 0.0 {
                    1.0
                } else if radial {
                    (px * px + py * py).sqrt() / length
                } else {
                    (px * dx + py * dy) / length_squared
                };
                let t = t.clamp(0.0, 1.0);
                self.color = if dither == DitherMode::None {
                    argb::lerp(from, to, t)
                } else if t > raster::bayer_threshold(x, y, dither == DitherMode::Bayer8) {
                    to
                } else {
                    from
                };
                if self.color >> 24 != 0 {
                    self.plot(target, x, y);
                }
            }
        }
        self.ink = ink;
        self.color = color;
    }

    /// Puts the pixels of an area back to how they were before the stroke.
    pub fn restore(&mut self, target: &mut PixelBuffer, area: RectI) {
        let area = target.clip(area);
        if area.is_empty() {
            return;
        }
        target.copy_from(&self.original, area);
        self.dirty = if self.dirty.is_empty() { area } else { RectI::union(self.dirty, area) };
    }

    /// Undoes everything painted so far, for redrawing a shape preview.
    pub fn restore_all(&mut self, target: &mut PixelBuffer) {
        if self.total.is_empty() {
            return;
        }
        let area = self.total;
        self.restore(target, area);
        self.total = RectI::EMPTY;
    }

    /// Undoes one stamp of the brush tip, used by pixel-perfect strokes to remove corner pixels.
    pub fn restore_stamp(&mut self, target: &mut PixelBuffer, x: i32, y: i32) {
        for k in 0..self.tip.len() {
            let p = self.tip[k];
            let (px, py) = (x + p.x, y + p.y);
            let (mx, my) = (self.axis_x2 - 1 - px, self.axis_y2 - 1 - py);
            self.restore_one(target, px, py);
            if matches!(self.symmetry, SymmetryMode::Horizontal | SymmetryMode::Both) {
                self.restore_one(target, mx, py);
            }
            if matches!(self.symmetry, SymmetryMode::Vertical | SymmetryMode::Both) {
                self.restore_one(target, px, my);
            }
            if self.symmetry == SymmetryMode::Both {
                self.restore_one(target, mx, my);
            }
        }
    }

    fn restore_one(&mut self, target: &mut PixelBuffer, mut px: i32, mut py: i32) {
        if self.tiled_x {
            px = px.rem_euclid(self.width);
        }
        if self.tiled_y {
            py = py.rem_euclid(self.height);
        }
        if (px as u32) >= self.width as u32 || (py as u32) >= self.height as u32 {
            return;
        }
        let i = (py * self.width + px) as usize;
        if target.pixels()[i] == self.original.pixels()[i] {
            return;
        }
        target.pixels_mut()[i] = self.original.pixels()[i];
        self.mark_dirty(px, py);
    }
}
