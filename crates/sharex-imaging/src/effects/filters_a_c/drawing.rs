//! The drawing-style effects of this module: `BlueprintDrawingImageEffect`, `CartoonStickerCutoutImageEffect`.

use super::super::helpers::*;
use super::super::skia::*;
use super::super::{effect, params, EffectCategory::*, EffectDefinition, Param, Values};
use super::common::*;
use image::RgbaImage;

pub(super) fn definitions() -> Vec<EffectDefinition> {
    vec![effect(
        "blueprint_drawing",
        "Blueprint drawing",
        "Transforms the image into a blueprint-style drawing.",
        "image-effect/compass",
        Filters,
        params![
            Param::slider("line_strength", "Line strength", 0.0, 100.0, 75.0),
            Param::slider("detail", "Detail", 0.0, 100.0, 45.0),
            Param::slider("grid_intensity", "Grid intensity", 0.0, 100.0, 30.0),
            Param::slider("texture", "Texture", 0.0, 100.0, 25.0),
            Param::slider("glow", "Glow", 0.0, 100.0, 35.0),
        ],
        |s, v| blueprint_drawing(s, v, DotNetRandom::shared().next_range(1, i32::MAX)),
    ),
    effect(
        "cartoon_sticker_cutout",
        "Cartoon sticker cutout",
        "Applies a cartoon sticker cutout effect with quantized colors and ink edges.",
        "image-effect/sticker",
        Filters,
        params![
            Param::int_slider("colorLevels", "Color levels", 2, 20, 8),
            Param::int_slider("edgeThreshold", "Edge threshold", 5, 120, 32),
            Param::slider("inkStrength", "Ink strength", 0.0, 100.0, 85.0),
            Param::int_slider("stickerBorder", "Sticker border", 0, 10, 3),
            Param::slider("borderStrength", "Border strength", 0.0, 100.0, 90.0),
        ],
        cartoon_sticker_cutout,
    ),
    effect(
        "chalk_drawing",
        "Chalk Drawing",
        "Simulates a chalk drawing on a dark surface.",
        "image-effect/chalk-brush",
        Filters,
        params![
            Param::slider("detail", "Detail", 0.0, 100.0, 50.0),
            Param::slider("roughness", "Roughness", 0.0, 100.0, 40.0),
            Param::color("chalk_color", "Chalk Color", [255, 255, 255, 255]),
            Param::color("board_color", "Board Color", [30, 50, 40, 255]),
        ],
        chalk_drawing,
    ),
    effect(
        "claymation_texture",
        "Claymation texture",
        "Gives the image a sculpted claymation look with chunky quantization and relief texture.",
        "image-effect/paint-roller",
        Filters,
        params![
            Param::int_slider("chunkSize", "Chunk size", 3, 18, 8),
            Param::slider("smoothness", "Smoothness", 0.0, 100.0, 55.0),
            Param::slider("relief", "Relief", 0.0, 100.0, 35.0),
            Param::slider("saturation", "Saturation", -100.0, 100.0, 20.0),
            Param::slider("textureGrain", "Texture grain", 0.0, 100.0, 30.0),
        ],
        |s, v| claymation_texture(s, v, DotNetRandom::shared().next_range(1, i32::MAX)),
    )]
}

fn claymation_texture(source: &RgbaImage, v: &Values, seed: i32) -> RgbaImage {
    let chunk = clamp_i(v.int("chunkSize"), 3, 18);
    let smoothness = v.f32("smoothness").clamp(0.0, 100.0) / 100.0;
    let relief = v.f32("relief").clamp(0.0, 100.0) / 100.0;
    let saturation = v.f32("saturation").clamp(-100.0, 100.0) / 100.0;
    let grain = v.f32("textureGrain").clamp(0.0, 100.0) / 100.0;
    let (w, h) = (source.width() as usize, source.height() as usize);
    let (right, bottom) = (w as i32 - 1, h as i32 - 1);
    let blur_radius = clamp_i(chunk / 4, 1, 4);
    let smooth_mix = smoothness * 0.9;
    let sat_factor = 1.0 + saturation;
    let cell = chunk as f32 * 1.85;
    let levels = clamp_i(20 - chunk, 5, 18);
    let step = 255.0 / (levels - 1) as f32;
    let quantize = |v: f32| round_half_even(v / step) * step;
    let px = skia_pixels(source);
    par_rows(w, h, |y, row| {
        let yi = y as i32;
        let y_up = (yi - blur_radius).max(0) as usize;
        let y_down = (yi + blur_radius).min(bottom) as usize;
        for (x, d) in row.iter_mut().enumerate() {
            let xi = x as i32;
            let x_left = (xi - blur_radius).max(0) as usize;
            let x_right = (xi + blur_radius).min(right) as usize;
            let c = px[y * w + x];
            let n = px[y_up * w + x];
            let s = px[y_down * w + x];
            let we = px[y * w + x_left];
            let e = px[y * w + x_right];
            let nw = px[y_up * w + x_left];
            let se = px[y_down * w + x_right];
            let avg = |i: usize| {
                ((c[i] as f32 * 3.0) + (n[i] as f32 * 1.5) + (s[i] as f32 * 1.5) + (we[i] as f32 * 1.5) + (e[i] as f32 * 1.5) + nw[i] as f32 + se[i] as f32) / 10.0
            };
            let mut r = quantize(lerp(c[0] as f32, avg(0), smooth_mix));
            let mut g = quantize(lerp(c[1] as f32, avg(1), smooth_mix));
            let mut b = quantize(lerp(c[2] as f32, avg(2), smooth_mix));

            let fx = x as f32 / cell;
            let fy = y as f32 / cell;
            let cx = fx.floor() as i32;
            let cy = fy.floor() as i32;
            let (tx, ty) = (fx - cx as f32, fy - cy as f32);
            let n00 = hash01(cx, cy, seed);
            let n10 = hash01(cx + 1, cy, seed);
            let n01 = hash01(cx, cy + 1, seed);
            let n11 = hash01(cx + 1, cy + 1, seed);
            let coarse = lerp(lerp(n00, n10, tx), lerp(n01, n11, tx), ty);
            let ridge_a = (((x as f32 + (coarse * 13.0)) / cell) * std::f32::consts::PI * 2.0).sin();
            let ridge_b = (((y as f32 - (coarse * 11.0)) / cell) * std::f32::consts::PI * 2.0).cos();
            let ridge = ridge_a * ridge_b;
            let fine = ((hash01(xi, yi, seed ^ 919) * 2.0) - 1.0) * grain;
            let relief_offset = (((coarse - 0.5) * 2.0) + (ridge * 0.65)) * relief * 23.0;
            let offset = relief_offset + fine * (4.0 + (relief * 7.0));
            r += offset + (relief * 2.0);
            g += offset;
            b += offset - (relief * 2.5);
            let gray = (0.2126 * r) + (0.7152 * g) + (0.0722 * b);
            r = gray + ((r - gray) * sat_factor);
            g = gray + ((g - gray) * sat_factor);
            b = gray + ((b - gray) * sat_factor);
            *d = [to_byte(r), to_byte(g), to_byte(b), c[3]];
        }
    })
}

fn chalk_drawing(source: &RgbaImage, v: &Values) -> RgbaImage {
    let (w, h) = (source.width() as usize, source.height() as usize);
    let detail = v.f32("detail").clamp(0.0, 100.0) / 100.0;
    let roughness = v.f32("roughness").clamp(0.0, 100.0) / 100.0;
    let px = skia_pixels(source);
    let lum: Vec<f32> = px.iter().map(|c| (0.299 * c[0] as f32 + 0.587 * c[1] as f32 + 0.114 * c[2] as f32) / 255.0).collect();

    let mut edges = vec![0f32; w * h];
    let mut max_edge = 0f32;
    for y in 1..h.saturating_sub(1) {
        let row = y * w;
        for x in 1..w - 1 {
            let l = |xx: usize, yy: usize| lum[yy * w + xx];
            let gx = -l(x - 1, y - 1) + l(x + 1, y - 1) - 2.0 * l(x - 1, y) + 2.0 * l(x + 1, y) - l(x - 1, y + 1) + l(x + 1, y + 1);
            let gy = -l(x - 1, y - 1) - 2.0 * l(x, y - 1) - l(x + 1, y - 1) + l(x - 1, y + 1) + 2.0 * l(x, y + 1) + l(x + 1, y + 1);
            let m = (gx * gx + gy * gy).sqrt();
            edges[row + x] = m;
            if m > max_edge {
                max_edge = m;
            }
        }
    }
    if max_edge > 0.0 {
        let inv = 1.0 / max_edge;
        for e in &mut edges {
            *e *= inv;
        }
    }
    let mut rng: i32 = 12345;
    let noise: Vec<f32> = (0..w * h)
        .map(|_| {
            rng ^= rng << 13;
            rng ^= rng >> 17;
            rng ^= rng << 5;
            (rng & 0x7FFF_FFFF) as f32 / i32::MAX as f32
        })
        .collect();

    let (board, chalk) = (v.color("board_color"), v.color("chalk_color"));
    let f = |c: u8| c as f32 / 255.0;
    let edge_weight = 0.3 + detail * 0.7;
    let lum_weight = 1.0 - edge_weight * 0.5;
    par_rows(w, h, |y, row| {
        for (x, d) in row.iter_mut().enumerate() {
            let i = y * w + x;
            let l = lum[i];
            let mut k = (edges[i] * edge_weight + l * lum_weight).clamp(0.0, 1.0);
            k *= 1.0 - roughness * (1.0 - noise[i]) * 0.6;
            k *= l.powf(0.5);
            k = k.clamp(0.0, 1.0);
            let ch = |c: usize| {
                let (b, c) = (f(board[c]), f(chalk[c]));
                round_half_even((b + (c - b) * k).clamp(0.0, 1.0) * 255.0) as u8
            };
            *d = [ch(0), ch(1), ch(2), px[i][3]];
        }
    })
}

fn cartoon_sticker_cutout(source: &RgbaImage, v: &Values) -> RgbaImage {
    let levels = clamp_i(v.int("colorLevels"), 2, 20);
    let threshold = clamp_i(v.int("edgeThreshold"), 5, 120);
    let ink = v.f32("inkStrength").clamp(0.0, 100.0) / 100.0;
    let radius = clamp_i(v.int("stickerBorder"), 0, 10);
    let border_strength = v.f32("borderStrength").clamp(0.0, 100.0) / 100.0;
    let (w, h) = (source.width() as usize, source.height() as usize);
    let (right, bottom) = (w as i32 - 1, h as i32 - 1);
    let step = 255.0 / (levels - 1) as f32;
    let quantize = |c: u8| to_byte(round_half_even(c as f32 / step) * step);
    let quantized: Vec<Px> = skia_pixels(source).iter().map(|c| [quantize(c[0]), quantize(c[1]), quantize(c[2]), c[3]]).collect();

    let edge_img = par_rows(w, h, |y, row| {
        let y_up = y.saturating_sub(1);
        let y_down = if (y as i32) < bottom { y + 1 } else { y };
        for (x, d) in row.iter_mut().enumerate() {
            let x_left = x.saturating_sub(1);
            let x_right = if (x as i32) < right { x + 1 } else { x };
            let l = quantized[y * w + x_left];
            let r = quantized[y * w + x_right];
            let u = quantized[y_up * w + x];
            let dn = quantized[y_down * w + x];
            let diff = |a: Px, b: Px| (0..3).map(|i| (a[i] as i32 - b[i] as i32).abs()).sum::<i32>();
            let edge = (diff(r, l) + diff(dn, u)) / 6;
            let n = (edge - threshold) * 255 / (255 - threshold).max(1);
            let m = if n <= 0 { 0 } else { n.min(255) as u8 };
            *d = [m, 0, 0, 0];
        }
    });
    let edge_mask: Vec<u8> = edge_img.as_raw().chunks_exact(4).map(|p| p[0]).collect();

    let border_mask: Option<Vec<u8>> = (radius > 0 && border_strength > 0.001).then(|| {
        let r2 = radius * radius;
        let img = par_rows(w, h, |y, row| {
            for (x, d) in row.iter_mut().enumerate() {
                let mut max = 0u8;
                'search: for ky in -radius..=radius {
                    let sy = clamp_i(y as i32 + ky, 0, bottom) as usize;
                    for kx in -radius..=radius {
                        if kx * kx + ky * ky > r2 {
                            continue;
                        }
                        let sx = clamp_i(x as i32 + kx, 0, right) as usize;
                        let value = edge_mask[sy * w + sx];
                        if value > max {
                            max = value;
                            if max == 255 {
                                break 'search;
                            }
                        }
                    }
                }
                *d = [max, 0, 0, 0];
            }
        });
        img.as_raw().chunks_exact(4).map(|p| p[0]).collect()
    });

    par_rows(w, h, |y, row| {
        for (x, d) in row.iter_mut().enumerate() {
            let i = y * w + x;
            let base = quantized[i];
            let (mut r, mut g, mut b) = (base[0] as f32, base[1] as f32, base[2] as f32);
            let edge = edge_mask[i] as f32 / 255.0;
            let ink_mix = edge * ink;
            if let Some(bm) = &border_mask {
                let border = bm[i] as f32 / 255.0;
                let mix = (border - (edge * 0.65)).max(0.0) * border_strength;
                if mix > 0.001 {
                    r = lerp(r, 255.0, mix);
                    g = lerp(g, 255.0, mix);
                    b = lerp(b, 255.0, mix);
                }
            }
            if ink_mix > 0.001 {
                r = lerp(r, 0.0, ink_mix);
                g = lerp(g, 0.0, ink_mix);
                b = lerp(b, 0.0, ink_mix);
            }
            *d = [to_byte(r), to_byte(g), to_byte(b), base[3]];
        }
    })
}

fn blueprint_drawing(source: &RgbaImage, v: &Values, seed: i32) -> RgbaImage {
    let line_strength = v.f32("line_strength").clamp(0.0, 100.0) / 100.0;
    let detail = v.f32("detail").clamp(0.0, 100.0) / 100.0;
    let grid = v.f32("grid_intensity").clamp(0.0, 100.0) / 100.0;
    let texture = v.f32("texture").clamp(0.0, 100.0) / 100.0;
    let glow = v.f32("glow").clamp(0.0, 100.0) / 100.0;
    let (w, h) = (source.width() as usize, source.height() as usize);
    let (right, bottom) = (w - 1, h - 1);
    let center_x = right as f32 * 0.5;
    let center_y = bottom as f32 * 0.5;
    let inv_spacing = 1.0 / (10.0 + ((1.0 - detail) * 20.0));
    let px = skia_pixels(source);
    let lum: Vec<f32> = px.iter().map(|&c| luminance(c) / 255.0).collect();
    let fr = (right as f32).max(1.0);
    let fb = (bottom as f32).max(1.0);
    par_rows(w, h, |y, row| {
        let y_up = y.saturating_sub(1);
        let y_down = if y < bottom { y + 1 } else { bottom };
        for (x, d) in row.iter_mut().enumerate() {
            let x_left = x.saturating_sub(1);
            let x_right = if x < right { x + 1 } else { right };
            let i = y * w + x;
            let l = lum[i];
            let gx = (lum[y * w + x_right] - lum[y * w + x_left]).abs();
            let gy = (lum[y_down * w + x] - lum[y_up * w + x]).abs();
            let edge = ((gx + gy) * (1.7 + (line_strength * 2.4))).clamp(0.0, 1.0);
            let tonal = (1.0 - l).powf(0.65 + ((1.0 - detail) * 1.5)) * (0.2 + (detail * 0.35));
            let line_mask = ((edge * (0.72 + (line_strength * 0.75))) + tonal).clamp(0.0, 1.0);

            let nx = x as f32 / fr;
            let ny = y as f32 / fb;
            let dx = (x as f32 - center_x) / fr;
            let dy = (y as f32 - center_y) / fb;
            let dist = ((dx * dx) + (dy * dy)).sqrt();
            let vignette = 1.0 - smooth_step(0.35, 0.95, dist);
            let base = 0.42 + (0.38 * vignette);

            let gxl = ((x as f32 * inv_spacing) - round_half_even(x as f32 * inv_spacing)).abs();
            let gyl = ((y as f32 * inv_spacing) - round_half_even(y as f32 * inv_spacing)).abs();
            let grid_line = (1.0 - (gxl * 18.0)).max(1.0 - (gyl * 18.0)).clamp(0.0, 1.0) * grid * 0.45;

            let na = ((hash01((nx * 1024.0) as i32, (ny * 1024.0) as i32, seed) * 2.0) - 1.0) * texture;
            let nb = ((hash01((nx * 320.0) as i32, (ny * 320.0) as i32, seed ^ 431) * 2.0) - 1.0) * texture * 0.6;
            let paper = (na + nb) * 12.0;

            let br = 10.0 + (12.0 * base) + (16.0 * grid_line) + paper;
            let bg = 52.0 + (46.0 * base) + (28.0 * grid_line) + paper;
            let bb = 122.0 + (88.0 * base) + (46.0 * grid_line) + paper;
            let glow_mix = line_mask * (0.55 + (glow * 0.45));
            let mut r = lerp(br, 230.0, glow_mix);
            let mut g = lerp(bg, 242.0, glow_mix);
            let mut b = lerp(bb, 255.0, glow_mix);
            let cyan = line_mask * glow * 0.28;
            r = lerp(r, 136.0, cyan);
            g = lerp(g, 224.0, cyan);
            b = lerp(b, 255.0, cyan);
            *d = [to_byte(r), to_byte(g), to_byte(b), px[i][3]];
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blueprint_is_blue_and_keeps_alpha() {
        let d = &definitions()[0];
        let src = RgbaImage::from_pixel(20, 10, image::Rgba([128, 128, 128, 200]));
        let out = blueprint_drawing(&src, &d.defaults(), 7);
        assert!(out.pixels().all(|p| p[3] == 200 && p[2] > p[0]));
    }
}
