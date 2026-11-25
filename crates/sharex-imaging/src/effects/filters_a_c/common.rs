//! Helpers the effects of this module share (`ProceduralEffectHelper`, `AnalogEffectHelper` parts that `helpers.rs`
//! does not have).

use super::super::helpers::*;
use image::RgbaImage;

/// `source.Pixels` of a premultiplied `SKBitmap`: the straight colors, with no color under zero alpha.
pub fn skia_pixels(image: &RgbaImage) -> Vec<Px> {
    Src::new(image).px.iter().map(|&c| if c[3] == 0 { TRANSPARENT } else { c }).collect()
}

/// A [`Src`] over a pixel vector.
pub fn src_of(px: &[Px], w: usize, h: usize) -> Src<'_> {
    Src { px, w, h }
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
    t * t * t * ((t * ((t * 6.0) - 15.0)) + 10.0)
}

/// `ProceduralEffectHelper.ValueNoise`.
pub fn value_noise(x: f32, y: f32, seed: i32) -> f32 {
    let x0 = x.floor() as i32;
    let y0 = y.floor() as i32;
    let x1 = x0.wrapping_add(1);
    let y1 = y0.wrapping_add(1);
    let tx = fade(x - x0 as f32);
    let ty = fade(y - y0 as f32);
    let v00 = hash01(x0, y0, seed);
    let v10 = hash01(x1, y0, seed);
    let v01 = hash01(x0, y1, seed);
    let v11 = hash01(x1, y1, seed);
    let vx0 = lerp(v00, v10, tx);
    let vx1 = lerp(v01, v11, tx);
    lerp(vx0, vx1, ty)
}

/// `ProceduralEffectHelper.FractalNoise`.
pub fn fractal_noise(x: f32, y: f32, octaves: i32, lacunarity: f32, gain: f32, seed: i32) -> f32 {
    let mut value = 0.0;
    let mut amplitude = 1.0;
    let mut frequency = 1.0;
    let mut normalization = 0.0;
    for i in 0..octaves {
        value += value_noise(x * frequency, y * frequency, seed.wrapping_add(i.wrapping_mul(1619))) * amplitude;
        normalization += amplitude;
        frequency *= lacunarity;
        amplitude *= gain;
    }
    if normalization > 0.0 { value / normalization } else { 0.0 }
}

/// `AnalogEffectHelper.Luminance` (0..255).
pub fn luminance(c: Px) -> f32 {
    (0.2126 * c[0] as f32) + (0.7152 * c[1] as f32) + (0.0722 * c[2] as f32)
}

/// `AnalogEffectHelper.Luminance01`.
pub fn luminance01(c: Px) -> f32 {
    luminance(c) / 255.0
}

/// `Math.Clamp(int)`.
pub fn clamp_i(v: i32, min: i32, max: i32) -> i32 {
    if v < min {
        min
    } else if v > max {
        max
    } else {
        v
    }
}

/// The pixels of a premultiplied pixmap as straight colors (`SKBitmap.Pixels` of a canvas target).
pub fn pixmap_pixels(pixmap: &tiny_skia::Pixmap) -> Vec<Px> {
    pixmap
        .pixels()
        .iter()
        .map(|p| {
            let c = p.demultiply();
            [c.red(), c.green(), c.blue(), c.alpha()]
        })
        .collect()
}

/// A pixmap from straight pixels (`new SKBitmap { Pixels = ... }` of a premultiplied bitmap).
pub fn pixmap_from(w: u32, h: u32, px: &[Px]) -> tiny_skia::Pixmap {
    let mut pixmap = tiny_skia::Pixmap::new(w.max(1), h.max(1)).expect("non-empty size");
    for (d, s) in pixmap.pixels_mut().iter_mut().zip(px) {
        *d = tiny_skia::ColorU8::from_rgba(s[0], s[1], s[2], s[3]).premultiply();
    }
    pixmap
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_and_noise_are_in_range_and_stable() {
        let h = hash01(3, 7, 11);
        assert!((0.0..=1.0).contains(&h));
        assert_eq!(h, hash01(3, 7, 11));
        let n = fractal_noise(1.3, 2.7, 4, 2.0, 0.5, 9);
        assert!((0.0..=1.0).contains(&n));
        assert_eq!(value_noise(2.0, 3.0, 5), hash01(2, 3, 5));
    }
}

/// `SKPath.ArcTo(oval, startAngle, sweepAngle, forceMoveTo)` (and `AddArc`, which forces the move) on the ellipse
/// centered at (`cx`, `cy`), in cubic segments of at most 90 degrees.
pub fn arc_to(pb: &mut tiny_skia::PathBuilder, cx: f32, cy: f32, rx: f32, ry: f32, start_deg: f32, sweep_deg: f32, force_move: bool) {
    let start = start_deg.to_radians();
    let sweep = sweep_deg.to_radians();
    let (sx, sy) = (cx + rx * start.cos(), cy + ry * start.sin());
    if force_move || pb.is_empty() {
        pb.move_to(sx, sy);
    } else {
        pb.line_to(sx, sy);
    }
    if sweep == 0.0 {
        return;
    }
    let segments = (sweep.abs() / std::f32::consts::FRAC_PI_2).ceil().max(1.0) as i32;
    let step = sweep / segments as f32;
    let k = 4.0 / 3.0 * (step / 4.0).tan();
    let mut a = start;
    for _ in 0..segments {
        let b = a + step;
        let (ca, sa, cb, sb) = (a.cos(), a.sin(), b.cos(), b.sin());
        pb.cubic_to(
            cx + rx * (ca - k * sa),
            cy + ry * (sa + k * ca),
            cx + rx * (cb + k * sb),
            cy + ry * (sb - k * cb),
            cx + rx * cb,
            cy + ry * sb,
        );
        a = b;
    }
}

/// `SKCanvas.DrawPath` with a fill paint (`SKPathFillType.Winding`).
pub fn fill(pixmap: &mut tiny_skia::Pixmap, path: &tiny_skia::Path, color: Px) {
    pixmap.fill_path(path, &super::super::skia::paint(color), tiny_skia::FillRule::Winding, tiny_skia::Transform::identity(), None);
}

/// `SKCanvas.DrawPath` with a stroke paint of `width` (butt caps, miter joins: Skia's defaults).
pub fn stroke(pixmap: &mut tiny_skia::Pixmap, path: &tiny_skia::Path, color: Px, width: f32) {
    let s = tiny_skia::Stroke { width, ..Default::default() };
    pixmap.stroke_path(path, &super::super::skia::paint(color), &s, tiny_skia::Transform::identity(), None);
}

/// `SKCanvas.DrawRect(x, y, w, h, paint)` with a stroke paint.
pub fn stroke_rect(pixmap: &mut tiny_skia::Pixmap, x: f32, y: f32, w: f32, h: f32, color: Px, width: f32) {
    if let Some(r) = tiny_skia::Rect::from_xywh(x, y, w, h) {
        stroke(pixmap, &tiny_skia::PathBuilder::from_rect(r), color, width);
    }
}

/// `SKCanvas.DrawRect` with a fill paint.
pub fn fill_rect(pixmap: &mut tiny_skia::Pixmap, x: f32, y: f32, w: f32, h: f32, color: Px) {
    if let Some(r) = tiny_skia::Rect::from_xywh(x, y, w, h) {
        pixmap.fill_rect(r, &super::super::skia::paint(color), tiny_skia::Transform::identity(), None);
    }
}

/// `SKCanvas.DrawBitmap(source, x, y)`: the source drawn source-over at a whole-pixel offset.
pub fn draw_image(pixmap: &mut tiny_skia::Pixmap, source: &RgbaImage, x: i32, y: i32) {
    let src = to_pixmap(source);
    pixmap.draw_pixmap(x, y, src.as_ref(), &tiny_skia::PixmapPaint::default(), tiny_skia::Transform::identity(), None);
}
