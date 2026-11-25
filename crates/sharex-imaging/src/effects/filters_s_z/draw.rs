//! Small `SKCanvas` equivalents the border and frame effects of this module draw with.

#![allow(dead_code)]

use super::prelude::*;
use tiny_skia::{GradientStop, IntRect, Mask, Paint, PathBuilder, Pixmap, PixmapPaint, Point, Rect, Shader, SpreadMode, Stroke, Transform};

/// `canvas.DrawRect(x, y, w, h, paint)` with a fill paint.
pub(super) fn fill_rect_xywh(target: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, paint: &Paint) {
    if let Some(r) = Rect::from_xywh(x, y, w, h) {
        target.fill_rect(r, paint, Transform::identity(), None);
    }
}

/// `canvas.DrawRect(x, y, w, h, paint)` with a stroke paint of `width`.
pub(super) fn stroke_rect_xywh(target: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, width: f32, paint: &Paint) {
    if let Some(r) = Rect::from_xywh(x, y, w, h) {
        let path = PathBuilder::from_rect(r);
        let stroke = Stroke { width, ..Default::default() };
        target.stroke_path(&path, paint, &stroke, Transform::identity(), None);
    }
}

/// `SKShader.CreateLinearGradient(start, end, colors, Clamp)` with evenly spaced stops.
pub(super) fn linear_gradient(start: Point, end: Point, colors: &[Px]) -> Option<Shader<'static>> {
    tiny_skia::LinearGradient::new(start, end, stops(colors), SpreadMode::Pad, Transform::identity())
}

/// `SKShader.CreateRadialGradient(center, radius, colors, Clamp)` with evenly spaced stops.
pub(super) fn radial_gradient(center: Point, radius: f32, colors: &[Px]) -> Option<Shader<'static>> {
    tiny_skia::RadialGradient::new(center, center, radius, stops(colors), SpreadMode::Pad, Transform::identity())
}

/// Evenly spaced gradient stops. Skia fades a color into a fully transparent stop without darkening it (measured:
/// a white to `SKColors.Transparent` highlight stays white), so a transparent stop takes its neighbor's color.
fn stops(colors: &[Px]) -> Vec<GradientStop> {
    let n = colors.len().max(2) - 1;
    colors
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let mut c = *c;
            if c[3] == 0 {
                let neighbor = colors[..i].iter().rev().chain(colors[i + 1..].iter()).find(|p| p[3] > 0);
                if let Some(p) = neighbor {
                    c = [p[0], p[1], p[2], 0];
                }
            }
            GradientStop::new(i as f32 / n as f32, color(c))
        })
        .collect()
}

/// A part of a canvas drawn on as if the canvas were clipped to it (`canvas.ClipRect` of whole pixels): the part is
/// copied out, drawn on with canvas coordinates, and copied back.
pub(super) struct ClipLayer {
    pub pixmap: Pixmap,
    pub ox: f32,
    pub oy: f32,
}

impl ClipLayer {
    /// A canvas point in the layer's coordinates.
    pub fn local(&self, x: f32, y: f32) -> Point {
        Point::from_xy(x - self.ox, y - self.oy)
    }

    pub fn transform(&self) -> Transform {
        Transform::from_translate(-self.ox, -self.oy)
    }

    /// `DrawRect` with an antialiased paint whose shader is in layer coordinates (see [`ClipLayer::local`]).
    pub fn fill_rect_shader(&mut self, x: f32, y: f32, w: f32, h: f32, shader: Shader<'static>) {
        let paint = Paint { shader, anti_alias: true, ..Default::default() };
        self.fill_rect(x, y, w, h, &paint);
    }

    pub fn fill_rect(&mut self, x: f32, y: f32, w: f32, h: f32, paint: &Paint) {
        if let Some(r) = Rect::from_xywh(x - self.ox, y - self.oy, w, h) {
            self.pixmap.fill_rect(r, paint, Transform::identity(), None);
        }
    }

    /// `DrawRect` with `SKMaskFilter.CreateBlur(Normal, sigma)` and an antialiased solid `color`.
    pub fn fill_rect_blurred(&mut self, x: f32, y: f32, w: f32, h: f32, color: Px, sigma: f32) {
        let Some(r) = Rect::from_xywh(x - self.ox, y - self.oy, w, h) else { return };
        let path = PathBuilder::from_rect(r);
        fill_path_blurred(&mut self.pixmap, &path, color, sigma, Transform::identity());
    }
}

/// Runs `draw` on the `w` x `h` part of `canvas` at (`x`, `y`), clipped to it.
pub(super) fn with_clip(canvas: &mut Pixmap, x: i32, y: i32, w: i32, h: i32, draw: impl FnOnce(&mut ClipLayer)) {
    let Some(rect) = IntRect::from_xywh(x, y, w.max(0) as u32, h.max(0) as u32) else { return };
    let Some(pixmap) = canvas.clone_rect(rect) else { return };
    let mut layer = ClipLayer { pixmap, ox: x as f32, oy: y as f32 };
    draw(&mut layer);
    let paint = PixmapPaint { blend_mode: tiny_skia::BlendMode::Source, ..Default::default() };
    canvas.draw_pixmap(x, y, layer.pixmap.as_ref(), &paint, Transform::identity(), None);
}

/// Fills `path` (antialiased) through a Gaussian blur of its coverage with `sigma`, in `color`, source over: a paint
/// with `SKMaskFilter.CreateBlur(SKBlurStyle.Normal, sigma)`. Only the blurred bounds are touched.
pub(super) fn fill_path_blurred(target: &mut Pixmap, path: &tiny_skia::Path, color: Px, sigma: f32, transform: Transform) {
    let Some(bounds) = path.clone().transform(transform).map(|p| p.bounds()) else { return };
    let reach = blur_reach(sigma) as f32 + 1.0;
    let (tw, th) = (target.width() as i32, target.height() as i32);
    let x0 = ((bounds.left() - reach).floor() as i32).max(0);
    let y0 = ((bounds.top() - reach).floor() as i32).max(0);
    let x1 = ((bounds.right() + reach).ceil() as i32).min(tw);
    let y1 = ((bounds.bottom() + reach).ceil() as i32).min(th);
    // The mask spans the full reach even where it leaves the target, so the blur near the edge sees the shape.
    let mx0 = (bounds.left() - reach).floor() as i32;
    let my0 = (bounds.top() - reach).floor() as i32;
    let mw = ((bounds.right() + reach).ceil() as i32 - mx0).max(1);
    let mh = ((bounds.bottom() + reach).ceil() as i32 - my0).max(1);
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    let Some(mut mask) = Mask::new(mw as u32, mh as u32) else { return };
    mask.fill_path(path, tiny_skia::FillRule::Winding, true, transform.post_translate(-mx0 as f32, -my0 as f32));
    let (mw, mh) = (mw as usize, mh as usize);
    blur_alpha(mask.data_mut(), mw, mh, sigma, sigma);
    composite_mask(target, mask.data(), mw, mx0, my0, x0, y0, x1, y1, color);
}

/// Source-over of `color` through a coverage `mask` whose top-left is at (`mx`, `my`), over the target pixels
/// x0..x1, y0..y1, rounded the way Skia's 8-bit blitters do.
#[allow(clippy::too_many_arguments)]
pub(super) fn composite_mask(target: &mut Pixmap, mask: &[u8], mw: usize, mx: i32, my: i32, x0: i32, y0: i32, x1: i32, y1: i32, color: Px) {
    let tw = target.width() as usize;
    let data = target.data_mut();
    let ca = color[3] as f32 / 255.0;
    let premul = [color[0] as f32 * ca, color[1] as f32 * ca, color[2] as f32 * ca, color[3] as f32];
    for y in y0..y1 {
        let mrow = (y - my) as usize * mw;
        for x in x0..x1 {
            let cov = mask[mrow + (x - mx) as usize];
            if cov == 0 {
                continue;
            }
            let k = cov as f32 / 255.0;
            let sa = premul[3] * k / 255.0;
            let i = (y as usize * tw + x as usize) * 4;
            for c in 0..4 {
                let d = data[i + c] as f32;
                data[i + c] = (premul[c] * k + d * (1.0 - sa)).round().clamp(0.0, 255.0) as u8;
            }
            let a = data[i + 3];
            for c in 0..3 {
                data[i + c] = data[i + c].min(a);
            }
        }
    }
}

/// `SKRoundRect(rect, r, r)` as a path: quarter circles as cubics, a plain rectangle when `r` is 0.
pub(super) fn round_rect(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<tiny_skia::Path> {
    let rect = Rect::from_xywh(x, y, w, h)?;
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    if r <= 0.0 {
        return Some(PathBuilder::from_rect(rect));
    }
    const K: f32 = 0.552_284_8;
    let (l, t, rr, b) = (rect.left(), rect.top(), rect.right(), rect.bottom());
    let mut pb = PathBuilder::new();
    pb.move_to(l + r, t);
    pb.line_to(rr - r, t);
    pb.cubic_to(rr - r + r * K, t, rr, t + r - r * K, rr, t + r);
    pb.line_to(rr, b - r);
    pb.cubic_to(rr, b - r + r * K, rr - r + r * K, b, rr - r, b);
    pb.line_to(l + r, b);
    pb.cubic_to(l + r - r * K, b, l, b - r + r * K, l, b - r);
    pb.line_to(l, t + r);
    pb.cubic_to(l, t + r - r * K, l + r - r * K, t, l + r, t);
    pb.close();
    pb.finish()
}

/// `canvas.DrawLine(x0, y0, x1, y1, paint)` with a stroke of `width` and `cap`.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_line(target: &mut Pixmap, x0: f32, y0: f32, x1: f32, y1: f32, width: f32, cap: tiny_skia::LineCap, paint: &Paint, mask: Option<&Mask>) {
    let mut pb = PathBuilder::new();
    pb.move_to(x0, y0);
    pb.line_to(x1, y1);
    if let Some(path) = pb.finish() {
        let stroke = Stroke { width, line_cap: cap, ..Default::default() };
        target.stroke_path(&path, paint, &stroke, Transform::identity(), mask);
    }
}

/// An antialiased clip mask of `path` over a `w` x `h` canvas (`canvas.ClipPath(path, Intersect, true)`).
pub(super) fn clip_mask(w: u32, h: u32, path: &tiny_skia::Path) -> Option<Mask> {
    let mut mask = Mask::new(w, h)?;
    mask.fill_path(path, tiny_skia::FillRule::Winding, true, Transform::identity());
    Some(mask)
}

/// `canvas.DrawRect` with an antialiased stroke paint of `width` and miter joins: Skia fills the frame between the
/// rectangle grown and shrunk by half the width (`SkScan::AntiFrameRect`), so even a 1 px stroke covers its corners
/// (a path stroke that thin would be drawn as a hairline, without them).
#[allow(clippy::too_many_arguments)]
pub(super) fn stroke_rect_frame(target: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, width: f32, paint: &Paint, mask: Option<&Mask>) {
    let half = width / 2.0;
    let Some(outer) = Rect::from_xywh(x - half, y - half, w + width, h + width) else { return };
    let mut pb = PathBuilder::new();
    pb.push_rect(outer);
    if let Some(inner) = Rect::from_xywh(x + half, y + half, w - width, h - width) {
        pb.push_rect(inner);
    }
    if let Some(path) = pb.finish() {
        target.fill_path(&path, paint, tiny_skia::FillRule::EvenOdd, Transform::identity(), mask);
    }
}
