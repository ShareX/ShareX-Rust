//! GhostTrail to GradientFadeBorder.

use super::common::*;
use crate::effects::helpers::*;
use crate::effects::skia::*;
use crate::effects::{effect, params, EffectCategory::*, EffectDefinition, Param, Values};
use image::RgbaImage;
use tiny_skia::{BlendMode, LineCap, Paint, Pixmap, SpreadMode, Stroke};

pub(super) fn definitions() -> Vec<EffectDefinition> {
    vec![
        effect(
            "ghost_trail",
            "Ghost trail",
            "Creates fading ghost copies offset from the original image.",
            "image-effect/ghost",
            Filters,
            params![
                Param::int_slider("copies", "Copies", 1, 8, 3),
                Param::int_slider("offset_x", "Offset X", -50, 50, 15),
                Param::int_slider("offset_y", "Offset Y", -50, 50, 5),
                Param::slider("fade", "Fade", 10.0, 90.0, 50.0),
            ],
            ghost_trail,
        ),
        effect(
            "glare",
            "Glare",
            "Adds a bright glare/light flare at a specified position.",
            "image-effect/sparkle",
            Filters,
            params![
                Param::slider("position_x", "Position X (%)", 0.0, 100.0, 50.0),
                Param::slider("position_y", "Position Y (%)", 0.0, 100.0, 30.0),
                Param::slider("radius", "Radius", 5.0, 100.0, 30.0),
                Param::slider("intensity", "Intensity", 0.0, 100.0, 80.0),
                Param::int_slider("ray_count", "Ray count", 0, 12, 6),
                Param::slider("ray_length", "Ray length", 0.0, 100.0, 50.0),
                Param::color("color", "Color", [255, 255, 255, 255]),
            ],
            glare,
        ),
        effect(
            "glitch_shift",
            "Glitch shift",
            "Randomly shifts horizontal bands of the image for a digital glitch look.",
            "app/zap",
            Filters,
            params![Param::int_slider("intensity", "Intensity", 1, 100, 30), Param::int_slider("bands", "Band count", 2, 50, 12)],
            glitch_shift,
        ),
        effect(
            "glow",
            "Glow",
            "Applies a glowing effect.",
            "app/lightbulb",
            Filters,
            params![
                Param::int_slider("size", "Size", 1, 100, 20).ticks(1.0, false),
                Param::slider("strength", "Strength", 1.0, 100.0, 80.0).ticks(1.0, false).format("{0:0}%"),
                Param::int_slider("offset_x", "Offset X", -100, 100, 0).ticks(1.0, false),
                Param::int_slider("offset_y", "Offset Y", -100, 100, 0).ticks(1.0, false),
                Param::color("color", "Color", [255, 255, 255, 255]),
                Param::toggle("auto_resize", "Auto resize", true),
            ],
            glow,
        ),
        effect(
            "golden_border",
            "Golden border",
            "Adds a luxurious picture frame border to the image.",
            "image-effect/crown",
            Filters,
            params![
                Param::int_slider("size", "Size", 5, 80, 25),
                Param::slider("bevel_strength", "Bevel strength", 0.0, 100.0, 60.0),
                Param::color("color", "Color", [212, 175, 55, 255]),
                Param::toggle("inner_border", "Inner border", true),
                Param::toggle("outer_border", "Outer border", true),
            ],
            golden_border,
        ),
        effect(
            "gradient_fade_border",
            "Gradient fade border",
            "Adds a multi-stop gradient border that smoothly fades between configurable colors.",
            "app/blend",
            Filters,
            params![
                Param::int_number("border_size", "Border size", 10, 300, 50),
                Param::color("outer_color", "Outer color", [10, 10, 35, 255]),
                Param::color("mid_color", "Mid color", [60, 20, 120, 255]),
                Param::color("inner_color", "Inner color", [180, 80, 200, 255]),
                Param::slider("mid_position", "Mid-color position %", 10.0, 90.0, 50.0),
                Param::toggle("glow_edge", "Inner glow edge", true),
            ],
            gradient_fade_border,
        ),
    ]
}

fn ghost_trail(source: &RgbaImage, v: &Values) -> RgbaImage {
    let copies = v.int("copies").max(1);
    let (ox, oy) = (v.int("offset_x"), v.int("offset_y"));
    let fade_step = (v.f32("fade") / 100.0).clamp(0.1, 0.9);
    let src = to_pixmap(source);
    let mut canvas = Pixmap::new(source.width(), source.height()).expect("non-empty size");
    for i in (1..=copies).rev() {
        let alpha = (1.0 - fade_step).powi(i);
        let a = (255.0 * alpha) as u8;
        draw_layer(&mut canvas, &src, ox * i, oy * i, Blend::SrcOver, a as f32 / 255.0);
    }
    draw_layer(&mut canvas, &src, 0, 0, Blend::SrcOver, 1.0);
    from_pixmap(&canvas)
}

fn glare(source: &RgbaImage, v: &Values) -> RgbaImage {
    let intensity = v.f32("intensity").clamp(0.0, 100.0) / 100.0;
    if intensity <= 0.0 {
        return source.clone();
    }
    let (w, h) = (source.width() as f32, source.height() as f32);
    let cx = w * v.f32("position_x").clamp(0.0, 100.0) / 100.0;
    let cy = h * v.f32("position_y").clamp(0.0, 100.0) / 100.0;
    let diagonal = (w * w + h * h).sqrt();
    let radius_px = diagonal * v.f32("radius").clamp(5.0, 100.0) / 200.0;
    let ray_length_px = diagonal * v.f32("ray_length").clamp(0.0, 100.0) / 200.0;
    let c = v.color("color");
    let mut canvas = to_pixmap(source);
    let glare_alpha = (255.0 * intensity) as u8;
    let center = with_alpha(c, glare_alpha);
    let edge = with_alpha(c, 0);
    let mid = with_alpha(c, (glare_alpha as f32 * 0.4) as u8);
    if let Some(shader) = radial((cx, cy), radius_px, &[center, mid, edge], Some(&[0.0, 0.4, 1.0]), SpreadMode::Pad) {
        let paint = Paint { shader, anti_alias: true, blend_mode: BlendMode::Screen, ..Default::default() };
        fill_rect(&mut canvas, 0.0, 0.0, w, h, &paint);
    }
    let ray_count = v.int("ray_count").clamp(0, 12);
    if ray_count > 0 && ray_length_px > 1.0 {
        let angle_step = 360.0 / ray_count as f32;
        let stroke = Stroke { width: radius_px * 0.15, line_cap: LineCap::Round, ..Default::default() };
        for i in 0..ray_count {
            let angle = i as f32 * angle_step * std::f32::consts::PI / 180.0;
            let (ex, ey) = (cx + angle.cos() * ray_length_px, cy + angle.sin() * ray_length_px);
            if let Some(shader) = linear((cx, cy), (ex, ey), &[center, edge], None, SpreadMode::Pad) {
                let paint = Paint { shader, anti_alias: true, blend_mode: BlendMode::Screen, ..Default::default() };
                draw_line(&mut canvas, cx, cy, ex, ey, &stroke, &paint);
            }
        }
    }
    from_pixmap(&canvas)
}

fn glitch_shift(source: &RgbaImage, v: &Values) -> RgbaImage {
    let intensity = v.int("intensity");
    if intensity <= 0 {
        return source.clone();
    }
    let (w, h) = (source.width() as i32, source.height() as i32);
    let src = pixels(source);
    let mut dst = src.clone();
    let mut rng = DotNetRandom::new(42);
    let max_shift = w * intensity / 100;
    let band_count = v.int("bands").max(2);
    for _ in 0..band_count {
        let band_start = rng.next_max(h);
        let band_height = rng.next_range(2, 3.max(h / band_count));
        let shift = rng.next_range(-max_shift, max_shift + 1);
        for y in band_start..(band_start + band_height).min(h) {
            for x in 0..w {
                let sx = x - shift;
                dst[(y * w + x) as usize] = if sx >= 0 && sx < w { src[(y * w + sx) as usize] } else { [0, 0, 0, 255] };
            }
        }
    }
    from_pixels(w as u32, h as u32, dst)
}

fn glow(source: &RgbaImage, v: &Values) -> RgbaImage {
    let size = v.int("size");
    let (ox, oy) = (v.int("offset_x"), v.int("offset_y"));
    let auto = v.bool("auto_resize");
    let pad = if auto { size } else { 0 };
    let (left, right) = if auto { ((-ox).max(0) + pad, ox.max(0) + pad) } else { (0, 0) };
    let (top, bottom) = if auto { ((-oy).max(0) + pad, oy.max(0) + pad) } else { (0, 0) };
    let (nw, nh) = (source.width() as i32 + left + right, source.height() as i32 + top + bottom);
    let mut canvas = Pixmap::new(nw.max(1) as u32, nh.max(1) as u32).expect("non-empty size");
    let glow_color = with_alpha(v.color("color"), (255.0 * v.f32("strength") / 100.0) as u8);
    let tinted = map_pixels(source, |c| blend_color_filter_px(c, glow_color, Blend::SrcIn));
    draw_blurred(&mut canvas, &to_pixmap(&tinted), left + ox, top + oy, size as f32, Blend::SrcOver, 1.0);
    draw_layer(&mut canvas, &to_pixmap(source), left, top, Blend::SrcOver, 1.0);
    from_pixmap(&canvas)
}

fn darken(c: Px, f: f32) -> Px {
    [(c[0] as f32 * (1.0 - f)) as u8, (c[1] as f32 * (1.0 - f)) as u8, (c[2] as f32 * (1.0 - f)) as u8, c[3]]
}

fn lighten(c: Px, f: f32) -> Px {
    let l = |v: u8| (255f32).min(v as f32 + (255 - v) as f32 * f) as u8;
    [l(c[0]), l(c[1]), l(c[2]), c[3]]
}

fn golden_border(source: &RgbaImage, v: &Values) -> RgbaImage {
    let size = v.int("size").clamp(5, 80);
    let bevel = v.f32("bevel_strength").clamp(0.0, 100.0) / 100.0;
    let base = v.color("color");
    let (dark, light, highlight) = (darken(base, 0.55), lighten(base, 0.35), lighten(base, 0.60));
    let (nw, nh) = (source.width() as i32 + size * 2, source.height() as i32 + size * 2);
    let mut canvas = Pixmap::new(nw as u32, nh as u32).expect("non-empty size");
    draw_golden_frame(&mut canvas, nw as f32, nh as f32, size as f32, bevel, base, dark, light, highlight);
    draw_image(&mut canvas, source, size, size);
    let line = paint(dark);
    if v.bool("inner_border") {
        stroke_rect(&mut canvas, (size - 1) as f32, (size - 1) as f32, (source.width() + 2) as f32, (source.height() + 2) as f32, 1.5, &line);
    }
    if v.bool("outer_border") {
        stroke_rect(&mut canvas, 0.5, 0.5, (nw - 1) as f32, (nh - 1) as f32, 1.5, &line);
    }
    from_pixmap(&canvas)
}

#[allow(clippy::too_many_arguments)]
fn draw_golden_frame(c: &mut Pixmap, width: f32, height: f32, size: f32, bevel: f32, base: Px, dark: Px, light: Px, highlight: Px) {
    let base_paint = paint(base);
    fill_rect(c, 0.0, 0.0, width, size, &base_paint);
    fill_rect(c, 0.0, height - size, width, size, &base_paint);
    fill_rect(c, 0.0, 0.0, size, height, &base_paint);
    fill_rect(c, width - size, 0.0, size, height, &base_paint);
    if bevel <= 0.0 {
        return;
    }
    let clear = with_alpha(base, 0);
    let a = |v: f32| (v * bevel) as u8;
    let band = |c: &mut Pixmap, p0: (f32, f32), p1: (f32, f32), from: Px, rect: (f32, f32, f32, f32)| {
        fill_rect_shader(c, rect.0, rect.1, rect.2, rect.3, linear(p0, p1, &[from, clear], None, SpreadMode::Pad));
    };
    let bw = size * 0.35 * bevel;
    band(c, (0.0, 0.0), (0.0, bw), with_alpha(highlight, a(200.0)), (0.0, 0.0, width, bw));
    band(c, (0.0, 0.0), (bw, 0.0), with_alpha(highlight, a(180.0)), (0.0, 0.0, bw, height));
    band(c, (0.0, height), (0.0, height - bw), with_alpha(dark, a(200.0)), (0.0, height - bw, width, bw));
    band(c, (width, 0.0), (width - bw, 0.0), with_alpha(dark, a(200.0)), (width - bw, 0.0, bw, height));
    let ib = size * 0.25 * bevel;
    band(c, (0.0, size), (0.0, size - ib), with_alpha(dark, a(160.0)), (size, size - ib, width - size * 2.0, ib));
    band(c, (size, 0.0), (size - ib, 0.0), with_alpha(dark, a(140.0)), (size - ib, size, ib, height - size * 2.0));
    band(c, (0.0, height - size), (0.0, height - size + ib), with_alpha(light, a(140.0)), (size, height - size, width - size * 2.0, ib));
    band(c, (width - size, 0.0), (width - size + ib, 0.0), with_alpha(light, a(140.0)), (width - size, size, ib, height - size * 2.0));
    let groove = size * 0.5;
    let stroke = Stroke { width: 1.0, ..Default::default() };
    for (color, d) in [(with_alpha(dark, a(120.0)), 0.0), (with_alpha(highlight, a(80.0)), 1.0)] {
        let p = paint(color);
        draw_line(c, 0.0, groove + d, width, groove + d, &stroke, &p);
        draw_line(c, 0.0, height - groove + d, width, height - groove + d, &stroke, &p);
        draw_line(c, groove + d, 0.0, groove + d, height, &stroke, &p);
        draw_line(c, width - groove + d, 0.0, width - groove + d, height, &stroke, &p);
    }
}

fn gradient_fade_border(source: &RgbaImage, v: &Values) -> RgbaImage {
    let border = v.int("border_size").clamp(10, 300);
    let mid_t = v.f32("mid_position").clamp(10.0, 90.0) / 100.0;
    let (outer, mid, inner) = (v.color("outer_color"), v.color("mid_color"), v.color("inner_color"));
    let (sw, sh) = (source.width() as i32, source.height() as i32);
    let (nw, nh) = (sw + border * 2, sh + border * 2);
    let lerp_c = |a: Px, b: Px, t: f32| -> Px { std::array::from_fn(|i| to_byte(a[i] as f32 + (b[i] as f32 - a[i] as f32) * t)) };
    let frame = par_rows(nw as usize, nh as usize, |y, row| {
        let y = y as i32;
        let (top, bottom) = (y < border, y >= border + sh);
        for (x, out) in row.iter_mut().enumerate() {
            let x = x as i32;
            let (left, right) = (x < border, x >= border + sw);
            if !top && !bottom && !left && !right {
                continue;
            }
            let dl = if left { border - x } else { 0 };
            let dr = if right { x - border - sw + 1 } else { 0 };
            let dt = if top { border - y } else { 0 };
            let db = if bottom { y - border - sh + 1 } else { 0 };
            let dist = dl.max(dr).max(dt.max(db));
            let t = (dist as f32 / border as f32).clamp(0.0, 1.0);
            *out = if t < mid_t {
                lerp_c(inner, mid, smooth_step(0.0, 1.0, t / mid_t))
            } else {
                lerp_c(mid, outer, smooth_step(0.0, 1.0, (t - mid_t) / (1.0 - mid_t)))
            };
        }
    });
    let mut canvas = to_pixmap(&frame);
    draw_image(&mut canvas, source, border, border);
    if v.bool("glow_edge") {
        let mut layer = Pixmap::new(nw as u32, nh as u32).expect("non-empty size");
        stroke_rect(&mut layer, border as f32, border as f32, sw as f32, sh as f32, 3.0, &paint(with_alpha(inner, 120)));
        draw_blurred(&mut canvas, &layer, 0, 0, 4.0, Blend::SrcOver, 1.0);
    }
    from_pixmap(&canvas)
}
