//! ConvolutionMatrix to Cyanotype.

use super::common::*;
use crate::effects::helpers::*;
use crate::effects::skia::*;
use crate::effects::{effect, params, EffectCategory::*, EffectDefinition, Param, Values};
use image::RgbaImage;
use tiny_skia::{Pixmap, SpreadMode};

pub(super) fn definitions() -> Vec<EffectDefinition> {
    vec![
        effect(
            "convolution_matrix",
            "Convolution matrix",
            "Applies a custom 3x3 convolution kernel to the image.",
            "app/grid",
            Filters,
            params![
                Param::int_number("x0y0", "X0 Y0", -99, 99, 0),
                Param::int_number("x1y0", "X1 Y0", -99, 99, 0),
                Param::int_number("x2y0", "X2 Y0", -99, 99, 0),
                Param::int_number("x0y1", "X0 Y1", -99, 99, 0),
                Param::int_number("x1y1", "X1 Y1", -99, 99, 1),
                Param::int_number("x2y1", "X2 Y1", -99, 99, 0),
                Param::int_number("x0y2", "X0 Y2", -99, 99, 0),
                Param::int_number("x1y2", "X1 Y2", -99, 99, 0),
                Param::int_number("x2y2", "X2 Y2", -99, 99, 0),
                Param::slider("factor", "Factor", 0.01, 10.0, 1.0),
                Param::int_number("offset", "Offset", -255, 255, 0),
            ],
            convolution_matrix,
        ),
        effect(
            "crimson_border",
            "Crimson border",
            "Adds a rich crimson/dark red border with an inner glow effect.",
            "image-effect/sword",
            Filters,
            params![
                Param::int_slider("size", "Size", 2, 60, 12),
                Param::color("color", "Color", [153, 0, 18, 255]),
                Param::slider("glow_strength", "Glow strength", 0.0, 100.0, 50.0),
                Param::toggle("inner_line", "Inner line", true),
                Param::toggle("outer_line", "Outer line", true),
            ],
            crimson_border,
        ),
        effect(
            "crosshatch",
            "Crosshatch",
            "Renders the image as a crosshatch pen drawing.",
            "app/hash",
            Filters,
            params![
                Param::int_slider("lineSpacing", "Line spacing", 4, 24, 8),
                Param::slider("lineThickness", "Line thickness", 0.5, 4.0, 1.2),
                Param::slider("contrast", "Contrast", 50.0, 200.0, 120.0),
                Param::int_slider("layerCount", "Layer count", 1, 6, 4),
            ],
            crosshatch,
        ),
        effect(
            "crystal_prism",
            "Crystal prism",
            "Refracts and disperses light through crystal-like facets.",
            "image-effect/gem",
            Filters,
            params![
                Param::int_slider("facetSize", "Facet size", 6, 96, 24),
                Param::slider("refraction", "Refraction", 0.0, 30.0, 8.0),
                Param::slider("dispersion", "Dispersion", 0.0, 20.0, 4.0),
                Param::slider("sparkle", "Sparkle", 0.0, 100.0, 25.0),
            ],
            crystal_prism,
        ),
        effect(
            "crystalize_shards",
            "Crystalize shards",
            "Breaks the image into crystalline Voronoi shards with edge highlights.",
            "image-effect/diamond",
            Filters,
            params![
                Param::int_slider("shardSize", "Shard size", 6, 80, 22),
                Param::slider("jitter", "Jitter", 0.0, 100.0, 65.0),
                Param::slider("edgeStrength", "Edge strength", 0.0, 100.0, 75.0),
                Param::slider("shine", "Shine", 0.0, 100.0, 30.0),
            ],
            crystalize_shards,
        ),
        effect(
            "cyanotype",
            "Cyanotype",
            "Simulates a cyanotype photographic printing process with blue-toned output.",
            "app/swatches",
            Filters,
            params![
                Param::slider("contrast", "Contrast", 50.0, 200.0, 118.0),
                Param::slider("paper_texture", "Paper texture", 0.0, 100.0, 34.0),
                Param::slider("stain", "Stain", 0.0, 100.0, 28.0),
                Param::slider("grain", "Grain", 0.0, 100.0, 12.0),
                Param::slider("vignette", "Vignette", 0.0, 100.0, 20.0),
            ],
            cyanotype,
        ),
    ]
}

fn convolution_matrix(s: &RgbaImage, v: &Values) -> RgbaImage {
    let factor = v.number("factor").max(0.01) as f32;
    let gain = 1.0 / factor;
    let bias = v.int("offset") as f32;
    let k = |key: &str| v.int(key) as f32;
    let kernel = [k("x0y0"), k("x1y0"), k("x2y0"), k("x0y1"), k("x1y1"), k("x2y1"), k("x0y2"), k("x1y2"), k("x2y2")];
    convolve_3x3(s, &kernel, gain, bias, false)
}

fn darken(c: Px, factor: f32) -> Px {
    [byte(c[0] as f32 * (1.0 - factor)), byte(c[1] as f32 * (1.0 - factor)), byte(c[2] as f32 * (1.0 - factor)), c[3]]
}

fn lighten(c: Px, factor: f32) -> Px {
    let l = |v: u8| byte((v as f32 + (255 - v) as f32 * factor).min(255.0));
    [l(c[0]), l(c[1]), l(c[2]), c[3]]
}

fn crimson_border(s: &RgbaImage, v: &Values) -> RgbaImage {
    let size = v.int("size").clamp(2, 60);
    let glow = v.f32("glow_strength").clamp(0.0, 100.0) / 100.0;
    let (sw, sh) = (s.width() as i32, s.height() as i32);
    let (nw, nh) = (sw + size * 2, sh + size * 2);
    let (nwf, nhf, sizef) = (nw as f32, nh as f32, size as f32);
    let base = v.color("color");
    let dark = darken(base, 0.5);
    let light = lighten(base, 0.3);
    let mut pm = Pixmap::new(nw as u32, nh as u32).expect("non-empty size");
    fill_rect(&mut pm, 0.0, 0.0, nwf, nhf, &paint(base));
    if glow > 0.0 {
        let gw = sizef * 0.7;
        let clear = with_alpha(base, 0);
        let d200 = with_alpha(dark, byte(200.0 * glow));
        let d180 = with_alpha(dark, byte(180.0 * glow));
        fill_rect_shader(&mut pm, 0.0, 0.0, nwf, gw, linear((0.0, 0.0), (0.0, gw), &[d200, clear], None, SpreadMode::Pad));
        fill_rect_shader(&mut pm, 0.0, nhf - gw, nwf, gw, linear((0.0, nhf), (0.0, nhf - gw), &[d200, clear], None, SpreadMode::Pad));
        fill_rect_shader(&mut pm, 0.0, 0.0, gw, nhf, linear((0.0, 0.0), (gw, 0.0), &[d180, clear], None, SpreadMode::Pad));
        fill_rect_shader(&mut pm, nwf - gw, 0.0, gw, nhf, linear((nwf, 0.0), (nwf - gw, 0.0), &[d180, clear], None, SpreadMode::Pad));
        let iw = sizef * 0.4;
        let l120 = with_alpha(light, byte(120.0 * glow));
        fill_rect_shader(&mut pm, sizef, sizef - iw, sw as f32, iw, linear((0.0, sizef), (0.0, sizef - iw), &[l120, clear], None, SpreadMode::Pad));
        fill_rect_shader(
            &mut pm,
            sizef,
            nhf - sizef,
            sw as f32,
            iw,
            linear((0.0, nhf - sizef), (0.0, nhf - sizef + iw), &[l120, clear], None, SpreadMode::Pad),
        );
    }
    draw_image(&mut pm, s, size, size);
    if v.bool("inner_line") {
        stroke_rect(&mut pm, sizef - 0.5, sizef - 0.5, (sw + 1) as f32, (sh + 1) as f32, 1.0, &paint(with_alpha(light, 180)));
    }
    if v.bool("outer_line") {
        stroke_rect(&mut pm, 0.5, 0.5, nwf - 1.0, nhf - 1.0, 1.5, &paint(dark));
    }
    from_pixmap(&pm)
}

fn is_line(value: f32, spacing: f32, thickness: f32) -> bool {
    let mut m = value % spacing;
    if m < 0.0 {
        m += spacing;
    }
    m.min(spacing - m) <= thickness * 0.5
}

// The diagonals use the C# code's 0.7071, not the exact 1 / sqrt(2), so the lines fall where they do there.
#[allow(clippy::approx_constant)]
fn crosshatch(s: &RgbaImage, v: &Values) -> RgbaImage {
    let spacing = v.int("lineSpacing").clamp(4, 24) as f32;
    let thickness = v.f32("lineThickness").clamp(0.5, 4.0);
    let contrast = v.f32("contrast").clamp(50.0, 200.0) / 100.0;
    let layers = v.int("layerCount").clamp(1, 6);
    let src = pixels(s);
    let w = s.width() as usize;
    const T: [f32; 6] = [0.14, 0.28, 0.42, 0.58, 0.74, 0.88];
    par_rows(w, s.height() as usize, |y, row| {
        let yi = y as i32;
        let yf = y as f32;
        for (x, out) in row.iter_mut().enumerate() {
            let c = src[y * w + x];
            let xi = x as i32;
            let xf = x as f32;
            let lum = luminance(c) / 255.0;
            let lum = ((lum - 0.5) * contrast + 0.5).clamp(0.0, 1.0);
            let dark = 1.0 - lum;
            let mut active = 0;
            if layers >= 1 && dark > T[0] && is_line(((xi + yi) as f32 * 0.7071).abs(), spacing, thickness) {
                active += 1;
            }
            if layers >= 2 && dark > T[1] && is_line(((xi - yi) as f32 * 0.7071).abs(), spacing, thickness) {
                active += 1;
            }
            if layers >= 3 && dark > T[2] && is_line(yf, spacing, thickness) {
                active += 1;
            }
            if layers >= 4 && dark > T[3] && is_line(xf, spacing, thickness) {
                active += 1;
            }
            if layers >= 5 && dark > T[4] && is_line(xf * 0.5 + yf, spacing, thickness) {
                active += 1;
            }
            if layers >= 6 && dark > T[5] && is_line(xf * 0.5 - yf, spacing, thickness) {
                active += 1;
            }
            let ink = active as f32 / layers as f32;
            let value = (lum * (1.0 - ink * 0.94)).min(lum + 0.06).clamp(0.0, 1.0);
            let b = to_byte(value * 255.0);
            *out = [b, b, b, c[3]];
        }
    })
}

fn crystal_prism(s: &RgbaImage, v: &Values) -> RgbaImage {
    const SEED: i32 = 4771;
    let facet = v.int("facetSize").clamp(6, 96);
    let refraction = v.f32("refraction").clamp(0.0, 30.0);
    let dispersion = v.f32("dispersion").clamp(0.0, 20.0);
    let sparkle = v.f32("sparkle").clamp(0.0, 100.0) / 100.0;
    if refraction <= 0.0 && dispersion <= 0.0 && sparkle <= 0.0 {
        return s.clone();
    }
    let px = pixels(s);
    let (w, h) = (s.width() as usize, s.height() as usize);
    let src = Src { px: &px, w, h };
    let ff = facet as f32;
    let blend_strength = 0.58 + 0.25 * (refraction / 30.0);
    par_rows(w, h, |y, row| {
        let yi = y as i32;
        for (x, out) in row.iter_mut().enumerate() {
            let xi = x as i32;
            let (cx, cy) = (xi / facet, yi / facet);
            let h0 = hash01(cx, cy, SEED);
            let h1 = hash01(cx, cy, SEED ^ 149);
            let h2 = hash01(cx, cy, SEED ^ 313);
            let h3 = hash01(cx, cy, SEED ^ 341);
            let center_x = (cx as f32 + 0.20 + 0.60 * h0) * ff;
            let center_y = (cy as f32 + 0.20 + 0.60 * h1) * ff;
            let dx = x as f32 - center_x;
            let dy = y as f32 - center_y;
            let dist = (dx * dx + dy * dy).sqrt();
            let radial = 1.0 - clamp01(dist / (ff * 0.85));
            let angle = h2 * std::f32::consts::TAU;
            let (dir_x, dir_y) = (angle.cos(), angle.sin());
            let mag = refraction * (0.30 + 0.70 * radial);
            let sx = x as f32 + dir_x * mag;
            let sy = y as f32 + dir_y * mag;
            let disp = dispersion * (0.25 + 0.75 * radial);
            let c_r = src.bilinear(sx + dir_y * disp, sy - dir_x * disp);
            let c_g = src.bilinear(sx, sy);
            let c_b = src.bilinear(sx - dir_y * disp, sy + dir_x * disp);
            let shade = 0.88 + (h3 - 0.5) * 0.30;
            let mut pr = c_r[0] as f32 / 255.0 * shade;
            let mut pg = c_g[1] as f32 / 255.0 * shade;
            let mut pb = c_b[2] as f32 / 255.0 * shade;
            let fx = (xi % facet) as f32 / ff;
            let fy = (yi % facet) as f32 / ff;
            let border = fx.min(1.0 - fx).min(fy.min(1.0 - fy));
            let edge = 1.0 - smooth_step(0.04, 0.28, border);
            let mask = edge * edge * sparkle;
            pr += mask * 0.32;
            pg += mask * 0.34;
            pb += mask * 0.38;
            let o = px[y * w + x];
            let r = lerp(o[0] as f32 / 255.0, pr, blend_strength);
            let g = lerp(o[1] as f32 / 255.0, pg, blend_strength);
            let b = lerp(o[2] as f32 / 255.0, pb, blend_strength);
            *out = [to_byte(r * 255.0), to_byte(g * 255.0), to_byte(b * 255.0), o[3]];
        }
    })
}

fn crystalize_shards(s: &RgbaImage, v: &Values) -> RgbaImage {
    const SEED: i32 = 4242;
    let cell = v.int("shardSize").clamp(6, 80) as f32;
    let inv = 1.0 / cell;
    let jitter = v.f32("jitter").clamp(0.0, 100.0) / 100.0;
    let edge_strength = v.f32("edgeStrength").clamp(0.0, 100.0) / 100.0;
    let shine = v.f32("shine").clamp(0.0, 100.0) / 100.0;
    let px = pixels(s);
    let (w, h) = (s.width() as usize, s.height() as usize);
    let src = Src { px: &px, w, h };
    par_rows(w, h, |y, row| {
        let yf = y as f32;
        for (x, out) in row.iter_mut().enumerate() {
            let xf = x as f32;
            let cx = (xf * inv).floor() as i32;
            let cy = (yf * inv).floor() as i32;
            let (mut nearest_d, mut second_d) = (f32::MAX, f32::MAX);
            let (mut nsx, mut nsy) = (xf, yf);
            let (mut ncx, mut ncy) = (cx, cy);
            for oy in -1..=1 {
                for ox in -1..=1 {
                    let (gx, gy) = (cx + ox, cy + oy);
                    let jx = (hash01(gx, gy, SEED) * 2.0 - 1.0) * 0.45 * jitter;
                    let jy = (hash01(gx, gy, SEED ^ 911) * 2.0 - 1.0) * 0.45 * jitter;
                    let seed_x = (gx as f32 + 0.5 + jx) * cell;
                    let seed_y = (gy as f32 + 0.5 + jy) * cell;
                    let (dx, dy) = (seed_x - xf, seed_y - yf);
                    let d = dx * dx + dy * dy;
                    if d < nearest_d {
                        second_d = nearest_d;
                        nearest_d = d;
                        nsx = seed_x;
                        nsy = seed_y;
                        ncx = gx;
                        ncy = gy;
                    } else if d < second_d {
                        second_d = d;
                    }
                }
            }
            let c = src.bilinear(nsx, nsy);
            let (mut r, mut g, mut b, a) = (c[0] as f32, c[1] as f32, c[2] as f32, c[3] as f32);
            let nearest = nearest_d.max(0.0).sqrt();
            let second = second_d.max(0.0).sqrt();
            let mut edge = 1.0 - smooth_step(0.0, cell * 0.12, second - nearest);
            edge *= edge_strength;
            let facet_noise = hash01(ncx, ncy, SEED ^ 1777);
            let center = 1.0 - (nearest / cell.max(1.0)).min(1.0);
            let shade = 1.0 + (facet_noise - 0.5) * 0.25 + center * shine * 0.45;
            r *= shade;
            g *= shade;
            b *= shade;
            if edge > 0.001 {
                let ed = edge * 0.78;
                r = lerp(r, r * 0.22, ed);
                g = lerp(g, g * 0.26, ed);
                b = lerp(b, b * 0.34, ed);
                let glint = edge * (0.20 + facet_noise * 0.25);
                r += 38.0 * glint;
                g += 52.0 * glint;
                b += 80.0 * glint;
            }
            *out = [to_byte(r), to_byte(g), to_byte(b), to_byte(a)];
        }
    })
}

fn cyanotype(s: &RgbaImage, v: &Values) -> RgbaImage {
    const SEED: i32 = 1842;
    let contrast = v.f32("contrast").clamp(50.0, 200.0) / 100.0;
    let paper_texture = v.f32("paper_texture").clamp(0.0, 100.0) / 100.0;
    let stain = v.f32("stain").clamp(0.0, 100.0) / 100.0;
    let grain = v.f32("grain").clamp(0.0, 100.0) / 100.0;
    let vignette = v.f32("vignette").clamp(0.0, 100.0) / 100.0;
    let (w, h) = (s.width() as usize, s.height() as usize);
    let cx = (w as f32 - 1.0) * 0.5;
    let cy = (h as f32 - 1.0) * 0.5;
    let max_dist = (cx * cx + cy * cy).sqrt().max(1.0);
    const PAPER: Px = [241, 236, 220, 255];
    const MID: Px = [87, 136, 170, 255];
    const DEEP: Px = [11, 45, 92, 255];
    let px = pixels(s);
    par_rows(w, h, |y, row| {
        let (yi, yf) = (y as i32, y as f32);
        for (x, out) in row.iter_mut().enumerate() {
            let (xi, xf) = (x as i32, x as f32);
            let c = px[y * w + x];
            let lum = apply_contrast(luminance(c) / 255.0, contrast);
            let ink = 1.0 - lum;
            let tone = if ink < 0.36 { lerp_color(PAPER, MID, ink / 0.36) } else { lerp_color(MID, DEEP, (ink - 0.36) / 0.64) };
            let paper_noise = (fractal_noise(xf * 0.022, yf * 0.022, 4, 2.1, 0.55, SEED) - 0.5) * paper_texture;
            let stain_noise = fractal_noise(xf * 0.006, yf * 0.006, 5, 2.0, 0.5, SEED ^ 901);
            let stain_mask = smooth_step(0.56, 0.92, stain_noise) * stain;
            let grain_noise = (hash01(xi, yi, SEED ^ 2111) * 2.0 - 1.0) * grain * 0.08;
            let radial = ((xf - cx).powf(2.0) + (yf - cy).powf(2.0)).sqrt() / max_dist;
            let vm = clamp01(1.0 - vignette * radial.powf(1.7) * 0.24);
            let r = clamp01((tone[0] as f32 / 255.0 + paper_noise * 0.08 + stain_mask * 0.06 + grain_noise) * vm);
            let g = clamp01((tone[1] as f32 / 255.0 + paper_noise * 0.10 + stain_mask * 0.08 + grain_noise) * vm);
            let b = clamp01((tone[2] as f32 / 255.0 + paper_noise * 0.14 + stain_mask * 0.10 + grain_noise) * vm);
            *out = [to_byte(r * 255.0), to_byte(g * 255.0), to_byte(b * 255.0), c[3]];
        }
    })
}
