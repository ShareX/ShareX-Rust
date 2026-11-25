//! Helpers the Filters effects ConvolutionMatrix to HeatMap share (`ProceduralEffectHelper` noise, gradients and
//! shapes drawn with tiny-skia the way the C# effects draw them with SkiaSharp).

use crate::effects::helpers::*;
use crate::effects::skia::*;
use image::RgbaImage;
use tiny_skia::{GradientStop, LinearGradient, Paint, PathBuilder, Pixmap, Point, Rect, Shader, SpreadMode, Stroke, Transform};

/// `source.Pixels`: the straight pixels as SkiaSharp hands them out from its premultiplied bitmap: no color under
/// zero alpha, and the colors of a translucent pixel as premultiplying and unpremultiplying them leaves them.
pub fn pixels(src: &RgbaImage) -> Vec<Px> {
    Src::new(src).px.iter().map(|&c| skia_round_trip(c)).collect()
}

/// A straight pixel stored premultiplied by Skia (`SkMulDiv255Round`) and read back straight.
pub fn skia_round_trip(c: Px) -> Px {
    let a = c[3];
    match a {
        0 => TRANSPARENT,
        255 => c,
        _ => {
            let un = |v: u8| {
                let prod = v as u32 * a as u32 + 128;
                let p = (prod + (prod >> 8)) >> 8;
                ((p as f32 * 255.0 / a as f32).round() as u32).min(255) as u8
            };
            [un(c[0]), un(c[1]), un(c[2]), a]
        }
    }
}

/// `ProceduralEffectHelper.Hash01`.
pub fn hash01(x: i32, y: i32, seed: i32) -> f32 {
    let mut h: u32 = 2_166_136_261;
    h = (h ^ x as u32).wrapping_mul(16_777_619);
    h = (h ^ y as u32).wrapping_mul(16_777_619);
    h = (h ^ seed as u32).wrapping_mul(16_777_619);
    h ^= h >> 13;
    h = h.wrapping_mul(1_274_126_177);
    h ^= h >> 16;
    (h & 0x00FF_FFFF) as f32 / 16_777_215.0
}

fn fade(t: f32) -> f32 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

/// `ProceduralEffectHelper.ValueNoise`.
pub fn value_noise(x: f32, y: f32, seed: i32) -> f32 {
    let x0 = x.floor() as i32;
    let y0 = y.floor() as i32;
    let (x1, y1) = (x0.wrapping_add(1), y0.wrapping_add(1));
    let tx = fade(x - x0 as f32);
    let ty = fade(y - y0 as f32);
    let v00 = hash01(x0, y0, seed);
    let v10 = hash01(x1, y0, seed);
    let v01 = hash01(x0, y1, seed);
    let v11 = hash01(x1, y1, seed);
    lerp(lerp(v00, v10, tx), lerp(v01, v11, tx), ty)
}

/// `ProceduralEffectHelper.FractalNoise`.
pub fn fractal_noise(x: f32, y: f32, octaves: i32, lacunarity: f32, gain: f32, seed: i32) -> f32 {
    let (mut value, mut amplitude, mut frequency, mut norm) = (0f32, 1f32, 1f32, 0f32);
    for i in 0..octaves {
        value += value_noise(x * frequency, y * frequency, seed.wrapping_add(i * 1619)) * amplitude;
        norm += amplitude;
        frequency *= lacunarity;
        amplitude *= gain;
    }
    if norm > 0.0 { value / norm } else { 0.0 }
}

/// `AnalogEffectHelper.Luminance` / `DistortionEffectHelper.GetLuminance`, 0..255.
pub fn luminance(c: Px) -> f32 {
    0.2126 * c[0] as f32 + 0.7152 * c[1] as f32 + 0.0722 * c[2] as f32
}

/// `AnalogEffectHelper.ApplyContrast`.
pub fn apply_contrast(value: f32, contrast: f32) -> f32 {
    clamp01((value - 0.5) * contrast + 0.5)
}

/// `AnalogEffectHelper.Screen`.
pub fn screen(base: f32, blend: f32) -> f32 {
    let (b, s) = (clamp01(base), clamp01(blend));
    1.0 - (1.0 - b) * (1.0 - s)
}

/// `AnalogEffectHelper.Overlay`.
pub fn overlay(base: f32, blend: f32) -> f32 {
    let (b, s) = (clamp01(base), clamp01(blend));
    if b < 0.5 { 2.0 * b * s } else { 1.0 - 2.0 * (1.0 - b) * (1.0 - s) }
}

/// `AnalogEffectHelper.LerpColor` / `DistortionEffectHelper.Blend`.
pub fn lerp_color(from: Px, to: Px, t: f32) -> Px {
    let a = clamp01(t);
    std::array::from_fn(|i| to_byte(lerp(from[i] as f32, to[i] as f32, a)))
}

/// `new SKColor(r, g, b, a)` from float channels cast with `(byte)`: truncated (values are in range).
pub fn byte(v: f32) -> u8 {
    v as u8
}

/// A linear gradient shader from `p0` to `p1` (`SKShader.CreateLinearGradient`), evenly spaced stops unless
/// `positions` is given.
pub fn linear(p0: (f32, f32), p1: (f32, f32), colors: &[Px], positions: Option<&[f32]>, mode: SpreadMode) -> Option<Shader<'static>> {
    let n = colors.len();
    let stops: Vec<GradientStop> = colors
        .iter()
        .enumerate()
        .map(|(i, &c)| {
            let pos = positions.map_or(if n > 1 { i as f32 / (n - 1) as f32 } else { 0.0 }, |p| p[i]);
            GradientStop::new(pos, color(c))
        })
        .collect();
    LinearGradient::new(Point::from_xy(p0.0, p0.1), Point::from_xy(p1.0, p1.1), stops, mode, Transform::identity())
}

/// A radial gradient shader (`SKShader.CreateRadialGradient`).
pub fn radial(center: (f32, f32), radius: f32, colors: &[Px], positions: Option<&[f32]>, mode: SpreadMode) -> Option<Shader<'static>> {
    let n = colors.len();
    let stops: Vec<GradientStop> = colors
        .iter()
        .enumerate()
        .map(|(i, &c)| {
            let pos = positions.map_or(if n > 1 { i as f32 / (n - 1) as f32 } else { 0.0 }, |p| p[i]);
            GradientStop::new(pos, color(c))
        })
        .collect();
    let c = Point::from_xy(center.0, center.1);
    tiny_skia::RadialGradient::new(c, c, radius.max(0.0), stops, mode, Transform::identity())
}

/// `canvas.DrawRect(x, y, w, h, paint)` filled.
pub fn fill_rect(pm: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, paint: &Paint) {
    if let Some(r) = Rect::from_xywh(x, y, w, h) {
        let path = PathBuilder::from_rect(r);
        pm.fill_path(&path, paint, tiny_skia::FillRule::Winding, Transform::identity(), None);
    }
}

/// `canvas.DrawLine(x0, y0, x1, y1, paint)` with the paint's stroke.
pub fn draw_line(pm: &mut Pixmap, x0: f32, y0: f32, x1: f32, y1: f32, stroke: &Stroke, paint: &Paint) {
    let mut pb = PathBuilder::new();
    pb.move_to(x0, y0);
    pb.line_to(x1, y1);
    if let Some(path) = pb.finish() {
        pm.stroke_path(&path, paint, stroke, Transform::identity(), None);
    }
}

/// The quarter arcs of a circle of radius `r` about the origin as Skia flattens its conics into quads: from the
/// right point clockwise (y down), the bottom-right, bottom-left, top-left and top-right quarters. Skia keeps one
/// quad per quarter when that is within a quarter pixel of the arc (`SkConic::computeQuadPOW2`), which tiny-skia
/// never does (it splits every conic at least once), so small circles there are rounder and slightly smaller.
pub fn circle_quarters(r: f32) -> [Vec<(Point, Point)>; 4] {
    let mut quarters: [Vec<(Point, Point)>; 4] = Default::default();
    let a = std::f32::consts::FRAC_1_SQRT_2 - 1.0;
    let k = a / (4.0 * (2.0 + a));
    let error = ((k * -r) * (k * -r) * 2.0).sqrt();
    if error <= 0.25 {
        let p = |x: f32, y: f32| Point::from_xy(x, y);
        quarters[0].push((p(r, r), p(0.0, r)));
        quarters[1].push((p(-r, r), p(-r, 0.0)));
        quarters[2].push((p(-r, -r), p(0.0, -r)));
        quarters[3].push((p(r, -r), p(r, 0.0)));
        return quarters;
    }
    let Some(oval) = PathBuilder::from_circle(0.0, 0.0, r) else { return quarters };
    let mut quarter = 0;
    for seg in oval.segments() {
        if let tiny_skia::PathSegment::QuadTo(c, p) = seg {
            quarters[quarter.min(3)].push((c, p));
            if (p.x.abs() < 1e-4 && p.y.abs() > 0.0) || (p.y.abs() < 1e-4 && p.x.abs() > 0.0) {
                quarter += 1;
            }
        }
    }
    quarters
}

/// Adds a circle (`SKPath.AddCircle`, `canvas.DrawCircle`) flattened as Skia does.
pub fn push_circle(pb: &mut PathBuilder, cx: f32, cy: f32, r: f32) {
    if !(r > 0.0) {
        return;
    }
    pb.move_to(cx + r, cy);
    for q in circle_quarters(r) {
        for (c, p) in q {
            pb.quad_to(c.x + cx, c.y + cy, p.x + cx, p.y + cy);
        }
    }
    pb.close();
}

/// Adds a rounded rectangle (`SKPath.AddRoundRect`, `canvas.DrawRoundRect`) with circular corners of `r`, flattened
/// as Skia does.
pub fn push_round_rect(pb: &mut PathBuilder, x: f32, y: f32, w: f32, h: f32, r: f32) {
    let r = r.min(w * 0.5).min(h * 0.5);
    let Some(rect) = Rect::from_xywh(x, y, w, h) else { return };
    if !(r > 0.0) {
        pb.push_rect(rect);
        return;
    }
    let quarters = circle_quarters(r);
    let (l, t, rt, b) = (rect.left(), rect.top(), rect.right(), rect.bottom());
    let centers = [(rt - r, b - r), (l + r, b - r), (l + r, t + r), (rt - r, t + r)];
    let starts = [(rt, b - r), (l + r, b), (l, t + r), (rt - r, t)];
    pb.move_to(rt, t + r);
    for (i, q) in quarters.iter().enumerate() {
        pb.line_to(starts[i].0, starts[i].1);
        let (cx, cy) = centers[i];
        for (c, p) in q {
            pb.quad_to(c.x + cx, c.y + cy, p.x + cx, p.y + cy);
        }
    }
    pb.close();
}

/// `canvas.DrawCircle(cx, cy, r, paint)` filled.
pub fn fill_circle(pm: &mut Pixmap, cx: f32, cy: f32, r: f32, paint: &Paint) {
    let mut pb = PathBuilder::new();
    push_circle(&mut pb, cx, cy, r);
    if let Some(path) = pb.finish() {
        pm.fill_path(&path, paint, tiny_skia::FillRule::Winding, Transform::identity(), None);
    }
}

/// `canvas.DrawRect(x, y, w, h, paint)` filled with `shader`, antialiased.
pub fn fill_rect_shader(pm: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, shader: Option<Shader<'static>>) {
    if let Some(shader) = shader {
        let paint = Paint { shader, anti_alias: true, ..Default::default() };
        fill_rect(pm, x, y, w, h, &paint);
    }
}

/// `canvas.DrawRect(x, y, w, h, paint)` stroked with `width` and Skia's default miter join: Skia fills the band
/// between the rectangle grown and shrunk by half the width (tiny-skia's stroker leaves the corners part covered).
pub fn stroke_rect(pm: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, width: f32, paint: &Paint) {
    let hw = width * 0.5;
    let Some(outer) = Rect::from_xywh(x - hw, y - hw, w + width, h + width) else { return };
    let mut pb = PathBuilder::new();
    pb.push_rect(outer);
    if let Some(inner) = Rect::from_xywh(x + hw, y + hw, w - width, h - width) {
        pb.push_rect(inner);
    }
    if let Some(path) = pb.finish() {
        pm.fill_path(&path, paint, tiny_skia::FillRule::EvenOdd, Transform::identity(), None);
    }
}

/// A stroke of `path` with `width` and Skia's defaults (miter join, butt cap).
#[allow(dead_code)]
pub fn stroke_path(pm: &mut Pixmap, path: &tiny_skia::Path, width: f32, paint: &Paint) {
    let stroke = Stroke { width, ..Default::default() };
    pm.stroke_path(path, paint, &stroke, Transform::identity(), None);
}

/// `canvas.DrawBitmap(bitmap, x, y)` at whole-pixel offsets.
pub fn draw_image(pm: &mut Pixmap, image: &RgbaImage, x: i32, y: i32) {
    draw_layer(pm, &to_pixmap(image), x, y, Blend::SrcOver, 1.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_is_in_range_and_repeatable() {
        let h = hash01(3, 4, 5);
        assert!((0.0..=1.0).contains(&h));
        assert_eq!(h, hash01(3, 4, 5));
        assert_ne!(h, hash01(4, 3, 5));
        let n = fractal_noise(1.3, 2.7, 3, 2.0, 0.5, 9);
        assert!((0.0..=1.0).contains(&n));
    }
}
