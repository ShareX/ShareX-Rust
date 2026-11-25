//! InkSplatterDrips to LightLeak.

use crate::effects::skia::*;
use super::*;
use crate::effects::Values;
use image::RgbaImage;
use tiny_skia::{Pixmap, Point, Transform};

/// `InkSplatterDripsImageEffect.Apply`; its seed is `Random.Shared.Next(1, int.MaxValue)`.
pub(super) fn ink_splatter_drips(source: &RgbaImage, v: &Values) -> RgbaImage {
    let seed = DotNetRandom::shared().next_range(1, i32::MAX);
    ink_splatter_drips_seeded(source, v, seed)
}

pub(super) fn ink_splatter_drips_seeded(source: &RgbaImage, v: &Values, seed: i32) -> RgbaImage {
    let ink_amount = v.f32("ink_amount").clamp(0.0, 100.0) / 100.0;
    let drip_length = v.f32("drip_length").clamp(0.0, 100.0) / 100.0;
    let spread = v.f32("spread").clamp(0.0, 100.0) / 100.0;
    let paper_fade = v.f32("paper_fade").clamp(0.0, 100.0) / 100.0;
    if ink_amount <= 0.0001 && paper_fade <= 0.0001 {
        return source.clone();
    }
    let height = source.height() as i32;
    let splat_cell = 14.0 + (1.0 - spread) * 16.0;
    let splat_radius = 3.6 + spread * 11.5;
    let splat_density = 0.04 + ink_amount * 0.25;
    let drip_cell = 12.0 + (1.0 - spread) * 24.0;
    let drip_probability = 0.12 + ink_amount * 0.42;
    let s = Src::new(source);
    par_rows(s.w, s.h, |y, row| {
        let yi = y as i32;
        for (x, out) in row.iter_mut().enumerate() {
            let xi = x as i32;
            let src = skia_px(s.at(x, y));
            let (mut r, mut g, mut b, a) = (src[0] as f32, src[1] as f32, src[2] as f32, src[3] as f32);
            if paper_fade > 0.0001 {
                let gray = 0.2126 * r + 0.7152 * g + 0.0722 * b;
                let paper_noise = (hash01(xi, yi, seed ^ 131) * 2.0 - 1.0) * paper_fade * 8.0;
                let target = gray + 9.0 * paper_fade + paper_noise;
                let mix = paper_fade * 0.48;
                r = lerp(r, target, mix);
                g = lerp(g, target, mix);
                b = lerp(b, target + 4.0, mix);
            }
            let splatter = splat_mask(xi, yi, splat_cell, splat_radius, splat_density, seed ^ 991);
            let drips = drip_mask(xi, yi, height, drip_cell, drip_probability, drip_length, spread, seed ^ 3701);
            let speckle = hash01(xi, yi, seed ^ 5239).powf(26.0) * ink_amount * 0.85;
            let ink_mask = (splatter * 0.9 + drips * 0.85 + speckle).clamp(0.0, 1.0) * ink_amount;
            if ink_mask > 0.0001 {
                let bleed = (splatter - 0.25).max(0.0) * 0.3;
                r = lerp(r, 11.0 + bleed * 10.0, ink_mask);
                g = lerp(g, 11.0 + bleed * 8.0, ink_mask);
                b = lerp(b, 15.0 + bleed * 12.0, ink_mask);
            }
            *out = [to_byte(r), to_byte(g), to_byte(b), to_byte(a)];
        }
    })
}

fn splat_mask(x: i32, y: i32, cell: f32, radius: f32, density: f32, seed: i32) -> f32 {
    let cell_x = (x as f32 / cell).floor() as i32;
    let cell_y = (y as f32 / cell).floor() as i32;
    let mut best = 0.0f32;
    for oy in -1..=1 {
        for ox in -1..=1 {
            let (nx, ny) = (cell_x + ox, cell_y + oy);
            if hash01(nx, ny, seed) > density {
                continue;
            }
            let cx = (nx as f32 + hash01(nx, ny, seed ^ 177)) * cell;
            let cy = (ny as f32 + hash01(nx, ny, seed ^ 571)) * cell;
            let (dx, dy) = (x as f32 - cx, y as f32 - cy);
            let dist = (dx * dx + dy * dy).sqrt();
            let local = radius * (0.42 + hash01(nx, ny, seed ^ 887) * 0.95);
            let core = 1.0 - smooth_step(local * 0.28, local, dist);
            if core > best {
                best = core;
            }
        }
    }
    best
}

#[allow(clippy::too_many_arguments)]
fn drip_mask(x: i32, y: i32, height: i32, cell_w: f32, probability: f32, drip_length: f32, spread: f32, seed: i32) -> f32 {
    let column = (x as f32 / cell_w).floor() as i32;
    let mut strongest = 0.0f32;
    for c in column - 1..=column + 1 {
        if hash01(c, 0, seed) > probability {
            continue;
        }
        let cx = (c as f32 + hash01(c, 1, seed ^ 211)) * cell_w;
        let start_y = hash01(c, 2, seed ^ 419) * height as f32 * 0.75;
        let len = (0.08 + drip_length * 0.85) * (0.4 + hash01(c, 3, seed ^ 677) * 0.9) * height as f32;
        let thickness = (0.9 + spread * 3.2) * (0.65 + hash01(c, 4, seed ^ 991) * 0.95);
        let dy = y as f32 - start_y;
        if dy < 0.0 || dy > len {
            continue;
        }
        let dx = (x as f32 - cx).abs();
        let line = 1.0 - smooth_step(thickness * 0.45, thickness, dx);
        if line <= 0.0 {
            continue;
        }
        let tail_fade = 1.0 - smooth_step(0.0, len, dy);
        let mut drip = line * (0.55 + 0.45 * tail_fade);
        let tip_y = start_y + len;
        let (tdx, tdy) = (x as f32 - cx, y as f32 - tip_y);
        let tip_dist = (tdx * tdx + tdy * tdy * 0.55).sqrt();
        let tip = 1.0 - smooth_step(thickness * 0.2, thickness * 1.6, tip_dist);
        drip = drip.max(tip * 0.9);
        if drip > strongest {
            strongest = drip;
        }
    }
    strongest
}

/// `InnerShadowImageEffect.Apply`.
pub(super) fn inner_shadow(source: &RgbaImage, v: &Values) -> RgbaImage {
    let opacity = v.f32("opacity").clamp(0.0, 100.0) / 100.0;
    let size = v.int("size").clamp(0, 300);
    let color = v.color("color");
    let (ox, oy) = (v.int("offset_x"), v.int("offset_y"));
    if opacity <= 0.0 || (size <= 0 && ox == 0 && oy == 0) || color[3] == 0 {
        return source.clone();
    }
    let s = Src::new(source);
    let (w, h) = (s.w, s.h);
    // The alpha mask drawn at (-offset_x, -offset_y), transparent where it leaves the image.
    let mut mask = vec![0u8; w * h];
    for y in 0..h {
        let sy = y as i64 + oy as i64;
        if sy < 0 || sy >= h as i64 {
            continue;
        }
        for x in 0..w {
            let sx = x as i64 + ox as i64;
            if sx >= 0 && sx < w as i64 {
                mask[y * w + x] = s.at(sx as usize, sy as usize)[3];
            }
        }
    }
    let radius = size as f32 / 2.0;
    if size > 0 && radius > 0.01 {
        let sigma = 0.001f32.max(radius / 3.0);
        blur_alpha(&mut mask, w, h, sigma, sigma);
    }
    let color_alpha = color[3] as f32 / 255.0;
    par_rows(w, h, |y, row| {
        for (x, out) in row.iter_mut().enumerate() {
            let src = skia_px(s.at(x, y));
            let sa = src[3] as f32 / 255.0;
            if sa <= 0.0 {
                *out = src;
                continue;
            }
            let shifted = mask[y * w + x] as f32 / 255.0;
            let mix = clamp01(sa - shifted) * opacity * color_alpha;
            *out = [
                to_byte(lerp(src[0] as f32, color[0] as f32, mix)),
                to_byte(lerp(src[1] as f32, color[1] as f32, mix)),
                to_byte(lerp(src[2] as f32, color[2] as f32, mix)),
                src[3],
            ];
        }
    })
}

/// `JpegArtifactImageEffect.Apply`. It simulates the artifacts with its own block math and does not encode a JPEG.
pub(super) fn jpeg_artifact(source: &RgbaImage, v: &Values) -> RgbaImage {
    let amount = v.f32("compression").clamp(0.0, 100.0) / 100.0;
    let block = v.int("block_size").clamp(4, 32) as usize;
    let chroma_bleed = v.f32("chroma_bleed").clamp(0.0, 100.0) / 100.0;
    let ringing = v.f32("ringing").clamp(0.0, 100.0) / 100.0;
    if amount <= 0.0001 && ringing <= 0.0001 {
        return source.clone();
    }
    let s = Src::new(source);
    let (w, h) = (s.w, s.h);
    let luma_step = 1.0 + amount * 22.0;
    let chroma_step = 2.0 + amount * 38.0;
    let chroma_mix = 0.15 + chroma_bleed * 0.70 + amount * 0.08;
    // Rows of blocks are independent: build them band by band.
    let band_rows = |by: usize, out: &mut [Px]| {
        let y1 = h.min(by + block);
        let mut bx = 0;
        while bx < w {
            let x1 = w.min(bx + block);
            let (mut ay, mut acb, mut acr, mut count) = (0f32, 0f32, 0f32, 0);
            for y in by..y1 {
                for x in bx..x1 {
                    let (yy, cb, cr) = to_ycbcr(skia_px(s.at(x, y)));
                    ay += yy;
                    acb += cb;
                    acr += cr;
                    count += 1;
                }
            }
            if count > 0 {
                let inv = 1.0 / count as f32;
                ay *= inv;
                acb *= inv;
                acr *= inv;
            }
            for y in by..y1 {
                for x in bx..x1 {
                    let src = skia_px(s.at(x, y));
                    let (yy, cb, cr) = to_ycbcr(src);
                    let qy = quantize(lerp(yy, ay, amount * 0.16), luma_step);
                    let qcb = quantize(lerp(cb, acb, chroma_mix), chroma_step);
                    let qcr = quantize(lerp(cr, acr, chroma_mix), chroma_step);
                    out[(y - by) * w + x] = from_ycbcr(qy, qcb, qcr, src[3]);
                }
            }
            bx += block;
        }
    };
    let mut compressed = vec![TRANSPARENT; w * h];
    let bands = h.div_ceil(block);
    let threads = if w * h < 65_536 { 1 } else { std::thread::available_parallelism().map_or(1, |n| n.get()).min(bands) };
    let per_thread = bands.div_ceil(threads.max(1));
    std::thread::scope(|scope| {
        for (t, chunk) in compressed.chunks_mut(per_thread * block * w).enumerate() {
            let band_rows = &band_rows;
            scope.spawn(move || {
                for (i, band) in chunk.chunks_mut(block * w).enumerate() {
                    band_rows((t * per_thread + i) * block, band);
                }
            });
        }
    });
    if ringing <= 0.0001 {
        return from_pixels(w as u32, h as u32, compressed);
    }
    let c = &compressed;
    let bs = block as i32;
    par_rows(w, h, |y, row| {
        for (x, out) in row.iter_mut().enumerate() {
            let current = c[y * w + x];
            let boundary = boundary_factor(x as i32, y as i32, bs);
            if boundary <= 0.0 {
                *out = current;
                continue;
            }
            let lum_left = luminance(c[y * w + x.saturating_sub(1)]);
            let lum_right = luminance(c[y * w + (x + 1).min(w - 1)]);
            let lum_top = luminance(c[y.saturating_sub(1) * w + x]);
            let lum_bottom = luminance(c[(y + 1).min(h - 1) * w + x]);
            let edge = ((lum_right - lum_left) + (lum_bottom - lum_top)) * 0.25;
            let (xi, yi) = (x as i32, y as i32);
            let oscillation = ((xi + yi) as f32 * 0.82 + ((xi / bs) + (yi / bs)) as f32 * 1.7).sin();
            let sharpen = edge * oscillation * ringing * boundary * 0.32;
            *out = [
                to_byte(current[0] as f32 + sharpen * 1.05),
                to_byte(current[1] as f32 + sharpen * 0.86),
                to_byte(current[2] as f32 - sharpen * 0.30),
                current[3],
            ];
        }
    })
}

fn quantize(value: f32, step: f32) -> f32 {
    round_half_even(value / step) * step
}

fn boundary_factor(x: i32, y: i32, block: i32) -> f32 {
    let (lx, ly) = (x % block, y % block);
    let fx = if lx <= 1 || lx >= block - 2 { 1.0 } else { 0.0 };
    let fy = if ly <= 1 || ly >= block - 2 { 1.0 } else { 0.0 };
    f32::max(fx, fy)
}

fn to_ycbcr(c: Px) -> (f32, f32, f32) {
    let (r, g, b) = (c[0] as f32, c[1] as f32, c[2] as f32);
    (0.299 * r + 0.587 * g + 0.114 * b, 128.0 - 0.168736 * r - 0.331264 * g + 0.5 * b, 128.0 + 0.5 * r - 0.418688 * g - 0.081312 * b)
}

fn from_ycbcr(y: f32, cb: f32, cr: f32, a: u8) -> Px {
    let r = y + 1.402 * (cr - 128.0);
    let g = y - 0.344136 * (cb - 128.0) - 0.714136 * (cr - 128.0);
    let b = y + 1.772 * (cb - 128.0);
    [to_byte(r), to_byte(g), to_byte(b), a]
}

/// `LavaMoltenBorderImageEffect.Apply`: the image grows by the border on every side.
pub(super) fn lava_molten_border(source: &RgbaImage, v: &Values) -> RgbaImage {
    const SEED: i32 = 8371;
    let border = v.int("border_size").clamp(12, 300);
    let rock = v.color("rock_color");
    let lava = v.color("lava_color");
    let density = v.f32("crack_density").clamp(10.0, 100.0) / 100.0;
    let glow_str = v.f32("glow_intensity").clamp(10.0, 100.0) / 100.0;
    let (sw, sh) = (source.width() as i32, source.height() as i32);
    let (nw, nh) = (sw + border * 2, sh + border * 2);
    let noise_scale = 0.04 + density * 0.06;
    let crack_width = 0.08 + density * 0.12;
    let rock_f = [rock[0] as f32 / 255.0, rock[1] as f32 / 255.0, rock[2] as f32 / 255.0];
    let lava_f = [lava[0] as f32 / 255.0, lava[1] as f32 / 255.0, lava[2] as f32 / 255.0];
    let base = par_rows(nw as usize, nh as usize, |y, row| {
        let y = y as i32;
        let top = y < border;
        let bottom = y >= border + sh;
        for (x, out) in row.iter_mut().enumerate() {
            let x = x as i32;
            if !top && !bottom && x >= border && x < border + sw {
                continue;
            }
            let (xf, yf) = (x as f32, y as f32);
            let n1 = fractal_noise(xf * noise_scale, yf * noise_scale, 4, 2.0, 0.5, SEED);
            let n2 = fractal_noise(xf * noise_scale * 1.7 + 100.0, yf * noise_scale * 1.7 + 200.0, 3, 2.0, 0.5, SEED ^ 0x55);
            let crack1 = 1.0 - smooth_step(0.0, crack_width, n1.abs());
            let crack2 = 1.0 - smooth_step(0.0, crack_width, n2.abs());
            let crack = crack1.max(crack2);
            let lava_blend = crack * glow_str;
            let rock_noise = hash01(x, y, SEED ^ 0x77) * 0.15 - 0.075;
            let mut c: [f32; 3] = std::array::from_fn(|i| (rock_f[i] + rock_noise) * (1.0 - lava_blend) + lava_f[i] * lava_blend);
            if crack > 0.7 {
                let boost = (crack - 0.7) / 0.3 * glow_str;
                c[0] += boost * 0.6;
                c[1] += boost * 0.3;
                c[2] += boost * 0.05;
            }
            *out = rgb01(c[0], c[1], c[2], 255);
        }
    });
    let mut canvas = to_pixmap(&base);
    if v.bool("ember_sparks") {
        let count = (nw + nh) / 8;
        for i in 0..count {
            let sx = hash01(i, 0, SEED ^ 0xAB) * nw as f32;
            let sy = hash01(0, i, SEED ^ 0xCD) * nh as f32;
            let b = border as f32;
            let in_border = sx < b || sx >= b + sw as f32 || sy < b || sy >= b + sh as f32;
            if !in_border {
                continue;
            }
            if fractal_noise(sx * noise_scale, sy * noise_scale, 4, 2.0, 0.5, SEED).abs() > 0.15 {
                continue;
            }
            let brightness = hash01(i, i, SEED ^ 0xEF);
            let color = [
                to_byte(255.0 * (0.8 + brightness * 0.2)),
                to_byte(180.0 * brightness),
                to_byte(40.0 * brightness),
                to_byte(150.0 + brightness * 100.0),
            ];
            if let Some(path) = circle_path(sx, sy, 1.0 + brightness * 2.0) {
                fill_blurred(&mut canvas, &path, None, color, 2.0);
            }
        }
    }
    let glow = [lava[0], lava[1], lava[2], (60.0 * glow_str) as u8];
    if let Some(rect) = tiny_skia::Rect::from_xywh(border as f32, border as f32, sw as f32, sh as f32) {
        let path = tiny_skia::PathBuilder::from_rect(rect);
        let stroke = tiny_skia::Stroke { width: 4.0, ..Default::default() };
        fill_blurred(&mut canvas, &path, Some(&stroke), glow, 6.0);
    }
    draw_layer(&mut canvas, &to_pixmap(source), border, border, Blend::SrcOver, 1.0);
    from_pixmap(&canvas)
}

/// A path filled (or stroked) with an antialiased solid color through `SKMaskFilter.CreateBlur(Normal, sigma)`:
/// the coverage mask is blurred in a layer around the shape, then the color is drawn through it.
pub(super) fn fill_blurred(canvas: &mut Pixmap, path: &tiny_skia::Path, stroke: Option<&tiny_skia::Stroke>, color: Px, sigma: f32) {
    if color[3] == 0 {
        return;
    }
    let pad = stroke.map_or(0.0, |s| s.width) + blur_reach(sigma) as f32 + 2.0;
    let b = path.bounds();
    let (x0, y0) = ((b.left() - pad).floor() as i32, (b.top() - pad).floor() as i32);
    let (x1, y1) = ((b.right() + pad).ceil() as i32, (b.bottom() + pad).ceil() as i32);
    // Only the part that can reach the canvas matters.
    let reach = blur_reach(sigma) as i32 + 1;
    let (cx0, cy0) = (x0.max(-reach), y0.max(-reach));
    let (cx1, cy1) = (x1.min(canvas.width() as i32 + reach), y1.min(canvas.height() as i32 + reach));
    if cx1 <= cx0 || cy1 <= cy0 {
        return;
    }
    let Some(mut layer) = Pixmap::new((cx1 - cx0) as u32, (cy1 - cy0) as u32) else { return };
    let mut white = paint([255, 255, 255, 255]);
    white.anti_alias = true;
    let t = Transform::from_translate(-cx0 as f32, -cy0 as f32);
    match stroke {
        Some(s) => layer.stroke_path(path, &white, s, t, None),
        None => layer.fill_path(path, &white, tiny_skia::FillRule::Winding, t, None),
    }
    blur_pixmap(&mut layer, sigma, sigma);
    for p in layer.pixels_mut() {
        let cov = p.alpha() as u32;
        let a = ((color[3] as u32 * cov + 127) / 255) as u8;
        *p = tiny_skia::ColorU8::from_rgba(color[0], color[1], color[2], a).premultiply();
    }
    draw_layer(canvas, &layer, cx0, cy0, Blend::SrcOver, 1.0);
}

/// `LensBlurImageEffect.Apply`: a disc kernel, its taps weighted up on highlights.
pub(super) fn lens_blur(source: &RgbaImage, v: &Values) -> RgbaImage {
    let radius = v.int("radius").clamp(1, 15);
    let threshold = v.f32("highlight_threshold").clamp(0.0, 100.0) / 100.0;
    let boost = v.f32("highlight_boost").clamp(0.0, 200.0) / 100.0;
    let use_boost = boost > 0.001;
    let threshold_inv = 1.0 / 0.0001f32.max(1.0 - threshold);
    if radius <= 1 && boost <= 0.01 {
        return source.clone();
    }
    let s = Src::new(source);
    let (w, h) = (s.w as i32, s.h as i32);
    let mut kernel: Vec<(i32, i32, f32)> = Vec::new();
    let inv_radius = 1.0 / radius as f32;
    for y in -radius..=radius {
        for x in -radius..=radius {
            let d2 = x * x + y * y;
            if d2 > radius * radius {
                continue;
            }
            let distance = (d2 as f32).sqrt() * inv_radius;
            kernel.push((x, y, 1.0 - distance * 0.35));
        }
    }
    let px: Vec<Px> = s.px.iter().map(|&c| skia_px(c)).collect();
    // The highlight weight of each source pixel, 1 when the boost is off.
    let hw: Vec<f32> = px
        .iter()
        .map(|c| {
            let mut weight = 1.0f32;
            if use_boost {
                let lum = (0.2126 * c[0] as f32 + 0.7152 * c[1] as f32 + 0.0722 * c[2] as f32) / 255.0;
                if lum > threshold {
                    weight += (lum - threshold) * threshold_inv * boost;
                }
            }
            weight
        })
        .collect();
    par_rows(s.w, s.h, |y, row| {
        let y = y as i32;
        for (x, out) in row.iter_mut().enumerate() {
            let x = x as i32;
            let (mut sr, mut sg, mut sb, mut sa, mut sw) = (0f32, 0f32, 0f32, 0f32, 0f32);
            let interior = x >= radius && y >= radius && x + radius < w && y + radius < h;
            for &(kx, ky, kw) in &kernel {
                let i = if interior {
                    ((y + ky) * w + x + kx) as usize
                } else {
                    ((y + ky).clamp(0, h - 1) * w + (x + kx).clamp(0, w - 1)) as usize
                };
                let c = px[i];
                let wt = kw * hw[i];
                sr += c[0] as f32 * wt;
                sg += c[1] as f32 * wt;
                sb += c[2] as f32 * wt;
                sa += c[3] as f32 * wt;
                sw += wt;
            }
            *out = if sw <= 0.0001 {
                px[(y * w + x) as usize]
            } else {
                let inv = 1.0 / sw;
                [to_byte(sr * inv), to_byte(sg * inv), to_byte(sb * inv), to_byte(sa * inv)]
            };
        }
    })
}

/// `LightLeakImageEffect.Apply`: a radial gradient from a corner or side, screened over the image.
pub(super) fn light_leak(source: &RgbaImage, v: &Values) -> RgbaImage {
    let alpha = (v.f32("intensity") / 100.0).clamp(0.0, 1.0);
    if alpha <= 0.0 {
        return source.clone();
    }
    let (w, h) = (source.width() as f32, source.height() as f32);
    let center = match v.choice("position") {
        0 => Point::from_xy(0.0, 0.0),
        1 => Point::from_xy(w, 0.0),
        2 => Point::from_xy(0.0, h),
        3 => Point::from_xy(w, h),
        4 => Point::from_xy(0.0, h / 2.0),
        5 => Point::from_xy(w, h / 2.0),
        _ => Point::from_xy(w, 0.0),
    };
    let wi = source.width() as i32;
    let hi = source.height() as i32;
    let radius = ((wi * wi + hi * hi) as f32).sqrt() * 0.8;
    let c = v.color("color");
    let leak = with_alpha(c, (255.0 * alpha) as u8);
    let mut canvas = to_pixmap(source);
    let Some(shader) = tiny_skia::RadialGradient::new(
        center,
        center,
        radius,
        vec![tiny_skia::GradientStop::new(0.0, color(leak)), tiny_skia::GradientStop::new(1.0, color(SK_TRANSPARENT))],
        tiny_skia::SpreadMode::Pad,
        Transform::identity(),
    ) else {
        return source.clone();
    };
    let p = tiny_skia::Paint { shader, blend_mode: tiny_skia::BlendMode::Screen, anti_alias: true, ..Default::default() };
    if let Some(rect) = tiny_skia::Rect::from_xywh(0.0, 0.0, w, h) {
        canvas.fill_rect(rect, &p, Transform::identity(), None);
    }
    from_pixmap(&canvas)
}
