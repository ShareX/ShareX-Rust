//! Filters effects (`Core/ImageEffects/Filters`), files SobelEdge to ZoomBlur.

mod draw;
mod sobel_spin;
mod stained;
mod star_thermal;
mod tilt_vhs;
mod vignette_voronoi;
mod water_wind;
mod windows_xray;
mod wood_zoom;

use super::EffectDefinition;

pub(super) fn definitions() -> Vec<EffectDefinition> {
    let mut all = sobel_spin::definitions();
    all.extend(stained::definitions());
    all.extend(star_thermal::definitions());
    all.extend(tilt_vhs::definitions());
    all.extend(vignette_voronoi::definitions());
    all.extend(water_wind::definitions());
    all.extend(windows_xray::definitions());
    all.extend(wood_zoom::definitions());
    all
}

/// What the effect files of this module share: the catalog types, the pixel and Skia helpers, and the small C#
/// helpers (`AnalogEffectHelper`, `ProceduralEffectHelper`) the shared modules do not have.
mod prelude {
    pub(super) use super::super::helpers::*;
    pub(super) use super::super::skia::*;
    pub(super) use super::super::{effect, params, EffectCategory::*, EffectDefinition, Param, Values};
    pub(super) use image::RgbaImage;

    /// `AnalogEffectHelper.Luminance` / `DistortionEffectHelper.GetLuminance`, in 0..255.
    #[inline]
    pub(super) fn luminance(c: Px) -> f32 {
        0.2126 * c[0] as f32 + 0.7152 * c[1] as f32 + 0.0722 * c[2] as f32
    }

    /// `AnalogEffectHelper.Luminance01`.
    #[inline]
    pub(super) fn luminance01(c: Px) -> f32 {
        luminance(c) / 255.0
    }

    /// `AnalogEffectHelper.Screen`.
    #[inline]
    pub(super) fn screen(base: f32, blend: f32) -> f32 {
        let (b, s) = (clamp01(base), clamp01(blend));
        1.0 - (1.0 - b) * (1.0 - s)
    }

    /// `AnalogEffectHelper.Overlay`.
    #[inline]
    #[allow(dead_code)]
    pub(super) fn overlay(base: f32, blend: f32) -> f32 {
        let (b, s) = (clamp01(base), clamp01(blend));
        if b < 0.5 { 2.0 * b * s } else { 1.0 - 2.0 * (1.0 - b) * (1.0 - s) }
    }

    /// `AnalogEffectHelper.ApplyContrast`.
    #[inline]
    pub(super) fn apply_contrast(value: f32, contrast: f32) -> f32 {
        clamp01((value - 0.5) * contrast + 0.5)
    }

    /// `ProceduralEffectHelper.Hash01`.
    #[inline]
    pub(super) fn hash01(x: i32, y: i32, seed: i32) -> f32 {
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
    #[allow(dead_code)]
    pub(super) fn value_noise(x: f32, y: f32, seed: i32) -> f32 {
        let x0 = x.floor() as i32;
        let y0 = y.floor() as i32;
        let tx = fade(x - x0 as f32);
        let ty = fade(y - y0 as f32);
        let v00 = hash01(x0, y0, seed);
        let v10 = hash01(x0.wrapping_add(1), y0, seed);
        let v01 = hash01(x0, y0.wrapping_add(1), seed);
        let v11 = hash01(x0.wrapping_add(1), y0.wrapping_add(1), seed);
        lerp(lerp(v00, v10, tx), lerp(v01, v11, tx), ty)
    }

    /// `ProceduralEffectHelper.FractalNoise`.
    #[allow(dead_code)]
    pub(super) fn fractal_noise(x: f32, y: f32, octaves: i32, lacunarity: f32, gain: f32, seed: i32) -> f32 {
        let (mut value, mut amplitude, mut frequency, mut norm) = (0f32, 1f32, 1f32, 0f32);
        for i in 0..octaves {
            value += value_noise(x * frequency, y * frequency, seed.wrapping_add(i.wrapping_mul(1619))) * amplitude;
            norm += amplitude;
            frequency *= lacunarity;
            amplitude *= gain;
        }
        if norm > 0.0 { value / norm } else { 0.0 }
    }

    /// `AnalogEffectHelper.LerpColor` (the same as `DistortionEffectHelper.Blend`).
    #[inline]
    #[allow(dead_code)]
    pub(super) fn lerp_color(from: Px, to: Px, t: f32) -> Px {
        blend(from, to, t)
    }

    /// The xorshift step the Voronoi mosaic and woodcut print effects draw their pseudo-random numbers with (C#
    /// `int` shifts: arithmetic right shift, bits shifted out on the left dropped).
    pub(super) fn xorshift(mut state: i32) -> i32 {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state
    }

    /// Builds a `w` x `h` image in bands of `band` rows, the bands split over the CPU cores: `f(y0, rows)` fills the
    /// rows from `y0` on (`rows.len() / w` of them). For effects that prepare something per band.
    pub(super) fn par_bands(w: usize, h: usize, band: usize, f: impl Fn(usize, &mut [Px]) + Sync) -> RgbaImage {
        let band = band.max(1);
        let mut out = vec![TRANSPARENT; w * h];
        let next = std::sync::atomic::AtomicUsize::new(0);
        let chunks: Vec<std::sync::Mutex<Option<(usize, &mut [Px])>>> =
            out.chunks_mut((band * w).max(1)).enumerate().map(|(i, c)| std::sync::Mutex::new(Some((i * band, c)))).collect();
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).min(chunks.len().max(1));
        std::thread::scope(|s| {
            for _ in 0..threads {
                s.spawn(|| loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(slot) = chunks.get(i) else { break };
                    if let Some((y0, rows)) = slot.lock().unwrap_or_else(|e| e.into_inner()).take() {
                        f(y0, rows);
                    }
                });
            }
        });
        drop(chunks);
        from_pixels(w as u32, h as u32, out)
    }

    /// The source pixel as C# reads it from `SKBitmap.Pixels`: no color under zero alpha.
    #[inline]
    #[allow(dead_code)]
    pub(super) fn px_at(s: &Src, x: usize, y: usize) -> Px {
        skia_px(s.at(x, y))
    }
}

#[cfg(test)]
mod tests {
    use super::prelude::*;
    use super::super::find;

    fn sample(w: u32, h: u32) -> RgbaImage {
        RgbaImage::from_fn(w, h, |x, y| {
            let v = ((x * 37 + y * 91) % 256) as u8;
            image::Rgba([v, (x * 255 / w.max(1)) as u8, (y * 255 / h.max(1)) as u8, 255])
        })
    }

    #[test]
    fn every_effect_runs_at_its_defaults() {
        for d in super::definitions() {
            for (w, h) in [(1, 1), (2, 3), (24, 17)] {
                let src = sample(w, h);
                let out = d.apply(&src, &d.defaults());
                assert!(out.width() > 0 && out.height() > 0, "{} on {w}x{h}", d.id);
            }
            assert!(find(d.id).is_some(), "{} is in the catalog", d.id);
        }
    }

    #[test]
    fn hash01_matches_the_csharp_helper() {
        // FNV-style hash of ProceduralEffectHelper.Hash01, worked by hand for (0, 0, 0).
        let mut h: u32 = 2_166_136_261u32.wrapping_mul(16_777_619);
        h = h.wrapping_mul(16_777_619);
        h = h.wrapping_mul(16_777_619);
        h ^= h >> 13;
        h = h.wrapping_mul(1_274_126_177);
        h ^= h >> 16;
        assert_eq!(hash01(0, 0, 0), (h & 0xFF_FFFF) as f32 / 16_777_215.0);
        assert!((0.0..=1.0).contains(&hash01(-5, 7, 99)));
    }

    #[test]
    fn sobel_edge_finds_a_vertical_edge_and_keeps_flat_areas_black() {
        let src = RgbaImage::from_fn(6, 4, |x, _| if x < 3 { image::Rgba([0, 0, 0, 255]) } else { image::Rgba([255, 255, 255, 255]) });
        let d = find("sobel_edge").unwrap();
        let out = d.apply(&src, &d.defaults());
        assert_eq!(out.get_pixel(0, 1).0, [0, 0, 0, 255]);
        // Luma of white is (255*256)>>8 = 255; gx = 4 * 255, magnitude 1020 * 1.2 clamps to 255.
        assert_eq!(out.get_pixel(2, 1).0, [255, 255, 255, 255]);
    }
}
