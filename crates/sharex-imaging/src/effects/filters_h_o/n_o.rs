//! NeonEdgeGlow to OilSlickInterference.

use super::h_i::hsv_to_rgb;
use super::i_l::fill_blurred;
use super::*;
use crate::effects::Values;
use image::RgbaImage;
use tiny_skia::Rect;

/// `NeonEdgeGlowImageEffect.Apply`: Sobel edges in the neon color, blurred into a glow and added to the dimmed image.
pub(super) fn neon_edge_glow(source: &RgbaImage, v: &Values) -> RgbaImage {
    let edge_strength = v.f32("edge_strength").clamp(0.1, 6.0);
    let threshold = v.int("threshold").clamp(0, 255);
    let glow_radius = v.f32("glow_radius").clamp(0.0, 40.0);
    let glow_intensity = v.f32("glow_intensity").clamp(0.0, 250.0) / 100.0;
    let base_dim = v.f32("base_dim").clamp(0.0, 100.0) / 100.0;
    let neon = v.color("neon_color");
    let s = Src::new(source);
    let (w, h) = (s.w, s.h);
    let neon_alpha = neon[3] as f32 / 255.0;
    let luma: Vec<i32> = s
        .px
        .iter()
        .map(|&c| {
            let c = skia_px(c);
            ((c[0] as i32 * 77 + c[1] as i32 * 150 + c[2] as i32 * 29) >> 8) & 0xFF
        })
        .collect();
    let core = par_rows(w, h, |y, row| {
        let (r0, r1, r2) = (y.saturating_sub(1) * w, y * w, (y + 1).min(h - 1) * w);
        for (x, out) in row.iter_mut().enumerate() {
            let (x0, x2) = (x.saturating_sub(1), (x + 1).min(w - 1));
            let (p00, p01, p02) = (luma[r0 + x0], luma[r0 + x], luma[r0 + x2]);
            let (p10, p12) = (luma[r1 + x0], luma[r1 + x2]);
            let (p20, p21, p22) = (luma[r2 + x0], luma[r2 + x], luma[r2 + x2]);
            let gx = (-p00 + p02) + (-2 * p10 + 2 * p12) + (-p20 + p22);
            let gy = (-p00 - 2 * p01 - p02) + (p20 + 2 * p21 + p22);
            let magnitude = ((gx * gx + gy * gy) as f32).sqrt() * edge_strength;
            let mask = edge_mask(magnitude, threshold) * neon_alpha;
            let src = skia_px(s.at(x, y));
            *out = [to_byte(neon[0] as f32 * mask), to_byte(neon[1] as f32 * mask), to_byte(neon[2] as f32 * mask), to_byte(src[3] as f32 * mask)];
        }
    });
    let glow = blurred_clamp(&core, glow_radius);
    let base_factor = 1.0 - base_dim;
    let core_gain = 0.85 + 0.35 * glow_intensity.min(1.6);
    let c = Src::new(&core);
    let g = Src::new(&glow);
    par_rows(w, h, |y, row| {
        for (x, out) in row.iter_mut().enumerate() {
            let src = skia_px(s.at(x, y));
            // The core is read from the pixel array as written; the glow from the blurred bitmap, as Skia stores it.
            let k = c.at(x, y);
            let gl = skia_px(g.at(x, y));
            let ch = |i: usize| to_byte(src[i] as f32 * base_factor + k[i] as f32 * core_gain + gl[i] as f32 * glow_intensity);
            *out = [ch(0), ch(1), ch(2), src[3]];
        }
    })
}

fn edge_mask(magnitude: f32, threshold: i32) -> f32 {
    if magnitude <= threshold as f32 {
        return 0.0;
    }
    let denom = 1f32.max(255.0 - threshold as f32);
    let t = clamp01((magnitude - threshold as f32) / denom);
    t * t * (3.0 - 2.0 * t)
}

/// `NeonGlowBorderImageEffect.Apply`: a dark border with neon tubes and their glow; the image grows by the border.
pub(super) fn neon_glow_border(source: &RgbaImage, v: &Values) -> RgbaImage {
    let border = v.int("border_size").clamp(10, 200);
    let glow = v.f32("glow_intensity").clamp(10.0, 100.0) / 100.0;
    let tube = v.f32("tube_width").clamp(1.0, 20.0);
    let neon = v.color("neon_color");
    let bg = v.color("bg_color");
    let (nw, nh) = (source.width() as i32 + border * 2, source.height() as i32 + border * 2);
    let mut canvas = filled_pixmap(nw as u32, nh as u32, bg);
    draw_layer(&mut canvas, &to_pixmap(source), border, border, Blend::SrcOver, 1.0);
    let id = tiny_skia::Transform::identity();
    let stroke_rect = |canvas: &mut tiny_skia::Pixmap, offset: f32, width: f32, color: Px, sigma: Option<f32>| {
        let Some(r) = Rect::from_ltrb(offset, offset, nw as f32 - offset, nh as f32 - offset) else { return };
        let path = tiny_skia::PathBuilder::from_rect(r);
        let stroke = tiny_skia::Stroke { width, ..Default::default() };
        match sigma {
            Some(sigma) if sigma > 0.0 => fill_blurred(canvas, &path, Some(&stroke), color, sigma),
            _ => canvas.stroke_path(&path, &paint(color), &stroke, id, None),
        }
    };
    let tube_offset = border as f32 * 0.5;
    let glow_sigma = border as f32 * 0.35 * glow;
    let alpha = |a: f32| (a * glow) as u8;
    stroke_rect(&mut canvas, tube_offset, tube * 5.0, with_alpha(neon, alpha(120.0)), Some(glow_sigma));
    stroke_rect(&mut canvas, tube_offset, tube * 3.0, with_alpha(neon, alpha(180.0)), Some(glow_sigma * 0.35));
    stroke_rect(&mut canvas, tube_offset, tube, [255, 255, 255, alpha(220.0)], None);
    stroke_rect(&mut canvas, tube_offset, tube * 1.4, with_alpha(neon, alpha(240.0)), None);
    if v.bool("double_tube") {
        let inner = border as f32 * 0.78;
        stroke_rect(&mut canvas, inner, tube * 2.5, with_alpha(neon, alpha(100.0)), Some(glow_sigma * 0.25));
        stroke_rect(&mut canvas, inner, tube * 0.8, with_alpha(neon, alpha(200.0)), None);
    }
    from_pixmap(&canvas)
}

/// `NightVisionImageEffect.Apply`.
pub(super) fn night_vision(source: &RgbaImage, v: &Values) -> RgbaImage {
    let intensity = v.f32("intensity").clamp(0.0, 100.0) / 100.0;
    let glow = v.f32("glow").clamp(0.0, 100.0) / 100.0;
    let noise = v.f32("noise").clamp(0.0, 100.0) / 100.0;
    let vignette = v.f32("vignette").clamp(0.0, 100.0) / 100.0;
    let scanlines = v.f32("scanlines").clamp(0.0, 100.0) / 100.0;
    if intensity <= 0.0001 {
        return source.clone();
    }
    let s = Src::new(source);
    let (w, h) = (s.w, s.h);
    let cx = (w as i32 - 1) as f32 * 0.5;
    let cy = (h as i32 - 1) as f32 * 0.5;
    let max_dist = (cx * cx + cy * cy).sqrt().max(1.0);
    let lum = |c: Px| luminance(skia_px(c)) / 255.0;
    par_rows(w, h, |y, row| {
        let yf = y as f32;
        let scan = 1.0 - scanlines * 0.16 * (0.5 + 0.5 * (yf * std::f32::consts::PI).sin());
        for (x, out) in row.iter_mut().enumerate() {
            let src = skia_px(s.at(x, y));
            let l = lum(src);
            let mut avg = l;
            avg += lum(s.at(x.saturating_sub(1), y));
            avg += lum(s.at((x + 1).min(w - 1), y));
            avg += lum(s.at(x, y.saturating_sub(1)));
            avg += lum(s.at(x, (y + 1).min(h - 1)));
            avg /= 5.0;
            let mut phosphor = lerp(l, avg, glow * 0.45) + l.powf(0.82) * glow * 0.26;
            phosphor *= 0.72 + intensity * 0.68;
            let (dx, dy) = (x as f32 - cx, yf - cy);
            let dist = (dx * dx + dy * dy).sqrt() / max_dist;
            let vmask = clamp01(1.0 - vignette * dist * dist) * (1.02 - dist * 0.08);
            let grain = (hash01(x as i32, y as i32, 1229) * 2.0 - 1.0) * noise * 0.12;
            let r = clamp01((phosphor * 0.12 + grain * 0.35) * vmask * scan);
            let g = clamp01((phosphor * 1.08 + grain) * vmask * scan);
            let b = clamp01((phosphor * 0.18 + grain * 0.28) * vmask * scan);
            *out = rgb01(r, g, b, src[3]);
        }
    })
}

/// `OilPaintImageEffect.Apply`: each pixel the average of the most common intensity level around it.
pub(super) fn oil_paint(source: &RgbaImage, v: &Values) -> RgbaImage {
    let radius = v.int("radius").clamp(1, 6) as i64;
    let levels = v.int("levels").clamp(8, 64) as usize;
    let s = Src::new(source);
    let (w, h) = (s.w as i64, s.h as i64);
    // The intensity level of each pixel, computed once.
    let px: Vec<Px> = s.px.iter().map(|&c| skia_px(c)).collect();
    let level: Vec<u8> = px
        .iter()
        .map(|c| (((c[0] as usize + c[1] as usize + c[2] as usize) * levels / 768).min(levels - 1)) as u8)
        .collect();
    par_rows(s.w, s.h, |y, row| {
        let mut count = [0i32; 64];
        let mut sums = [[0i32; 4]; 64];
        for (x, out) in row.iter_mut().enumerate() {
            count[..levels].fill(0);
            sums[..levels].fill([0; 4]);
            for ky in -radius..=radius {
                let sy = (y as i64 + ky).clamp(0, h - 1);
                for kx in -radius..=radius {
                    let sx = (x as i64 + kx).clamp(0, w - 1);
                    let i = (sy * w + sx) as usize;
                    let l = level[i] as usize;
                    let c = px[i];
                    count[l] += 1;
                    for k in 0..4 {
                        sums[l][k] += c[k] as i32;
                    }
                }
            }
            let mut best = 0;
            for i in 1..levels {
                if count[i] > count[best] {
                    best = i;
                }
            }
            let n = count[best].max(1);
            *out = std::array::from_fn(|k| (sums[best][k] / n) as u8);
        }
    })
}

/// `OilSlickInterferenceImageEffect.Apply`.
pub(super) fn oil_slick_interference(source: &RgbaImage, v: &Values) -> RgbaImage {
    let intensity = v.f32("intensity").clamp(0.0, 100.0) / 100.0;
    let scale = 24.0 + v.f32("scale").clamp(0.0, 100.0) / 100.0 * 180.0;
    let inv_scale = 1.0 / scale;
    let darkness = v.f32("darkness").clamp(0.0, 100.0) / 100.0;
    let gloss = v.f32("gloss").clamp(0.0, 100.0) / 100.0;
    let shift = v.f32("shift").clamp(0.0, 360.0) / 360.0;
    if intensity <= 0.0001 {
        return source.clone();
    }
    let s = Src::new(source);
    let (w, h) = (s.w, s.h);
    let lum = |c: Px| luminance(skia_px(c)) / 255.0;
    let screen = |src: f32, overlay: f32| 1.0 - (1.0 - src) * (1.0 - clamp01(overlay));
    par_rows(w, h, |y, row| {
        for (x, out) in row.iter_mut().enumerate() {
            let src = skia_px(s.at(x, y));
            let (sr, sg, sb) = (src[0] as f32 / 255.0, src[1] as f32 / 255.0, src[2] as f32 / 255.0);
            let l = 0.2126 * sr + 0.7152 * sg + 0.0722 * sb;
            let ll = lum(s.at(x.saturating_sub(1), y));
            let lr = lum(s.at((x + 1).min(w - 1), y));
            let lt = lum(s.at(x, y.saturating_sub(1)));
            let lb = lum(s.at(x, (y + 1).min(h - 1)));
            let edge = clamp01(((lr - ll).abs() + (lb - lt).abs()) * 1.2);
            let u = x as f32 * inv_scale;
            let vv = y as f32 * inv_scale;
            let wave_a = (u * 2.7 + vv * 1.6 + 0.7).sin();
            let wave_b = (u * 4.4 - vv * 2.8 - 1.1).cos();
            let wave_c = ((u + vv) * 3.6 + 1.9).sin();
            let bands = (wave_a * 0.40 + wave_b * 0.34 + wave_c * 0.26) * 0.5 + 0.5;
            let mut hue = shift + bands * 0.32 + u * 0.06 + vv * 0.03;
            hue -= hue.floor();
            let slick = clamp01(intensity * ((1.0 - l) * 0.45 + edge * 0.30 + bands * 0.25));
            let (ir, ig, ib) = hsv_to_rgb(hue, 0.84, 0.92 + gloss * 0.08);
            let dark_r = sr * (1.0 - darkness * 0.58);
            let dark_g = sg * (1.0 - darkness * 0.60);
            let dark_b = sb * (1.0 - darkness * 0.66);
            let gloss_mask = gloss * smooth_step(0.58, 0.96, bands);
            let or = ir * slick + gloss_mask * 0.24;
            let og = ig * slick + gloss_mask * 0.20;
            let ob = ib * slick + gloss_mask * 0.28;
            *out = rgb01(screen(dark_r, or), screen(dark_g, og), screen(dark_b, ob), src[3]);
        }
    })
}
