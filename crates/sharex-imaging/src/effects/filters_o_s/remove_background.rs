//! `RemoveBackgroundImageEffect`: border-connected background colors made transparent. The image is analysed at
//! 256 pixels at most, the background found by a flood fill from the border, and the mask scaled back up and feathered.

use super::super::helpers::*;
use super::super::skia::*;
use super::super::Values;
use image::RgbaImage;

const TRANSPARENT_ALPHA_THRESHOLD: u8 = 20;
const MAX_PROCESS_DIMENSION: f32 = 256.0;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Feature {
    luma: f32,
    blue_difference: f32,
    red_difference: f32,
    saturation: f32,
}

impl Feature {
    fn from_color(c: Px) -> Self {
        let (r, g, b) = (c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0);
        let luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        Self {
            luma,
            blue_difference: (b - luma) * 1.15,
            red_difference: (r - luma) * 1.15,
            saturation: r.max(g.max(b)) - r.min(g.min(b)),
        }
    }

    fn distance_squared(self, o: Self) -> f32 {
        let l = self.luma - o.luma;
        let b = self.blue_difference - o.blue_difference;
        let r = self.red_difference - o.red_difference;
        let s = self.saturation - o.saturation;
        l * l * 0.52 + b * b * 0.94 + r * r * 0.94 + s * s * 0.35
    }
}

fn nearest_index(f: Feature, prototypes: &[Feature]) -> usize {
    let (mut index, mut nearest) = (0, f32::MAX);
    for (i, p) in prototypes.iter().enumerate() {
        let d = f.distance_squared(*p);
        if d < nearest {
            nearest = d;
            index = i;
        }
    }
    index
}

fn nearest_distance(f: Feature, prototypes: &[Feature]) -> f32 {
    if prototypes.is_empty() {
        return 1.0;
    }
    let mut nearest = f32::MAX;
    for p in prototypes {
        let d = f.distance_squared(*p);
        if d < nearest {
            nearest = d;
        }
    }
    nearest.sqrt()
}

pub(super) fn remove_background(source: &RgbaImage, v: &Values) -> RgbaImage {
    let (width, height) = (source.width() as usize, source.height() as usize);
    let sensitivity = v.f32("sensitivity").clamp(0.0, 100.0) / 100.0;
    let center_protection = v.f32("center_protection").clamp(0.0, 100.0) / 100.0;
    let feather_radius = v.f32("edge_feather").clamp(0.0, 24.0);
    let source_px = Src::new(source).px;
    if !source_px.iter().any(|p| p[3] > TRANSPARENT_ALPHA_THRESHOLD) {
        return source.clone();
    }

    let process_scale = (MAX_PROCESS_DIMENSION / width.max(height) as f32).min(1.0);
    let pw = (round_half_even(width as f32 * process_scale) as usize).max(1);
    let ph = (round_half_even(height as f32 * process_scale) as usize).max(1);
    let premul = premultiplied(source_px);
    let working: Vec<Px> = if process_scale < 0.999 {
        resize_catmull_rom(&premul, width, height, pw, ph).into_iter().map(unpremultiply).collect()
    } else {
        source_px.iter().map(|&c| skia_px(c)).collect()
    };
    let count = pw * ph;

    let mut features = Vec::with_capacity(count);
    let mut luma = Vec::with_capacity(count);
    let mut alpha = Vec::with_capacity(count);
    let mut border_samples = Vec::new();
    let mut center_candidates = Vec::new();
    let border_band = (round_half_even(pw.min(ph) as f32 * 0.08) as i32).clamp(1, 24);
    let center_inset_x = (round_half_even(pw as f32 * 0.22) as i32).clamp(border_band, border_band.max(pw as i32 / 2));
    let center_inset_y = (round_half_even(ph as f32 * 0.18) as i32).clamp(border_band, border_band.max(ph as i32 / 2));
    let (center_left, center_top) = (center_inset_x, center_inset_y);
    let center_right = center_left.max(pw as i32 - center_inset_x - 1);
    let center_bottom = center_top.max(ph as i32 - center_inset_y - 1);
    for y in 0..ph as i32 {
        let is_border_row = y < border_band || y >= ph as i32 - border_band;
        let is_center_row = y >= center_top && y <= center_bottom;
        for x in 0..pw as i32 {
            let color = working[y as usize * pw + x as usize];
            alpha.push(color[3]);
            let feature = Feature::from_color(color);
            features.push(feature);
            luma.push(feature.luma);
            if color[3] <= TRANSPARENT_ALPHA_THRESHOLD {
                continue;
            }
            if is_border_row || x < border_band || x >= pw as i32 - border_band {
                border_samples.push(feature);
            }
            if is_center_row && x >= center_left && x <= center_right {
                center_candidates.push(feature);
            }
        }
    }
    if border_samples.len() < 12 {
        return source.clone();
    }

    let background_prototypes = build_prototypes(&border_samples, 4);
    let foreground_samples = select_foreground_samples(center_candidates, &background_prototypes);
    let foreground_prototypes = build_prototypes(&foreground_samples, 3);
    let background_scale = affinity_scale(&border_samples, &background_prototypes, 0.045);
    let foreground_scale = if foreground_prototypes.is_empty() { 0.08 } else { affinity_scale(&foreground_samples, &foreground_prototypes, 0.055) };

    let edge_magnitude = edge_magnitude(&luma, pw, ph);
    let mut likelihood = vec![0f32; count];
    let mut penalty = vec![0f32; count];
    for y in 0..ph {
        for x in 0..pw {
            let i = y * pw + x;
            if alpha[i] <= TRANSPARENT_ALPHA_THRESHOLD {
                likelihood[i] = 1.0;
                penalty[i] = 0.0;
                continue;
            }
            let f = features[i];
            let background_distance = nearest_distance(f, &background_prototypes);
            let foreground_distance =
                if foreground_prototypes.is_empty() { background_distance + 0.16 } else { nearest_distance(f, &foreground_prototypes) };
            let background_affinity = (-background_distance / background_scale).exp();
            let foreground_affinity = if foreground_prototypes.is_empty() { 0.16 } else { (-foreground_distance / foreground_scale).exp() };
            let l = background_affinity / (background_affinity + foreground_affinity + 0.0001);
            likelihood[i] = l;
            let center_weight = center_weight(x as f32, y as f32, pw as f32, ph as f32);
            let alpha_lift = 1.0 - alpha[i] as f32 / 255.0;
            let local = (1.0 - l) * 0.72 + edge_magnitude[i] * 0.18 + center_weight * center_protection * 0.22 - alpha_lift * 0.12;
            penalty[i] = local.max(0.0);
        }
    }

    let background = flood_background(&alpha, &likelihood, &edge_magnitude, &penalty, pw, ph, sensitivity);
    // CreateMaskBitmap stores (a, a, a, a) straight, which Skia keeps premultiplied: only the alpha matters.
    let small_mask: Vec<[u8; 4]> = background.iter().map(|&bg| if bg { [0; 4] } else { [255; 4] }).collect();
    let scaled: Vec<[u8; 4]> = if pw == width && ph == height { small_mask } else { resize_catmull_rom(&small_mask, pw, ph, width, height) };
    let mask: Vec<u8> = if feather_radius > 0.05 {
        // ApplyTransparentBlur: the mask padded with transparency by more than the blur reaches, blurred, cut back.
        let mut a: Vec<u8> = scaled.iter().map(|p| p[3]).collect();
        let sigma = (feather_radius / 3.0).max(0.001);
        blur_alpha(&mut a, width, height, sigma, sigma);
        a
    } else {
        scaled.iter().map(|p| p[3]).collect()
    };

    par_rows(width, height, |y, row| {
        for (x, d) in row.iter_mut().enumerate() {
            let i = y * width + x;
            let c = skia_px(source_px[i]);
            let mask_alpha = mask[i] as f32 / 255.0;
            *d = [c[0], c[1], c[2], to_byte(c[3] as f32 * mask_alpha)];
        }
    })
}

fn select_foreground_samples(candidates: Vec<Feature>, background_prototypes: &[Feature]) -> Vec<Feature> {
    if candidates.is_empty() || background_prototypes.is_empty() {
        return candidates;
    }
    let mut distances = Vec::with_capacity(candidates.len());
    let (mut sum, mut max) = (0f32, 0f32);
    for c in &candidates {
        let d = nearest_distance(*c, background_prototypes);
        distances.push(d);
        sum += d;
        if d > max {
            max = d;
        }
    }
    let average = sum / candidates.len().max(1) as f32;
    let cutoff = average + (max - average) * 0.18;
    let select = |cutoff: f32| -> Vec<Feature> { candidates.iter().zip(&distances).filter(|(_, d)| **d >= cutoff).map(|(c, _)| *c).collect() };
    let selected = select(cutoff);
    if selected.len() >= 16.max(candidates.len() / 8) {
        return selected;
    }
    let selected = select(average);
    if selected.len() >= 8 { selected } else { candidates }
}

fn build_prototypes(samples: &[Feature], max_count: usize) -> Vec<Feature> {
    if samples.is_empty() || max_count == 0 {
        return Vec::new();
    }
    let count = max_count.min(samples.len());
    let mut prototypes = vec![samples[0]; count];
    for i in 1..count {
        let (mut farthest_index, mut farthest_distance) = (0, -1f32);
        for (si, s) in samples.iter().enumerate() {
            let d = nearest_distance(*s, &prototypes[..i]);
            if d > farthest_distance {
                farthest_distance = d;
                farthest_index = si;
            }
        }
        prototypes[i] = samples[farthest_index];
    }
    for _ in 0..5 {
        let mut sums = vec![[0f32; 4]; count];
        let mut counts = vec![0u32; count];
        for s in samples {
            let n = nearest_index(*s, &prototypes);
            sums[n][0] += s.luma;
            sums[n][1] += s.blue_difference;
            sums[n][2] += s.red_difference;
            sums[n][3] += s.saturation;
            counts[n] += 1;
        }
        for p in 0..count {
            if counts[p] == 0 {
                prototypes[p] = samples[(p * samples.len()) / count];
                continue;
            }
            let inv = 1.0 / counts[p] as f32;
            prototypes[p] = Feature { luma: sums[p][0] * inv, blue_difference: sums[p][1] * inv, red_difference: sums[p][2] * inv, saturation: sums[p][3] * inv };
        }
    }
    prototypes
}

fn affinity_scale(samples: &[Feature], prototypes: &[Feature], fallback: f32) -> f32 {
    if samples.is_empty() || prototypes.is_empty() {
        return fallback;
    }
    let mut sum = 0f32;
    for s in samples {
        sum += nearest_distance(*s, prototypes);
    }
    let average = sum / samples.len() as f32;
    fallback.max(average * 2.8 + fallback * 0.4)
}

fn edge_magnitude(luma: &[f32], w: usize, h: usize) -> Vec<f32> {
    let mut edges = vec![0f32; luma.len()];
    for y in 0..h {
        let (y0, y2) = (y.saturating_sub(1), (y + 1).min(h - 1));
        for x in 0..w {
            let (x0, x2) = (x.saturating_sub(1), (x + 1).min(w - 1));
            let l = |xx: usize, yy: usize| luma[yy * w + xx];
            let (tl, tc, tr) = (l(x0, y0), l(x, y0), l(x2, y0));
            let (ml, mr) = (l(x0, y), l(x2, y));
            let (bl, bc, br) = (l(x0, y2), l(x, y2), l(x2, y2));
            let gx = (-tl + tr) + (-2.0 * ml + 2.0 * mr) + (-bl + br);
            let gy = (-tl - 2.0 * tc - tr) + (bl + 2.0 * bc + br);
            edges[y * w + x] = ((gx * gx + gy * gy).sqrt() / 1.35).clamp(0.0, 1.0);
        }
    }
    edges
}

fn flood_background(alpha: &[u8], likelihood: &[f32], edge: &[f32], penalty: &[f32], w: usize, h: usize, sensitivity: f32) -> Vec<bool> {
    let mut visited = vec![false; penalty.len()];
    let mut queue = std::collections::VecDeque::with_capacity(64.max(penalty.len() / 8));
    let base_threshold = 0.19 + sensitivity * 0.28;
    let seed_threshold = base_threshold + 0.04;
    let certainty_boost = 0.04 + sensitivity * 0.06;
    let try_seed =|i: usize, visited: &mut Vec<bool>, queue: &mut std::collections::VecDeque<usize>| {
        if visited[i] {
            return;
        }
        if alpha[i] <= TRANSPARENT_ALPHA_THRESHOLD || penalty[i] <= seed_threshold || likelihood[i] >= 0.82 {
            visited[i] = true;
            queue.push_back(i);
        }
    };
    for x in 0..w {
        try_seed(x, &mut visited, &mut queue);
        try_seed((h - 1) * w + x, &mut visited, &mut queue);
    }
    for y in 1..h.saturating_sub(1) {
        try_seed(y * w, &mut visited, &mut queue);
        try_seed(y * w + (w - 1), &mut visited, &mut queue);
    }
    while let Some(i) = queue.pop_front() {
        let (x, y) = ((i % w) as i64, (i / w) as i64);
        for oy in -1..=1i64 {
            let ny = y + oy;
            if ny < 0 || ny >= h as i64 {
                continue;
            }
            for ox in -1..=1i64 {
                if ox == 0 && oy == 0 {
                    continue;
                }
                let nx = x + ox;
                if nx < 0 || nx >= w as i64 {
                    continue;
                }
                let n = ny as usize * w + nx as usize;
                if visited[n] {
                    continue;
                }
                if alpha[n] <= TRANSPARENT_ALPHA_THRESHOLD {
                    visited[n] = true;
                    queue.push_back(n);
                    continue;
                }
                let local = base_threshold + (1.0 - edge[n]) * 0.05 + likelihood[n] * certainty_boost;
                if penalty[n] <= local {
                    visited[n] = true;
                    queue.push_back(n);
                }
            }
        }
    }
    visited
}

fn center_weight(x: f32, y: f32, w: f32, h: f32) -> f32 {
    let (cx, cy) = ((w - 1.0) * 0.5, (h - 1.0) * 0.5);
    let dx = (x - cx) / (w * 0.5).max(1.0);
    let dy = (y - cy) / (h * 0.5).max(1.0);
    1.0 - smooth_step(0.22, 1.0, (dx * dx + dy * dy).sqrt())
}

/// The straight pixels premultiplied, as Skia stores them.
fn premultiplied(px: &[Px]) -> Vec<[u8; 4]> {
    px.iter()
        .map(|&c| {
            let p = tiny_skia::ColorU8::from_rgba(c[0], c[1], c[2], c[3]).premultiply();
            [p.red(), p.green(), p.blue(), p.alpha()]
        })
        .collect()
}

/// A premultiplied pixel read back straight (`SKBitmap.Pixels`): each channel divided by alpha in float, rounded.
fn unpremultiply(p: [u8; 4]) -> Px {
    if p[3] == 0 {
        return TRANSPARENT;
    }
    let scale = 255.0 / p[3] as f32;
    let c = |v: u8| round_half_even((v as f32 * scale).min(255.0)) as u8;
    [c(p[0]), c(p[1]), c(p[2]), p[3]]
}

/// `ResizeBitmap`: `DrawImage` of a premultiplied image onto `dw` x `dh` with `SKCubicResampler.CatmullRom`. Each
/// destination pixel center maps back into the source, where Skia's bicubic stage weighs the 4 x 4 nearest pixels
/// (edges clamped), clamps the premultiplied result to its alpha and rounds.
fn resize_catmull_rom(src: &[[u8; 4]], sw: usize, sh: usize, dw: usize, dh: usize) -> Vec<[u8; 4]> {
    let (scale_x, scale_y) = (sw as f32 / dw as f32, sh as f32 / dh as f32);
    // Catmull-Rom (B = 0, C = 1/2) weights of the four taps around a sample whose fraction is `t`.
    let weights = |t: f32| -> [f32; 4] {
        let (t2, t3) = (t * t, t * t * t);
        [-0.5 * t3 + t2 - 0.5 * t, 1.5 * t3 - 2.5 * t2 + 1.0, -1.5 * t3 + 2.0 * t2 + 0.5 * t, 0.5 * t3 - 0.5 * t2]
    };
    let taps = |c: f32, len: usize| -> ([usize; 4], [f32; 4]) {
        let f = (c + 0.5) - (c + 0.5).floor();
        let base = (c - 1.5).floor() as i64;
        (std::array::from_fn(|k| (base + k as i64).clamp(0, len as i64 - 1) as usize), weights(f))
    };
    let columns: Vec<([usize; 4], [f32; 4])> = (0..dw).map(|x| taps((x as f32 + 0.5) * scale_x, sw)).collect();
    let img = par_rows(dw, dh, |y, row| {
        let (ys, wy) = taps((y as f32 + 0.5) * scale_y, sh);
        for (x, d) in row.iter_mut().enumerate() {
            let (xs, wx) = &columns[x];
            let mut acc = [0f32; 4];
            for (j, &sy) in ys.iter().enumerate() {
                let mut line = [0f32; 4];
                for (i, &sx) in xs.iter().enumerate() {
                    let p = src[sy * sw + sx];
                    for c in 0..4 {
                        line[c] += wx[i] * (p[c] as f32 / 255.0);
                    }
                }
                for c in 0..4 {
                    acc[c] += wy[j] * line[c];
                }
            }
            let a = acc[3].clamp(0.0, 1.0);
            let ch = |v: f32| round_half_even(v.clamp(0.0, a) * 255.0) as u8;
            *d = [ch(acc[0]), ch(acc[1]), ch(acc[2]), round_half_even(a * 255.0) as u8];
        }
    });
    Src::new(&img).px.to_vec()
}
