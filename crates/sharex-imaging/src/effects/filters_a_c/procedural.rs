//! `CloudsImageEffect`, `ColorHalftoneImageEffect`.

use super::super::helpers::*;
use super::super::{effect, params, EffectCategory::*, EffectDefinition, Param, Values};
use super::common::*;
use image::RgbaImage;

pub(super) fn definitions() -> Vec<EffectDefinition> {
    vec![
        effect(
            "clouds",
            "Clouds",
            "Overlays procedurally generated clouds onto the image.",
            "app/cloud",
            Filters,
            params![
                Param::slider("coverage", "Coverage", 0.0, 100.0, 55.0),
                Param::slider("scale", "Scale", 0.0, 100.0, 72.0),
                Param::slider("heightBias", "Height bias", 0.0, 100.0, 62.0),
                Param::slider("softness", "Softness", 0.0, 100.0, 64.0),
                Param::slider("sunlight", "Sunlight", 0.0, 100.0, 38.0),
            ],
            clouds,
        ),
        effect(
            "color_halftone",
            "Color halftone",
            "Simulates CMYK color halftone printing with rotated dot grids.",
            "image-effect/circle-dot",
            Filters,
            params![Param::int_slider("size", "Dot size", 4, 30, 8)],
            color_halftone,
        ),
    ]
}

#[derive(Default)]
struct Cloud {
    field: f32,
    light: f32,
    shadow: f32,
}

fn accumulate_puff(x: f32, y: f32, cx: f32, cy: f32, radius: f32, c: &mut Cloud) {
    let nx = (x - cx) / (radius * 1.18);
    let dy = y - cy;
    let ny = if dy < 0.0 { dy / (radius * 0.96) } else { dy / (radius * 0.70) };
    let dist = ((nx * nx) + (ny * ny)).sqrt();
    if dist >= 1.0 {
        return;
    }
    let puff = 1.0 - smooth_step(0.10, 1.0, dist);
    let local_light = clamp01(0.72 - (nx * 0.34) - (ny * 0.58));
    let underside = clamp01((ny * 0.90) + 0.12);
    c.field = 1.0 - ((1.0 - c.field) * (1.0 - puff));
    c.light = c.light.max(puff * local_light);
    c.shadow = c.shadow.max(puff * (1.0 - local_light) * underside);
}

fn sample_cloud_layer(x: f32, y: f32, cell: f32, spawn_threshold: f32, seed: i32) -> Cloud {
    let mut c = Cloud::default();
    let cell_x = (x / cell).floor() as i32;
    let cell_y = (y / cell).floor() as i32;
    for oy in -1..=1 {
        for ox in -1..=1 {
            let nx = cell_x.wrapping_add(ox);
            let ny = cell_y.wrapping_add(oy);
            if hash01(nx, ny, seed) < spawn_threshold {
                continue;
            }
            let cx = (nx as f32 + 0.18 + (hash01(nx, ny, seed ^ 0x0713) * 0.64)) * cell;
            let cy = (ny as f32 + 0.22 + (hash01(nx, ny, seed ^ 0x1731) * 0.52)) * cell;
            let radius = cell * (0.28 + (hash01(nx, ny, seed ^ 0x2A51) * 0.20));
            accumulate_puff(x, y, cx, cy, radius, &mut c);
            if hash01(nx, ny, seed ^ 0x3C17) > 0.32 {
                let angle = hash01(nx, ny, seed ^ 0x49D3) * (std::f32::consts::PI * 2.0);
                let offset = radius * (0.35 + (hash01(nx, ny, seed ^ 0x5123) * 0.40));
                let sat_r = radius * (0.42 + (hash01(nx, ny, seed ^ 0x6891) * 0.28));
                let sx = cx + (angle.cos() * offset);
                let sy = cy + (angle.sin() * offset * 0.72);
                accumulate_puff(x, y, sx, sy, sat_r, &mut c);
            }
        }
    }
    c
}

fn sample_billow(x: f32, y: f32, octaves: i32, lacunarity: f32, gain: f32, seed: i32) -> f32 {
    1.0 - ((fractal_noise(x, y, octaves, lacunarity, gain, seed) * 2.0) - 1.0).abs()
}

fn clouds(source: &RgbaImage, v: &Values) -> RgbaImage {
    let coverage = v.f32("coverage").clamp(0.0, 100.0) / 100.0;
    let scale = v.f32("scale").clamp(0.0, 100.0) / 100.0;
    let height_bias = v.f32("heightBias").clamp(0.0, 100.0) / 100.0;
    let softness = v.f32("softness").clamp(0.0, 100.0) / 100.0;
    let sunlight = v.f32("sunlight").clamp(0.0, 100.0) / 100.0;
    if coverage <= 0.0001 {
        return source.clone();
    }
    let (w, h) = (source.width() as usize, source.height() as usize);
    let px = skia_pixels(source);
    let cell = 36.0 + (scale * 140.0);
    let detail_cell = (cell * 0.52).max(18.0);
    let warp_freq = 0.0045 + ((1.0 - scale) * 0.012);
    let warp_amount = 10.0 + (scale * 40.0);
    let erosion_freq = 0.010 + ((1.0 - scale) * 0.020);
    let spawn = 0.82 - (coverage * 0.45);
    let inv_w = if w > 1 { 1.0 / (w as f32 - 1.0) } else { 0.0 };
    let inv_h = if h > 1 { 1.0 / (h as f32 - 1.0) } else { 0.0 };
    par_rows(w, h, |y, row| {
        let fy = y as f32;
        let vv = fy * inv_h;
        let band_start = 0.20 + (height_bias * 0.55);
        let vertical = 1.0 - smooth_step(band_start, 1.0, vv);
        for (x, d) in row.iter_mut().enumerate() {
            let src = px[y * w + x];
            let (sr, sg, sb) = (src[0] as f32 / 255.0, src[1] as f32 / 255.0, src[2] as f32 / 255.0);
            let fx = x as f32;
            let u = fx * inv_w;
            let warp_x = ((fractal_noise((fx * warp_freq) + 4.7, (fy * warp_freq * 0.92) - 2.1, 3, 2.02, 0.56, 1411) * 2.0) - 1.0) * warp_amount;
            let warp_y = ((fractal_noise((fx * warp_freq * 0.88) - 6.4, (fy * warp_freq) + 3.6, 3, 2.10, 0.54, 2311) * 2.0) - 1.0) * (warp_amount * 0.65);
            let sx = fx + warp_x;
            let sy = fy + warp_y;
            let macro_ = sample_cloud_layer(sx, sy, cell, spawn, 3571);
            let detail = sample_cloud_layer(sx + (cell * 0.24), sy - (cell * 0.15), detail_cell, spawn + 0.08, 5171);
            let field = 1.0 - ((1.0 - macro_.field) * (1.0 - (detail.field * 0.72)));
            let breakup = sample_billow((sx * erosion_freq) - 3.2, (sy * erosion_freq) + 5.9, 3, 2.00, 0.56, 6211);
            let curls = fractal_noise((sx * erosion_freq * 2.2) + 11.3, (sy * erosion_freq * 1.9) - 7.6, 2, 2.12, 0.58, 7351);
            let bank_wave = 0.5 + (0.5 * ((u * 5.6) + (vv * 1.7) + 0.8).sin());
            let mut structure = field * (0.72 + (0.22 * breakup) + (0.10 * curls));
            structure = clamp01(structure + (bank_wave * 0.07));
            let threshold = 0.30 - (coverage * 0.18) - (vertical * 0.08);
            let mut mask = smooth_step(threshold, 0.84, structure * (0.70 + (0.30 * vertical)));
            mask = mask.powf(1.45 - (softness * 0.95));
            let light = macro_.light.max(detail.light * 0.88);
            let shadow = macro_.shadow.max(detail.shadow * 0.92);
            let sun_bias = clamp01(0.68 + (((0.78 - u) * 0.42) + ((0.40 - vv) * 0.74)));
            let highlight = sunlight * mask * (0.18 + (0.34 * light) + (0.18 * sun_bias));
            let shade = mask * ((0.08 + (0.22 * shadow)) * (0.90 - (sunlight * 0.20)));
            let body = 0.79 + (0.12 * structure) + (0.05 * breakup);
            let cr = clamp01(body - shade + (highlight * 1.06));
            let cg = clamp01((body + 0.03) - (shade * 0.94) + highlight);
            let cb = clamp01((body + 0.08) - (shade * 0.84) + (highlight * 0.82));
            let haze = coverage * vertical * (0.006 + (0.016 * structure));
            let hr = lerp(sr, 0.84, haze);
            let hg = lerp(sg, 0.89, haze);
            let hb = lerp(sb, 0.95, haze);
            let blend = mask * (0.52 + (coverage * 0.34));
            *d = [to_byte(lerp(hr, cr, blend) * 255.0), to_byte(lerp(hg, cg, blend) * 255.0), to_byte(lerp(hb, cb, blend) * 255.0), src[3]];
        }
    })
}

/// The share of the pixel whose top-left is (`px`, `py`) that a circle at (`cx`, `cy`) of `r` covers, by exact
/// horizontal extents on 16 sub-rows (Skia's antialiased `DrawCircle`).
fn circle_coverage(px: f32, py: f32, cx: f32, cy: f32, r: f32) -> f32 {
    let (dx, dy) = (px + 0.5 - cx, py + 0.5 - cy);
    let d = (dx * dx + dy * dy).sqrt();
    if d <= r - 0.7072 {
        return 1.0;
    }
    if d >= r + 0.7072 {
        return 0.0;
    }
    const ROWS: usize = 16;
    let mut sum = 0.0;
    for i in 0..ROWS {
        let sy = py + (i as f32 + 0.5) / ROWS as f32 - cy;
        let k = r * r - sy * sy;
        if k <= 0.0 {
            continue;
        }
        let half = k.sqrt();
        let l = (cx - half).max(px);
        let rr = (cx + half).min(px + 1.0);
        if rr > l {
            sum += rr - l;
        }
    }
    sum / ROWS as f32
}

fn color_halftone(source: &RgbaImage, v: &Values) -> RgbaImage {
    let size = v.int("size").max(4);
    let (w, h) = (source.width() as i32, source.height() as i32);
    let px = skia_pixels(source);
    // The C# rotates each channel's grid but then samples and draws at the unrotated grid point, so all four share
    // one axis-aligned grid: gx, gy = -size, 0, size, ... below w + 2 size and h + 2 size.
    let count = |len: i32| ((len + size * 2 - 1 + size) / size).max(0) as usize;
    let (gw, gh) = (count(w), count(h));
    // Dot radii per grid point and channel (cyan, magenta, yellow, key), 0 when no dot is drawn.
    let mut radii = vec![[0f32; 4]; gw * gh];
    for j in 0..gh {
        let gy = -size + j as i32 * size;
        for i in 0..gw {
            let gx = -size + i as i32 * size;
            let sc = px[(clamp_i(gy, 0, h - 1) * w + clamp_i(gx, 0, w - 1)) as usize];
            let values = [
                1.0 - sc[0] as f32 / 255.0,
                1.0 - sc[1] as f32 / 255.0,
                1.0 - sc[2] as f32 / 255.0,
                1.0 - (0.2126 * sc[0] as f32 + 0.7152 * sc[1] as f32 + 0.0722 * sc[2] as f32) / 255.0,
            ];
            for (r, value) in radii[j * gw + i].iter_mut().zip(values) {
                let dot = size as f32 * 0.5 * value;
                *r = if dot > 0.5 { dot } else { 0.0 };
            }
        }
    }
    // Multiply with cyan, magenta, yellow and black darkens red, green, blue, and all three.
    const DARKENS: [[bool; 3]; 4] = [[true, false, false], [false, true, false], [false, false, true], [true, true, true]];
    par_rows(w as usize, h as usize, |y, row| {
        let fy = y as f32;
        let j0 = ((y as i32 + size) / size).max(0) as usize;
        for (x, d) in row.iter_mut().enumerate() {
            let fx = x as f32;
            let i0 = ((x as i32 + size) / size).max(0) as usize;
            let mut c = [255f32; 3];
            for ch in 0..4 {
                for j in [j0, j0 + 1] {
                    if j >= gh {
                        continue;
                    }
                    let gy = (-size + j as i32 * size) as f32;
                    for i in [i0, i0 + 1] {
                        if i >= gw {
                            continue;
                        }
                        let r = radii[j * gw + i][ch];
                        if r <= 0.0 {
                            continue;
                        }
                        let gx = (-size + i as i32 * size) as f32;
                        let cov = circle_coverage(fx, fy, gx, gy, r);
                        if cov <= 0.0 {
                            continue;
                        }
                        for k in 0..3 {
                            if DARKENS[ch][k] {
                                c[k] = round_half_even(c[k] * (1.0 - cov));
                            }
                        }
                    }
                }
            }
            *d = [c[0] as u8, c[1] as u8, c[2] as u8, 255];
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn circle_coverage_is_exact_inside_and_outside_and_close_on_edges() {
        assert_eq!(circle_coverage(0.0, 0.0, 0.5, 0.5, 3.0), 1.0);
        assert_eq!(circle_coverage(10.0, 0.0, 0.5, 0.5, 3.0), 0.0);
        // A circle of radius 1 at a pixel corner covers a quarter of its area of each of the four pixels.
        let q = circle_coverage(0.0, 0.0, 1.0, 1.0, 1.0);
        assert!((q - std::f32::consts::PI / 4.0).abs() < 0.02, "{q}");
    }

    #[test]
    fn halftone_of_white_is_white_and_of_black_is_dark() {
        let d = &definitions()[1];
        let white = RgbaImage::from_pixel(20, 20, image::Rgba([255, 255, 255, 255]));
        assert!(d.apply(&white, &d.defaults()).pixels().all(|p| p.0 == [255, 255, 255, 255]));
        let black = RgbaImage::from_pixel(20, 20, image::Rgba([0, 0, 0, 255]));
        let out = d.apply(&black, &d.defaults());
        assert_eq!(out.get_pixel(8, 8).0, [0, 0, 0, 255]);
    }
}
