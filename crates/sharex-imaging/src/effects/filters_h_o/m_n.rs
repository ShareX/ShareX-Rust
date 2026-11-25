//! MosaicTileBorder to NebulaStarfield.

use super::*;
use crate::effects::Values;
use image::RgbaImage;
use tiny_skia::{Rect, Transform};

/// `MosaicTileBorderImageEffect.Apply`: the image grows by the border on every side.
pub(super) fn mosaic_tile_border(source: &RgbaImage, v: &Values) -> RgbaImage {
    const SEED: i32 = 5923;
    let border = v.int("border_size").clamp(12, 300);
    let tile = v.f32("tile_size").clamp(4.0, 60.0);
    let grout_w = v.f32("grout_width").clamp(0.5, 8.0);
    let variety = v.f32("color_variety").clamp(0.0, 100.0) / 100.0;
    let sat = v.f32("saturation").clamp(0.0, 100.0);
    let grout = v.color("grout_color");
    let (sw, sh) = (source.width() as i32, source.height() as i32);
    let (nw, nh) = (sw + border * 2, sh + border * 2);
    let half = grout_w * 0.5;
    let frame = par_rows(nw as usize, nh as usize, |y, row| {
        let y = y as i32;
        let band_y = y < border || y >= border + sh;
        for (x, out) in row.iter_mut().enumerate() {
            let x = x as i32;
            if !band_y && x >= border && x < border + sw {
                continue;
            }
            let (xf, yf) = (x as f32, y as f32);
            let col = (xf / tile).floor() as i32;
            let row = (yf / tile).floor() as i32;
            let mut wx = xf % tile;
            let mut wy = yf % tile;
            if wx < 0.0 {
                wx += tile;
            }
            if wy < 0.0 {
                wy += tile;
            }
            if wx < half || wx > tile - half || wy < half || wy > tile - half {
                *out = grout;
                continue;
            }
            let hue = hash01(col, row, SEED) * 360.0 * variety;
            let brightness = 55.0 + hash01(col ^ 0x55, row ^ 0xAA, SEED ^ 0x17) * 40.0;
            let c = from_hsv(hue, sat, brightness, 255);
            let dist = (wx - half).min(tile - half - wx).min((wy - half).min(tile - half - wy));
            let bevel = smooth_step(tile * 0.15, 0.0, dist) * 0.2;
            let noise = (hash01(x, y, SEED ^ 0x99) - 0.5) * 0.06;
            *out = rgb01(c[0] as f32 / 255.0 - bevel + noise, c[1] as f32 / 255.0 - bevel + noise, c[2] as f32 / 255.0 - bevel + noise, 255);
        }
    });
    let mut canvas = to_pixmap(&frame);
    draw_layer(&mut canvas, &to_pixmap(source), border, border, Blend::SrcOver, 1.0);
    let b = border as f32;
    if let Some(r) = Rect::from_xywh(b - grout_w * 0.5, b - grout_w * 0.5, sw as f32 + grout_w, sh as f32 + grout_w) {
        let mut p = paint(grout);
        p.anti_alias = false;
        let path = tiny_skia::PathBuilder::from_rect(r);
        canvas.stroke_path(&path, &p, &tiny_skia::Stroke { width: grout_w, ..Default::default() }, Transform::identity(), None);
    }
    from_pixmap(&canvas)
}

/// `MotionBlurImageEffect.Apply`: the average of `distance` pixels along the angle, the nearest pixel each.
pub(super) fn motion_blur(source: &RgbaImage, v: &Values) -> RgbaImage {
    let distance = v.int("distance").clamp(1, 200);
    if distance <= 1 {
        return source.clone();
    }
    let s = Src::new(source);
    let (right, bottom) = (s.w as i32 - 1, s.h as i32 - 1);
    let radians = v.f32("angle") * (std::f32::consts::PI / 180.0);
    let (dx, dy) = (radians.cos(), radians.sin());
    let start = -((distance - 1) / 2);
    let end = distance / 2;
    par_rows(s.w, s.h, |y, row| {
        for (x, out) in row.iter_mut().enumerate() {
            let mut sum = [0i32; 4];
            let mut samples = 0;
            for i in start..=end {
                let sx = (round_half_even(x as f32 + i as f32 * dx) as i32).clamp(0, right);
                let sy = (round_half_even(y as f32 + i as f32 * dy) as i32).clamp(0, bottom);
                let c = skia_px(s.at(sx as usize, sy as usize));
                for k in 0..4 {
                    sum[k] += c[k] as i32;
                }
                samples += 1;
            }
            *out = std::array::from_fn(|k| (sum[k] / samples) as u8);
        }
    })
}

/// `NebulaStarfieldImageEffect.Apply`.
pub(super) fn nebula_starfield(source: &RgbaImage, v: &Values) -> RgbaImage {
    const SEED: i32 = 1337;
    let intensity = v.f32("intensity").clamp(0.0, 100.0) / 100.0;
    if intensity <= 0.0 {
        return source.clone();
    }
    let scale = v.f32("scale").clamp(0.0, 100.0) / 100.0;
    let hue_shift = v.f32("hue_shift").clamp(-180.0, 180.0);
    let star_density = v.f32("star_density").clamp(0.0, 100.0) / 100.0;
    let star_size = v.f32("star_size").clamp(0.0, 200.0) / 200.0;
    let twinkle = v.f32("twinkle").clamp(0.0, 100.0) / 100.0;
    let vignette = v.f32("vignette_strength").clamp(0.0, 100.0) / 100.0;
    let s = Src::new(source);
    let (w, h) = (s.w as i32, s.h as i32);
    let (wf, hf) = (w as f32, h as f32);
    let cx = hash01(SEED, 1, SEED ^ 31) * (w - 1) as f32;
    let cy = hash01(SEED, 2, SEED ^ 47) * (h - 1) as f32;
    let max_dist = ((w - 1) as f32 * (w - 1) as f32 + (h - 1) as f32 * (h - 1) as f32).sqrt().max(1.0);
    let base_hue = (hue_shift + 180.0) * (1.0 / 360.0);
    let (neb_r, neb_g, neb_b) = nebula_hsv_to_rgb(base_hue, 0.85, 1.0);
    let cell = (round_half_even(10.0 - star_size * 6.0) as i32).clamp(3, 16);
    let threshold = 1.0 - star_density;
    let radius_base = 0.18 + 0.55 * star_size;
    let radius_feather = 0.05 + 0.10 * star_size;
    let freq = 0.25 + scale * 2.25;
    let phase = (SEED % 1000) as f32 * 0.013;
    let u_div = 1.max(w - 1) as f32;
    let v_div = 1.max(h - 1) as f32;
    par_rows(s.w, s.h, |y, row| {
        let (yi, yf) = (y as i32, y as f32);
        for (x, out) in row.iter_mut().enumerate() {
            let (xi, xf) = (x as i32, x as f32);
            let src = skia_px(s.at(x, y));
            let nx = (xf - cx) / wf;
            let ny = (yf - cy) / hf;
            let dist = (nx * nx + ny * ny).sqrt();
            let u = xf / u_div;
            let vv = yf / v_div;
            let wave_a = (u * freq * 8.0 + vv * freq * 5.0 + phase).sin();
            let wave_b = (u * freq * 13.0 - vv * freq * 9.0 + phase * 1.37).sin();
            let wave_c = ((u + vv) * freq * 7.0 + phase * 0.77).sin();
            let noise = (wave_a * 0.45 + wave_b * 0.35 + wave_c * 0.20) * 0.5 + 0.5;
            let falloff = (-(dist * dist) * (2.2 + scale * 3.2)).exp();
            let nebula = intensity * (0.10 + 0.90 * noise) * falloff;
            let (cell_x, cell_y) = (xi / cell, yi / cell);
            let mut star = 0.0f32;
            if hash01(cell_x, cell_y, SEED ^ 0x3A17) > threshold {
                let ox = hash01(cell_x, cell_y, SEED ^ 0xBEEF);
                let oy = hash01(cell_x, cell_y, SEED ^ 0xCAFE);
                let scx = (cell_x * cell) as f32 + ox * cell as f32;
                let scy = (cell_y * cell) as f32 + oy * cell as f32;
                let (dx, dy) = (xf - scx, yf - scy);
                let mut d01 = (dx * dx + dy * dy).sqrt() / (cell as f32 * 0.5);
                let tseed = hash01(cell_x, cell_y, SEED ^ 0x51A7);
                let wave = 0.5 + 0.5 * (tseed * std::f32::consts::PI * 10.0 + phase + cell_x as f32 * 0.91 + cell_y as f32 * 1.37).sin();
                let t_radius = lerp(1.0, 0.82 + wave * 0.70, twinkle);
                let t_intensity = lerp(1.0, 0.35 + wave * 1.65, twinkle);
                d01 /= 0.35f32.max(t_radius);
                let r = radius_base;
                let fw = radius_feather * lerp(1.0, 1.35, twinkle);
                star = 1.0 - smooth_step(r, r + fw, d01);
                if twinkle > 0.001 {
                    let streak_scale = 0.08 + star_size * 0.20;
                    let ax = dx.abs() / 0.0001f32.max(cell as f32 * streak_scale);
                    let ay = dy.abs() / 0.0001f32.max(cell as f32 * streak_scale);
                    let sx = 1.0 - smooth_step(0.2, 1.45, ax);
                    let sy = 1.0 - smooth_step(0.2, 1.45, ay);
                    let halo = 1.0 - smooth_step(r * 0.7, r + (1.25 + star_size), d01);
                    let glint = sx.max(sy) * halo;
                    star = star * t_intensity + glint * twinkle * (t_intensity - 1.0).max(0.0) * 0.45;
                }
            }
            let star_strength = intensity * star * (0.25 + 0.75 * star_size);
            let r_center = ((xf - cx) * (xf - cx) + (yf - cy) * (yf - cy)).sqrt() / max_dist;
            let vign = clamp01(1.0 - vignette * r_center * r_center);
            let add = (nebula + star_strength).min(1.0);
            let remaining = 1.0 - add;
            let mix = |c: u8, n: f32| ((c as f32 / 255.0) * remaining + n * nebula + n * star_strength) * vign;
            *out = rgb01(mix(src[0], neb_r), mix(src[1], neb_g), mix(src[2], neb_b), src[3]);
        }
    })
}

fn nebula_hsv_to_rgb(h: f32, s: f32, v: f32) -> (f32, f32, f32) {
    let h = h - h.floor();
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
