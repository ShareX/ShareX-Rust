//! Built-in palettes and colour reduction (`Core/Palettes.cs`). The palette files (`.gpl`, `.hex`, `.pal`, `.txt` and
//! images) come with the file part of PE-04.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::sync::LazyLock;

use crate::argb;
use crate::buffer::PixelBuffer;
use crate::dotnet::{list_sort, round_to_i32};
use crate::raster::bayer_threshold;

/// A built-in palette. The names are the palettes' own names, which the C# app does not translate either.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PalettePreset {
    pub name: &'static str,
    pub colors: Vec<u32>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RemapDither {
    #[default]
    None,
    Ordered,
    FloydSteinberg,
}

/// How [`sort`] orders colours (the C# `by` strings: `"hue"`, `"saturation"`, `"reverse"`, anything else is luma).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortBy {
    Hue,
    Saturation,
    Reverse,
    Luma,
}

fn parse(hex: &str) -> Vec<u32> {
    hex.split(' ').filter(|s| !s.is_empty()).map(|h| 0xFF00_0000 | u32::from_str_radix(h, 16).expect("preset colour")).collect()
}

static PRESETS: LazyLock<Vec<PalettePreset>> = LazyLock::new(|| {
    let p = |name, hex| PalettePreset { name, colors: parse(hex) };
    vec![
        p("DawnBringer 32", "000000 222034 45283c 663931 8f563b df7126 d9a066 eec39a fbf236 99e550 6abe30 37946e 4b692f 524b24 323c39 3f3f74 306082 5b6ee1 639bff 5fcde4 cbdbfc ffffff 9badb7 847e87 696a6a 595652 76428a ac3232 d95763 d77bba 8f974a 8a6f30"),
        p("DawnBringer 16", "140c1c 442434 30346d 4e4a4e 854c30 346524 d04648 757161 597dce d27d2c 8595a1 6daa2c d2aa99 6dc2ca dad45e deeed6"),
        p("Endesga 32", "be4a2f d77643 ead4aa e4a672 b86f50 733e39 3e2731 a22633 e43b44 f77622 feae34 fee761 63c74d 3e8948 265c42 193c3e 124e89 0099db 2ce8f5 ffffff c0cbdc 8b9bb4 5a6988 3a4466 262b44 181425 ff0044 68386c b55088 f6757a e8b796 c28569"),
        p("Sweetie 16", "1a1c2c 5d275d b13e53 ef7d57 ffcd75 a7f070 38b764 257179 29366f 3b5dc9 41a6f6 73eff7 f4f4f4 94b0c2 566c86 333c57"),
        p("PICO-8", "000000 1d2b53 7e2553 008751 ab5236 5f574f c2c3c7 fff1e8 ff004d ffa300 ffec27 00e436 29adff 83769c ff77a8 ffccaa"),
        p("Arne 16", "000000 9d9d9d ffffff be2633 e06f8b 493c2b a46422 eb8931 f7e26b 2f484e 44891a a3ce27 1b2632 005784 31a2f2 b2dcef"),
        p("Game Boy", "0f380f 306230 8bac0f 9bbc0f"),
        p("CGA", "000000 0000aa 00aa00 00aaaa aa0000 aa00aa aa5500 aaaaaa 555555 5555ff 55ff55 55ffff ff5555 ff55ff ffff55 ffffff"),
        p("Commodore 64", "000000 ffffff 68372b 70a4b2 6f3d86 588d43 352879 b8c76f 6f4f25 433900 9a6759 444444 6c6c6c 9ad284 6c5eb5 959595"),
        p("ZX Spectrum", "000000 0000d7 d70000 d700d7 00d700 00d7d7 d7d700 d7d7d7 0000ff ff0000 ff00ff 00ff00 00ffff ffff00 ffffff"),
        PalettePreset { name: "Grayscale 16", colors: (0..16).map(|i| argb::make(255, i * 17, i * 17, i * 17)).collect() },
        p("Grayscale 4", "000000 555555 aaaaaa ffffff"),
        p("1-Bit", "000000 ffffff"),
        PalettePreset {
            name: "RGB 3-3-2",
            colors: (0..256).map(|i| argb::make(255, (i >> 5) * 255 / 7, ((i >> 2) & 7) * 255 / 7, (i & 3) * 255 / 3)).collect(),
        },
        PalettePreset { name: "Web Safe", colors: (0..216).map(|i| argb::make(255, i / 36 * 51, i / 6 % 6 * 51, i % 6 * 51)).collect() },
    ]
});

/// The built-in palettes, in the C# order.
pub fn presets() -> &'static [PalettePreset] {
    &PRESETS
}

/// The palette a new sprite starts with (DawnBringer 32).
pub fn default_palette() -> &'static [u32] {
    &PRESETS[0].colors
}

/// The distinct opaque colours of an image in order of first use, reduced with median cut when there are more than
/// `max_colors`.
pub fn from_image(buffer: &PixelBuffer, max_colors: usize) -> Vec<u32> {
    from_images([buffer], max_colors)
}

pub fn from_images<'a>(buffers: impl IntoIterator<Item = &'a PixelBuffer>, max_colors: usize) -> Vec<u32> {
    let mut histogram: HashMap<u32, i32> = HashMap::new();
    let mut order: Vec<u32> = Vec::new();
    for buffer in buffers {
        for &p in buffer.pixels() {
            if p >> 24 == 0 {
                continue;
            }
            let key = argb::opaque(p);
            let count = histogram.entry(key).or_insert(0);
            if *count == 0 {
                order.push(key);
            }
            *count += 1;
        }
    }
    if order.len() <= max_colors {
        return order;
    }
    // A .NET Dictionary that is only added to enumerates in insertion order.
    let entries: Vec<(u32, i32)> = order.iter().map(|c| (*c, histogram[c])).collect();
    median_cut(entries, max_colors)
}

struct ColorBox {
    colors: Vec<(u32, i32)>,
    range: i32,
    axis: i32,
}

impl ColorBox {
    fn new(colors: Vec<(u32, i32)>) -> Self {
        let mut b = Self { colors, range: 0, axis: 0 };
        b.measure();
        b
    }

    fn measure(&mut self) {
        let (mut min_r, mut min_g, mut min_b, mut max_r, mut max_g, mut max_b) = (255, 255, 255, 0, 0, 0);
        for &(c, _) in &self.colors {
            min_r = min_r.min(argb::r(c));
            max_r = max_r.max(argb::r(c));
            min_g = min_g.min(argb::g(c));
            max_g = max_g.max(argb::g(c));
            min_b = min_b.min(argb::b(c));
            max_b = max_b.max(argb::b(c));
        }
        let (r, g, b) = (max_r - min_r, max_g - min_g, max_b - min_b);
        self.range = r.max(g.max(b));
        self.axis = if g >= r && g >= b {
            1
        } else if r >= b {
            0
        } else {
            2
        };
    }
}

fn component(c: u32, axis: i32) -> i32 {
    match axis {
        0 => argb::r(c),
        1 => argb::g(c),
        _ => argb::b(c),
    }
}

fn median_cut(histogram: Vec<(u32, i32)>, max_colors: usize) -> Vec<u32> {
    let mut boxes = vec![ColorBox::new(histogram)];
    while boxes.len() < max_colors {
        // OrderByDescending(score).FirstOrDefault(): the first box with the highest score.
        let mut best: Option<(usize, f64)> = None;
        for (i, b) in boxes.iter().enumerate() {
            if b.colors.len() <= 1 {
                continue;
            }
            let score = b.range as f64 * ((b.colors.len() + 1) as f64).ln();
            if best.is_none_or(|(_, s)| score > s) {
                best = Some((i, score));
            }
        }
        let Some((index, _)) = best else { break };
        let other = {
            let b = &mut boxes[index];
            let axis = b.axis;
            list_sort(&mut b.colors, |x, y| component(x.0, axis).cmp(&component(y.0, axis)));
            let total: i64 = b.colors.iter().map(|c| c.1 as i64).sum();
            let mut half = 0i64;
            let mut split = 0usize;
            while split < b.colors.len() - 1 {
                half += b.colors[split].1 as i64;
                if half >= total / 2 {
                    break;
                }
                split += 1;
            }
            let split = (split + 1).clamp(1, b.colors.len() - 1);
            let rest = b.colors.split_off(split);
            b.measure();
            ColorBox::new(rest)
        };
        boxes.push(other);
    }
    let mut result: Vec<u32> = Vec::new();
    for b in &boxes {
        let (mut r, mut g, mut bl, mut n) = (0i64, 0i64, 0i64, 0i64);
        for &(c, count) in &b.colors {
            r += argb::r(c) as i64 * count as i64;
            g += argb::g(c) as i64 * count as i64;
            bl += argb::b(c) as i64 * count as i64;
            n += count as i64;
        }
        if n > 0 {
            let c = argb::make(255, (r / n) as i32, (g / n) as i32, (bl / n) as i32);
            // Distinct(), keeping the first of equal colours.
            if !result.contains(&c) {
                result.push(c);
            }
        }
    }
    result
}

/// The index of the palette colour nearest to `color` by weighted RGB distance (alpha ignored); the first on a tie, 0
/// for an empty palette.
pub fn nearest(palette: &[u32], color: u32) -> usize {
    let mut best = 0;
    let mut best_distance = i64::MAX;
    for (i, &p) in palette.iter().enumerate() {
        let (dr, dg, db) = (argb::r(p) - argb::r(color), argb::g(p) - argb::g(color), argb::b(p) - argb::b(color));
        let d = (2 * dr * dr + 4 * dg * dg + 3 * db * db) as i64;
        if d < best_distance {
            best_distance = d;
            best = i;
        }
    }
    best
}

/// Maps every pixel to its nearest palette colour, optionally with dithering. Alpha is kept, or made binary. Pixels
/// outside `mask` and fully transparent ones are left as they are.
pub fn remap(source: &PixelBuffer, palette: &[u32], dither: RemapDither, binary_alpha: bool, mask: Option<&[bool]>) -> PixelBuffer {
    let mut result = source.clone();
    if palette.is_empty() {
        return result;
    }
    let (w, h) = (source.width(), source.height());
    let mut cache: HashMap<u32, u32> = HashMap::new();
    let mut map = |rgb: u32| *cache.entry(rgb).or_insert_with(|| palette[nearest(palette, rgb)] & 0xFF_FFFF);
    let mut errors = (dither == RemapDither::FloydSteinberg).then(|| vec![0f32; (w * h * 3) as usize]);
    let src = source.pixels();
    for y in 0..h {
        for x in 0..w {
            let i = (y * w + x) as usize;
            let p = src[i];
            let mut a = argb::a(p);
            if a == 0 || mask.is_some_and(|m| !m[i]) {
                continue;
            }
            if binary_alpha {
                a = if a >= 128 { 255 } else { 0 };
            }
            if a == 0 {
                result.pixels_mut()[i] = 0;
                continue;
            }
            let (mut r, mut g, mut b) = (argb::r(p), argb::g(p), argb::b(p));
            if dither == RemapDither::Ordered {
                let offset = ((bayer_threshold(x, y, false) - 0.5) * 48.0) as i32;
                r += offset;
                g += offset;
                b += offset;
            } else if let Some(errors) = &errors {
                r += round_to_i32(errors[i * 3]);
                g += round_to_i32(errors[i * 3 + 1]);
                b += round_to_i32(errors[i * 3 + 2]);
            }
            let wanted = argb::make(255, r, g, b) & 0xFF_FFFF;
            let mapped = map(wanted);
            result.pixels_mut()[i] = mapped | ((a as u32) << 24);
            if let Some(errors) = &mut errors {
                let er = r.clamp(0, 255) as f32 - argb::r(mapped) as f32;
                let eg = g.clamp(0, 255) as f32 - argb::g(mapped) as f32;
                let eb = b.clamp(0, 255) as f32 - argb::b(mapped) as f32;
                let mut spread = |nx: i32, ny: i32, factor: f32| {
                    if (nx as u32) >= w as u32 || (ny as u32) >= h as u32 {
                        return;
                    }
                    let n = ((ny * w + nx) * 3) as usize;
                    errors[n] += er * factor;
                    errors[n + 1] += eg * factor;
                    errors[n + 2] += eb * factor;
                };
                spread(x + 1, y, 7.0 / 16.0);
                spread(x - 1, y + 1, 3.0 / 16.0);
                spread(x, y + 1, 5.0 / 16.0);
                spread(x + 1, y + 1, 1.0 / 16.0);
            }
        }
    }
    result
}

/// Sorts colours by hue (greys first), saturation or luma, or reverses them. Stable, as LINQ's `OrderBy`.
pub fn sort(colors: &[u32], by: SortBy) -> Vec<u32> {
    let mut result = colors.to_vec();
    match by {
        SortBy::Reverse => result.reverse(),
        SortBy::Hue => {
            let key = |c: u32| {
                let (h, s, _) = argb::to_hsv(c);
                if s < 0.08 { -1.0 } else { h }
            };
            result.sort_by(|&a, &b| key(a).partial_cmp(&key(b)).unwrap_or(Ordering::Equal).then(argb::luma(a).cmp(&argb::luma(b))));
        }
        SortBy::Saturation => {
            result.sort_by(|&a, &b| argb::to_hsv(a).1.partial_cmp(&argb::to_hsv(b).1).unwrap_or(Ordering::Equal).then(argb::luma(a).cmp(&argb::luma(b))));
        }
        SortBy::Luma => result.sort_by_key(|&c| argb::luma(c)),
    }
    result
}

/// A ramp of evenly spaced colours between two colours in HSV, including both ends.
pub fn ramp(from: u32, to: u32, steps: i32) -> Vec<u32> {
    let (mut h0, s0, v0) = argb::to_hsv(from);
    let (h1, s1, v1) = argb::to_hsv(to);
    let mut dh = h1 - h0;
    if dh > 180.0 {
        dh -= 360.0;
    }
    if dh < -180.0 {
        dh += 360.0;
    }
    // Grey ends have no hue of their own, so they take the hue of the other end.
    if s0 < 0.02 {
        h0 = h1;
        dh = 0.0;
    }
    if s1 < 0.02 {
        dh = 0.0;
    }
    (0..steps.max(0))
        .map(|i| {
            let t = if steps <= 1 { 0.0 } else { i as f32 / (steps - 1) as f32 };
            argb::from_hsv(h0 + dh * t, s0 + (s1 - s0) * t, v0 + (v1 - v0) * t, 255)
        })
        .collect()
}
