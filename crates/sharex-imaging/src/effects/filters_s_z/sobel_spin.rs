//! Sobel edge, Soft diffusion, Spin blur, Star filter.

use super::prelude::*;

pub(super) fn definitions() -> Vec<EffectDefinition> {
    vec![
        effect(
            "sobel_edge",
            "Sobel edge",
            "Detects edges using the Sobel operator.",
            "app/region",
            Filters,
            params![Param::slider("strength", "Strength", 0.1, 5.0, 1.2), Param::int_slider("threshold", "Threshold", 0, 255, 20)],
            sobel_edge,
        ),
        effect(
            "soft_diffusion",
            "Soft diffusion",
            "Applies a soft diffusion glow with bloom and warmth.",
            "image-effect/soft-glow",
            Filters,
            params![
                Param::slider("amount", "Amount", 0.0, 100.0, 52.0),
                Param::slider("radius", "Radius", 0.0, 30.0, 12.0),
                Param::slider("highlight_bloom", "Highlight bloom", 0.0, 100.0, 40.0),
                Param::slider("contrast_softening", "Contrast softening", 0.0, 100.0, 28.0),
                Param::slider("warmth", "Warmth", 0.0, 100.0, 22.0),
            ],
            soft_diffusion,
        ),
        effect(
            "spin_blur",
            "Spin blur",
            "Applies a rotational motion blur around a center point.",
            "image-effect/rotate-clockwise",
            Filters,
            params![
                Param::slider("angle", "Angle", 0.0, 180.0, 20.0),
                Param::int_slider("samples", "Samples", 4, 64, 24),
                Param::slider("center_x", "Center X", 0.0, 100.0, 50.0),
                Param::slider("center_y", "Center Y", 0.0, 100.0, 50.0),
            ],
            spin_blur,
        ),
        effect(
            "star_filter",
            "Star filter",
            "Adds star-shaped light streaks to bright areas.",
            "app/star",
            Filters,
            params![
                Param::slider("threshold", "Threshold", 0.0, 100.0, 74.0),
                Param::slider("length", "Length", 4.0, 80.0, 40.0),
                Param::slider("strength", "Strength", 0.0, 100.0, 58.0),
                Param::slider("rotation", "Rotation", 0.0, 360.0, 0.0),
                Param::slider("warmth", "Warmth", 0.0, 100.0, 48.0),
            ],
            star_filter,
        ),
    ]
}

fn sobel_edge(source: &RgbaImage, v: &Values) -> RgbaImage {
    let strength = v.f32("strength").clamp(0.1, 5.0);
    let threshold = v.int("threshold").clamp(0, 255);
    let s = Src::new(source);
    let (w, h) = (s.w, s.h);
    let luma: Vec<u8> = s
        .px
        .iter()
        .map(|&c| {
            let c = skia_px(c);
            ((c[0] as i32 * 77 + c[1] as i32 * 150 + c[2] as i32 * 29) >> 8) as u8
        })
        .collect();
    par_rows(w, h, |y, row| {
        let r0 = y.saturating_sub(1) * w;
        let r1 = y * w;
        let r2 = (y + 1).min(h - 1) * w;
        for (x, out) in row.iter_mut().enumerate() {
            let x0 = x.saturating_sub(1);
            let x2 = (x + 1).min(w - 1);
            let p = |r: usize, c: usize| luma[r + c] as i32;
            let gx = (-p(r0, x0) + p(r0, x2)) + (-2 * p(r1, x0) + 2 * p(r1, x2)) + (-p(r2, x0) + p(r2, x2));
            let gy = (-p(r0, x0) - 2 * p(r0, x) - p(r0, x2)) + (p(r2, x0) + 2 * p(r2, x) + p(r2, x2));
            let magnitude = ((gx * gx + gy * gy) as f32).sqrt() * strength;
            let edge = if magnitude >= threshold as f32 { to_byte(magnitude) } else { 0 };
            *out = [edge, edge, edge, s.px[r1 + x][3]];
        }
    })
}

fn soft_diffusion(source: &RgbaImage, v: &Values) -> RgbaImage {
    let amount = v.f32("amount").clamp(0.0, 100.0) / 100.0;
    let radius = v.f32("radius").clamp(0.0, 30.0);
    let bloom = v.f32("highlight_bloom").clamp(0.0, 100.0) / 100.0;
    let softness = v.f32("contrast_softening").clamp(0.0, 100.0) / 100.0;
    let warmth = v.f32("warmth").clamp(0.0, 100.0) / 100.0;
    if amount <= 0.0001 {
        return source.clone();
    }
    let blurred = blurred_clamp(source, radius.max(0.1));
    let s = Src::new(source);
    let b = Src::new(&blurred);
    let post_contrast = 1.0 - softness * 0.28;
    par_rows(s.w, s.h, |y, row| {
        for (x, out) in row.iter_mut().enumerate() {
            let src = skia_px(s.at(x, y));
            let blur = skia_px(b.at(x, y));
            let (sr, sg, sb) = (src[0] as f32 / 255.0, src[1] as f32 / 255.0, src[2] as f32 / 255.0);
            let (br, bg, bb) = (blur[0] as f32 / 255.0, blur[1] as f32 / 255.0, blur[2] as f32 / 255.0);
            let blur_lum = luminance01(blur);
            let bloom_mask = 0.45 + bloom * blur_lum.powf(1.7) * 0.85;
            let diff_r = screen(sr, br * bloom_mask * (1.02 + warmth * 0.08));
            let diff_g = screen(sg, bg * bloom_mask * 0.96);
            let diff_b = screen(sb, bb * bloom_mask * (0.92 - warmth * 0.06));
            let mut r = apply_contrast(lerp(sr, diff_r, amount), post_contrast);
            let mut g = apply_contrast(lerp(sg, diff_g, amount), post_contrast);
            let mut bl = apply_contrast(lerp(sb, diff_b, amount), post_contrast);
            if warmth > 0.0001 {
                let warm_mask = warmth * blur_lum.powf(1.35) * 0.22;
                r = screen(r, warm_mask);
                g = screen(g, warm_mask * 0.55);
                bl = lerp(bl, (bl - warm_mask * 0.12).max(0.0), warm_mask);
            }
            *out = [to_byte(r * 255.0), to_byte(g * 255.0), to_byte(bl * 255.0), src[3]];
        }
    })
}

fn spin_blur(source: &RgbaImage, v: &Values) -> RgbaImage {
    let angle = v.f32("angle").clamp(0.0, 180.0);
    let sample_count = v.int("samples").clamp(4, 64) as usize;
    if angle <= 0.001 {
        return source.clone();
    }
    let s = Src::new(source);
    let cx = v.f32("center_x").clamp(0.0, 100.0) / 100.0 * (s.w as f32 - 1.0);
    let cy = v.f32("center_y").clamp(0.0, 100.0) / 100.0 * (s.h as f32 - 1.0);
    let max_radians = angle * (std::f32::consts::PI / 180.0);
    let half = (sample_count as f32 - 1.0) * 0.5;
    let inv_half = if half <= 0.0001 { 1.0 } else { 1.0 / half };
    let taps: Vec<(f32, f32, f32)> = (0..sample_count)
        .map(|i| {
            let t = (i as f32 - half) * inv_half;
            let theta = t * max_radians;
            (theta.sin(), theta.cos(), 1.0 - t.abs() * 0.7)
        })
        .collect();
    par_rows(s.w, s.h, |y, row| {
        for (x, out) in row.iter_mut().enumerate() {
            let dx = x as f32 - cx;
            let dy = y as f32 - cy;
            if dx * dx + dy * dy < 0.25 {
                *out = s.at(x, y);
                continue;
            }
            let mut sum = [0f32; 4];
            let mut sum_w = 0f32;
            for &(sin, cos, w) in &taps {
                let sample = s.bilinear(cx + (dx * cos - dy * sin), cy + (dx * sin + dy * cos));
                for c in 0..4 {
                    sum[c] += sample[c] as f32 * w;
                }
                sum_w += w;
            }
            let inv = 1.0 / sum_w.max(0.0001);
            *out = std::array::from_fn(|c| to_byte(sum[c] * inv));
        }
    })
}

fn star_filter(source: &RgbaImage, v: &Values) -> RgbaImage {
    let threshold = v.f32("threshold").clamp(0.0, 100.0) / 100.0;
    let length = v.f32("length").clamp(4.0, 80.0);
    let strength = v.f32("strength").clamp(0.0, 100.0) / 100.0;
    let warmth = v.f32("warmth").clamp(0.0, 100.0) / 100.0;
    if strength <= 0.0001 {
        return source.clone();
    }
    let sample_count = (round_half_even(length / 4.0) as i32).clamp(3, 18);
    let step = (length / sample_count as f32).max(1.0);
    let base = v.f32("rotation") * (std::f32::consts::PI / 180.0);
    let pi = std::f32::consts::PI;
    let angles = [base, base + pi * 0.5, base + pi * 0.25, base + pi * 0.75];
    let weights = [1.0f32, 1.0, 0.68, 0.68];
    let dirs: Vec<(f32, f32)> = angles.iter().map(|a| (a.cos(), a.sin())).collect();
    let s = Src::new(source);
    let range = (1.0 - threshold).max(0.0001);
    // Luminance is linear in the channels, so sampling a luminance map bilinearly gives what the C# gets from the
    // luminance of a bilinear sample (to its byte rounding), at a quarter of the work: 4K went from 2.5 s to well
    // under one (measured).
    let lum: Vec<f32> = s.px.iter().map(|&c| luminance01(skia_px(c))).collect();
    let (w, h) = (s.w, s.h);
    let sample = |x: f32, y: f32| -> f32 {
        let x = x.clamp(0.0, (w - 1) as f32);
        let y = y.clamp(0.0, (h - 1) as f32);
        let (x0, y0) = (x as usize, y as usize);
        let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
        let (tx, ty) = (x - x0 as f32, y - y0 as f32);
        let top = lerp(lum[y0 * w + x0], lum[y0 * w + x1], tx);
        let bottom = lerp(lum[y1 * w + x0], lum[y1 * w + x1], tx);
        lerp(top, bottom, ty)
    };
    let taps: Vec<(f32, f32, f32)> = dirs
        .iter()
        .enumerate()
        .flat_map(|(d, &(dx, dy))| {
            (1..=sample_count).map(move |i| {
                let falloff = 1.0 - i as f32 / (sample_count + 1) as f32;
                let offset = i as f32 * step;
                (dx * offset, dy * offset, falloff * weights[d])
            })
        })
        .collect();
    par_rows(s.w, s.h, |y, row| {
        for (x, out) in row.iter_mut().enumerate() {
            let (fx, fy) = (x as f32, y as f32);
            let mut streak = 0f32;
            for &(ox, oy, weight) in &taps {
                let lum_a = (sample(fx + ox, fy + oy) - threshold).max(0.0) / range;
                let lum_b = (sample(fx - ox, fy - oy) - threshold).max(0.0) / range;
                streak += (lum_a * lum_a + lum_b * lum_b) * weight;
            }
            let star = strength * (streak / (sample_count as f32 * 3.6));
            let src = skia_px(s.at(x, y));
            let r = screen(src[0] as f32 / 255.0, star * (0.90 + warmth * 0.18));
            let g = screen(src[1] as f32 / 255.0, star * (0.74 + warmth * 0.08));
            let b = screen(src[2] as f32 / 255.0, star * (0.52 - warmth * 0.16));
            *out = [to_byte(r * 255.0), to_byte(g * 255.0), to_byte(b * 255.0), src[3]];
        }
    })
}
