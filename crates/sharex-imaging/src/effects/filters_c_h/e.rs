//! EdgeDetect to EtchedGlass.

use super::common::*;
use crate::effects::helpers::*;
use crate::effects::skia::*;
use crate::effects::{effect, params, EffectCategory::*, EffectDefinition, Param, Values};
use image::RgbaImage;
use tiny_skia::{LineCap, LineJoin, Stroke};

pub(super) fn definitions() -> Vec<EffectDefinition> {
    vec![
        effect("edge_detect", "Edge detect", "Detects visible edges in the image.", "app/inspect-window", Filters, params![], |s, _| {
            convolve_3x3(s, &[-1.0, -1.0, -1.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0], 1.0, 127.0, false)
        }),
        effect("emboss", "Emboss", "Applies an emboss effect.", "app/stamp", Filters, params![], |s, _| {
            convolve_3x3(s, &[-1.0, 0.0, -1.0, 0.0, 4.0, 0.0, -1.0, 0.0, -1.0], 1.0, 127.0, false)
        }),
        effect(
            "edge_feather",
            "Edge feather",
            "Softens the edges of non-transparent regions with a feathered alpha falloff.",
            "app/circle-dashed",
            Filters,
            params![Param::slider("radius", "Radius", 0.0, 100.0, 12.0)],
            edge_feather,
        ),
        effect(
            "embroidery",
            "Embroidery",
            "Simulates a cross-stitch embroidery pattern.",
            "app/stamp",
            Filters,
            params![
                Param::int_slider("stitch_size", "Stitch Size", 4, 40, 10),
                Param::int_slider("color_count", "Color Count", 2, 64, 16),
                Param::toggle("show_grid", "Show Grid", true),
                Param::color("fabric_color", "Fabric Color", [240, 235, 220, 255]),
            ],
            embroidery,
        ),
        effect(
            "engraving",
            "Engraving",
            "Simulates a line engraving effect like banknote illustrations.",
            "app/annotate",
            Filters,
            params![
                Param::slider("line_spacing", "Line Spacing", 2.0, 20.0, 5.0).ticks(0.5, false).format("{0:0.0}"),
                Param::slider("angle", "Angle", 0.0, 180.0, 45.0),
                Param::slider("line_width_max", "Max Line Width", 0.5, 8.0, 2.5).ticks(0.1, false).format("{0:0.0}"),
                Param::color("line_color", "Line Color", [20, 20, 40, 255]),
                Param::color("paper_color", "Paper Color", [245, 240, 230, 255]),
            ],
            engraving,
        ),
        effect(
            "etched_glass",
            "Etched glass",
            "Simulates an etched glass surface with frost, engraving, and refraction effects.",
            "image-effect/glass",
            Filters,
            params![
                Param::slider("frost", "Frost", 0.0, 100.0, 48.0),
                Param::slider("engrave", "Engrave", 0.0, 100.0, 68.0),
                Param::slider("refraction", "Refraction", 0.0, 100.0, 18.0),
                Param::slider("highlight", "Highlight", 0.0, 100.0, 42.0),
                Param::slider("background_fade", "Background fade", 0.0, 100.0, 38.0),
            ],
            etched_glass,
        ),
//DEFS
    ]
}

fn edge_feather(s: &RgbaImage, v: &Values) -> RgbaImage {
    let radius = v.f32("radius").clamp(0.0, 100.0);
    if radius <= 0.01 {
        return s.clone();
    }
    let (w, h) = (s.width() as usize, s.height() as usize);
    let px = pixels(s);
    // The mask is opaque where alpha is over 16; outside the image is transparent, so the padded blur of the C#
    // code is a plain blur.
    let mut mask: Vec<u8> = px.iter().map(|c| if c[3] > 16 { 255 } else { 0 }).collect();
    let sigma = (radius / 3.0).max(0.001);
    blur_alpha(&mut mask, w, h, sigma, sigma);
    let out: Vec<Px> = px
        .iter()
        .zip(&mask)
        .map(|(c, &m)| [c[0], c[1], c[2], to_byte(c[3] as f32 * (m as f32 / 255.0))])
        .collect();
    from_pixels(w as u32, h as u32, out)
}

fn embroidery_quantize(value: u8, levels: i32) -> u8 {
    let step = 255.0 / (levels - 1) as f32;
    let q = round_half_even(value as f32 / step) as i32;
    (round_half_even(q as f32 * step) as i32).clamp(0, 255) as u8
}

fn embroidery(s: &RgbaImage, v: &Values) -> RgbaImage {
    let (w, h) = (s.width() as usize, s.height() as usize);
    let size = v.int("stitch_size").clamp(2, 100) as usize;
    let colors = v.int("color_count").clamp(2, 256);
    let px = pixels(s);
    let levels = 2.max((colors as f32).powf(1.0 / 3.0).ceil() as i32);
    let fabric = v.color("fabric_color");
    let mut pm = filled_pixmap(w as u32, h as u32, fabric);
    let (cols, rows) = (w.div_ceil(size), h.div_ceil(size));
    let stroke_w = (size as f32 * 0.15).max(1.0);
    let stroke = Stroke { width: stroke_w, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() };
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
            let q = |sum: i64| embroidery_quantize((sum / count) as u8, levels);
            let color = paint([q(sr), q(sg), q(sb), 255]);
            let margin = size as f32 * 0.1;
            let (sx, sy) = (x0 as f32 + margin, y0 as f32 + margin);
            let (ex, ey) = (x1 as f32 - margin, y1 as f32 - margin);
            draw_line(&mut pm, sx, sy, ex, ey, &stroke, &color);
            draw_line(&mut pm, sx, ey, ex, sy, &stroke, &color);
        }
    }
    if v.bool("show_grid") {
        let c = |v: u8| (v as i32 - 30).clamp(0, 255) as u8;
        let mut grid = paint([c(fabric[0]), c(fabric[1]), c(fabric[2]), 80]);
        grid.anti_alias = false;
        let line = Stroke { width: 1.0, ..Default::default() };
        let (wf, hf) = (w as f32, h as f32);
        for gx in 0..=cols {
            let x = (gx * size).min(w - 1) as f32;
            draw_line(&mut pm, x, 0.0, x, hf, &line, &grid);
        }
        for gy in 0..=rows {
            let y = (gy * size).min(h - 1) as f32;
            draw_line(&mut pm, 0.0, y, wf, y, &line, &grid);
        }
    }
    from_pixmap(&pm)
}

fn engraving(s: &RgbaImage, v: &Values) -> RgbaImage {
    let (w, h) = (s.width() as usize, s.height() as usize);
    let spacing = v.f32("line_spacing").clamp(1.0, 50.0);
    let max_width = v.f32("line_width_max").clamp(0.1, 20.0);
    let angle = v.f32("angle") * std::f32::consts::PI / 180.0;
    let lum: Vec<f32> = pixels(s).iter().map(|c| (0.299 * c[0] as f32 + 0.587 * c[1] as f32 + 0.114 * c[2] as f32) / 255.0).collect();
    let mut pm = filled_pixmap(w as u32, h as u32, v.color("paper_color"));
    let (cos_a, sin_a) = (angle.cos(), angle.sin());
    let (wi, hi) = (w as i32, h as i32);
    let diagonal = (wi.wrapping_mul(wi).wrapping_add(hi.wrapping_mul(hi)) as f32).sqrt();
    let line_count = (diagonal / spacing).ceil() as i32 + 1;
    let line_paint = paint(v.color("line_color"));
    let (cx, cy) = (w as f32 * 0.5, h as f32 * 0.5);
    for i in -line_count..=line_count {
        let offset = i as f32 * spacing;
        let bx = cx + cos_a * offset;
        let by = cy + sin_a * offset;
        let x0 = bx - sin_a * diagonal;
        let y0 = by + cos_a * diagonal;
        let x1 = bx + sin_a * diagonal;
        let y1 = by - cos_a * diagonal;
        let steps = (diagonal * 2.0 / spacing) as i32 + 1;
        let (mut prev_x, mut prev_y) = (x0, y0);
        for st in 1..=steps {
            let t = st as f32 / steps as f32;
            let px = x0 + (x1 - x0) * t;
            let py = y0 + (y1 - y0) * t;
            let (sx, sy) = (round_half_even(px) as i32, round_half_even(py) as i32);
            if sx >= 0 && sx < wi && sy >= 0 && sy < hi {
                let width = (1.0 - lum[sy as usize * w + sx as usize]) * max_width;
                if width > 0.05 {
                    let stroke = Stroke { width, line_cap: LineCap::Round, ..Default::default() };
                    draw_line(&mut pm, prev_x, prev_y, px, py, &stroke, &line_paint);
                }
            }
            prev_x = px;
            prev_y = py;
        }
    }
    from_pixmap(&pm)
}

fn etched_glass(s: &RgbaImage, v: &Values) -> RgbaImage {
    let frost = v.f32("frost").clamp(0.0, 100.0) / 100.0;
    let engrave = v.f32("engrave").clamp(0.0, 100.0) / 100.0;
    let refraction = v.f32("refraction").clamp(0.0, 100.0) / 100.0;
    let highlight = v.f32("highlight").clamp(0.0, 100.0) / 100.0;
    let fade = v.f32("background_fade").clamp(0.0, 100.0) / 100.0;
    let (w, h) = (s.width() as usize, s.height() as usize);
    let px = pixels(s);
    let src = Src { px: &px, w, h };
    let refraction_px = 0.6 + refraction * 5.4;
    par_rows(w, h, |y, row| {
        let yi = y as i32;
        let (top, bottom) = (y.saturating_sub(2), (y + 2).min(h - 1));
        let (top1, bottom1) = (y.saturating_sub(1), (y + 1).min(h - 1));
        for (x, out) in row.iter_mut().enumerate() {
            let xi = x as i32;
            let c = px[y * w + x];
            let nx = (hash01(xi / 3, yi / 3, 2011) * 2.0 - 1.0) * refraction_px;
            let ny = (hash01(xi / 3, yi / 3, 3001) * 2.0 - 1.0) * refraction_px;
            let refracted = src.bilinear(x as f32 + nx, y as f32 + ny);
            // SampleBlurred: the pixel and the ones two away on each side, averaged.
            let (left, right) = (x.saturating_sub(2), (x + 2).min(w - 1));
            let taps = [c, px[y * w + left], px[y * w + right], px[top * w + x], px[bottom * w + x]];
            let avg = |i: usize| to_byte(taps.iter().map(|t| t[i] as f32).fold(0.0, |a, b| a + b) / 5.0);
            let blurred = [avg(0), avg(1), avg(2)];
            let lum = luminance(refracted) / 255.0;
            // SampleEdge.
            let (left1, right1) = (x.saturating_sub(1), (x + 1).min(w - 1));
            let l = |p: Px| luminance(p) / 255.0;
            let edge = clamp01(
                ((l(px[y * w + right1]) - l(px[y * w + left1])).abs() + (l(px[bottom1 * w + x]) - l(px[top1 * w + x])).abs()) * 1.25,
            );
            let base_r = lerp(c[0] as f32 / 255.0, blurred[0] as f32 / 255.0, fade * 0.72);
            let base_g = lerp(c[1] as f32 / 255.0, blurred[1] as f32 / 255.0, fade * 0.72);
            let base_b = lerp(c[2] as f32 / 255.0, blurred[2] as f32 / 255.0, fade * 0.72);
            let gray = lum * 0.88 + 0.07;
            let mut r = lerp(base_r, gray + 0.07, frost * 0.58);
            let mut g = lerp(base_g, gray + 0.08, frost * 0.60);
            let mut b = lerp(base_b, gray + 0.10, frost * 0.64);
            let engraving = edge * engrave;
            r *= 1.0 - engraving * 0.36;
            g *= 1.0 - engraving * 0.38;
            b *= 1.0 - engraving * 0.40;
            let spec = edge * highlight;
            r = lerp(r, 1.0, spec * 0.16);
            g = lerp(g, 1.0, spec * 0.18);
            b = lerp(b, 1.0, spec * 0.22);
            *out = [to_byte(r * 255.0), to_byte(g * 255.0), to_byte(b * 255.0), c[3]];
        }
    })
}

//FNS
