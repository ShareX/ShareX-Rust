//! The per-pixel effects of this module: `AddNoiseImageEffect`, `Anaglyph3DImageEffect`,
//! `AnamorphicLensFlareImageEffect`, `AnimeSpeedLinesImageEffect`.

use super::super::helpers::*;
use super::super::{effect, params, EffectCategory::*, EffectDefinition, Param, Values};
use super::common::*;
use image::RgbaImage;

pub(super) fn definitions() -> Vec<EffectDefinition> {
    vec![
        effect(
            "add_noise",
            "Add noise",
            "Adds random noise to the image.",
            "image-effect/spray-can",
            Filters,
            params![Param::slider("amount", "Amount", 0.0, 100.0, 8.0)],
            add_noise,
        ),
        effect(
            "anaglyph_3d",
            "Anaglyph 3D",
            "Simulates a retro anaglyph 3D stereoscopic effect.",
            "image-effect/glasses",
            Filters,
            params![
                Param::choice("mode", "Mode", &["Red / Cyan", "Amber / Blue", "Green / Magenta"], 0),
                Param::int_slider("separation_x", "Separation X", -100, 100, 10),
                Param::int_slider("separation_y", "Separation Y", -100, 100, 0),
                Param::slider("ghost_reduction", "Ghost reduction", 0.0, 100.0, 45.0),
            ],
            anaglyph_3d,
        ),
        effect(
            "anamorphic_lens_flare",
            "Anamorphic lens flare",
            "Adds cinematic horizontal lens flare streaks to bright areas.",
            "image-effect/sparkle",
            Filters,
            params![
                Param::slider("intensity", "Intensity", 0.0, 100.0, 60.0),
                Param::slider("threshold", "Threshold", 0.0, 100.0, 72.0),
                Param::slider("streak_length", "Streak length", 0.0, 100.0, 55.0),
                Param::slider("warmth", "Warmth", 0.0, 100.0, 45.0),
                Param::slider("ghosting", "Ghosting", 0.0, 100.0, 35.0),
            ],
            anamorphic_lens_flare,
        ),
        effect(
            "anime_speed_lines",
            "Anime speed lines",
            "Overlays radial speed lines in a manga/anime style.",
            "app/scan-line",
            Filters,
            params![
                Param::slider("density", "Density", 10.0, 100.0, 70.0),
                Param::slider("strength", "Strength", 0.0, 100.0, 65.0),
                Param::slider("focus_radius", "Focus radius", 0.0, 80.0, 18.0),
                Param::slider("center_x", "Center X", 0.0, 100.0, 50.0),
                Param::slider("center_y", "Center Y", 0.0, 100.0, 50.0),
                Param::slider("contrast", "Contrast", 0.0, 100.0, 35.0),
            ],
            anime_speed_lines,
        ),
        effect(
            "bevel",
            "Bevel",
            "Adds a beveled edge effect with highlights and shadows.",
            "app/layers",
            Filters,
            params![
                Param::int_slider("size", "Size", 1, 40, 10),
                Param::slider("strength", "Strength", 0.0, 100.0, 70.0),
                Param::slider("light_angle", "Light angle", 0.0, 360.0, 225.0),
                Param::color("highlight_color", "Highlight color", [255, 255, 255, 217]),
                Param::color("shadow_color", "Shadow color", [0, 0, 0, 176]),
            ],
            bevel,
        ),
        effect(
            "crt",
            "CRT",
            "Simulates a CRT monitor with scanlines, RGB shift, noise, and vignette.",
            "app/monitor",
            Filters,
            params![
                Param::slider("scanlineStrength", "Scanline strength", 0.0, 100.0, 35.0),
                Param::int_slider("rgbShift", "RGB shift", 0, 8, 1),
                Param::slider("noiseAmount", "Noise amount", 0.0, 100.0, 8.0),
                Param::slider("vignetteStrength", "Vignette strength", 0.0, 100.0, 18.0),
            ],
            crt,
        ),
        effect(
            "chromatic_aberration",
            "Chromatic aberration",
            "Simulates lens chromatic aberration with RGB channel splitting.",
            "image-effect/aperture",
            Filters,
            params![
                Param::slider("amount", "Amount", 0.0, 40.0, 8.0),
                // The C# slider keeps FloatSlider's defaults (ticks of 1, snapped) over 0..0.95.
                Param::slider("edgeStart", "Edge start", 0.0, 0.95, 0.20),
                Param::slider("strength", "Strength", 0.0, 100.0, 75.0),
            ],
            chromatic_aberration,
        ),
        effect(
            "color_depth",
            "Color depth",
            "Reduces the number of bits per color channel.",
            "app/layers",
            Filters,
            params![Param::int_slider("bitsPerChannel", "Bits per channel", 1, 8, 4)],
            color_depth,
        ),
        effect(
            "color_splash",
            "Color splash",
            "Keeps one color and desaturates the rest of the image.",
            "image-effect/droplets",
            Filters,
            params![Param::int_slider("hue", "Target hue", 0, 360, 0), Param::int_slider("tolerance", "Tolerance", 1, 180, 30)],
            color_splash,
        ),
    ]
}

fn color_depth(source: &RgbaImage, v: &Values) -> RgbaImage {
    let bits = clamp_i(v.int("bitsPerChannel"), 1, 8);
    if bits == 8 {
        return source.clone();
    }
    let interval = 255.0 / (2f64.powi(bits) - 1.0);
    let remap = |c: u8| round_half_even_f64(round_half_even_f64(c as f64 / interval) * interval) as u8;
    let table: [u8; 256] = std::array::from_fn(|i| remap(i as u8));
    super::super::skia::map_pixels(source, |c| {
        let c = super::super::skia::skia_px(c);
        [table[c[0] as usize], table[c[1] as usize], table[c[2] as usize], c[3]]
    })
}

fn color_splash(source: &RgbaImage, v: &Values) -> RgbaImage {
    let target = v.int("hue") as f32;
    let tol = v.int("tolerance") as f32;
    super::super::skia::map_pixels(source, |c| {
        let c = super::super::skia::skia_px(c);
        let (hue, sat, _) = super::super::skia::to_hsl(c);
        let mut diff = (hue - target).abs();
        if diff > 180.0 {
            diff = 360.0 - diff;
        }
        if diff <= tol && sat > 5.0 {
            c
        } else {
            let gray = (0.2126 * c[0] as f32 + 0.7152 * c[1] as f32 + 0.0722 * c[2] as f32) as u8;
            [gray, gray, gray, c[3]]
        }
    })
}

fn chromatic_aberration(source: &RgbaImage, v: &Values) -> RgbaImage {
    let amount = v.f32("amount").clamp(0.0, 40.0);
    let edge_start = v.f32("edgeStart").clamp(0.0, 0.95);
    let strength = v.f32("strength").clamp(0.0, 100.0) / 100.0;
    if amount <= 0.0 || strength <= 0.0 {
        return source.clone();
    }
    let (w, h) = (source.width() as usize, source.height() as usize);
    let px = skia_pixels(source);
    let s = src_of(&px, w, h);
    let cx = (w as f32 - 1.0) * 0.5;
    let cy = (h as f32 - 1.0) * 0.5;
    let inv_cx = if cx > 0.0 { 1.0 / cx } else { 0.0 };
    let inv_cy = if cy > 0.0 { 1.0 / cy } else { 0.0 };
    const INV_SQRT2: f32 = std::f32::consts::FRAC_1_SQRT_2;
    par_rows(w, h, |y, row| {
        let dyn_ = (y as f32 - cy) * inv_cy;
        for (x, d) in row.iter_mut().enumerate() {
            let o = px[y * w + x];
            let dxn = (x as f32 - cx) * inv_cx;
            let dist = ((dxn * dxn) + (dyn_ * dyn_)).sqrt() * INV_SQRT2;
            let radial = smooth_step(edge_start, 1.0, dist);
            if radial <= 0.0 {
                *d = o;
                continue;
            }
            let len = ((dxn * dxn) + (dyn_ * dyn_)).sqrt();
            let dir_x = if len > 0.0001 { dxn / len } else { 0.0 };
            let dir_y = if len > 0.0001 { dyn_ / len } else { 0.0 };
            let mix = strength * radial;
            if mix <= 0.0001 {
                *d = o;
                continue;
            }
            let shift = amount * radial;
            let sr = s.bilinear(x as f32 + (dir_x * shift), y as f32 + (dir_y * shift));
            let sb = s.bilinear(x as f32 - (dir_x * shift), y as f32 - (dir_y * shift));
            let split = smooth_step(0.01, 0.30, (luminance01(sr) - luminance01(sb)).abs());
            let boost = mix * (0.85 + (1.35 * split));
            let f = |c: u8| c as f32;
            let red = lerp(f(o[0]), f(sr[0]), mix) + ((sr[0] as i32 - o[0] as i32) as f32 * boost);
            let green = lerp(f(o[1]), (sr[1] as i32 + o[1] as i32 + sb[1] as i32) as f32 / 3.0, mix * 0.06);
            let blue = lerp(f(o[2]), f(sb[2]), mix) + ((sb[2] as i32 - o[2] as i32) as f32 * boost);
            let alpha = lerp(f(o[3]), (sr[3] as i32 + o[3] as i32 + sb[3] as i32) as f32 / 3.0, mix);
            *d = [to_byte(red), to_byte(green), to_byte(blue), to_byte(alpha)];
        }
    })
}

fn crt(source: &RgbaImage, v: &Values) -> RgbaImage {
    let scanline = v.f32("scanlineStrength").clamp(0.0, 100.0) / 100.0;
    let shift = clamp_i(v.int("rgbShift"), 0, 8);
    let noise = v.f32("noiseAmount").clamp(0.0, 100.0);
    let vignette = v.f32("vignetteStrength").clamp(0.0, 100.0) / 100.0;
    if scanline <= 0.0 && shift == 0 && noise <= 0.0 && vignette <= 0.0 {
        return source.clone();
    }
    let (w, h) = (source.width() as usize, source.height() as usize);
    let right = w as i32 - 1;
    let amplitude = round_half_even(noise * 0.6) as i32;
    let cx = (w as f32 - 1.0) * 0.5;
    let cy = (h as f32 - 1.0) * 0.5;
    let inv_cx = if cx > 0.0 { 1.0 / cx } else { 1.0 };
    let inv_cy = if cy > 0.0 { 1.0 / cy } else { 1.0 };
    const INV_SQRT2: f32 = std::f32::consts::FRAC_1_SQRT_2;
    let px = skia_pixels(source);
    let seed = 1337u32.wrapping_mul(747_796_405);
    let clamp = |v: i32| v.clamp(0, 255) as u8;
    par_rows(w, h, |y, row| {
        let base = y * w;
        let line_factor = if scanline > 0.0 { 1.0 - (scanline * if y & 1 == 0 { 0.62 } else { 0.18 }) } else { 1.0 };
        let dy = (y as f32 - cy) * inv_cy;
        for (x, d) in row.iter_mut().enumerate() {
            let idx = base + x;
            let xr = clamp_i(x as i32 + shift, 0, right) as usize;
            let xb = clamp_i(x as i32 - shift, 0, right) as usize;
            let (sr, sg, sb) = (px[base + xr], px[idx], px[base + xb]);
            let (mr, mg, mb) = match x % 3 {
                0 => (1.06, 0.97, 0.93),
                1 => (0.93, 1.06, 0.97),
                _ => (0.97, 0.93, 1.06),
            };
            let mut vf = 1.0;
            if vignette > 0.0 {
                let dx = (x as f32 - cx) * inv_cx;
                let dist = ((dx * dx) + (dy * dy)).sqrt() * INV_SQRT2;
                let t = ((dist - 0.55) / 0.45).clamp(0.0, 1.0);
                vf = 1.0 - (vignette * (t * t * (3.0 - (2.0 * t))));
            }
            let brightness = line_factor * vf;
            let (mut nr, mut ng, mut nb) = (0, 0, 0);
            if amplitude > 0 {
                let mut hh = noise_hash(idx as u32 ^ seed);
                nr = ((hh & 0xFF) as i32 - 128) * amplitude / 128;
                hh = noise_hash(hh ^ 0x9E37_79B9);
                ng = ((hh & 0xFF) as i32 - 128) * amplitude / 128;
                hh = noise_hash(hh ^ 0x85EB_CA6B);
                nb = ((hh & 0xFF) as i32 - 128) * amplitude / 128;
            }
            let r = round_half_even(sr[0] as f32 * mr * brightness) as i32 + nr;
            let g = round_half_even(sg[1] as f32 * mg * brightness) as i32 + ng;
            let b = round_half_even(sb[2] as f32 * mb * brightness) as i32 + nb;
            *d = [clamp(r), clamp(g), clamp(b), sg[3]];
        }
    })
}

fn noise_hash(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7FEB_352D);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846C_A68B);
    x ^= x >> 16;
    x
}

fn add_noise(source: &RgbaImage, v: &Values) -> RgbaImage {
    let amount = v.f32("amount").clamp(0.0, 100.0);
    let amplitude = round_half_even(amount * 1.27) as i32;
    if amplitude <= 0 {
        return source.clone();
    }
    let src = skia_pixels(source);
    let (w, h) = (source.width() as usize, source.height() as usize);
    let seed = 1337u32.wrapping_mul(747_796_405);
    let clamp = |v: i32| v.clamp(0, 255) as u8;
    par_rows(w, h, |y, row| {
        for (x, d) in row.iter_mut().enumerate() {
            let i = y * w + x;
            let c = src[i];
            let mut hh = noise_hash(i as u32 ^ seed);
            let nr = ((hh & 0xFF) as i32 - 128) * amplitude / 128;
            hh = noise_hash(hh ^ 0x9E37_79B9);
            let ng = ((hh & 0xFF) as i32 - 128) * amplitude / 128;
            hh = noise_hash(hh ^ 0x85EB_CA6B);
            let nb = ((hh & 0xFF) as i32 - 128) * amplitude / 128;
            *d = [clamp(c[0] as i32 + nr), clamp(c[1] as i32 + ng), clamp(c[2] as i32 + nb), c[3]];
        }
    })
}

fn anaglyph_3d(source: &RgbaImage, v: &Values) -> RgbaImage {
    let ghost = v.f32("ghost_reduction").clamp(0.0, 100.0) / 100.0;
    let (sx, sy) = (v.int("separation_x"), v.int("separation_y"));
    if sx == 0 && sy == 0 {
        return source.clone();
    }
    let mode = v.choice("mode");
    let (w, h) = (source.width() as usize, source.height() as usize);
    let px = skia_pixels(source);
    let s = src_of(&px, w, h);
    let (half_x, half_y) = (sx as f32 * 0.5, sy as f32 * 0.5);
    par_rows(w, h, |y, row| {
        for (x, d) in row.iter_mut().enumerate() {
            let left = s.bilinear(x as f32 - half_x, y as f32 - half_y);
            let right = s.bilinear(x as f32 + half_x, y as f32 + half_y);
            let lg = luminance01(left);
            let rg = luminance01(right);
            let f = |c: u8| c as f32 / 255.0;
            let (r, g, b) = match mode {
                1 => (lerp(f(left[0]), lg, ghost * 0.85), lerp(f(left[1]), lg, ghost * 0.50), lerp(f(right[2]), rg, ghost)),
                2 => (lerp(f(right[0]), rg, ghost * 0.85), lerp(f(left[1]), lg, ghost), lerp(f(right[2]), rg, ghost * 0.85)),
                _ => (lerp(f(left[0]), lg, ghost), lerp(f(right[1]), rg, ghost * 0.90), lerp(f(right[2]), rg, ghost)),
            };
            *d = [to_byte(r * 255.0), to_byte(g * 255.0), to_byte(b * 255.0), ((left[3] as u32 + right[3] as u32) / 2) as u8];
        }
    })
}

fn screen_overlay(source: f32, overlay: f32) -> f32 {
    let overlay = overlay.max(0.0).min(1.0);
    1.0 - ((1.0 - source) * (1.0 - overlay))
}

fn anamorphic_lens_flare(source: &RgbaImage, v: &Values) -> RgbaImage {
    let intensity = v.f32("intensity").clamp(0.0, 100.0) / 100.0;
    let threshold = v.f32("threshold").clamp(0.0, 100.0) / 100.0;
    let streak = v.f32("streak_length").clamp(0.0, 100.0) / 100.0;
    let warmth = v.f32("warmth").clamp(0.0, 100.0) / 100.0;
    let ghosting = v.f32("ghosting").clamp(0.0, 100.0) / 100.0;
    if intensity <= 0.0001 {
        return source.clone();
    }
    let (w, h) = (source.width() as usize, source.height() as usize);
    let px = skia_pixels(source);
    let s = src_of(&px, w, h);
    let center_x = (w as f32 - 1.0) * 0.5;
    let center_y = (h as f32 - 1.0) * 0.5;
    let sigma = 0.14 + (streak * 0.22);
    let sigma_inv = 1.0 / (2.0 * sigma * sigma).max(0.0001);
    let max_offset = 10.0 + (streak * 120.0);
    let steps = 5 + round_half_even(streak * 4.0) as i32;
    let weights: Vec<f32> = (-steps..=steps).map(|i| 1.0 / (1.0 + (i.abs() as f32 * 0.7))).collect();

    let warm_g = lerp(1.0, 0.86, warmth);
    let warm_b = lerp(1.0, 0.58, warmth);
    let ghost_r = lerp(0.88, 1.0, warmth);
    let ghost_g = 0.82;
    let ghost_b = lerp(1.0, 0.74, warmth);
    let bright_div = (1.0 - threshold).max(0.0001);
    let ghost_div = (1.0 - (threshold * 0.82)).max(0.0001);

    par_rows(w, h, |y, row| {
        let y_norm = (y as f32 - center_y) / (h as f32 - 1.0).max(1.0);
        let profile = 0.62 + (0.38 * (-(y_norm * y_norm) * sigma_inv).exp());
        for (x, d) in row.iter_mut().enumerate() {
            let c = px[y * w + x];
            let (sr, sg, sb) = (c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0);
            let mut flare = 0.0;
            for (k, i) in (-steps..=steps).enumerate() {
                let t = i as f32 / steps.max(1) as f32;
                let offset = t * max_offset;
                let sample = s.bilinear(x as f32 + offset, y as f32);
                let lum = luminance(sample) / 255.0;
                let bright = clamp01((lum - threshold) / bright_div);
                flare += bright * weights[k];
            }
            let gx = ((w as f32 - 1.0) - x as f32) + ((x as f32 - center_x) * (0.40 + (ghosting * 0.85)));
            let gl = luminance(s.bilinear(gx, y as f32)) / 255.0;
            let mut ghost = clamp01((gl - (threshold * 0.82)) / ghost_div);
            ghost *= intensity * ghosting * 0.55 * profile;
            let fs = flare * intensity * 0.12 * profile;
            let or = (fs * 1.0) + (ghost * ghost_r);
            let og = (fs * warm_g) + (ghost * ghost_g);
            let ob = (fs * warm_b) + (ghost * ghost_b);
            *d = [
                to_byte(screen_overlay(sr, or) * 255.0),
                to_byte(screen_overlay(sg, og) * 255.0),
                to_byte(screen_overlay(sb, ob) * 255.0),
                c[3],
            ];
        }
    })
}

fn anime_speed_lines(source: &RgbaImage, v: &Values) -> RgbaImage {
    let density = v.f32("density").clamp(10.0, 100.0) / 100.0;
    let strength = v.f32("strength").clamp(0.0, 100.0) / 100.0;
    let focus_radius = v.f32("focus_radius").clamp(0.0, 80.0) / 100.0;
    let contrast = v.f32("contrast").clamp(0.0, 100.0) / 100.0;
    if strength <= 0.0001 {
        return source.clone();
    }
    const SEED: i32 = 9911;
    let (w, h) = (source.width() as usize, source.height() as usize);
    let px = skia_pixels(source);
    let center_x = (v.f32("center_x").clamp(0.0, 100.0) / 100.0) * (w as f32 - 1.0);
    let center_y = (v.f32("center_y").clamp(0.0, 100.0) / 100.0) * (h as f32 - 1.0);
    let min_dim = (w as f32).min(h as f32);
    let focus_px = min_dim * focus_radius;
    let feather_px = (min_dim * 0.22).max(8.0);
    let freq = 40.0 + (density * 180.0);
    let base_desat = 0.25 + (contrast * 0.45);

    par_rows(w, h, |y, row| {
        for (x, d) in row.iter_mut().enumerate() {
            let c = px[y * w + x];
            let (mut r, mut g, mut b, a) = (c[0] as f32, c[1] as f32, c[2] as f32, c[3] as f32);
            let gray = (0.2126 * r) + (0.7152 * g) + (0.0722 * b);
            r = lerp(r, gray, base_desat);
            g = lerp(g, gray, base_desat);
            b = lerp(b, gray, base_desat);

            let dx = x as f32 - center_x;
            let dy = y as f32 - center_y;
            let dist = ((dx * dx) + (dy * dy)).sqrt();
            let radial = smooth_step(focus_px, focus_px + feather_px, dist);
            let theta = dy.atan2(dx);
            let band_phase = (dist * 0.018) + (hash01((dist * 0.12) as i32, (theta * 160.0) as i32, SEED) * 0.85);
            let stripe = 0.5 + (0.5 * ((theta * freq) + band_phase).sin());
            let bright_line = stripe.powf(36.0);
            let dark_line = (1.0 - stripe).powf(30.0);
            let line_mask = radial * strength;
            let bright_mix = bright_line * line_mask * 0.92;
            let dark_mix = dark_line * line_mask * 0.58;
            r = lerp(r, 255.0, bright_mix);
            g = lerp(g, 255.0, bright_mix);
            b = lerp(b, 255.0, bright_mix);
            r = lerp(r, 0.0, dark_mix);
            g = lerp(g, 0.0, dark_mix);
            b = lerp(b, 0.0, dark_mix);
            *d = [to_byte(r), to_byte(g), to_byte(b), to_byte(a)];
        }
    })
}

fn bevel_edge_weights(length: usize, size: i32, from_start: bool) -> Vec<f32> {
    (0..length)
        .map(|i| {
            let d = if from_start { i as i32 } else { (length - 1 - i) as i32 };
            if d < 0 || d >= size { 0.0 } else { 1.0 - smooth_step(0.0, size as f32, d as f32) }
        })
        .collect()
}

fn bevel_sample_alpha(px: &[Px], w: usize, h: usize, x: f32, y: f32) -> f32 {
    let (right, bottom) = (w as i32 - 1, h as i32 - 1);
    let x = x.clamp(0.0, right as f32);
    let y = y.clamp(0.0, bottom as f32);
    let x0 = x.floor() as i32;
    let y0 = y.floor() as i32;
    let x1 = if x0 < right { x0 + 1 } else { right };
    let y1 = if y0 < bottom { y0 + 1 } else { bottom };
    let (tx, ty) = (x - x0 as f32, y - y0 as f32);
    let a = |xx: i32, yy: i32| px[yy as usize * w + xx as usize][3] as f32;
    let a0 = lerp(a(x0, y0), a(x1, y0), tx);
    let a1 = lerp(a(x0, y1), a(x1, y1), tx);
    lerp(a0, a1, ty) / 255.0
}

fn bevel(source: &RgbaImage, v: &Values) -> RgbaImage {
    let size = clamp_i(v.int("size"), 1, 40);
    let strength = v.f32("strength").clamp(0.0, 100.0) / 100.0;
    let hi = v.color("highlight_color");
    let sh = v.color("shadow_color");
    if strength <= 0.0 || size <= 0 || (hi[3] == 0 && sh[3] == 0) {
        return source.clone();
    }
    let (w, h) = (source.width() as usize, source.height() as usize);
    let px = skia_pixels(source);
    let transparent = px.iter().any(|p| p[3] != 255);
    let angle = v.f32("light_angle") * std::f32::consts::PI / 180.0;
    let (dir_x, dir_y) = (angle.cos(), angle.sin());
    let samples = clamp_i(size, 1, 12) as usize;
    let mut weight_sum = 0.0;
    let mut offsets = vec![0f32; samples];
    let mut weights = vec![0f32; samples];
    for i in 0..samples {
        let t = (i as f32 + 1.0) / samples as f32;
        offsets[i] = t * size as f32;
        weights[i] = 1.0 - (t * 0.72);
        weight_sum += weights[i];
    }
    let hi_alpha = hi[3] as f32 / 255.0;
    let sh_alpha = sh[3] as f32 / 255.0;
    let left_w = bevel_edge_weights(w, size, true);
    let right_w = bevel_edge_weights(w, size, false);
    let top_w = bevel_edge_weights(h, size, true);
    let bottom_w = bevel_edge_weights(h, size, false);
    let (mut off_x, mut off_y) = (vec![0i32; samples], vec![0i32; samples]);
    if transparent {
        for i in 0..samples {
            off_x[i] = round_half_even(dir_x * offsets[i]) as i32;
            off_y[i] = round_half_even(dir_y * offsets[i]) as i32;
        }
    }
    par_rows(w, h, |y, row| {
        let (tw, bw) = (top_w[y], bottom_w[y]);
        for (x, d) in row.iter_mut().enumerate() {
            let o = px[y * w + x];
            if o[3] == 0 {
                *d = o;
                continue;
            }
            let oa = o[3] as f32 / 255.0;
            let (lw, rw) = (left_w[x], right_w[x]);
            let bound_response = (lw * -dir_x) + (rw * dir_x) + (tw * -dir_y) + (bw * dir_y);
            let bound_presence = clamp01(lw.max(rw).max(tw.max(bw)) + ((lw + rw + tw + bw).min(1.0) * 0.35));
            let mut response = bound_response * 0.95;
            let mut edge = bound_presence;
            if transparent {
                let mut ar = 0.0;
                let mut ae = 0.0;
                for i in 0..samples {
                    let (dx, dy) = (off_x[i], off_y[i]);
                    let toward = bevel_sample_alpha(&px, w, h, (x as i32 + dx) as f32, (y as i32 + dy) as f32);
                    let away = bevel_sample_alpha(&px, w, h, (x as i32 - dx) as f32, (y as i32 - dy) as f32);
                    let delta = away - toward;
                    ar += delta * weights[i];
                    ae += delta.abs() * weights[i];
                }
                ar /= weight_sum;
                ae = clamp01((ae / weight_sum) * 1.45);
                response += ar * 1.25;
                edge = clamp01(edge.max(ae));
            }
            let hm = clamp01(response.max(0.0) * 1.55 * strength) * edge * hi_alpha * oa;
            let sm = clamp01((-response).max(0.0) * 1.55 * strength) * edge * sh_alpha * oa;
            let (mut r, mut g, mut b) = (o[0] as f32, o[1] as f32, o[2] as f32);
            if sm > 0.0 {
                r = lerp(r, sh[0] as f32, sm);
                g = lerp(g, sh[1] as f32, sm);
                b = lerp(b, sh[2] as f32, sm);
            }
            if hm > 0.0 {
                r = lerp(r, hi[0] as f32, hm);
                g = lerp(g, hi[1] as f32, hm);
                b = lerp(b, hi[2] as f32, hm);
            }
            let lift = (hm - sm) * 26.0 * strength;
            *d = [to_byte(r + lift), to_byte(g + lift), to_byte(b + lift), o[3]];
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noise_hash_matches_the_csharp_constants() {
        // Hash(0) is 0 for this integer hash; Hash(1) worked by hand from the C# steps.
        assert_eq!(noise_hash(0), 0);
        let mut x = 1u32;
        x ^= x >> 16;
        x = x.wrapping_mul(0x7FEB_352D);
        x ^= x >> 15;
        x = x.wrapping_mul(0x846C_A68B);
        x ^= x >> 16;
        assert_eq!(noise_hash(1), x);
    }

    #[test]
    fn anaglyph_without_separation_keeps_the_image() {
        let d = definitions().into_iter().find(|d| d.id == "anaglyph_3d").unwrap();
        let src = RgbaImage::from_fn(6, 4, |x, y| image::Rgba([(x * 40) as u8, (y * 50) as u8, 9, 255]));
        let mut v = d.defaults();
        v.set_key("separation_x", super::super::super::Value::Number(0.0));
        assert_eq!(d.apply(&src, &v), src);
    }

    #[test]
    fn anime_lines_keep_alpha() {
        let d = definitions().into_iter().find(|d| d.id == "anime_speed_lines").unwrap();
        let src = RgbaImage::from_pixel(9, 9, image::Rgba([100, 120, 140, 77]));
        assert!(d.apply(&src, &d.defaults()).pixels().all(|p| p[3] == 77));
    }
}
