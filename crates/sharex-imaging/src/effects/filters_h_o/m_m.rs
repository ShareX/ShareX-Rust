//! MatrixDigitalRain to MosaicPolygon.

use super::i_l::fill_blurred;
use super::*;
use crate::effects::Values;
use image::RgbaImage;
use std::collections::HashMap;
use tiny_skia::{Pixmap, Rect, Transform};

const MATRIX_CHARS: &str = "01<>[]{}*+-/\\=#$%&";

/// `MatrixDigitalRainImageEffect.Apply`.
pub(super) fn matrix_digital_rain(source: &RgbaImage, v: &Values) -> RgbaImage {
    const SEED: i32 = 1337;
    let (width, height) = (source.width() as i32, source.height() as i32);
    let cell = v.int("cell_size").clamp(6, 24);
    let density = v.f32("density").clamp(0.0, 100.0) / 100.0;
    let trail = v.int("trail_length").clamp(3, 50);
    let glow = v.f32("glow_amount").clamp(0.0, 100.0) / 100.0;
    let source_blend = v.f32("source_blend").clamp(0.0, 100.0) / 100.0;
    let rain_offset = v.f32("rain_offset").clamp(0.0, 100.0) / 100.0;
    let lum_influence = v.f32("luminance_influence").clamp(0.0, 100.0) / 100.0;
    // NormalizeCharacters, in UTF-16 units as C# indexes the string.
    let set = v.text("character_set");
    let chars: Vec<u16> = if set.trim().is_empty() {
        MATRIX_CHARS.encode_utf16().collect()
    } else {
        let mut c: Vec<u16> = set.trim().encode_utf16().collect();
        if c.len() == 1 {
            c.push(u16::from(b'0'));
        }
        c
    };
    let columns = (width as f32 / cell as f32).ceil() as i32;
    let rows = (height as f32 / cell as f32).ceil() as i32;
    let s = Src::new(source);
    let mut canvas = filled_pixmap(width as u32, height as u32, [0, 12, 0, 255]);
    if source_blend > 0.0 {
        let alpha = to_byte(source_blend * 255.0);
        draw_layer(&mut canvas, &to_pixmap(source), 0, 0, Blend::SrcOver, alpha as f32 / 255.0);
    }
    let font_size = cell as f32 * 1.02;
    let mut glyphs: HashMap<u16, TextPath> = HashMap::new();
    let glow_sigma = 2.2 + glow * 3.4;
    let baseline = cell as f32 * 0.88;
    let len = chars.len() as f32;
    for col in 0..columns {
        let head = ((hash01(col, SEED, SEED ^ 9) + rain_offset) % 1.0) * rows as f32;
        let head2 = ((hash01(col, SEED ^ 37, SEED ^ 101) + rain_offset * 0.63) % 1.0) * rows as f32;
        for row in 0..rows {
            let (x0, y0) = (col * cell, row * cell);
            if x0 >= width || y0 >= height {
                continue;
            }
            let (x1, y1) = (width.min(x0 + cell), height.min(y0 + cell));
            let (lum, alpha) = average_luminance(&s, x0 as usize, y0 as usize, x1 as usize, y1 as usize);
            let spawn = hash01(col, row, SEED ^ 503);
            let local_density = density * (0.35 + 0.65 * (lum_influence * lum + (1.0 - lum_influence)));
            if spawn > local_density {
                continue;
            }
            let t1 = row_trail_factor(row, head, rows, trail as f32);
            let t2 = row_trail_factor(row, head2, rows, trail as f32 * 0.75);
            let trail_factor = t1.max(t2);
            let base_intensity = lum * lum_influence + 0.35 * (1.0 - lum_influence);
            let intensity = (base_intensity * 0.55 + trail_factor * 0.9).clamp(0.0, 1.2);
            if intensity <= 0.03 {
                continue;
            }
            let mut index = ((lum * len + row as f32 * 0.61 + col as f32 * 0.17) % len).floor().abs() as usize;
            if index >= chars.len() {
                index = chars.len() - 1;
            }
            let unit = chars[index];
            let glyph = glyphs.entry(unit).or_insert_with(|| text_path(&String::from_utf16_lossy(&[unit]), "Consolas", font_size, false, false));
            let Some(path) = glyph.path.as_ref() else { continue };
            let transform = Transform::from_translate(x0 as f32, y0 as f32 + baseline - glyph.baseline);
            let glow_strength = glow * (intensity - 0.35).max(0.0);
            if glow_strength > 0.0 {
                let c = [
                    to_byte(56.0 + intensity * 72.0),
                    to_byte(180.0 + intensity * 60.0),
                    to_byte(56.0 + intensity * 70.0),
                    to_byte(glow_strength * 180.0),
                ];
                if let Some(p) = path.clone().transform(transform) {
                    fill_blurred(&mut canvas, &p, None, c, glow_sigma);
                }
            }
            let c = [to_byte(28.0 + intensity * 118.0), to_byte(120.0 + intensity * 135.0), to_byte(28.0 + intensity * 118.0), alpha];
            canvas.fill_path(path, &paint(c), tiny_skia::FillRule::Winding, transform, None);
        }
    }
    from_pixmap(&canvas)
}

fn row_trail_factor(row: i32, head: f32, rows: i32, length: f32) -> f32 {
    let mut dist = row as f32 - head;
    if dist < 0.0 {
        dist += rows as f32;
    }
    if dist < 0.0 || dist > length {
        return 0.0;
    }
    1.0 - dist / length.max(1.0)
}

fn average_luminance(s: &Src, x0: usize, y0: usize, x1: usize, y1: usize) -> (f32, u8) {
    let (mut sum_lum, mut sum_alpha, mut count) = (0f32, 0f32, 0);
    for y in y0..y1 {
        for x in x0..x1 {
            let c = skia_px(s.at(x, y));
            sum_lum += luminance(c) / 255.0;
            sum_alpha += c[3] as f32;
            count += 1;
        }
    }
    if count == 0 {
        return (0.0, 255);
    }
    let inv = 1.0 / count as f32;
    (sum_lum * inv, to_byte(sum_alpha * inv))
}

/// `MeanRemovalImageEffect.Apply`: a 3 x 3 sharpening convolution.
pub(super) fn mean_removal(source: &RgbaImage, _: &Values) -> RgbaImage {
    convolve_3x3(source, &[-1.0, -1.0, -1.0, -1.0, 9.0, -1.0, -1.0, -1.0, -1.0], 1.0, 0.0, false)
}

/// `MedianFilterImageEffect.Apply`: each channel the median of its own values over the square around the pixel.
pub(super) fn median_filter(source: &RgbaImage, v: &Values) -> RgbaImage {
    let radius = v.int("radius").clamp(1, 5) as i64;
    let s = Src::new(source);
    let (w, h) = (s.w as i64, s.h as i64);
    let samples = ((radius * 2 + 1) * (radius * 2 + 1)) as usize;
    par_rows(s.w, s.h, |y, row| {
        let mut ch = [vec![0u8; samples], vec![0u8; samples], vec![0u8; samples], vec![0u8; samples]];
        for (x, out) in row.iter_mut().enumerate() {
            let mut n = 0;
            for ky in -radius..=radius {
                let sy = (y as i64 + ky).clamp(0, h - 1) as usize;
                for kx in -radius..=radius {
                    let sx = (x as i64 + kx).clamp(0, w - 1) as usize;
                    let c = skia_px(s.at(sx, sy));
                    for i in 0..4 {
                        ch[i][n] = c[i];
                    }
                    n += 1;
                }
            }
            let mid = n >> 1;
            *out = std::array::from_fn(|i| *ch[i][..n].select_nth_unstable(mid).1);
        }
    })
}

/// `MinecraftGrassImageEffect.Apply`: grass and dirt blocks along the bottom (or top) edge; the image grows by the
/// border less the overlap.
pub(super) fn minecraft_grass(source: &RgbaImage, v: &Values) -> RgbaImage {
    let block = v.int("block_size").clamp(4, 64);
    let grass_rows = v.int("grass_rows").clamp(1, 8);
    let dirt_rows = v.int("dirt_rows").clamp(1, 16);
    let top = v.bool("top_edge");
    let grass = v.color("grass_color");
    let dirt = v.color("dirt_color");
    let total_rows = grass_rows + dirt_rows;
    let border_h = total_rows * block;
    let overlap = v.int("overlap").clamp(0, 8) * block;
    let (sw, sh) = (source.width() as i32, source.height() as i32);
    // The C# canvas has no size left when the overlap eats the image and the border; keep one row.
    let new_h = (sh + border_h - overlap).max(1);
    let mut canvas = Pixmap::new(sw as u32, new_h as u32).expect("non-empty size");
    let image_y = if top { border_h - overlap } else { 0 };
    draw_layer(&mut canvas, &to_pixmap(source), 0, image_y, Blend::SrcOver, 1.0);
    let border_y = if top { 0 } else { sh - overlap };
    let cols = (sw + block - 1) / block;
    let fill = |canvas: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, c: Px| {
        // Skia fills a rectangle without antialiasing over its edges rounded to whole pixels (`SkScalarRoundToInt`);
        // tiny-skia would drop the fraction instead.
        let round = |v: f32| (v + 0.5).floor();
        let (l, t, r, b) = (round(x), round(y), round(x + w), round(y + h));
        if let Some(r) = Rect::from_ltrb(l, t, r, b) {
            let mut p = paint(c);
            p.anti_alias = false;
            canvas.fill_rect(r, &p, Transform::identity(), None);
        }
    };
    let byte = |v: i32| v.clamp(0, 255) as u8;
    for col in 0..cols {
        let jagged = if hash01(col, 0, 42) > 0.5 { block } else { 0 };
        for row in 0..total_rows {
            let x = col * block;
            let y = if top { border_h - (row + 1) * block } else { border_y + row * block };
            let from_top = if top { total_rows - 1 - row } else { row };
            if from_top == 0 && jagged > 0 {
                continue;
            }
            let variation = hash01(col, row, 137);
            let base = if from_top < grass_rows {
                let r_var = (variation * 20.0 - 10.0) as i32;
                let g_var = (variation * 30.0 - 15.0) as i32;
                [byte(grass[0] as i32 + r_var), byte(grass[1] as i32 + g_var), byte(grass[2] as i32 + r_var), 255]
            } else {
                let d_var = (variation * 24.0 - 12.0) as i32;
                [byte(dirt[0] as i32 + d_var), byte(dirt[1] as i32 + d_var), byte(dirt[2] as i32 + d_var + 4), 255]
            };
            let draw_w = block.min(sw - x);
            if draw_w <= 0 {
                continue;
            }
            fill(&mut canvas, x as f32, y as f32, draw_w as f32, block as f32, base);
            if hash01(col, row + 100, 271) > 0.6 {
                let speckle = 1.max(block / 4);
                let sx = x as f32 + hash01(col, row, 311) * (block - speckle) as f32;
                let sy = y as f32 + hash01(col, row, 419) * (block - speckle) as f32;
                let c = [byte(base[0] as i32 - 25), byte(base[1] as i32 - 20), byte(base[2] as i32 - 20), 255];
                fill(&mut canvas, sx, sy, speckle as f32, speckle as f32, c);
            }
        }
    }
    from_pixmap(&canvas)
}

/// `MiniatureImageEffect.Apply`: blurred above and below a sharp band, saturation boosted.
pub(super) fn miniature(source: &RgbaImage, v: &Values) -> RgbaImage {
    let radius = v.int("blur_radius").max(1) as f32;
    let h = source.height() as f32;
    let blurred = blur(source, radius, radius);
    let focus_y = h * v.f32("focus_position") / 100.0;
    let band_half = h * v.f32("focus_band") / 200.0;
    let top_edge = focus_y - band_half;
    let bottom_edge = focus_y + band_half;
    let sat_boost = 1.0 + v.f32("saturation") / 100.0;
    let s = Src::new(source);
    let b = Src::new(&blurred);
    par_rows(s.w, s.h, |y, row| {
        let yf = y as f32;
        let t = if yf < top_edge {
            1.0 - ((top_edge - yf) / (top_edge + 1.0)).clamp(0.0, 1.0)
        } else if yf > bottom_edge {
            1.0 - ((yf - bottom_edge) / (h - bottom_edge + 1.0)).clamp(0.0, 1.0)
        } else {
            1.0
        };
        let sharp_weight = t * t * (3.0 - 2.0 * t);
        for (x, out) in row.iter_mut().enumerate() {
            let sp = skia_px(s.at(x, y));
            let bp = skia_px(b.at(x, y));
            let mix = |i: usize| (sp[i] as f32 * sharp_weight + bp[i] as f32 * (1.0 - sharp_weight)) as u8;
            let (hue, sat, lum) = to_hsl([mix(0), mix(1), mix(2), sp[3]]);
            *out = from_hsl(hue, (sat * sat_boost).clamp(0.0, 100.0), lum, sp[3]);
        }
    })
}

/// `MosaicPolygonImageEffect.Apply`: hexagon or triangle tiles in the color under their (jittered) centers.
pub(super) fn mosaic_polygon(source: &RgbaImage, v: &Values) -> RgbaImage {
    const SEED: i32 = 9031;
    let (width, height) = (source.width() as f32, source.height() as f32);
    let cell = v.int("cell_size").clamp(8, 80) as f32;
    let border_width = v.f32("border_width").clamp(0.0, 6.0);
    let border_opacity = v.f32("border_opacity").clamp(0.0, 100.0) / 100.0;
    let randomness = v.f32("randomness").clamp(0.0, 100.0) / 100.0;
    let s = Src::new(source);
    let mut canvas = Pixmap::new(source.width(), source.height()).expect("non-empty size");
    let stroke_color = [0, 0, 0, to_byte(255.0 * border_opacity)];
    let stroke = tiny_skia::Stroke { width: border_width, line_join: tiny_skia::LineJoin::Round, ..Default::default() };
    let id = Transform::identity();
    let draw = |canvas: &mut Pixmap, path: &tiny_skia::Path, c: Px| {
        canvas.fill_path(path, &paint(c), tiny_skia::FillRule::Winding, id, None);
        if border_width > 0.0 && stroke_color[3] > 0 {
            canvas.stroke_path(path, &paint(stroke_color), &stroke, id, None);
        }
    };
    if v.choice("shape") == 0 {
        let radius = cell * 0.5;
        let vertical = 1.732_050_8 * radius;
        let horizontal = 1.5 * radius;
        let jitter = randomness * radius * 0.45;
        let mut col = -1i32;
        loop {
            let center_x = radius + col as f32 * horizontal;
            if center_x > width + radius {
                break;
            }
            let start_y = radius + if col & 1 != 0 { vertical * 0.5 } else { 0.0 };
            let mut center_y = start_y - vertical;
            while center_y < height + radius {
                let gx = col + 4096;
                let gy = ((center_y + vertical) / vertical.max(0.0001)).floor() as i32;
                let ox = (hash01(gx, gy, SEED ^ 17) * 2.0 - 1.0) * jitter;
                let oy = (hash01(gx, gy, SEED ^ 73) * 2.0 - 1.0) * jitter;
                let (cx, cy) = (center_x + ox, center_y + oy);
                let c = s.bilinear(cx, cy);
                let mut pb = tiny_skia::PathBuilder::new();
                for i in 0..6 {
                    let angle = std::f32::consts::PI / 3.0 * i as f32 - std::f32::consts::PI / 6.0;
                    let (x, y) = (cx + angle.cos() * radius, cy + angle.sin() * radius);
                    if i == 0 {
                        pb.move_to(x, y);
                    } else {
                        pb.line_to(x, y);
                    }
                }
                pb.close();
                if let Some(path) = pb.finish() {
                    draw(&mut canvas, &path, c);
                }
                center_y += vertical;
            }
            col += 1;
        }
    } else {
        let side = cell;
        let tri_h = side * 0.866_025_4;
        let half = side * 0.5;
        let jitter = randomness * side * 0.30;
        let rows = (height / tri_h).ceil() as i32 + 2;
        let cols = (width / half).ceil() as i32 + 2;
        for row in -1..rows {
            let base_y = row as f32 * tri_h;
            for col in -1..cols {
                let base_x = col as f32 * half;
                let up = (row + col) & 1 == 0;
                let (p1, p2, p3) = if up {
                    ((base_x, base_y + tri_h), (base_x + half, base_y), (base_x + side, base_y + tri_h))
                } else {
                    ((base_x, base_y), (base_x + side, base_y), (base_x + half, base_y + tri_h))
                };
                let mut cx = (p1.0 + p2.0 + p3.0) / 3.0;
                let mut cy = (p1.1 + p2.1 + p3.1) / 3.0;
                cx += (hash01(col, row, SEED ^ 173) * 2.0 - 1.0) * jitter;
                cy += (hash01(col, row, SEED ^ 719) * 2.0 - 1.0) * jitter;
                let c = s.bilinear(cx, cy);
                let mut pb = tiny_skia::PathBuilder::new();
                pb.move_to(p1.0, p1.1);
                pb.line_to(p2.0, p2.1);
                pb.line_to(p3.0, p3.1);
                pb.close();
                if let Some(path) = pb.finish() {
                    draw(&mut canvas, &path, c);
                }
            }
        }
    }
    from_pixmap(&canvas)
}
