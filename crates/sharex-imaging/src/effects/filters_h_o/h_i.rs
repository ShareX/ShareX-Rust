//! HexagonalPixelate to InfraredFalseColor.

use super::*;
use crate::effects::Values;
use image::RgbaImage;
use std::f32::consts::PI;

/// `HexagonalPixelateImageEffect.Apply`.
pub(super) fn hexagonal_pixelate(source: &RgbaImage, v: &Values) -> RgbaImage {
    let size = v.int("size").max(4);
    let (w, h) = (source.width() as i32, source.height() as i32);
    let s = Src::new(source);
    let mut canvas = tiny_skia::Pixmap::new(w as u32, h as u32).expect("non-empty size");
    let size_f = size as f32;
    let hex_w = size_f * 2.0;
    let hex_h = size_f * 3f32.sqrt();
    let mut row = -1.0f32;
    while row * hex_h / 2.0 < h as f32 + hex_h {
        let y_center = row * hex_h / 2.0;
        let x_offset = if row % 2.0 == 0.0 { 0.0 } else { size_f * 1.5 };
        let mut col = -1.0f32;
        while col * hex_w * 0.75 < w as f32 + hex_w {
            let x_center = col * size_f * 3.0 + x_offset;
            let sx = (x_center as i32).clamp(0, w - 1) as usize;
            let sy = (y_center as i32).clamp(0, h - 1) as usize;
            let c = skia_px(s.at(sx, sy));
            if c[3] > 0 {
                let mut pb = tiny_skia::PathBuilder::new();
                for i in 0..6 {
                    let angle = PI / 3.0 * i as f32 - PI / 6.0;
                    let (x, y) = (x_center + size_f * angle.cos(), y_center + size_f * angle.sin());
                    if i == 0 {
                        pb.move_to(x, y);
                    } else {
                        pb.line_to(x, y);
                    }
                }
                pb.close();
                if let Some(path) = pb.finish() {
                    let mut p = paint(c);
                    p.anti_alias = false;
                    canvas.fill_path(&path, &p, tiny_skia::FillRule::Winding, tiny_skia::Transform::identity(), None);
                }
            }
            col += 1.0;
        }
        row += 1.0;
    }
    from_pixmap(&canvas)
}

/// `HologramScanImageEffect.Apply`.
pub(super) fn hologram_scan(source: &RgbaImage, v: &Values) -> RgbaImage {
    const SEED: i32 = 6006;
    let scanline = v.f32("scanline_strength").clamp(0.0, 100.0) / 100.0;
    let glitch = v.f32("glitch_amount").clamp(0.0, 100.0) / 100.0;
    let chroma = v.int("chroma_shift").clamp(0, 12);
    let glow = v.f32("glow_amount").clamp(0.0, 100.0) / 100.0;
    if scanline <= 0.0 && glitch <= 0.0 && chroma <= 0 && glow <= 0.0 {
        return source.clone();
    }
    let s = Src::new(source);
    let chroma = chroma as f32;
    par_rows(s.w, s.h, |y, row| {
        let yi = y as i32;
        let yf = y as f32;
        let band = yi / 6;
        let band_noise = hash01(band, 13, SEED);
        let band_sign = hash01(band, 31, SEED) * 2.0 - 1.0;
        let max_shift = glitch * 18.0;
        let burst = if band_noise > 0.60 { (band_noise - 0.60) / 0.40 } else { 0.0 };
        let row_shift = burst * max_shift * band_sign + (yf * 0.11 + SEED as f32 * 0.001).sin() * glitch * 2.5;
        let line_sine = 0.5 + 0.5 * (yf * PI).sin();
        let scanline_factor = 1.0 - scanline * (0.30 + 0.70 * line_sine);
        for (x, out) in row.iter_mut().enumerate() {
            let fx = x as f32 + row_shift;
            let sample_r = s.bilinear(fx + chroma, yf);
            let sample_g = s.bilinear(fx, yf);
            let sample_b = s.bilinear(fx - chroma, yf);
            let r = sample_r[0] as f32 / 255.0;
            let g = sample_g[1] as f32 / 255.0;
            let b = sample_b[2] as f32 / 255.0;
            let lum = 0.2126 * r + 0.7152 * g + 0.0722 * b;
            let mut hr = lum * 0.18 + r * 0.20;
            let mut hg = lum * 0.85 + g * 0.35;
            let mut hb = lum * 1.25 + b * 0.45;
            let pulse = 0.85 + 0.15 * (yf * 0.45 + x as f32 * 0.03 + SEED as f32 * 0.0003).sin();
            hr *= scanline_factor * pulse;
            hg *= scanline_factor * pulse;
            hb *= scanline_factor * pulse;
            let glow_boost = glow * lum.powf(2.2);
            hr += glow_boost * 0.08;
            hg += glow_boost * 0.25;
            hb += glow_boost * 0.45;
            if band_noise > 0.92 && hash01(x as i32, yi, SEED ^ 99) > 0.97 {
                hr += 0.35;
                hg += 0.35;
                hb += 0.35;
            }
            *out = rgb01(hr, hg, hb, sample_g[3]);
        }
    })
}

/// `HolographicFoilShimmerImageEffect.Apply`.
pub(super) fn holographic_foil_shimmer(source: &RgbaImage, v: &Values) -> RgbaImage {
    const SEED: i32 = 2026;
    let intensity = v.f32("intensity").clamp(0.0, 100.0) / 100.0;
    let scale = v.f32("scale").clamp(40.0, 300.0);
    let inv_scale = 1.0 / scale;
    let phase = v.f32("shift").clamp(0.0, 360.0) * (PI / 180.0);
    let specular = v.f32("specular").clamp(0.0, 100.0) / 100.0;
    let grain = v.f32("grain").clamp(0.0, 100.0) / 100.0;
    if intensity <= 0.0001 {
        return source.clone();
    }
    let s = Src::new(source);
    par_rows(s.w, s.h, |y, row| {
        for (x, out) in row.iter_mut().enumerate() {
            let src = skia_px(s.at(x, y));
            let (sr, sg, sb) = (src[0] as f32 / 255.0, src[1] as f32 / 255.0, src[2] as f32 / 255.0);
            let lum = 0.2126 * sr + 0.7152 * sg + 0.0722 * sb;
            let u = x as f32 * inv_scale;
            let vv = y as f32 * inv_scale;
            let wave_a = (u * 2.7 + vv * 1.9 + phase).sin();
            let wave_b = (u * 3.6 - vv * 2.2 - phase * 0.7).cos();
            let wave_c = ((u + vv) * 4.1 + phase * 1.3).sin();
            let wave = wave_a * 0.45 + wave_b * 0.35 + wave_c * 0.2;
            let mut hue = wave * 0.5 + 0.5 + u * 0.08 + vv * 0.04;
            hue -= hue.floor();
            let sat = 0.65 + 0.25 * lum;
            let val = 0.80 + 0.20 * lum;
            let (hr, hg, hb) = hsv_to_rgb(hue, sat, val);
            let scan = 0.5 + 0.5 * (((u + vv * 0.35) * 35.0) + phase * 2.0).sin();
            let shimmer = intensity * (scan * 0.55 + 0.45);
            let spec_band = (u * 8.0 - vv * 5.0 + phase * 1.5).sin();
            let spec_band = spec_band.max(0.0).powf(8.0) * specular;
            let mut or = hr * shimmer + spec_band;
            let mut og = hg * shimmer + spec_band * 0.92;
            let mut ob = hb * shimmer + spec_band * 1.08;
            if grain > 0.001 {
                let micro = hash01(x as i32, y as i32, SEED);
                let sparkle = micro.powf(22.0) * grain * 1.8;
                or += sparkle;
                og += sparkle * 0.95;
                ob += sparkle * 1.1;
            }
            let blend = intensity * (0.42 + 0.58 * lum);
            let scr = |c: f32, o: f32| 1.0 - (1.0 - c) * (1.0 - o.min(1.0));
            *out = rgb01(lerp(sr, scr(sr, or), blend), lerp(sg, scr(sg, og), blend), lerp(sb, scr(sb, ob), blend), src[3]);
        }
    })
}

/// `HolographicFoilShimmerImageEffect.HsvToRgb`.
pub(super) fn hsv_to_rgb(h: f32, s: f32, v: f32) -> (f32, f32, f32) {
    if s <= 0.0001 {
        return (v, v, v);
    }
    let scaled = h * 6.0;
    let sector = scaled.floor() as i32;
    let frac = scaled - sector as f32;
    let p = v * (1.0 - s);
    let q = v * (1.0 - s * frac);
    let t = v * (1.0 - s * (1.0 - frac));
    match sector {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    }
}

/// `InfraredFalseColorImageEffect.Apply`.
pub(super) fn infrared_false_color(source: &RgbaImage, v: &Values) -> RgbaImage {
    let intensity = v.f32("intensity").clamp(0.0, 100.0) / 100.0;
    let foliage_shift = v.f32("foliage_shift").clamp(0.0, 100.0) / 100.0;
    let sky_darkening = v.f32("sky_darkening").clamp(0.0, 100.0) / 100.0;
    let glow = v.f32("glow").clamp(0.0, 100.0) / 100.0;
    let contrast = v.f32("contrast").clamp(50.0, 200.0) / 100.0;
    if intensity <= 0.0001 {
        return source.clone();
    }
    let glow_bitmap = (glow > 0.01).then(|| blurred_clamp(source, 6.0 + glow * 12.0));
    let s = Src::new(source);
    let g = Src::new(glow_bitmap.as_ref().unwrap_or(source));
    par_rows(s.w, s.h, |y, row| {
        for (x, out) in row.iter_mut().enumerate() {
            let src = skia_px(s.at(x, y));
            let (h, sat, l) = to_hsl(src);
            let (nh, ns, nl);
            let is_foliage = (45.0..=170.0).contains(&h) && sat >= 18.0;
            let is_sky = (170.0..=260.0).contains(&h) && sat >= 12.0;
            if is_foliage {
                nh = lerp(h, 8.0 + l * 0.16, foliage_shift * (0.55 + intensity * 0.35));
                ns = 100f32.min(sat * (1.0 + 0.18 * intensity + 0.32 * foliage_shift));
                nl = 100f32.min(l + intensity * 14.0 + foliage_shift * 10.0);
            } else if is_sky {
                nh = lerp(h, 196.0, 0.22 + intensity * 0.28);
                ns = 100f32.min(sat * (1.03 + 0.10 * intensity));
                nl = 0f32.max(l * (1.0 - sky_darkening * 0.46));
            } else {
                nh = lerp(h, h + 6.0, intensity * 0.10);
                ns = 100f32.min(sat * (1.0 + intensity * 0.06));
                nl = (l + intensity * 3.0).clamp(0.0, 100.0);
            }
            let mapped = analog_from_hsl(nh, ns, nl, src[3]);
            let mut r = apply_contrast(mapped[0] as f32 / 255.0, contrast);
            let mut gg = apply_contrast(mapped[1] as f32 / 255.0, contrast);
            let mut b = apply_contrast(mapped[2] as f32 / 255.0, contrast);
            if glow > 0.0001 {
                let mask = 0f32.max((luminance01(skia_px(g.at(x, y))) - 0.52) / 0.48);
                let mask = mask.powf(1.55) * glow;
                r = screen(r, mask * 0.80);
                gg = screen(gg, mask * 0.18);
                b = screen(b, mask * 0.42);
            }
            *out = rgb01(r, gg, b, src[3]);
        }
    })
}
