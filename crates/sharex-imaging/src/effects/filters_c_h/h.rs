//! Halation to HeatMap.

use super::common::*;
use crate::effects::helpers::*;
use crate::effects::skia::*;
use crate::effects::{effect, params, EffectCategory::*, EffectDefinition, Param, Values};
use image::RgbaImage;

pub(super) fn definitions() -> Vec<EffectDefinition> {
    vec![
        effect(
            "halation",
            "Halation",
            "Simulates film halation where bright areas bleed warm light into surrounding regions.",
            "image-effect/sunrise",
            Filters,
            params![
                Param::slider("threshold", "Threshold", 0.0, 100.0, 72.0),
                Param::slider("radius", "Radius", 1.0, 100.0, 18.0),
                Param::slider("strength", "Strength", 0.0, 150.0, 60.0),
                Param::slider("warmth", "Warmth", 0.0, 100.0, 70.0),
            ],
            halation,
        ),
        effect(
            "halftone",
            "Halftone",
            "Converts the image into a CMYK halftone dot pattern.",
            "image-effect/circle-dot",
            Filters,
            params![
                Param::int_slider("cell_size", "Cell size", 3, 24, 8),
                Param::slider("dot_softness", "Dot softness", 0.0, 100.0, 18.0),
                Param::slider("ink_strength", "Ink strength", 0.0, 100.0, 90.0),
                Param::slider("source_blend", "Source blend", 0.0, 100.0, 20.0),
                Param::slider("angle_offset", "Angle offset", -45.0, 45.0, 0.0),
            ],
            halftone,
        ),
        effect(
            "heat_haze_refraction",
            "Heat haze refraction",
            "Simulates heat haze refraction with wavy distortion.",
            "image-effect/thermometer-sun",
            Filters,
            params![
                Param::slider("strength", "Strength", 0.0, 100.0, 45.0),
                Param::slider("frequency", "Frequency", 0.0, 100.0, 40.0),
                Param::slider("blur_radius", "Blur radius", 0.0, 200.0, 10.0),
                Param::slider("offset", "Offset", -200.0, 200.0, 6.0),
                Param::slider("luminance_influence", "Luminance influence", 0.0, 100.0, 55.0),
            ],
            heat_haze_refraction,
        ),
        effect("heat_map", "Heat map", "Maps image luminance to a fire-like color gradient.", "image-effect/flame", Filters, &[], heat_map),
    ]
}

fn lum01(c: Px) -> f32 {
    ((0.2126 * c[0] as f32) + (0.7152 * c[1] as f32) + (0.0722 * c[2] as f32)) / 255.0
}

fn halation(source: &RgbaImage, v: &Values) -> RgbaImage {
    let threshold = v.f32("threshold").clamp(0.0, 100.0) / 100.0;
    let radius = v.f32("radius").clamp(1.0, 100.0);
    let strength = v.f32("strength").clamp(0.0, 150.0) / 100.0;
    let warmth = v.f32("warmth").clamp(0.0, 100.0) / 100.0;
    if strength <= 0.0 {
        return source.clone();
    }
    let src = pixels(source);
    let (w, h) = (source.width(), source.height());
    let low = (threshold - 0.18).clamp(0.0, 1.0);
    let high = (threshold + 0.12).clamp(0.0, 1.0);
    let red_boost = lerp(1.20, 1.85, warmth);
    let green_boost = lerp(0.55, 0.85, warmth);
    let blue_boost = lerp(0.35, 0.15, warmth);
    let halo_src: Vec<Px> = src
        .iter()
        .map(|&c| {
            let l = lum01(c);
            let mask = smooth_step(low, high, l);
            if mask <= 0.0 {
                return TRANSPARENT;
            }
            let gain = mask * (0.40 + 0.60 * l.powf(1.4));
            skia_round_trip([
                to_byte(c[0] as f32 * gain * red_boost),
                to_byte(c[1] as f32 * gain * green_boost),
                to_byte(c[2] as f32 * gain * blue_boost),
                to_byte(c[3] as f32 * mask),
            ])
        })
        .collect();
    let halo = blurred_clamp(&from_pixels(w, h, halo_src), radius);
    let halo = pixels(&halo);
    let blend = |s: u8, n: f32| {
        let src = s as f32 / 255.0;
        let mut screen = 1.0 - (1.0 - src) * (1.0 - n.clamp(0.0, 1.0));
        if n > 1.0 {
            screen += (n - 1.0) * 0.35;
        }
        to_byte(screen * 255.0)
    };
    let out: Vec<Px> = src
        .iter()
        .zip(&halo)
        .map(|(&s, &hl)| {
            let hr = (hl[0] as f32 / 255.0) * strength * (1.0 + warmth * 0.5);
            let hg = (hl[1] as f32 / 255.0) * strength * (0.85 + warmth * 0.15);
            let hb = (hl[2] as f32 / 255.0) * strength * (0.65 - warmth * 0.25);
            [blend(s[0], hr), blend(s[1], hg), blend(s[2], hb), s[3]]
        })
        .collect();
    from_pixels(w, h, out)
}

fn halftone(source: &RgbaImage, v: &Values) -> RgbaImage {
    let cell = v.int("cell_size").clamp(3, 24) as f32;
    let softness = v.f32("dot_softness").clamp(0.0, 100.0) / 100.0;
    let ink = v.f32("ink_strength").clamp(0.0, 100.0) / 100.0;
    let source_blend = v.f32("source_blend").clamp(0.0, 100.0) / 100.0;
    let offset = v.f32("angle_offset").clamp(-45.0, 45.0) * (std::f32::consts::PI / 180.0);
    let rot = |deg: f32| {
        let a = deg * (std::f32::consts::PI / 180.0) + offset;
        (a.cos(), a.sin())
    };
    let (cr, mr, yr, kr) = (rot(15.0), rot(75.0), (offset.cos(), offset.sin()), rot(45.0));
    let src = pixels(source);
    let w = source.width() as usize;
    let coverage = |x: f32, y: f32, (c, s): (f32, f32), intensity: f32| -> f32 {
        if intensity <= 0.0001 {
            return 0.0;
        }
        let u = (x * c + y * s) / cell;
        let vv = (-x * s + y * c) / cell;
        let fu = u - u.floor() - 0.5;
        let fv = vv - vv.floor() - 0.5;
        let distance = (fu * fu + fv * fv).sqrt();
        let radius = 0.5 * intensity.clamp(0.0, 1.0).sqrt();
        let soft = 0.01 + softness * 0.14;
        1.0 - smooth_step((radius - soft).max(0.0), radius + soft, distance)
    };
    par_rows(w, source.height() as usize, |y, row| {
        for (x, out) in row.iter_mut().enumerate() {
            let p = src[y * w + x];
            let (r, g, b) = (p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0);
            let mut k = 1.0 - r.max(g.max(b));
            let denom = 1.0 - k;
            let (c, m, yv) = if denom <= 0.0001 {
                (0.0, 0.0, 0.0)
            } else {
                (((1.0 - r - k) / denom).clamp(0.0, 1.0), ((1.0 - g - k) / denom).clamp(0.0, 1.0), ((1.0 - b - k) / denom).clamp(0.0, 1.0))
            };
            if denom > 0.0001 {
                k = k.clamp(0.0, 1.0);
            }
            let (fx, fy) = (x as f32, y as f32);
            let dots = [
                (coverage(fx, fy, cr, c) * ink, [0.0, 1.0, 1.0]),
                (coverage(fx, fy, mr, m) * ink, [1.0, 0.0, 1.0]),
                (coverage(fx, fy, yr, yv) * ink, [1.0, 1.0, 0.0]),
                (coverage(fx, fy, kr, k) * ink * 1.1, [0.0, 0.0, 0.0]),
            ];
            let mut o = [1.0f32; 3];
            for (alpha, color) in dots {
                let t = alpha.clamp(0.0, 1.0);
                for i in 0..3 {
                    o[i] = lerp(o[i], color[i], t);
                }
            }
            let s = [r, g, b];
            *out = [
                to_byte(lerp(o[0], s[0], source_blend) * 255.0),
                to_byte(lerp(o[1], s[1], source_blend) * 255.0),
                to_byte(lerp(o[2], s[2], source_blend) * 255.0),
                p[3],
            ];
        }
    })
}

fn heat_haze_refraction(source: &RgbaImage, v: &Values) -> RgbaImage {
    let strength = v.f32("strength").clamp(0.0, 100.0) / 100.0;
    if strength <= 0.0 {
        return source.clone();
    }
    let frequency = v.f32("frequency").clamp(0.0, 100.0) / 100.0;
    let blur_radius = v.f32("blur_radius").clamp(0.0, 30.0);
    let max_offset = v.f32("offset").clamp(-200.0, 200.0) * (0.5 + 1.2 * frequency) * strength;
    let lum_influence = v.f32("luminance_influence").clamp(0.0, 100.0) / 100.0;
    let (w, h) = (source.width() as usize, source.height() as usize);
    let src_px = pixels(source);
    let blurred = (blur_radius > 0.01 && strength > 0.01).then(|| pixels(&blur(source, blur_radius, blur_radius)));
    let inv_w = 1.0 / (w as i32 - 1).max(1) as f32;
    let inv_h = 1.0 / (h as i32 - 1).max(1) as f32;
    const SEED: i32 = 2026;
    let phase = (SEED % 10_000) as f32 * 0.017;
    let sampler = Src { px: &src_px, w, h };
    par_rows(w, h, |y, row| {
        let vv = y as f32 * inv_h;
        for (x, out) in row.iter_mut().enumerate() {
            let idx = y * w + x;
            let s = src_px[idx];
            let lum_weight = lerp(1.0, lum01(s), lum_influence);
            let u = x as f32 * inv_w;
            let w1 = ((u * 10.0 + vv * 6.0) * (0.6 + frequency * 1.8) + phase).sin();
            let w2 = ((u * 7.0 - vv * 12.0) * (0.4 + frequency * 1.7) - phase * 1.23).cos();
            let dx = (w1 * 0.60 + w2 * 0.40) * max_offset * lum_weight;
            let dy = (w2 * 0.55 - w1 * 0.45) * max_offset * lum_weight;
            let warped = sampler.bilinear(x as f32 + dx, y as f32 + dy);
            let mut wc = [warped[0] as f32 / 255.0, warped[1] as f32 / 255.0, warped[2] as f32 / 255.0];
            if let Some(bl) = &blurred {
                let b = bl[idx];
                let mix = strength * (0.25 + 0.75 * (blur_radius / 30.0));
                for i in 0..3 {
                    wc[i] = lerp(wc[i], b[i] as f32 / 255.0, mix);
                }
            }
            *out = [
                to_byte(lerp(s[0] as f32 / 255.0, wc[0], strength) * 255.0),
                to_byte(lerp(s[1] as f32 / 255.0, wc[1], strength) * 255.0),
                to_byte(lerp(s[2] as f32 / 255.0, wc[2], strength) * 255.0),
                s[3],
            ];
        }
    })
}

fn heat_map(source: &RgbaImage, _: &Values) -> RgbaImage {
    let src = pixels(source);
    let out = src
        .iter()
        .map(|&c| {
            let t = lum01(c);
            let b = |v: f32| v as u8;
            let (r, g, bl) = if t < 0.2 {
                (0, 0, b(t / 0.2 * 255.0))
            } else if t < 0.4 {
                (0, b((t - 0.2) / 0.2 * 255.0), 255)
            } else if t < 0.6 {
                (0, 255, b((1.0 - (t - 0.4) / 0.2) * 255.0))
            } else if t < 0.8 {
                (b((t - 0.6) / 0.2 * 255.0), 255, 0)
            } else {
                let s = (t - 0.8) / 0.2;
                (255, b((1.0 - s) * 255.0), b(s * 255.0))
            };
            [r, g, bl, c[3]]
        })
        .collect();
    from_pixels(source.width(), source.height(), out)
}
