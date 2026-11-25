//! Wooden frame, Zigzag border, Zoom blur.

use super::draw::*;
use super::prelude::*;
use tiny_skia::{PathBuilder, PixmapPaint, Stroke, Transform};

pub(super) fn definitions() -> Vec<EffectDefinition> {
    vec![
        effect(
            "wooden_frame",
            "Wooden frame",
            "Adds a procedural wooden frame around the image.",
            "image-effect/frame",
            Filters,
            params![
                Param::int_number("frame_width", "Frame width", 2, 300, 48),
                Param::slider("grain_strength", "Grain strength", 0.0, 100.0, 60.0),
                Param::slider("bevel_strength", "Bevel strength", 0.0, 100.0, 65.0),
                Param::color("wood_color", "Wood color", [139, 94, 60, 255]),
            ],
            wooden_frame,
        ),
        effect(
            "zigzag_border",
            "Zigzag border",
            "Adds a border with decorative jagged zigzag inner teeth that bite into the image edges.",
            "image-effect/waves",
            Filters,
            params![
                Param::int_number("border_size", "Border size", 8, 200, 36),
                Param::slider("teeth_height", "Teeth height", 5.0, 80.0, 40.0),
                Param::slider("teeth_width", "Teeth width", 4.0, 80.0, 24.0),
                Param::color("frame_color", "Frame color", [40, 40, 50, 255]),
                Param::color("accent_color", "Accent color", [220, 180, 60, 255]),
                Param::toggle("accent_stripe", "Accent stripe", true),
            ],
            zigzag_border,
        ),
        effect(
            "zoom_blur",
            "Zoom blur",
            "Applies a radial zoom blur emanating from a center point.",
            "app/zoom-in",
            Filters,
            params![
                Param::slider("strength", "Strength", 0.0, 100.0, 35.0),
                Param::int_slider("samples", "Samples", 4, 64, 24),
                Param::slider("center_x", "Center X", 0.0, 100.0, 50.0),
                Param::slider("center_y", "Center Y", 0.0, 100.0, 50.0),
            ],
            zoom_blur,
        ),
    ]
}

// ---------------------------------------------------------------------------------------------------------------------
// Wooden frame

const WOOD_SEED: i32 = 1649;

#[derive(Clone, Copy, PartialEq)]
enum Side {
    Top,
    Bottom,
    Left,
    Right,
}

fn wooden_frame(source: &RgbaImage, v: &Values) -> RgbaImage {
    let fw = v.int("frame_width").clamp(2, 300);
    let grain_strength = v.f32("grain_strength").clamp(0.0, 100.0) / 100.0;
    let bevel_strength = v.f32("bevel_strength").clamp(0.0, 100.0) / 100.0;
    let wood = v.color("wood_color");
    let (sw, sh) = (source.width() as i32, source.height() as i32);
    let (nw, nh) = (sw + fw * 2, sh + fw * 2);
    let frame = par_rows(nw as usize, nh as usize, |y, row| {
        let y = y as i32;
        let (top_band, bottom_band) = (y < fw, y >= fw + sh);
        for (x, out) in row.iter_mut().enumerate() {
            let x = x as i32;
            let (left_band, right_band) = (x < fw, x >= fw + sw);
            if !top_band && !bottom_band && !left_band && !right_band {
                continue;
            }
            let (side, along, across, outer, inner, board) = if top_band {
                (Side::Top, x, y, y, (fw - 1) - y, WOOD_SEED ^ 0x1C3)
            } else if bottom_band {
                (Side::Bottom, x, y - (fw + sh), (nh - 1) - y, y - (fw + sh), WOOD_SEED ^ 0x29B)
            } else if left_band {
                (Side::Left, y, x, x, (fw - 1) - x, WOOD_SEED ^ 0x35F)
            } else {
                (Side::Right, y, x - (fw + sw), (nw - 1) - x, x - (fw + sw), WOOD_SEED ^ 0x41D)
            };
            let (along, across) = (along as f32, across as f32);
            let span = (fw as f32 - 1.0).max(1.0);
            let across_ratio = across / span;
            let variation = (hash01(board, fw, WOOD_SEED) * 2.0 - 1.0) * 0.06;
            let grain = wood_grain(along, across, grain_strength, board);
            let mut shade = variation + bevel_shade(side, across_ratio, outer as f32, inner as f32, fw, bevel_strength);
            shade -= miter_seam_shade(x, y, nw, nh, fw);
            let r = wood[0] as f32 * (1.0 + grain + shade + 0.03);
            let g = wood[1] as f32 * (1.0 + grain * 0.82 + shade);
            let b = wood[2] as f32 * (1.0 + grain * 0.48 + shade - 0.03);
            *out = [to_byte(r), to_byte(g), to_byte(b), 255];
        }
    });
    let mut canvas = to_pixmap(&frame);
    draw_layer(&mut canvas, &to_pixmap(source), fw, fw, Blend::SrcOver, 1.0);
    from_pixmap(&canvas)
}

fn wood_grain(along: f32, across: f32, strength: f32, seed: i32) -> f32 {
    let coarse = hash01((along * 0.20) as i32, (across * 0.08) as i32, seed) * 2.0 - 1.0;
    let medium = hash01((along * 0.55) as i32, (across * 0.16) as i32, seed ^ 0x57) * 2.0 - 1.0;
    let fine = hash01((along * 1.30) as i32, (across * 0.42) as i32, seed ^ 0xA1) * 2.0 - 1.0;
    let wave1 = (along * 0.075 + coarse * 5.6 + across * 0.028).sin();
    let wave2 = (along * 0.19 - medium * 3.1 + across * 0.012).sin();
    // MathF.Sign: -1, 0 or 1 (Rust's signum gives 1 for +0).
    let sign = if wave1 > 0.0 { 1.0 } else if wave1 < 0.0 { -1.0 } else { 0.0 };
    let ridge = sign * wave1.abs().powf(1.75);
    let pore = fine * 0.12;
    let cross_tint = (across * 0.55 + coarse * 2.2).sin() * 0.04;
    (ridge * 0.20 + wave2 * 0.08 + pore + cross_tint) * strength
}

fn bevel_shade(side: Side, across_ratio: f32, outer: f32, inner: f32, fw: i32, strength: f32) -> f32 {
    let span = (fw as f32 * (0.16 + 0.10 * strength)).max(2.0);
    let outer_mask = 1.0 - smooth_step(0.0, span, outer);
    let inner_mask = 1.0 - smooth_step(0.0, span, inner);
    let slope = 0.5 - across_ratio;
    let shade = match side {
        Side::Top => outer_mask * 0.24 - inner_mask * 0.28 + slope * 0.12,
        Side::Left => outer_mask * 0.18 - inner_mask * 0.22 + slope * 0.10,
        Side::Right => -(outer_mask * 0.20) + inner_mask * 0.08 - slope * 0.08,
        Side::Bottom => -(outer_mask * 0.26) + inner_mask * 0.10 - slope * 0.12,
    };
    shade * strength
}

fn miter_seam_shade(x: i32, y: i32, w: i32, h: i32, fw: i32) -> f32 {
    let seam = (fw as f32 * 0.08).max(1.5);
    let f = |diagonal: f32| (1.0 - smooth_step(0.0, seam, diagonal.abs())) * 0.10;
    let fw1 = fw as f32 - 1.0;
    if x < fw && y < fw {
        f((x + y) as f32 - fw1)
    } else if x >= w - fw && y < fw {
        f(((w - 1 - x) + y) as f32 - fw1)
    } else if x < fw && y >= h - fw {
        f((x + (h - 1 - y)) as f32 - fw1)
    } else if x >= w - fw && y >= h - fw {
        f(((w - 1 - x) + (h - 1 - y)) as f32 - fw1)
    } else {
        0.0
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Zigzag border

fn zigzag_path(cw: i32, ch: i32, border: i32, tw: f32, th: f32) -> Option<tiny_skia::Path> {
    let (l, t) = (border as f32, border as f32);
    let (r, b) = ((cw - border) as f32, (ch - border) as f32);
    let mut pb = PathBuilder::new();
    pb.move_to(l, t);
    let mut x = l;
    while x < r {
        let next = (x + tw).min(r);
        let mid = x + tw * 0.5;
        if mid < r {
            pb.line_to(mid, t + th);
        }
        pb.line_to(next, t);
        x = next;
    }
    let mut y = t;
    while y < b {
        let next = (y + tw).min(b);
        let mid = y + tw * 0.5;
        if mid < b {
            pb.line_to(r - th, mid);
        }
        pb.line_to(r, next);
        y = next;
    }
    x = r;
    while x > l {
        let next = (x - tw).max(l);
        let mid = x - tw * 0.5;
        if mid > l {
            pb.line_to(mid, b - th);
        }
        pb.line_to(next, b);
        x = next;
    }
    y = b;
    while y > t {
        let next = (y - tw).max(t);
        let mid = y - tw * 0.5;
        if mid > t {
            pb.line_to(l + th, mid);
        }
        pb.line_to(l, next);
        y = next;
    }
    pb.close();
    pb.finish()
}

fn zigzag_border(source: &RgbaImage, v: &Values) -> RgbaImage {
    let border = v.int("border_size").clamp(8, 200);
    let th = v.f32("teeth_height").clamp(5.0, 80.0);
    let tw = v.f32("teeth_width").clamp(4.0, 80.0);
    let (nw, nh) = (source.width() as i32 + border * 2, source.height() as i32 + border * 2);
    let mut canvas = filled_pixmap(nw as u32, nh as u32, v.color("frame_color"));
    let Some(path) = zigzag_path(nw, nh, border, tw, th) else { return from_pixmap(&canvas) };
    if let Some(mask) = clip_mask(nw as u32, nh as u32, &path) {
        canvas.draw_pixmap(border, border, to_pixmap(source).as_ref(), &PixmapPaint::default(), Transform::identity(), Some(&mask));
    }
    if v.bool("accent_stripe") {
        let stroke = Stroke { width: (border as f32 * 0.1).max(2.0), ..Default::default() };
        canvas.stroke_path(&path, &paint(v.color("accent_color")), &stroke, Transform::identity(), None);
    }
    from_pixmap(&canvas)
}

// ---------------------------------------------------------------------------------------------------------------------
// Zoom blur

fn zoom_blur(source: &RgbaImage, v: &Values) -> RgbaImage {
    let strength = v.f32("strength").clamp(0.0, 100.0) / 100.0;
    let count = v.int("samples").clamp(4, 64) as usize;
    if strength <= 0.0001 {
        return source.clone();
    }
    let s = Src::new(source);
    let cx = v.f32("center_x").clamp(0.0, 100.0) / 100.0 * (s.w as f32 - 1.0);
    let cy = v.f32("center_y").clamp(0.0, 100.0) / 100.0 * (s.h as f32 - 1.0);
    let inv = if count <= 1 { 1.0 } else { 1.0 / (count - 1) as f32 };
    let taps: Vec<(f32, f32)> = (0..count)
        .map(|i| {
            let t = i as f32 * inv;
            (1.0 - t * strength, 1.0 - t * 0.6)
        })
        .collect();
    par_rows(s.w, s.h, |y, row| {
        let dy = y as f32 - cy;
        for (x, out) in row.iter_mut().enumerate() {
            let dx = x as f32 - cx;
            let mut sum = [0f32; 4];
            let mut sum_w = 0f32;
            for &(factor, w) in &taps {
                let p = s.bilinear(cx + dx * factor, cy + dy * factor);
                for c in 0..4 {
                    sum[c] += p[c] as f32 * w;
                }
                sum_w += w;
            }
            let inv = 1.0 / sum_w.max(0.0001);
            *out = std::array::from_fn(|c| to_byte(sum[c] * inv));
        }
    })
}
