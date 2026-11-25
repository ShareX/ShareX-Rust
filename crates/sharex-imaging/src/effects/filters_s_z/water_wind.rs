//! Watercolor / Kuwahara, Wave edge, Wet plate collodion, Wind streaks.

use super::prelude::*;
use tiny_skia::{FillRule, FilterQuality, Paint, PathBuilder, Pattern, Pixmap, SpreadMode, Transform};

pub(super) fn definitions() -> Vec<EffectDefinition> {
    vec![
        effect(
            "watercolor_kuwahara",
            "Watercolor / Kuwahara",
            "Applies a Kuwahara filter for a watercolor painting effect.",
            "image-effect/paint-brush",
            Filters,
            params![
                Param::int_slider("radius", "Radius", 2, 10, 4),
                Param::slider("saturation_boost", "Saturation boost", 0.0, 100.0, 20.0),
                Param::slider("detail_blend", "Detail blend", 0.0, 100.0, 18.0),
            ],
            watercolor_kuwahara,
        ),
        effect(
            "wave_edge",
            "Wave edge",
            "Adds a wavy edge to the image.",
            "image-effect/waves",
            Filters,
            params![
                Param::int_slider("depth", "Depth", 1, 100, 15).ticks(1.0, false),
                Param::int_slider("range", "Range", 1, 100, 20).ticks(1.0, false),
                Param::toggle("top", "Top", true),
                Param::toggle("right", "Right", true),
                Param::toggle("bottom", "Bottom", true),
                Param::toggle("left", "Left", true),
            ],
            wave_edge,
        ),
        effect(
            "wet_plate_collodion",
            "Wet plate collodion",
            "Simulates the wet plate collodion photographic process with stains and silvering.",
            "app/film",
            Filters,
            params![
                Param::slider("contrast", "Contrast", 50.0, 200.0, 132.0),
                Param::slider("plate_stains", "Plate stains", 0.0, 100.0, 34.0),
                Param::slider("scratches", "Scratches", 0.0, 100.0, 24.0),
                Param::slider("silvering", "Silvering", 0.0, 100.0, 36.0),
                Param::slider("vignette", "Vignette", 0.0, 100.0, 58.0),
            ],
            wet_plate_collodion,
        ),
        effect(
            "wind_streaks",
            "Wind streaks",
            "Adds directional wind streak trails to bright areas.",
            "image-effect/wind",
            Filters,
            params![
                Param::int_slider("length", "Streak length", 5, 100, 30),
                Param::int_slider("threshold", "Brightness threshold", 100, 254, 200),
                Param::slider("opacity", "Opacity", 0.0, 100.0, 40.0),
                Param::choice("direction", "Direction", &["Left", "Right"], 1),
            ],
            wind_streaks,
        ),
    ]
}

// ---------------------------------------------------------------------------------------------------------------------
// Watercolor / Kuwahara
//
// The C# code keeps five double integral images of the whole picture (40 bytes a pixel, 1.3 GB at 8K x 4K). This
// port builds them per band of rows, in exact integers: luminance is kept as 2126 R + 7152 G + 722 B (the C# value
// times 2 550 000, which leaves every comparison of variances the same) and variances are compared as exact
// fractions. Only quadrants whose variances the C# doubles round to a tie can come out differently.

const KUWAHARA_BAND: usize = 32;

struct Integral {
    stride: usize,
    top: usize,
    rgb: Vec<[i64; 3]>,
    l: Vec<i64>,
    l2: Vec<i128>,
}

impl Integral {
    /// The integral of source rows `top..bottom`.
    fn new(s: &Src, top: usize, bottom: usize) -> Self {
        let stride = s.w + 1;
        let rows = bottom - top;
        let mut rgb = vec![[0i64; 3]; stride * (rows + 1)];
        let mut l = vec![0i64; stride * (rows + 1)];
        let mut l2 = vec![0i128; stride * (rows + 1)];
        for ry in 1..=rows {
            let src_row = (top + ry - 1) * s.w;
            let (mut sr, mut sg, mut sb, mut sl, mut sl2) = (0i64, 0i64, 0i64, 0i64, 0i128);
            for x in 1..=s.w {
                let c = skia_px(s.px[src_row + x - 1]);
                let lum = 2126 * c[0] as i64 + 7152 * c[1] as i64 + 722 * c[2] as i64;
                sr += c[0] as i64;
                sg += c[1] as i64;
                sb += c[2] as i64;
                sl += lum;
                sl2 += (lum * lum) as i128;
                let (i, p) = (ry * stride + x, (ry - 1) * stride + x);
                rgb[i] = [rgb[p][0] + sr, rgb[p][1] + sg, rgb[p][2] + sb];
                l[i] = l[p] + sl;
                l2[i] = l2[p] + sl2;
            }
        }
        Self { stride, top, rgb, l, l2 }
    }

    /// The sums over columns `x0..x1` of source rows `y0..y1`.
    fn rect(&self, x0: usize, y0: usize, x1: usize, y1: usize) -> ([i64; 3], i64, i128) {
        let (y0, y1) = (y0 - self.top, y1 - self.top);
        let (a, b, c, d) = (y0 * self.stride + x0, y0 * self.stride + x1, y1 * self.stride + x0, y1 * self.stride + x1);
        let rgb = std::array::from_fn(|k| self.rgb[d][k] - self.rgb[b][k] - self.rgb[c][k] + self.rgb[a][k]);
        (rgb, self.l[d] - self.l[b] - self.l[c] + self.l[a], self.l2[d] - self.l2[b] - self.l2[c] + self.l2[a])
    }
}

fn watercolor_kuwahara(source: &RgbaImage, v: &Values) -> RgbaImage {
    let radius = v.int("radius").clamp(2, 10) as i64;
    let saturation = v.f32("saturation_boost").clamp(0.0, 100.0) / 100.0;
    let detail = v.f32("detail_blend").clamp(0.0, 100.0) / 100.0;
    let s = Src::new(source);
    let (w, h) = (s.w as i64, s.h as i64);
    par_bands(s.w, s.h, KUWAHARA_BAND, |y0, rows| {
        let y1 = y0 + rows.len() / s.w;
        let top = (y0 as i64 - radius).max(0) as usize;
        let bottom = (y1 as i64 + radius).min(h) as usize;
        let integral = Integral::new(&s, top, bottom);
        for (i, out) in rows.iter_mut().enumerate() {
            let (x, y) = ((i % s.w) as i64, (y0 + i / s.w) as i64);
            let quadrants = [
                (x - radius, y - radius, x + 1, y + 1),
                (x, y - radius, x + radius + 1, y + 1),
                (x - radius, y, x + 1, y + radius + 1),
                (x, y, x + radius + 1, y + radius + 1),
            ];
            // The best quadrant: its sums, its count and its variance times count squared.
            let mut best: Option<([i64; 3], i64, i128)> = None;
            for (qx0, qy0, qx1, qy1) in quadrants {
                let (left, right) = (qx0.clamp(0, w), qx1.clamp(0, w));
                let (qtop, qbottom) = (qy0.clamp(0, h), qy1.clamp(0, h));
                if right <= left || qbottom <= qtop {
                    continue;
                }
                let n = (right - left) * (qbottom - qtop);
                let (rgb, sl, sl2) = integral.rect(left as usize, qtop as usize, right as usize, qbottom as usize);
                let var = sl2 * n as i128 - sl as i128 * sl as i128;
                let better = match best {
                    None => true,
                    Some((_, bn, bvar)) => var * (bn as i128 * bn as i128) < bvar * (n as i128 * n as i128),
                };
                if better {
                    best = Some((rgb, n, var));
                }
            }
            let (rgb, n, _) = best.expect("the pixel's own quadrant is never empty");
            let inv = 1.0 / n as f64;
            let src = px_at(&s, x as usize, y as usize);
            let mut c = [to_byte((rgb[0] as f64 * inv) as f32), to_byte((rgb[1] as f64 * inv) as f32), to_byte((rgb[2] as f64 * inv) as f32), src[3]];
            if saturation > 0.0 {
                let (r, g, b) = (c[0] as f32, c[1] as f32, c[2] as f32);
                let gray = (r + g + b) / 3.0;
                let f = 1.0 + saturation;
                c = [to_byte(gray + (r - gray) * f), to_byte(gray + (g - gray) * f), to_byte(gray + (b - gray) * f), c[3]];
            }
            if detail > 0.0 {
                c = blend(c, src, detail * 0.55);
            }
            *out = c;
        }
    })
}

// ---------------------------------------------------------------------------------------------------------------------
// Wave edge

fn wave(t: i32, max: i32, depth: i32) -> f32 {
    ((1.0 - (t as f64 * std::f64::consts::PI / max as f64).cos()) * depth as f64 / 2.0) as f32
}

fn wave_edge(source: &RgbaImage, v: &Values) -> RgbaImage {
    let (depth, range) = (v.int("depth"), v.int("range"));
    let (top, right, bottom, left) = (v.bool("top"), v.bool("right"), v.bool("bottom"), v.bool("left"));
    if depth < 1 || range < 1 || (!top && !right && !bottom && !left) {
        return source.clone();
    }
    let (w, h) = (source.width() as i32, source.height() as i32);
    let h_waves = (((w / range + 1) / 2) * 2).max(2) - 1;
    let v_waves = (((h / range + 1) / 2) * 2).max(2) - 1;
    let h_range = w / h_waves;
    let v_range = h / v_waves;
    let step = (range / depth).max(1).min(10) as usize;
    let mut points: Vec<(f32, f32)> = Vec::new();
    if top {
        let start = if left { depth } else { 0 };
        let end = if right { w - depth } else { w };
        for x in (start..end).step_by(step) {
            points.push((x as f32, wave(x, h_range, depth)));
        }
        points.push((end as f32, wave(end, h_range, depth)));
    } else {
        points.push((0.0, 0.0));
    }
    if right {
        let start = if top { depth } else { 0 };
        let end = if bottom { h - depth } else { h };
        for y in (start..end).step_by(step) {
            points.push(((w - depth) as f32 + wave(y, v_range, depth), y as f32));
        }
        points.push(((w - depth) as f32 + wave(end, v_range, depth), end as f32));
    } else {
        let last = points[points.len() - 1];
        points.push((w as f32, last.1));
    }
    if bottom {
        let start = if right { w - depth } else { w };
        let end = if left { depth } else { 0 };
        let mut x = start;
        while x >= end {
            points.push((x as f32, (h - depth) as f32 + wave(x, h_range, depth)));
            x -= step as i32;
        }
        points.push((end as f32, (h - depth) as f32 + wave(end, h_range, depth)));
    } else {
        let last = points[points.len() - 1];
        points.push((last.0, h as f32));
    }
    if left {
        let start = if bottom { h - depth } else { h };
        let end = if top { depth } else { 0 };
        let mut y = start;
        while y >= end {
            points.push((wave(y, v_range, depth), y as f32));
            y -= step as i32;
        }
        points.push((wave(end, v_range, depth), end as f32));
    } else {
        let last = points[points.len() - 1];
        points.push((0.0, last.1));
    }
    if !top {
        let last = points[points.len() - 1];
        points[0] = (last.0, 0.0);
    }
    if points.len() <= 2 {
        return source.clone();
    }
    let mut canvas = Pixmap::new(w as u32, h as u32).expect("non-empty size");
    let mut pb = PathBuilder::new();
    pb.move_to(points[0].0, points[0].1);
    for p in &points[1..] {
        pb.line_to(p.0, p.1);
    }
    pb.close();
    if let Some(path) = pb.finish() {
        let src = to_pixmap(source);
        let shader = Pattern::new(src.as_ref(), SpreadMode::Pad, FilterQuality::Nearest, 1.0, Transform::identity());
        let paint = Paint { shader, anti_alias: true, ..Default::default() };
        canvas.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
    }
    from_pixmap(&canvas)
}

// ---------------------------------------------------------------------------------------------------------------------
// Wet plate collodion

const PLATE_SEED: i32 = 1855;

fn wet_plate_collodion(source: &RgbaImage, v: &Values) -> RgbaImage {
    let contrast = v.f32("contrast").clamp(50.0, 200.0) / 100.0;
    let stains = v.f32("plate_stains").clamp(0.0, 100.0) / 100.0;
    let scratches = v.f32("scratches").clamp(0.0, 100.0) / 100.0;
    let silvering = v.f32("silvering").clamp(0.0, 100.0) / 100.0;
    let vignette = v.f32("vignette").clamp(0.0, 100.0) / 100.0;
    let s = Src::new(source);
    let (w, h) = (s.w as i32, s.h as i32);
    let cx = (w - 1) as f32 * 0.5;
    let cy = (h - 1) as f32 * 0.5;
    let max_dist = (cx * cx + cy * cy).sqrt().max(1.0);
    let shadow: Px = [20, 16, 18, 255];
    let highlight: Px = [220, 213, 202, 255];
    let edge_scale = (w.min(h) as f32 * 0.16).max(1.0);
    par_rows(s.w, s.h, |y, row| {
        let yi = y as i32;
        let fy = y as f32;
        for (x, out) in row.iter_mut().enumerate() {
            let xi = x as i32;
            let fx = x as f32;
            let src = px_at(&s, x, y);
            let lum = apply_contrast(luminance01(src), contrast);
            let tone = blend(shadow, highlight, lum.powf(0.88));
            let chem = fractal_noise(fx * 0.008, fy * 0.008, 5, 2.05, 0.52, PLATE_SEED);
            let streak = fractal_noise(fx * 0.024, fy * 0.0026, 4, 2.2, 0.48, PLATE_SEED ^ 337);
            let mut stain = smooth_step(0.54, 0.92, chem) * stains;
            stain += (streak - 0.72).max(0.0) * stains * 0.45;
            let edge_distance = xi.min(w - 1 - xi).min(yi.min(h - 1 - yi)) as f32;
            let edge01 = 1.0 - (edge_distance / edge_scale).clamp(0.0, 1.0);
            let silver = silvering * edge01 * lum.max(0.02).powf(0.55);
            let radial = ((fx - cx).powf(2.0) + (fy - cy).powf(2.0)).sqrt() / max_dist;
            let vig = clamp01(1.0 - vignette * radial.powf(1.95) * 0.78);
            let mut scratch = 0.0;
            if hash01(xi / 3, yi, PLATE_SEED ^ 173) > 0.9975 {
                scratch += scratches * 0.55;
            }
            if hash01(xi, yi / 5, PLATE_SEED ^ 811) > 0.9984 {
                scratch += scratches * 0.35;
            }
            let mut r = tone[0] as f32 / 255.0;
            let mut g = tone[1] as f32 / 255.0;
            let mut b = tone[2] as f32 / 255.0;
            r = lerp(r, 0.88, silver * 0.34);
            g = lerp(g, 0.84, silver * 0.30);
            b = lerp(b, 0.92, silver * 0.38);
            r = clamp01((r - stain * 0.10 + scratch) * vig);
            g = clamp01((g - stain * 0.08 + scratch) * vig);
            b = clamp01((b - stain * 0.06 + scratch) * vig);
            *out = [to_byte(r * 255.0), to_byte(g * 255.0), to_byte(b * 255.0), src[3]];
        }
    })
}

// ---------------------------------------------------------------------------------------------------------------------
// Wind streaks

fn wind_streaks(source: &RgbaImage, v: &Values) -> RgbaImage {
    let len = v.int("length").max(1);
    let threshold = v.int("threshold");
    let alpha = (v.f32("opacity") / 100.0).clamp(0.0, 1.0);
    let dir: i32 = if v.choice("direction") == 1 { 1 } else { -1 };
    let s = Src::new(source);
    let w = s.w as i32;
    par_rows(s.w, s.h, |y, row| {
        let src = &s.px[y * s.w..(y + 1) * s.w];
        for (d, c) in row.iter_mut().zip(src) {
            *d = skia_px(*c);
        }
        for x in 0..w {
            let c = skia_px(src[x as usize]);
            let lum = 0.2126 * c[0] as f32 + 0.7152 * c[1] as f32 + 0.0722 * c[2] as f32;
            if lum < threshold as f32 {
                continue;
            }
            let streak = alpha * ((lum - threshold as f32) / (255.0 - threshold as f32));
            for step in 1..=len {
                let tx = x + step * dir;
                if tx < 0 || tx >= w {
                    break;
                }
                let blend = streak * (1.0 - step as f32 / len as f32);
                let e = row[tx as usize];
                let f = |i: usize| (e[i] as f32 + (c[i] as f32 - e[i] as f32) * blend) as u8;
                row[tx as usize] = [f(0), f(1), f(2), e[3]];
            }
        }
    })
}
