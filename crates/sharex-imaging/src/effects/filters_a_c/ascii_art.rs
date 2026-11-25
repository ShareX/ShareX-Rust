//! `ASCIIArtImageEffect`.

use super::super::helpers::*;
use super::super::skia::*;
use super::super::{effect, params, EffectCategory::*, EffectDefinition, Param, Values};
use super::common::*;
use image::RgbaImage;

const DEFAULT_CHARSET: &str = "@%#*+=-:. ";

pub(super) fn definition() -> EffectDefinition {
    effect(
        "ascii_art",
        "ASCII art",
        "Converts the image into ASCII character art.",
        "app/terminal",
        Filters,
        params![
            Param::int_slider("cell_size", "Cell size", 4, 24, 8),
            Param::slider("contrast", "Contrast", 50.0, 200.0, 110.0),
            Param::text("character_set", "Character set", DEFAULT_CHARSET),
            Param::toggle("invert", "Invert", false),
            Param::toggle("dark_background", "Dark background", true),
            Param::toggle("use_source_color", "Use source color", true),
        ],
        apply,
    )
}

/// A glyph's coverage, rasterized once at the sub-pixel offset every cell draws it at.
struct Glyph {
    mask: Option<tiny_skia::Mask>,
    /// The mask's top-left relative to the cell's top-left.
    dx: i32,
    dy: i32,
}

fn glyph(c: char, size: f32, baseline_offset: f32) -> Glyph {
    let t = text_path(&c.to_string(), "Consolas", size, false, false);
    let none = Glyph { mask: None, dx: 0, dy: 0 };
    let Some(path) = t.path else { return none };
    // DrawText(x0, y0 + baselineOffset): the outline's top-left is at (x0, y0 + baselineOffset - baseline).
    let oy = baseline_offset - t.baseline;
    let b = path.bounds();
    let mx = -(b.left().floor() as i32) + 1;
    let my = -((b.top() + oy).floor() as i32) + 1;
    let mw = (b.right().ceil() as i32 + mx + 2).max(1) as u32;
    let mh = ((b.bottom() + oy).ceil() as i32 + my + 2).max(1) as u32;
    let Some(mut mask) = tiny_skia::Mask::new(mw, mh) else { return none };
    mask.fill_path(&path, tiny_skia::FillRule::Winding, true, tiny_skia::Transform::from_translate(mx as f32, my as f32 + oy));
    Glyph { mask: Some(mask), dx: -mx, dy: -my }
}

fn normalize_character_set(input: &str) -> Vec<char> {
    if input.is_empty() {
        return DEFAULT_CHARSET.chars().collect();
    }
    let mut chars: Vec<char> = Vec::with_capacity(input.len());
    for c in input.chars() {
        if !chars.contains(&c) {
            chars.push(c);
        }
    }
    if chars.len() == 1 {
        chars.push(' ');
    }
    chars
}

fn monochrome(dark_background: bool, luminance: f32, alpha: u8) -> Px {
    let v = if dark_background { to_byte((0.80 + (0.20 * luminance)) * 255.0) } else { to_byte((0.10 + (0.55 * (1.0 - luminance))) * 255.0) };
    [v, v, v, alpha]
}

fn apply(source: &RgbaImage, v: &Values) -> RgbaImage {
    let cell = clamp_i(v.int("cell_size"), 4, 24);
    let contrast = v.f32("contrast").clamp(50.0, 200.0) / 100.0;
    let charset = normalize_character_set(v.text("character_set"));
    let invert = v.bool("invert");
    let dark = v.bool("dark_background");
    let use_source = v.bool("use_source_color");

    let (width, height) = (source.width() as i32, source.height() as i32);
    let src = skia_pixels(source);
    let bg: Px = if dark { [12, 12, 12, 255] } else { [255, 255, 255, 255] };
    let mut out = vec![bg; src.len()];

    let size = cell as f32 * 1.02;
    let baseline_offset = cell as f32 * 0.90;
    let glyphs: Vec<Glyph> = charset.iter().map(|&c| if c.is_whitespace() { Glyph { mask: None, dx: 0, dy: 0 } } else { glyph(c, size, baseline_offset) }).collect();

    let columns = (width as f32 / cell as f32).ceil() as i32;
    let rows = (height as f32 / cell as f32).ceil() as i32;
    let n = charset.len() as i32;
    for row in 0..rows {
        let y0 = row * cell;
        let y1 = height.min(y0 + cell);
        for col in 0..columns {
            let x0 = col * cell;
            let x1 = width.min(x0 + cell);
            if x0 >= x1 || y0 >= y1 {
                continue;
            }
            let (mut sr, mut sg, mut sb, mut sa) = (0f32, 0f32, 0f32, 0f32);
            let mut count = 0;
            for y in y0..y1 {
                let r = (y * width) as usize;
                for x in x0..x1 {
                    let c = src[r + x as usize];
                    sr += c[0] as f32;
                    sg += c[1] as f32;
                    sb += c[2] as f32;
                    sa += c[3] as f32;
                    count += 1;
                }
            }
            let inv = 1.0 / count as f32;
            let (ar, ag, ab) = (sr * inv, sg * inv, sb * inv);
            let aa = to_byte(sa * inv);

            let mut lum = ((0.2126 * ar) + (0.7152 * ag) + (0.0722 * ab)) / 255.0;
            lum = (((lum - 0.5) * contrast) + 0.5).clamp(0.0, 1.0);
            if invert {
                lum = 1.0 - lum;
            }
            let index = clamp_i(round_half_even(lum * (n - 1) as f32) as i32, 0, n - 1) as usize;
            if charset[index].is_whitespace() {
                continue;
            }
            let g = &glyphs[index];
            let Some(mask) = &g.mask else { continue };
            let color = if use_source { [to_byte(ar), to_byte(ag), to_byte(ab), aa] } else { monochrome(dark, lum, aa) };
            composite(&mut out, width, height, mask, x0 + g.dx, y0 + g.dy, color);
        }
    }
    from_pixels(width as u32, height as u32, out)
}

/// Source-over of `color` through `mask` at (`ox`, `oy`) onto an opaque image.
fn composite(out: &mut [Px], width: i32, height: i32, mask: &tiny_skia::Mask, ox: i32, oy: i32, color: Px) {
    let (mw, mh) = (mask.width() as i32, mask.height() as i32);
    let data = mask.data();
    let a = color[3] as f32 / 255.0;
    for my in 0..mh {
        let y = oy + my;
        if y < 0 || y >= height {
            continue;
        }
        for mx in 0..mw {
            let x = ox + mx;
            if x < 0 || x >= width {
                continue;
            }
            let cov = data[(my * mw + mx) as usize];
            if cov == 0 {
                continue;
            }
            let k = cov as f32 / 255.0 * a;
            let d = &mut out[(y * width + x) as usize];
            for i in 0..3 {
                d[i] = to_byte(color[i] as f32 * k + d[i] as f32 * (1.0 - k));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn character_set_drops_duplicates_and_pads_one_glyph() {
        assert_eq!(normalize_character_set("aab"), vec!['a', 'b']);
        assert_eq!(normalize_character_set("x"), vec!['x', ' ']);
        assert_eq!(normalize_character_set("").len(), DEFAULT_CHARSET.len());
    }

    #[test]
    fn a_white_image_is_background_only_and_opaque() {
        let d = definition();
        let src = RgbaImage::from_pixel(32, 16, image::Rgba([255, 255, 255, 255]));
        // White maps to the last character, a space: nothing is drawn.
        let out = d.apply(&src, &d.defaults());
        assert!(out.pixels().all(|p| p.0 == [12, 12, 12, 255]));
    }
}
