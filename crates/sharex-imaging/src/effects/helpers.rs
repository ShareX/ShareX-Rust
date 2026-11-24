//! Pixel helpers shared by the effects (`ProceduralEffectHelper`, `DistortionEffectHelper`).

use image::{Rgba, RgbaImage};
use tiny_skia::{Pixmap, PremultipliedColorU8};

pub type Px = [u8; 4];

pub const TRANSPARENT: Px = [0, 0, 0, 0];

pub fn clamp01(v: f32) -> f32 {
    v.clamp(0.0, 1.0)
}

pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

pub fn smooth_step(edge0: f32, edge1: f32, value: f32) -> f32 {
    if (edge1 - edge0).abs() < 0.000_001 {
        return if value >= edge1 { 1.0 } else { 0.0 };
    }
    let t = clamp01((value - edge0) / (edge1 - edge0));
    t * t * (3.0 - 2.0 * t)
}

/// `ClampToByte`: clamped to 0..=255 and rounded like `MathF.Round`, halves to even, so results match the C# editor.
pub fn to_byte(v: f32) -> u8 {
    if v <= 0.0 {
        0
    } else if v >= 255.0 {
        255
    } else {
        round_half_even(v) as u8
    }
}

/// `MathF.Round(v)`: to the nearest whole number, halves to the even one.
pub fn round_half_even(v: f32) -> f32 {
    let r = v.round();
    if (v - v.trunc()).abs() == 0.5 && r % 2.0 != 0.0 { r - v.signum() } else { r }
}

/// `Math.Round(double)`: halves to even.
pub fn round_half_even_f64(v: f64) -> f64 {
    let r = v.round();
    if (v - v.trunc()).abs() == 0.5 && r % 2.0 != 0.0 { r - v.signum() } else { r }
}

/// `PercentageToX` / `PercentageToY`: a percentage of the last pixel index.
pub fn percentage_to(length: u32, percentage: f32) -> f32 {
    percentage.clamp(0.0, 100.0) / 100.0 * length.saturating_sub(1) as f32
}

/// `WrapAngle`: radians into [0, 2pi).
pub fn wrap_angle(radians: f32) -> f32 {
    let two_pi = std::f32::consts::TAU;
    let r = radians % two_pi;
    if r < 0.0 { r + two_pi } else { r }
}

/// The source pixels as a flat slice, for the per-pixel effects.
pub struct Src<'a> {
    pub px: &'a [Px],
    pub w: usize,
    pub h: usize,
}

impl<'a> Src<'a> {
    pub fn new(image: &'a RgbaImage) -> Self {
        let raw: &[u8] = image.as_raw();
        // SAFETY: `[u8; 4]` has the size and alignment of four bytes, and the buffer is width * height * 4 long.
        let px = unsafe { std::slice::from_raw_parts(raw.as_ptr() as *const Px, raw.len() / 4) };
        Self { px, w: image.width() as usize, h: image.height() as usize }
    }

    #[inline]
    pub fn at(&self, x: usize, y: usize) -> Px {
        self.px[y * self.w + x]
    }

    /// `BilinearSample` (and `SampleClamped`): coordinates clamped to the image, straight channels interpolated.
    pub fn bilinear(&self, x: f32, y: f32) -> Px {
        let right = (self.w - 1) as f32;
        let bottom = (self.h - 1) as f32;
        let x = if x.is_nan() { 0.0 } else { x.clamp(0.0, right) };
        let y = if y.is_nan() { 0.0 } else { y.clamp(0.0, bottom) };
        let x0 = x.floor() as usize;
        let y0 = y.floor() as usize;
        let x1 = (x0 + 1).min(self.w - 1);
        let y1 = (y0 + 1).min(self.h - 1);
        let tx = x - x0 as f32;
        let ty = y - y0 as f32;
        let c00 = self.at(x0, y0);
        let c10 = self.at(x1, y0);
        let c01 = self.at(x0, y1);
        let c11 = self.at(x1, y1);
        let mut out = [0u8; 4];
        for i in 0..4 {
            let top = lerp(c00[i] as f32, c10[i] as f32, tx);
            let bot = lerp(c01[i] as f32, c11[i] as f32, tx);
            out[i] = to_byte(lerp(top, bot, ty));
        }
        out
    }

    /// `SampleTransparent`: transparent outside the image, else bilinear.
    pub fn bilinear_or_transparent(&self, x: f32, y: f32) -> Px {
        if !(x >= 0.0 && x <= (self.w - 1) as f32 && y >= 0.0 && y <= (self.h - 1) as f32) {
            return TRANSPARENT;
        }
        self.bilinear(x, y)
    }
}

/// `MultiplyRgb`: scales the color channels, keeps alpha.
pub fn multiply_rgb(c: Px, factor: f32) -> Px {
    let f = factor.max(0.0);
    [to_byte(c[0] as f32 * f), to_byte(c[1] as f32 * f), to_byte(c[2] as f32 * f), c[3]]
}

/// `Blend`: per-channel interpolation, alpha included.
pub fn blend(from: Px, to: Px, amount: f32) -> Px {
    let t = clamp01(amount);
    std::array::from_fn(|i| to_byte(lerp(from[i] as f32, to[i] as f32, t)))
}

/// Builds the output image row by row, rows split over the CPU cores (`Parallel.For` over rows).
pub fn par_rows(w: usize, h: usize, f: impl Fn(usize, &mut [Px]) + Sync) -> RgbaImage {
    let mut out = vec![TRANSPARENT; w * h];
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).min(h.max(1));
    // Below about 64k pixels the threads cost more than they save.
    if threads <= 1 || w * h < 65_536 {
        for (y, row) in out.chunks_mut(w.max(1)).enumerate() {
            f(y, row);
        }
    } else {
        let rows_per = h.div_ceil(threads);
        std::thread::scope(|s| {
            for (chunk_index, chunk) in out.chunks_mut(rows_per * w).enumerate() {
                let f = &f;
                s.spawn(move || {
                    for (i, row) in chunk.chunks_mut(w).enumerate() {
                        f(chunk_index * rows_per + i, row);
                    }
                });
            }
        });
    }
    from_pixels(w as u32, h as u32, out)
}

pub fn from_pixels(w: u32, h: u32, px: Vec<Px>) -> RgbaImage {
    RgbaImage::from_raw(w, h, px.into_iter().flatten().collect()).expect("pixel count matches the size")
}

/// A transparent image of `w` x `h` (at least 1 x 1).
pub fn transparent(w: u32, h: u32) -> RgbaImage {
    RgbaImage::new(w.max(1), h.max(1))
}

/// A premultiplied copy for drawing with tiny-skia.
pub fn to_pixmap(image: &RgbaImage) -> Pixmap {
    let mut pixmap = Pixmap::new(image.width().max(1), image.height().max(1)).expect("non-empty size");
    for (dst, src) in pixmap.pixels_mut().iter_mut().zip(image.pixels()) {
        let Rgba([r, g, b, a]) = *src;
        *dst = tiny_skia::ColorU8::from_rgba(r, g, b, a).premultiply();
    }
    pixmap
}

/// A straight-alpha copy of a tiny-skia pixmap.
pub fn from_pixmap(pixmap: &Pixmap) -> RgbaImage {
    let px = pixmap
        .pixels()
        .iter()
        .map(|p: &PremultipliedColorU8| {
            let c = p.demultiply();
            [c.red(), c.green(), c.blue(), c.alpha()]
        })
        .collect();
    from_pixels(pixmap.width(), pixmap.height(), px)
}

/// A pixmap filled with a straight-alpha color (`canvas.Clear(color)`).
pub fn filled_pixmap(w: u32, h: u32, color: Px) -> Pixmap {
    let mut pixmap = Pixmap::new(w.max(1), h.max(1)).expect("non-empty size");
    pixmap.fill(tiny_skia::Color::from_rgba8(color[0], color[1], color[2], color[3]));
    pixmap
}

/// Draws `src` with `transform` and bilinear filtering, source over.
pub fn draw(target: &mut Pixmap, src: &Pixmap, transform: tiny_skia::Transform) {
    let paint = tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() };
    target.draw_pixmap(0, 0, src.as_ref(), &paint, transform, None);
}

/// Draws the `src_rect` part of `src` stretched over `dst_rect`, source over (`DrawBitmap(src, srcRect, dstRect)`).
/// Same-size copies use the nearest pixel so they stay sharp at fractional offsets.
pub fn draw_rect(target: &mut Pixmap, src: &Pixmap, src_rect: tiny_skia::Rect, dst_rect: tiny_skia::Rect) {
    if src_rect.width() <= 0.0 || src_rect.height() <= 0.0 {
        return;
    }
    let sx = dst_rect.width() / src_rect.width();
    let sy = dst_rect.height() / src_rect.height();
    let transform = tiny_skia::Transform::from_row(sx, 0.0, 0.0, sy, dst_rect.left() - src_rect.left() * sx, dst_rect.top() - src_rect.top() * sy);
    let quality = if (sx - 1.0).abs() < 1e-4 && (sy - 1.0).abs() < 1e-4 {
        tiny_skia::FilterQuality::Nearest
    } else {
        tiny_skia::FilterQuality::Bilinear
    };
    let pattern = tiny_skia::Pattern::new(src.as_ref(), tiny_skia::SpreadMode::Pad, quality, 1.0, transform);
    let paint = tiny_skia::Paint { shader: pattern, anti_alias: false, ..Default::default() };
    target.fill_rect(dst_rect, &paint, tiny_skia::Transform::identity(), None);
}

/// Source-over of a straight-alpha pixel onto another, both straight alpha.
pub fn over(dst: Px, src: Px) -> Px {
    let sa = src[3] as f32 / 255.0;
    if sa >= 1.0 {
        return src;
    }
    if sa <= 0.0 {
        return dst;
    }
    let da = dst[3] as f32 / 255.0;
    let oa = sa + da * (1.0 - sa);
    let mut out = [0u8; 4];
    for i in 0..3 {
        let c = (src[i] as f32 * sa + dst[i] as f32 * da * (1.0 - sa)) / oa;
        out[i] = c.round().clamp(0.0, 255.0) as u8;
    }
    out[3] = (oa * 255.0).round() as u8;
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounding_matches_dotnet() {
        assert_eq!(to_byte(2.5), 2);
        assert_eq!(to_byte(3.5), 4);
        assert_eq!(to_byte(3.49), 3);
        assert_eq!(to_byte(-1.0), 0);
        assert_eq!(to_byte(300.0), 255);
    }

    #[test]
    fn bilinear_interpolates_and_clamps() {
        let img = from_pixels(2, 1, vec![[0, 0, 0, 255], [200, 100, 50, 255]]);
        let s = Src::new(&img);
        assert_eq!(s.bilinear(0.5, 0.0), [100, 50, 25, 255]);
        assert_eq!(s.bilinear(-5.0, 9.0), [0, 0, 0, 255]);
        assert_eq!(s.bilinear_or_transparent(-0.1, 0.0), TRANSPARENT);
    }

    #[test]
    fn par_rows_fills_every_row_in_order() {
        let img = par_rows(300, 300, |y, row| {
            for (x, p) in row.iter_mut().enumerate() {
                *p = [x as u8, y as u8, 0, 255];
            }
        });
        assert_eq!(img.get_pixel(299, 299).0, [43, 43, 0, 255]);
        assert_eq!(img.get_pixel(5, 200).0, [5, 200, 0, 255]);
    }

    #[test]
    fn pixmap_round_trip_keeps_opaque_pixels() {
        let img = from_pixels(2, 1, vec![[10, 20, 30, 255], [0, 0, 0, 0]]);
        assert_eq!(from_pixmap(&to_pixmap(&img)), img);
    }

    #[test]
    fn over_blends_straight_alpha() {
        assert_eq!(over([0, 0, 255, 255], [255, 0, 0, 255]), [255, 0, 0, 255]);
        assert_eq!(over([0, 0, 255, 255], [255, 0, 0, 0]), [0, 0, 255, 255]);
        assert_eq!(over([0, 0, 0, 0], [255, 0, 0, 128]), [255, 0, 0, 128]);
    }
}
