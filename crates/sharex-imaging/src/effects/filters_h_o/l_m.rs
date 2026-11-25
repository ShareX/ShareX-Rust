//! LiquidGlass to MarbleBorder.

use crate::effects::skia::*;
use super::i_l::fill_blurred;
use super::*;
use crate::effects::Values;
use image::RgbaImage;
use tiny_skia::{Mask, Pixmap, Rect, Transform};

/// `LiquidGlassImageEffect.Apply`.
pub(super) fn liquid_glass(source: &RgbaImage, v: &Values) -> RgbaImage {
    const SEED: i32 = 9421;
    let distortion = v.f32("distortion").clamp(0.0, 35.0);
    let refraction = v.f32("refraction").clamp(0.0, 100.0) / 100.0;
    let chroma = v.int("chroma_shift").clamp(0, 8);
    let gloss = v.f32("gloss").clamp(0.0, 100.0) / 100.0;
    let flow_scale = v.f32("flow_scale").clamp(40.0, 220.0) / 100.0;
    if distortion <= 0.0 && refraction <= 0.0 && chroma <= 0 && gloss <= 0.0 {
        return source.clone();
    }
    let s = Src::new(source);
    let (w, h) = (s.w, s.h);
    let freq_x = 0.072 / flow_scale;
    let freq_y = 0.061 / flow_scale;
    let lum = |c: Px| luminance(skia_px(c)) / 255.0;
    par_rows(w, h, |y, row| {
        let (yi, yf) = (y as i32, y as f32);
        let y_top = y.saturating_sub(1);
        let y_bottom = (y + 1).min(h - 1);
        for (x, out) in row.iter_mut().enumerate() {
            let (xi, xf) = (x as i32, x as f32);
            let cell = hash01(xi / 18, yi / 18, SEED) * 2.0 - 1.0;
            let wave1 = (xf * freq_x + yf * (freq_y * 0.45) + cell * 2.4 + SEED as f32 * 0.001).sin();
            let wave2 = (xf * (freq_x * 0.58) - yf * (freq_y * 1.12) + cell * 1.7).cos();
            let wave3 = ((xi + yi) as f32 * (freq_x * 0.62) + cell * 3.1).sin();
            let mut ox = distortion * (0.52 * wave1 + 0.26 * wave3);
            let mut oy = distortion * (0.46 * wave2 - 0.22 * wave3);
            if refraction > 0.0 {
                let gx = lum(s.at((x + 1).min(w - 1), y)) - lum(s.at(x.saturating_sub(1), y));
                let gy = lum(s.at(x, y_bottom)) - lum(s.at(x, y_top));
                let edge = (gx * gx + gy * gy).sqrt();
                let boost = 1.0 + edge * 3.2 * refraction;
                ox = ox * boost + gx * refraction * distortion * 3.0;
                oy = oy * boost + gy * refraction * distortion * 3.0;
            }
            let (sx, sy) = (xf + ox, yf + oy);
            let (mut r, mut g, mut b, a);
            if chroma > 0 {
                let shift = chroma as f32 * 0.75;
                let cr = s.bilinear(sx + shift, sy - shift * 0.15);
                let cg = s.bilinear(sx, sy);
                let cb = s.bilinear(sx - shift, sy + shift * 0.15);
                (r, g, b, a) = (cr[0] as f32, cg[1] as f32, cb[2] as f32, cg[3]);
            } else {
                let c = s.bilinear(sx, sy);
                (r, g, b, a) = (c[0] as f32, c[1] as f32, c[2] as f32, c[3]);
            }
            if refraction > 0.0 {
                let n1 = s.bilinear(sx + 1.0, sy);
                let n2 = s.bilinear(sx - 1.0, sy);
                let n3 = s.bilinear(sx, sy + 1.0);
                let n4 = s.bilinear(sx, sy - 1.0);
                let avg = |i: usize| (n1[i] as f32 + n2[i] as f32 + n3[i] as f32 + n4[i] as f32) * 0.25;
                let mix = 0.06 + 0.18 * refraction;
                r = lerp(r, avg(0), mix);
                g = lerp(g, avg(1), mix);
                b = lerp(b, avg(2), mix);
            }
            let ridge = (wave1 - wave2).abs();
            let micro = wave3.abs();
            let spec = (1.0 - ridge * 1.35).max(0.0).powf(6.0);
            let streak = (1.0 - micro * 1.55).max(0.0).powf(4.0);
            let l = (0.2126 * r + 0.7152 * g + 0.0722 * b) / 255.0;
            let highlight = gloss * (spec * 0.62 + streak * 0.24 + l.powf(2.8) * 0.14);
            r += highlight * 88.0;
            g += highlight * 102.0;
            b += highlight * 126.0;
            let tint = (0.04 + 0.10 * refraction) * (0.4 + 0.6 * gloss);
            r = lerp(r, r + 6.0, tint);
            g = lerp(g, g + 12.0, tint);
            b = lerp(b, b + 22.0, tint);
            *out = [to_byte(r), to_byte(g), to_byte(b), a];
        }
    })
}

/// `LiquidMercuryImageEffect.Apply`.
pub(super) fn liquid_mercury(source: &RgbaImage, v: &Values) -> RgbaImage {
    let reflection = v.f32("reflection").clamp(0.0, 100.0) / 100.0;
    let ripple = v.f32("ripple").clamp(0.0, 100.0) / 100.0;
    let shine = v.f32("shine").clamp(0.0, 100.0) / 100.0;
    let fluidity = v.f32("fluidity").clamp(0.0, 100.0) / 100.0;
    let depth = v.f32("depth").clamp(0.0, 100.0) / 100.0;
    let s = Src::new(source);
    let (w, h) = (s.w, s.h);
    let inv_w = 1.0 / 1.max(w as i32 - 1) as f32;
    let inv_h = 1.0 / 1.max(h as i32 - 1) as f32;
    let lum = |c: Px| luminance(skia_px(c)) / 255.0;
    par_rows(w, h, |y, row| {
        let vv = y as f32 * inv_h;
        for (x, out) in row.iter_mut().enumerate() {
            let src = skia_px(s.at(x, y));
            let l = lum(src);
            let gx = lum(s.at((x + 1).min(w - 1), y)) - lum(s.at(x.saturating_sub(1), y));
            let gy = lum(s.at(x, (y + 1).min(h - 1))) - lum(s.at(x, y.saturating_sub(1)));
            let u = x as f32 * inv_w;
            let wave_a = (u * 12.0 + vv * 6.5 + 0.8).sin();
            let wave_b = (u * 7.5 - vv * 14.0 - 1.4).cos();
            let field = (wave_a * 0.6 + wave_b * 0.4) * ripple;
            let mut nx = -gx * (1.35 + depth * 3.8) + field * 0.45;
            let mut ny = -gy * (1.35 + depth * 3.8) + field * 0.22;
            let mut nz = 1.0f32;
            let len = (nx * nx + ny * ny + nz * nz).sqrt();
            if len <= 0.0001 {
                (nx, ny, nz) = (0.0, 0.0, 1.0);
            } else {
                let inv = 1.0 / len;
                nx *= inv;
                ny *= inv;
                nz *= inv;
            }
            let ru = u + nx * (0.55 + fluidity * 0.55) + wave_b * fluidity * 0.05;
            let rv = vv - ny * (0.85 + fluidity * 0.45) + wave_a * fluidity * 0.03;
            let env = sample_environment(ru, rv);
            let diffuse = clamp01(nz * 0.65 + 0.15);
            let fresnel = (1.0 - clamp01(nz)).powf(2.7);
            let specular = clamp01(nx * -0.22 + ny * -0.32 + nz * 0.92).powf(12.0 + shine * 42.0);
            let mut metal = clamp01(l * 0.20 + diffuse * 0.26 + env * (0.32 + reflection * 0.42));
            metal = clamp01((metal - 0.5) * (1.15 + depth * 1.55) + 0.5);
            let mut silver = lerp(0.06, 0.94, metal);
            silver = lerp(silver, 1.0, specular * (0.34 + shine * 0.46));
            silver = lerp(silver, 1.0, fresnel * (0.20 + reflection * 0.22));
            let cool = 0.01 + env * 0.03;
            *out = rgb01(clamp01(silver - cool), clamp01(silver), clamp01(silver + cool * 1.25), src[3]);
        }
    })
}

fn sample_environment(u: f32, v: f32) -> f32 {
    let a = (u * 11.5 + v * 2.1 + 0.7).sin();
    let b = (u * 18.5 - v * 8.2 - 1.1).cos();
    let c = ((u * 0.82 + v * 1.28) * 12.0 + 2.6).sin();
    (a * 0.42 + b * 0.36 + c * 0.22) * 0.5 + 0.5
}

/// `LuminanceContourLinesImageEffect.Apply`.
pub(super) fn luminance_contour_lines(source: &RgbaImage, v: &Values) -> RgbaImage {
    let levels = v.int("levels").clamp(2, 64);
    let bg_strength = v.f32("background_strength").clamp(0.0, 100.0) / 100.0;
    let line_strength = v.f32("line_strength").clamp(0.0, 100.0) / 100.0;
    if line_strength <= 0.0 && bg_strength <= 0.0 {
        return source.clone();
    }
    let bias = v.f32("threshold").clamp(0.0, 255.0) / 255.0;
    let line_width = v.f32("line_width").clamp(0.0, 200.0) / 200.0;
    let feather = 0.04 + 0.22 * line_width;
    let lc = v.color("line_color");
    let la = lc[3] as f32 / 255.0;
    let (lr, lg, lb) = (lc[0] as f32 / 255.0, lc[1] as f32 / 255.0, lc[2] as f32 / 255.0);
    let invert = v.bool("invert");
    let levels_f = levels as f32;
    map_pixels(source, |c| {
        let src = skia_px(c);
        let lum = clamp01(luminance(src) / 255.0 + bias);
        let scaled = lum * levels_f;
        let q = scaled.floor();
        let frac = scaled - q;
        let q_lum = clamp01((q + 0.5) / levels_f);
        let dist = frac.min(1.0 - frac);
        let t = smooth_step(0.0, feather, dist);
        let mut mask = 1.0 - t;
        mask *= mask;
        if invert {
            mask = 1.0 - mask;
        }
        let bg = clamp01(lerp(lum, q_lum, bg_strength));
        let mix = mask * line_strength * la;
        rgb01(lerp(bg, lr, mix), lerp(bg, lg, mix), lerp(bg, lb, mix), src[3])
    })
}

/// A rounded rectangle path (`SKRoundRect`), the corners quarter circles.
pub(super) fn round_rect(rect: Rect, r: f32) -> Option<tiny_skia::Path> {
    let r = r.min(rect.width() / 2.0).min(rect.height() / 2.0).max(0.0);
    if r <= 0.0 {
        return Some(tiny_skia::PathBuilder::from_rect(rect));
    }
    // A quarter circle as one cubic: control points at 0.5523 of the radius.
    let k = r * (1.0 - 0.552_284_8);
    let (l, t, rt, b) = (rect.left(), rect.top(), rect.right(), rect.bottom());
    let mut pb = tiny_skia::PathBuilder::new();
    pb.move_to(l + r, t);
    pb.line_to(rt - r, t);
    pb.cubic_to(rt - k, t, rt, t + k, rt, t + r);
    pb.line_to(rt, b - r);
    pb.cubic_to(rt, b - k, rt - k, b, rt - r, b);
    pb.line_to(l + r, b);
    pb.cubic_to(l + k, b, l, b - k, l, b - r);
    pb.line_to(l, t + r);
    pb.cubic_to(l, t + k, l + k, t, l + r, t);
    pb.close();
    pb.finish()
}

/// `MacOSWindowImageEffect.Apply`: the image in a window frame with a title bar, on a canvas grown by the padding
/// and the shadow.
pub(super) fn macos_window(source: &RgbaImage, v: &Values) -> RgbaImage {
    const TITLE_BAR: i32 = 38;
    const BUTTON_RADIUS: f32 = 6.0;
    const BUTTON_SPACING: f32 = 20.0;
    const BUTTON_LEFT: f32 = 14.0;
    let corner = v.int("corner_radius").clamp(0, 30) as f32;
    let shadow = v.int("shadow_size").clamp(0, 60);
    let padding = v.int("padding").clamp(0, 100);
    let dark = v.bool("dark_mode");
    let (ww, wh) = (source.width() as i32, TITLE_BAR + source.height() as i32);
    let (tw, th) = (ww + padding * 2 + shadow * 2, wh + padding * 2 + shadow * 2);
    let mut canvas = Pixmap::new(tw as u32, th as u32).expect("non-empty size");
    let (wx, wy) = ((padding + shadow) as f32, (padding + shadow) as f32);
    let Some(window_rect) = Rect::from_xywh(wx, wy, ww as f32, wh as f32) else { return source.clone() };
    let Some(window) = round_rect(window_rect, corner) else { return source.clone() };
    if shadow > 0 {
        fill_blurred(&mut canvas, &window, None, [0, 0, 0, 60], shadow as f32 / 2.0);
    }
    let mut clip = Mask::new(tw as u32, th as u32).expect("non-empty size");
    clip.fill_path(&window, tiny_skia::FillRule::Winding, true, Transform::identity());
    let clip = Some(&clip);
    let id = Transform::identity();
    let (bar, bar_border) = if dark { ([56, 55, 57, 255], [45, 44, 46, 255]) } else { ([232, 232, 232, 255], [208, 208, 208, 255]) };
    if let Some(r) = Rect::from_xywh(wx, wy, ww as f32, TITLE_BAR as f32) {
        canvas.fill_rect(r, &paint(bar), id, clip);
    }
    let line_y = wy + TITLE_BAR as f32;
    let mut pb = tiny_skia::PathBuilder::new();
    pb.move_to(wx, line_y);
    pb.line_to(wx + ww as f32, line_y);
    if let Some(line) = pb.finish() {
        canvas.stroke_path(&line, &paint(bar_border), &tiny_skia::Stroke { width: 1.0, ..Default::default() }, id, clip);
    }
    let by = wy + TITLE_BAR as f32 / 2.0;
    let bx = wx + BUTTON_LEFT + BUTTON_RADIUS;
    for (i, c) in [[255u8, 95, 87, 255], [255, 189, 46, 255], [39, 201, 63, 255]].into_iter().enumerate() {
        if let Some(circle) = circle_path(bx + BUTTON_SPACING * i as f32, by, BUTTON_RADIUS) {
            canvas.fill_path(&circle, &paint(c), tiny_skia::FillRule::Winding, id, clip);
            let edge = [(c[0] as f32 * 0.8) as u8, (c[1] as f32 * 0.8) as u8, (c[2] as f32 * 0.8) as u8, 200];
            canvas.stroke_path(&circle, &paint(edge), &tiny_skia::Stroke { width: 0.5, ..Default::default() }, id, clip);
        }
    }
    let title = v.text("title");
    if !title.trim().is_empty() {
        let text_color = if dark { [220, 220, 220, 255] } else { [74, 74, 74, 255] };
        // "San Francisco", then "Segoe UI", Medium: the system's sans serif.
        let text_y = wy + TITLE_BAR as f32 / 2.0 + 13.0 / 3.0;
        let width = measure_text(title, "", 13.0, false, false);
        let t = text_path(title, "", 13.0, false, false);
        if let Some(path) = &t.path {
            let transform = Transform::from_translate(wx + ww as f32 / 2.0 - width / 2.0, text_y - t.baseline);
            canvas.fill_path(path, &paint(text_color), tiny_skia::FillRule::Winding, transform, clip);
        }
    }
    let src = to_pixmap(source);
    let pp = tiny_skia::PixmapPaint::default();
    canvas.draw_pixmap(wx as i32, wy as i32 + TITLE_BAR, src.as_ref(), &pp, id, clip);
    let border = if dark { [70, 70, 70, 180] } else { [180, 180, 180, 180] };
    canvas.stroke_path(&window, &paint(border), &tiny_skia::Stroke { width: 1.0, ..Default::default() }, id, None);
    from_pixmap(&canvas)
}

/// `MarbleBorderImageEffect.Apply`: the image grows by the border on every side.
pub(super) fn marble_border(source: &RgbaImage, v: &Values) -> RgbaImage {
    let border = v.int("border_size").clamp(2, 300);
    let vein_str = v.f32("vein_strength").clamp(0.0, 100.0) / 100.0;
    let scale = v.f32("vein_scale").clamp(5.0, 100.0) / 1000.0;
    let base = v.color("base_color");
    let vein = v.color("vein_color");
    let bevel = v.bool("inner_bevel");
    let (sw, sh) = (source.width() as i32, source.height() as i32);
    let (nw, nh) = (sw + border * 2, sh + border * 2);
    let frame = par_rows(nw as usize, nh as usize, |y, row| {
        let y = y as i32;
        let band_y = y < border || y >= border + sh;
        for (x, out) in row.iter_mut().enumerate() {
            let x = x as i32;
            if !band_y && x >= border && x < border + sw {
                continue;
            }
            let turbulence = fractal_noise(x as f32 * scale, y as f32 * scale, 6, 2.0, 0.5, 42);
            let diag = (x + y) as f32 * scale * 2.0;
            let marble = ((diag + vein_str * turbulence * 20.0).sin() + 1.0) * 0.5;
            let marble = marble.powf(1.5);
            let mut c = [
                to_byte(lerp(base[0] as f32, vein[0] as f32, marble)),
                to_byte(lerp(base[1] as f32, vein[1] as f32, marble)),
                to_byte(lerp(base[2] as f32, vein[2] as f32, marble)),
                255,
            ];
            if bevel {
                let depth = inner_bevel_shade(x, y, border, sw, sh);
                if depth > 0.0 {
                    c = shade(c, -depth * 0.25);
                }
            }
            *out = c;
        }
    });
    let mut canvas = to_pixmap(&frame);
    draw_layer(&mut canvas, &to_pixmap(source), border, border, Blend::SrcOver, 1.0);
    let b = border as f32;
    if let Some(r) = Rect::from_xywh(b - 0.75, b - 0.75, sw as f32 + 1.5, sh as f32 + 1.5) {
        let path = tiny_skia::PathBuilder::from_rect(r);
        canvas.stroke_path(&path, &paint(shade(vein, -0.3)), &tiny_skia::Stroke { width: 1.5, ..Default::default() }, Transform::identity(), None);
    }
    from_pixmap(&canvas)
}

fn inner_bevel_shade(x: i32, y: i32, border: i32, sw: i32, sh: i32) -> f32 {
    let zone = border as f32 * 0.4;
    let (il, it, ir, ib) = (border as f32, border as f32, (border + sw) as f32, (border + sh) as f32);
    let (xf, yf) = (x as f32, y as f32);
    let mut d = f32::MAX;
    if xf < il {
        d = d.min(il - xf);
    }
    if xf >= ir {
        d = d.min(xf - (ir - 1.0));
    }
    if yf < it {
        d = d.min(it - yf);
    }
    if yf >= ib {
        d = d.min(yf - (ib - 1.0));
    }
    let t = 1.0 - (d / zone).clamp(0.0, 1.0);
    smooth_step(0.0, 1.0, t)
}

fn shade(c: Px, amount: f32) -> Px {
    rgb01(c[0] as f32 / 255.0 + amount, c[1] as f32 / 255.0 + amount, c[2] as f32 / 255.0 + amount, c[3])
}
