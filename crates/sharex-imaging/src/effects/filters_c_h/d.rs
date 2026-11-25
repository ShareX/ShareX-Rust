//! DatamoshSmear to DreamGlow.

use super::common::*;
use crate::effects::helpers::*;
use crate::effects::skia::*;
use crate::effects::{effect, params, EffectCategory::*, EffectDefinition, Param, Values};
use image::RgbaImage;

pub(super) fn definitions() -> Vec<EffectDefinition> {
    vec![
        effect(
            "datamosh_smear",
            "Datamosh smear",
            "Simulates digital datamoshing with smeared pixel blocks and channel splitting.",
            "image-effect/cpu",
            Filters,
            params![
                Param::choice("direction", "Direction", &["Horizontal", "Vertical"], 0),
                Param::slider("smear_amount", "Smear amount", 0.0, 100.0, 58.0),
                Param::slider("corruption", "Corruption", 0.0, 100.0, 36.0),
                Param::int_slider("block_size", "Block size", 4, 64, 12),
                Param::slider("drift", "Drift", -100.0, 100.0, 24.0),
                Param::slider("channel_split", "Channel split", 0.0, 100.0, 25.0),
            ],
            datamosh_smear,
        ),
        effect(
            "diamond_pixelate",
            "Diamond pixelate",
            "Pixelates the image using diamond-shaped blocks.",
            "image-effect/diamond",
            Filters,
            params![Param::int_slider("size", "Size", 4, 100, 16)],
            diamond_pixelate,
        ),
        effect(
            "disposable_camera",
            "Disposable camera",
            "Simulates the look of a disposable film camera with flash, grain, and warmth.",
            "app/camera",
            Filters,
            params![
                Param::slider("flash", "Flash", 0.0, 100.0, 55.0),
                Param::slider("softness", "Softness", 0.0, 24.0, 8.0),
                Param::slider("grain", "Grain", 0.0, 100.0, 24.0),
                Param::slider("vignette", "Vignette", 0.0, 100.0, 34.0),
                Param::slider("warmth", "Warmth", 0.0, 100.0, 42.0),
            ],
            disposable_camera,
        ),
        effect(
            "dithering",
            "Dithering",
            "Applies dithering to reduce color depth with various methods and palettes.",
            "image-effect/checkerboard",
            Filters,
            params![
                Param::choice("method", "Method", &["Floyd-Steinberg", "Bayer 4x4"], 0),
                Param::choice("palette", "Palette", &["1-bit B&W", "Web safe 216", "RGB332", "Grayscale 4"], 0),
                Param::toggle("serpentine", "Serpentine", true),
                Param::slider("strength", "Strength", 0.0, 100.0, 100.0),
            ],
            dithering,
        ),
        effect(
            "dot_matrix",
            "Dot Matrix",
            "Simulates a vintage dot matrix printer output.",
            "app/printer",
            Filters,
            params![
                Param::int_slider("cell_size", "Cell Size", 3, 30, 8),
                Param::slider("dot_scale", "Dot Scale", 0.1, 1.0, 0.85).ticks(0.05, false).format("{0:0.00}"),
                Param::toggle("color_mode", "Color", false),
                Param::color("dot_color", "Dot Color", [20, 20, 20, 255]),
                Param::color("paper_color", "Paper Color", [250, 245, 235, 255]),
            ],
            dot_matrix,
        ),
        effect(
            "double_exposure",
            "Double exposure",
            "Blends a blurred ghost of the image over itself to simulate double exposure.",
            "app/images",
            Filters,
            params![
                Param::slider("blend_amount", "Blend amount", 0.0, 100.0, 62.0),
                Param::int_number("offset_x", "Offset X", -500, 500, 22),
                Param::int_number("offset_y", "Offset Y", -500, 500, -14),
                Param::slider("ghost_blur", "Ghost blur", 0.0, 30.0, 8.0),
                Param::slider("highlight_bias", "Highlight bias", 0.0, 100.0, 55.0),
                Param::slider("contrast", "Contrast", 50.0, 200.0, 112.0),
            ],
            double_exposure,
        ),
        effect(
            "dream_glow",
            "Dream glow",
            "Creates a dreamy soft glow by blending a blurred copy over the original.",
            "app/cloud",
            Filters,
            params![
                Param::int_slider("radius", "Blur radius", 1, 50, 15),
                Param::slider("opacity", "Blend opacity", 0.0, 100.0, 50.0),
            ],
            dream_glow,
        ),
    ]
}

fn datamosh_smear(s: &RgbaImage, v: &Values) -> RgbaImage {
    const SEED: i32 = 9011;
    let smear = v.f32("smear_amount").clamp(0.0, 100.0) / 100.0;
    let corruption = v.f32("corruption").clamp(0.0, 100.0) / 100.0;
    let block = v.int("block_size").clamp(4, 64);
    let drift = v.f32("drift").clamp(-100.0, 100.0);
    let split = v.f32("channel_split").clamp(0.0, 100.0) / 100.0 * 7.0;
    if smear <= 0.0001 && corruption <= 0.0001 && drift.abs() <= 0.0001 {
        return s.clone();
    }
    let (w, h) = (s.width() as usize, s.height() as usize);
    let px = pixels(s);
    let src = Src { px: &px, w, h };
    let distance = smear * block as f32 * 5.5;
    let b = block as usize;
    let pick = |sr: Px, sg: Px, sb: Px| [sr[0], sg[1], sb[2], sg[3]];
    if v.choice("direction") == 0 {
        par_rows(w, h, |y, row| {
            let yi = y as i32;
            let row_noise = hash01(yi / block, 7, SEED) * 2.0 - 1.0;
            let base_shift = ((y as f32 * 0.09 + 0.4).sin() + row_noise * 1.15) * drift * 0.34;
            let mut carry = 0f32;
            let mut bx = 0;
            while bx < w {
                let bi = (bx / b) as i32;
                let trigger = hash01(bi, yi / block, SEED ^ 313);
                if trigger > 1.0 - corruption * 0.78 {
                    let sign = hash01(bi, yi, SEED ^ 743) * 2.0 - 1.0;
                    carry += sign * distance * (0.35 + trigger);
                } else {
                    carry *= 0.82;
                }
                for x in bx..(bx + b).min(w) {
                    let fx = x as f32 - carry - base_shift;
                    let yf = y as f32;
                    row[x] = pick(src.bilinear(fx + split, yf), src.bilinear(fx, yf), src.bilinear(fx - split, yf));
                }
                bx += b;
            }
        })
    } else {
        // Each column carries its smear down its blocks: work the shifts out per column first, then fill by rows.
        let blocks = h.div_ceil(b);
        let mut carries = vec![0f32; w * blocks];
        let mut base_shifts = vec![0f32; w];
        for x in 0..w {
            let xi = x as i32;
            let col_noise = hash01(xi / block, 11, SEED) * 2.0 - 1.0;
            base_shifts[x] = ((x as f32 * 0.07 + 1.1).cos() + col_noise * 1.20) * drift * 0.34;
            let mut carry = 0f32;
            for bi in 0..blocks {
                let trigger = hash01(xi / block, bi as i32, SEED ^ 919);
                if trigger > 1.0 - corruption * 0.78 {
                    let sign = hash01(xi, bi as i32, SEED ^ 1597) * 2.0 - 1.0;
                    carry += sign * distance * (0.35 + trigger);
                } else {
                    carry *= 0.82;
                }
                carries[x * blocks + bi] = carry;
            }
        }
        par_rows(w, h, |y, row| {
            let bi = y / b;
            for (x, out) in row.iter_mut().enumerate() {
                let xf = x as f32;
                let fy = y as f32 - carries[x * blocks + bi] - base_shifts[x];
                *out = pick(src.bilinear(xf, fy + split), src.bilinear(xf, fy), src.bilinear(xf, fy - split));
            }
        })
    }
}

fn diamond_pixelate(s: &RgbaImage, v: &Values) -> RgbaImage {
    let size = v.int("size").max(4);
    let (w, h) = (s.width() as i32, s.height() as i32);
    let px = pixels(s);
    let half = size / 2;
    // Every diamond is the same path at a whole-pixel offset, so its non-antialiased coverage is drawn once and
    // stamped in the C# drawing order (later diamonds over earlier ones).
    let span = (half * 2 + 1) as u32;
    let mut mask_pm = tiny_skia::Pixmap::new(span, span).expect("non-empty size");
    let mut pb = tiny_skia::PathBuilder::new();
    let c = half as f32;
    pb.move_to(c, 0.0);
    pb.line_to(c + c, c);
    pb.line_to(c, c + c);
    pb.line_to(0.0, c);
    pb.close();
    if let Some(path) = pb.finish() {
        let mut p = paint([255, 255, 255, 255]);
        p.anti_alias = false;
        mask_pm.fill_path(&path, &p, tiny_skia::FillRule::Winding, tiny_skia::Transform::identity(), None);
    }
    let mask: Vec<(i32, i32)> = mask_pm
        .pixels()
        .iter()
        .enumerate()
        .filter(|(_, p)| p.alpha() > 0)
        .map(|(i, _)| ((i as u32 % span) as i32 - half, (i as u32 / span) as i32 - half))
        .collect();
    let mut out = vec![TRANSPARENT; (w * h) as usize];
    let mut cy = 0;
    while cy < h + size {
        let mut cx = 0;
        while cx < w + size {
            let offset_x = if (cy / half) % 2 == 0 { 0 } else { half };
            let dx = cx + offset_x;
            let color = px[(cy.clamp(0, h - 1) * w + dx.clamp(0, w - 1)) as usize];
            for &(mx, my) in &mask {
                let (x, y) = (dx + mx, cy + my);
                if x >= 0 && y >= 0 && x < w && y < h {
                    out[(y * w + x) as usize] = color;
                }
            }
            cx += size;
        }
        cy += half;
    }
    from_pixels(w as u32, h as u32, out)
}

fn disposable_camera(s: &RgbaImage, v: &Values) -> RgbaImage {
    const SEED: i32 = 1996;
    let flash = v.f32("flash").clamp(0.0, 100.0) / 100.0;
    let softness = v.f32("softness").clamp(0.0, 24.0);
    let grain = v.f32("grain").clamp(0.0, 100.0) / 100.0;
    let vignette = v.f32("vignette").clamp(0.0, 100.0) / 100.0;
    let warmth = v.f32("warmth").clamp(0.0, 100.0) / 100.0;
    if flash <= 0.0001 && softness <= 0.0001 && grain <= 0.0001 && vignette <= 0.0001 && warmth <= 0.0001 {
        return s.clone();
    }
    let (w, h) = (s.width() as usize, s.height() as usize);
    let center_x = (w as f32 - 1.0) * 0.56;
    let center_y = (h as f32 - 1.0) * 0.44;
    let max_dist = (center_x * center_x + center_y * center_y).sqrt().max(1.0);
    let px = pixels(s);
    let blurred = if softness > 0.01 { Some(pixels(&blurred_clamp(s, softness))) } else { None };
    let soft_px = blurred.as_deref().unwrap_or(&px);
    let sigma_inv = 1.0 / (2.0 * (0.22 + flash * 0.20f32).powf(2.0)).max(0.0001);
    let soft_mix = softness / 24.0 * 0.34;
    let contrast = 1.08 + flash * 0.16 + warmth * 0.08;
    let (wd, hd) = ((w as i32 - 1).max(1) as f32, (h as i32 - 1).max(1) as f32);
    par_rows(w, h, |y, row| {
        let yf = y as f32;
        for (x, out) in row.iter_mut().enumerate() {
            let xf = x as f32;
            let c = px[y * w + x];
            let sc = soft_px[y * w + x];
            let mut r = apply_contrast(lerp(c[0] as f32 / 255.0, sc[0] as f32 / 255.0, soft_mix), contrast);
            let mut g = apply_contrast(lerp(c[1] as f32 / 255.0, sc[1] as f32 / 255.0, soft_mix), contrast);
            let mut b = apply_contrast(lerp(c[2] as f32 / 255.0, sc[2] as f32 / 255.0, soft_mix), contrast);
            let dx = (xf - center_x) / wd;
            let dy = (yf - center_y) / hd;
            let dist = (dx * dx + dy * dy).sqrt();
            let flash_mask = flash * (-(dist * dist) * sigma_inv).exp();
            r = screen(r, flash_mask * (0.22 + warmth * 0.10));
            g = screen(g, flash_mask * 0.18);
            b = screen(b, flash_mask * (0.11 - warmth * 0.02));
            if warmth > 0.0001 {
                let mix = warmth * (0.14 + flash_mask * 0.30);
                r = lerp(r, (r + 0.22).min(1.0), mix);
                g = lerp(g, (g + 0.10).min(1.0), mix * 0.75);
                b = lerp(b, (b - 0.05).max(0.0), mix * 0.70);
            }
            let radial = ((xf - (w as f32 - 1.0) * 0.5).powf(2.0) + (yf - (h as f32 - 1.0) * 0.5).powf(2.0)).sqrt() / max_dist;
            let vm = clamp01(1.0 - vignette * radial.powf(1.85) * 0.62);
            let noise = (hash01(x as i32, y as i32, SEED) * 2.0 - 1.0) * grain * 0.11;
            r = clamp01(r * vm + noise * 1.02);
            g = clamp01(g * vm + noise);
            b = clamp01(b * vm + noise * 0.92);
            *out = [to_byte(r * 255.0), to_byte(g * 255.0), to_byte(b * 255.0), c[3]];
        }
    })
}

fn quantize_channel(value: f32, levels: i32) -> u8 {
    let clamped = value.clamp(0.0, 255.0) / 255.0;
    let steps = levels - 1;
    let q = round_half_even(clamped * steps as f32) as i32;
    to_byte(q as f32 / steps as f32 * 255.0)
}

fn quantize(r: f32, g: f32, b: f32, palette: usize) -> [u8; 3] {
    match palette {
        0 => {
            let bw = if 0.2126 * r + 0.7152 * g + 0.0722 * b >= 128.0 { 255 } else { 0 };
            [bw; 3]
        }
        1 => [quantize_channel(r, 6), quantize_channel(g, 6), quantize_channel(b, 6)],
        2 => [quantize_channel(r, 8), quantize_channel(g, 8), quantize_channel(b, 4)],
        _ => [quantize_channel(0.2126 * r + 0.7152 * g + 0.0722 * b, 4); 3],
    }
}

fn dithering(s: &RgbaImage, v: &Values) -> RgbaImage {
    let (w, h) = (s.width() as usize, s.height() as usize);
    let strength = v.f32("strength").clamp(0.0, 100.0) / 100.0;
    if strength <= 0.0 {
        return s.clone();
    }
    let px = pixels(s);
    let palette = v.choice("palette");
    let dithered: Vec<[u8; 3]> = if v.choice("method") == 1 {
        const BAYER: [[i32; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];
        px.iter()
            .enumerate()
            .map(|(i, c)| {
                let (x, y) = (i % w, i / w);
                let bias = (BAYER[y & 3][x & 3] as f32 / 16.0 - 0.5) * 36.0;
                quantize(c[0] as f32 + bias, c[1] as f32 + bias, c[2] as f32 + bias, palette)
            })
            .collect()
    } else {
        let serpentine = v.bool("serpentine");
        let mut ch: Vec<[f32; 3]> = px.iter().map(|c| [c[0] as f32, c[1] as f32, c[2] as f32]).collect();
        let mut out = vec![[0u8; 3]; px.len()];
        for y in 0..h {
            let reverse = serpentine && y & 1 == 1;
            let dir: isize = if reverse { -1 } else { 1 };
            for k in 0..w {
                let x = if reverse { w - 1 - k } else { k };
                let index = y * w + x;
                let c = ch[index];
                let q = quantize(c[0], c[1], c[2], palette);
                out[index] = q;
                let e = [c[0] - q[0] as f32, c[1] - q[1] as f32, c[2] - q[2] as f32];
                let xi = x as isize;
                for (tx, ty, f) in [(xi + dir, y, 7.0 / 16.0), (xi - dir, y + 1, 3.0 / 16.0), (xi, y + 1, 5.0 / 16.0), (xi + dir, y + 1, 1.0 / 16.0)] {
                    if tx < 0 || tx >= w as isize || ty >= h {
                        continue;
                    }
                    let t = &mut ch[ty * w + tx as usize];
                    for i in 0..3 {
                        t[i] = (t[i] + e[i] * f).clamp(0.0, 255.0);
                    }
                }
            }
        }
        out
    };
    let out: Vec<Px> = px
        .iter()
        .zip(&dithered)
        .map(|(c, d)| {
            let m = |i: usize| to_byte(lerp(c[i] as f32, d[i] as f32, strength));
            [m(0), m(1), m(2), c[3]]
        })
        .collect();
    from_pixels(w as u32, h as u32, out)
}

fn dot_matrix(s: &RgbaImage, v: &Values) -> RgbaImage {
    let (w, h) = (s.width() as usize, s.height() as usize);
    let size = v.int("cell_size").clamp(2, 100) as usize;
    let dot_scale = v.f32("dot_scale").clamp(0.05, 1.0);
    let max_radius = size as f32 * 0.5 * dot_scale;
    let px = pixels(s);
    let (cols, rows) = (w.div_ceil(size), h.div_ceil(size));
    let mut pm = filled_pixmap(w as u32, h as u32, v.color("paper_color"));
    let color_mode = v.bool("color_mode");
    let dot_color = v.color("dot_color");
    for gy in 0..rows {
        for gx in 0..cols {
            let (x0, y0) = (gx * size, gy * size);
            let (x1, y1) = ((x0 + size).min(w), (y0 + size).min(h));
            let (mut sr, mut sg, mut sb, mut count) = (0i64, 0i64, 0i64, 0i64);
            for py in y0..y1 {
                for c in &px[py * w + x0..py * w + x1] {
                    sr += c[0] as i64;
                    sg += c[1] as i64;
                    sb += c[2] as i64;
                    count += 1;
                }
            }
            if count == 0 {
                continue;
            }
            let (ar, ag, ab) = ((sr / count) as u8, (sg / count) as u8, (sb / count) as u8);
            let lum = (0.299 * ar as f32 + 0.587 * ag as f32 + 0.114 * ab as f32) / 255.0;
            let radius = (1.0 - lum) * max_radius;
            if radius < 0.3 {
                continue;
            }
            let color = if color_mode { [ar, ag, ab, 255] } else { dot_color };
            fill_circle(&mut pm, x0 as f32 + size as f32 * 0.5, y0 as f32 + size as f32 * 0.5, radius, &paint(color));
        }
    }
    from_pixmap(&pm)
}

fn double_exposure(s: &RgbaImage, v: &Values) -> RgbaImage {
    let blend = v.f32("blend_amount").clamp(0.0, 100.0) / 100.0;
    let blur_r = v.f32("ghost_blur").clamp(0.0, 30.0);
    let bias = v.f32("highlight_bias").clamp(0.0, 100.0) / 100.0;
    let contrast = v.f32("contrast").clamp(50.0, 200.0) / 100.0;
    let (ox, oy) = (v.int("offset_x"), v.int("offset_y"));
    if blend <= 0.0001 && blur_r <= 0.0001 && ox == 0 && oy == 0 {
        return s.clone();
    }
    let (w, h) = (s.width() as usize, s.height() as usize);
    let px = pixels(s);
    let ghost_px = if blur_r > 0.01 { Some(pixels(&blurred_clamp(s, blur_r))) } else { None };
    let ghost = Src { px: ghost_px.as_deref().unwrap_or(&px), w, h };
    par_rows(w, h, |y, row| {
        for (x, out) in row.iter_mut().enumerate() {
            let c = px[y * w + x];
            let g = ghost.bilinear((x as i32 - ox) as f32, (y as i32 - oy) as f32);
            let (sr, sg, sb) = (c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0);
            let gl = luminance(g) / 255.0;
            let gr = apply_contrast(lerp(g[0] as f32 / 255.0, gl * (1.12 + bias * 0.48), 0.68), contrast);
            let gg = apply_contrast(lerp(g[1] as f32 / 255.0, gl * 0.95, 0.78), contrast);
            let gb = apply_contrast(lerp(g[2] as f32 / 255.0, gl * 0.82, 0.84), contrast);
            let local = blend * (0.55 + gl * 0.45);
            let r = lerp(sr, screen(sr, gr), local);
            let gch = lerp(sg, screen(sg, gg), local * 0.92);
            let b = lerp(sb, screen(sb, gb), local * 0.88);
            *out = [to_byte(r * 255.0), to_byte(gch * 255.0), to_byte(b * 255.0), c[3]];
        }
    })
}

fn dream_glow(s: &RgbaImage, v: &Values) -> RgbaImage {
    let alpha = (v.f32("opacity") / 100.0).clamp(0.0, 1.0);
    let radius = v.int("radius");
    if alpha <= 0.0 || radius <= 0 {
        return s.clone();
    }
    let blurred = blur(s, radius as f32, radius as f32);
    let mut pm = to_pixmap(s);
    draw_layer(&mut pm, &to_pixmap(&blurred), 0, 0, Blend::Screen, byte(255.0 * alpha) as f32 / 255.0);
    from_pixmap(&pm)
}
