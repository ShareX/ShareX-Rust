//! The Drawings effects that scatter random shapes over the image: Confetti, Snowflakes and Fake cursor. They use
//! `Random.Shared` in C#, so every run differs there too.

use super::super::helpers::*;
use super::super::skia::*;
use super::super::{effect, params, EffectCategory::*, EffectDefinition, Param, Values};
use super::{draw_line_px, solid, stroke};
use image::RgbaImage;
use tiny_skia::{FillRule, LineCap, LineJoin, PathBuilder, Pixmap, Rect, Transform};

pub(super) fn definitions() -> Vec<EffectDefinition> {
    vec![
        effect(
            "confetti",
            "Confetti",
            "Scatters colorful confetti pieces over the image.",
            "image-effect/party-popper",
            Drawings,
            params![
                Param::int_slider("count", "Count", 10, 1000, 150),
                Param::int_slider("min_size", "Min size", 2, 40, 4),
                Param::int_slider("max_size", "Max size", 4, 80, 12),
                Param::slider("opacity", "Opacity", 0.0, 100.0, 90.0),
                Param::toggle("background", "Background", false),
            ],
            confetti,
        ),
        effect(
            "snowflakes",
            "Snowflakes",
            "Scatters snowflakes over the image.",
            "image-effect/snowflake",
            Drawings,
            params![
                Param::int_slider("count", "Count", 10, 500, 80),
                Param::int_slider("min_size", "Min size", 2, 20, 3),
                Param::int_slider("max_size", "Max size", 4, 60, 14),
                Param::slider("opacity", "Opacity", 0.0, 100.0, 85.0),
                Param::toggle("random_angle", "Random angle", true),
                Param::toggle("background", "Background", false),
            ],
            snowflakes,
        ),
        effect(
            "fake_cursor",
            "Fake cursor",
            "Draws fake mouse cursors at random positions on the image.",
            "image-editor/cursor",
            Drawings,
            params![
                Param::int_slider("count", "Count", 1, 200, 1),
                Param::slider("scale", "Scale", 0.5, 5.0, 1.0).ticks(0.5, true),
                Param::toggle("random_size", "Random size", false),
                Param::slider("random_size_min", "Random size min", 0.5, 5.0, 0.5).ticks(0.5, true),
                Param::slider("random_size_max", "Random size max", 0.5, 5.0, 2.0).ticks(0.5, true),
                Param::toggle("random_angle", "Random angle", false),
                Param::int_number("random_angle_min", "Random angle min", 0, 360, 0),
                Param::int_number("random_angle_max", "Random angle max", 0, 360, 360),
                Param::color("fill_color", "Fill color", [255, 255, 255, 255]),
                Param::color("border_color", "Border color", [0, 0, 0, 255]),
            ],
            fake_cursor,
        ),
    ]
}

/// The result canvas: the source, or a cleared one when the effect draws behind the image (`Background`).
fn start(source: &RgbaImage, background: bool) -> Pixmap {
    if background { Pixmap::new(source.width(), source.height()).expect("non-empty size") } else { to_pixmap(source) }
}

/// Draws the source over the drawings when they go behind it, and returns the image.
fn finish(mut canvas: Pixmap, source: &RgbaImage, background: bool) -> RgbaImage {
    if background {
        draw_layer(&mut canvas, &to_pixmap(source), 0, 0, Blend::SrcOver, 1.0);
    }
    from_pixmap(&canvas)
}

const CONFETTI_COLORS: [Px; 10] = [
    [255, 56, 96, 255],
    [255, 165, 0, 255],
    [255, 215, 0, 255],
    [0, 200, 83, 255],
    [0, 176, 255, 255],
    [156, 39, 176, 255],
    [255, 64, 129, 255],
    [0, 230, 118, 255],
    [255, 234, 0, 255],
    [29, 233, 182, 255],
];

/// `ConfettiImageEffect`: rotated rectangles, ovals and triangles in party colors.
fn confetti(source: &RgbaImage, v: &Values) -> RgbaImage {
    let count = v.int("count");
    if count <= 0 {
        return source.clone();
    }
    let alpha = (v.f32("opacity") / 100.0).clamp(0.0, 1.0);
    if alpha <= 0.0 {
        return source.clone();
    }
    let (min_setting, max_setting) = (v.int("min_size"), v.int("max_size"));
    let min_size = 2.max(min_setting.min(max_setting));
    let max_size = min_size.max(max_setting);
    let background = v.bool("background");
    let mut canvas = start(source, background);
    let (sw, sh) = (source.width() as i32, source.height() as i32);
    let mut random = DotNetRandom::shared();
    for _ in 0..count {
        let x = random.next_range(0, sw) as f32;
        let y = random.next_range(0, sh) as f32;
        let w = random.next_range(min_size, max_size + 1) as f32;
        let h = random.next_range(min_size, max_size + 1) as f32;
        let angle = random.next_range(0, 360) as f32;
        let c = CONFETTI_COLORS[random.next_max(CONFETTI_COLORS.len() as i32) as usize];
        let p = solid(with_alpha(c, (c[3] as f32 * alpha) as u8), true);
        let ts = Transform::from_translate(x, y).pre_concat(Transform::from_rotate(angle));
        let path = match random.next_max(3) {
            0 => Rect::from_xywh(-w / 2.0, -h / 2.0, w, h).map(PathBuilder::from_rect),
            1 => Rect::from_ltrb(-w / 2.0, -h / 2.0, w / 2.0, h / 2.0).and_then(PathBuilder::from_oval),
            _ => {
                let mut pb = PathBuilder::new();
                pb.move_to(0.0, -h / 2.0);
                pb.line_to(w / 2.0, h / 2.0);
                pb.line_to(-w / 2.0, h / 2.0);
                pb.close();
                pb.finish()
            }
        };
        if let Some(path) = path {
            canvas.fill_path(&path, &p, FillRule::Winding, ts, None);
        }
    }
    finish(canvas, source, background)
}

/// `SnowflakesImageEffect`: six-branched flakes with a soft glow.
fn snowflakes(source: &RgbaImage, v: &Values) -> RgbaImage {
    let count = v.int("count");
    if count <= 0 {
        return source.clone();
    }
    let alpha = (v.f32("opacity") / 100.0).clamp(0.0, 1.0);
    if alpha <= 0.0 {
        return source.clone();
    }
    let (min_setting, max_setting) = (v.int("min_size"), v.int("max_size"));
    let min_size = 2.max(min_setting.min(max_setting));
    let max_size = min_size.max(max_setting);
    let background = v.bool("background");
    let random_angle = v.bool("random_angle");
    let mut canvas = start(source, background);
    let (sw, sh) = (source.width() as i32, source.height() as i32);
    let mut random = DotNetRandom::shared();
    for _ in 0..count {
        let x = random.next_range(0, sw) as f32;
        let y = random.next_range(0, sh) as f32;
        let size = random.next_range(min_size, max_size + 1) as f32;
        let flake_alpha = alpha * (0.5 + random.next_single() * 0.5);
        let angle = if random_angle { random.next_single() * 360.0 } else { 0.0 };
        draw_snowflake(&mut canvas, x, y, size, flake_alpha, angle);
    }
    finish(canvas, source, background)
}

/// `SnowflakesImageEffect.DrawSnowflake`.
fn draw_snowflake(canvas: &mut Pixmap, cx: f32, cy: f32, size: f32, alpha: f32, rotation: f32) {
    let a = (255.0 * alpha) as u8;
    let ts = Transform::from_rotate_at(rotation, cx, cy);

    // The glow: a circle drawn with SKMaskFilter.CreateBlur(Normal, size * 0.4). Rotating a circle about its center
    // changes nothing, so it is drawn without the rotation.
    draw_blurred_circle(canvas, cx, cy, size * 0.6, size * 0.4, [200, 220, 255, (a as f32 * 0.3) as u8]);

    let line = stroke(1f32.max(size * 0.1), LineCap::Round, LineJoin::Miter);
    let line_color = [240, 248, 255, a];
    let half_size = size / 2.0;
    for b in 0..6 {
        let angle = b as f32 * 60.0 * std::f32::consts::PI / 180.0;
        let (sin, cos) = angle.sin_cos();
        let (ex, ey) = (cx + cos * half_size, cy + sin * half_size);
        draw_line_px(canvas, (cx, cy), (ex, ey), line_color, &line, ts);
        if size >= 6.0 {
            let branch_len = half_size * 0.35;
            let (mid_x, mid_y) = (cx + cos * half_size * 0.55, cy + sin * half_size * 0.55);
            for side in [-1.0f32, 1.0] {
                let side_angle = angle + side * std::f32::consts::PI / 3.0;
                let (bex, bey) = (mid_x + side_angle.cos() * branch_len, mid_y + side_angle.sin() * branch_len);
                draw_line_px(canvas, (mid_x, mid_y), (bex, bey), line_color, &line, ts);
            }
        }
    }

    if let Some(dot) = PathBuilder::from_circle(cx, cy, 1f32.max(size * 0.08)) {
        canvas.fill_path(&dot, &solid([255, 255, 255, a], true), FillRule::Winding, ts, None);
    }
}

/// A filled circle drawn with a Gaussian mask blur of `sigma` (`SKMaskFilter.CreateBlur(SKBlurStyle.Normal, sigma)`):
/// its coverage is blurred, then filled with `color`.
fn draw_blurred_circle(canvas: &mut Pixmap, cx: f32, cy: f32, radius: f32, sigma: f32, color: Px) {
    if color[3] == 0 || radius <= 0.0 {
        return;
    }
    let half = radius.ceil() as i32 + blur_reach(sigma) as i32 + 2;
    let (ox, oy) = (cx.floor() as i32 - half, cy.floor() as i32 - half);
    let side = (half * 2 + 1) as u32;
    let Some(mut mask_pixmap) = Pixmap::new(side, side) else { return };
    let Some(circle) = PathBuilder::from_circle(cx - ox as f32, cy - oy as f32, radius) else { return };
    mask_pixmap.fill_path(&circle, &solid([255, 255, 255, 255], true), FillRule::Winding, Transform::identity(), None);
    let mut mask: Vec<u8> = mask_pixmap.pixels().iter().map(|p| p.alpha()).collect();
    blur_alpha(&mut mask, side as usize, side as usize, sigma, sigma);
    let mut layer = mask_pixmap;
    for (p, m) in layer.pixels_mut().iter_mut().zip(&mask) {
        let a = ((*m as u32 * color[3] as u32 + 127) / 255) as u8;
        *p = tiny_skia::ColorU8::from_rgba(color[0], color[1], color[2], a).premultiply();
    }
    draw_layer(canvas, &layer, ox, oy, Blend::SrcOver, 1.0);
}

/// The arrow of `FakeCursorImageEffect`: a standard pointer about 15 x 23 pixels at a scale of one.
const CURSOR_OUTLINE: [(f32, f32); 7] = [(0.0, 0.0), (0.0, 20.4), (5.7, 15.6), (9.6, 23.4), (12.6, 22.2), (8.7, 14.4), (15.3, 14.4)];

/// `FakeCursorImageEffect`: arrow pointers at random places, of random sizes and angles when asked.
fn fake_cursor(source: &RgbaImage, v: &Values) -> RgbaImage {
    let count = v.int("count").clamp(1, 200);
    let (scale_setting, random_size) = (v.f32("scale"), v.bool("random_size"));
    let (size_min, size_max) = (v.f32("random_size_min"), v.f32("random_size_max"));
    let random_angle = v.bool("random_angle");
    let (angle_min, angle_max) = (v.int("random_angle_min"), v.int("random_angle_max"));
    let (fill, border) = (v.color("fill_color"), v.color("border_color"));
    let mut canvas = to_pixmap(source);
    let (sw, sh) = (source.width() as i32, source.height() as i32);
    let mut pb = PathBuilder::new();
    pb.move_to(CURSOR_OUTLINE[0].0, CURSOR_OUTLINE[0].1);
    for &(x, y) in &CURSOR_OUTLINE[1..] {
        pb.line_to(x, y);
    }
    pb.close();
    let Some(path) = pb.finish() else { return source.clone() };
    let border_stroke = stroke(1.5, LineCap::Butt, LineJoin::Round);
    let mut random = DotNetRandom::shared();
    for _ in 0..count {
        let scale = if random_size { size_min + random.next_single() * (size_min.max(size_max) - size_min) } else { scale_setting };
        let scale = scale.clamp(0.5, 5.0);
        let (cursor_width, cursor_height) = (15.3 * scale, 23.4 * scale);
        let x = random.next_range(0, 1.max(sw - cursor_width as i32)) as f32;
        let y = random.next_range(0, 1.max(sh - cursor_height as i32)) as f32;
        let mut ts = Transform::from_translate(x, y);
        if random_angle {
            let (min_a, max_a) = (angle_min.min(angle_max), angle_min.max(angle_max));
            let angle = if min_a == max_a { min_a } else { random.next_range(min_a, max_a) };
            ts = ts.pre_concat(Transform::from_rotate_at(angle as f32, cursor_width / 2.0, cursor_height / 2.0));
        }
        ts = ts.pre_scale(scale, scale);
        canvas.stroke_path(&path, &solid(border, true), &border_stroke, ts, None);
        canvas.fill_path(&path, &solid(fill, true), FillRule::Winding, ts, None);
    }
    from_pixmap(&canvas)
}
