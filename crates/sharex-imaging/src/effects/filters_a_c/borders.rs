//! The border effects of this module: `ArtDecoBorderImageEffect`, `BorderImageEffect`, `BrickWallBorderImageEffect`.

use crate::effects::skia::*;
use super::super::helpers::*;
use super::super::{effect, params, EffectCategory::*, EffectDefinition, Param, Values};
use super::common::*;
use image::RgbaImage;
use std::f32::consts::PI;
use tiny_skia::{PathBuilder, Pixmap};

pub(super) fn definitions() -> Vec<EffectDefinition> {
    vec![
        art_deco_definition(),
        border_definition(),
        brick_wall_definition(),
        candy_cane_definition(),
        celtic_knot_definition(),
        chain_link_definition(),
        chrome_definition(),
        circuit_board_definition(),
    ]
}

fn circuit_board_definition() -> EffectDefinition {
    effect(
        "circuit_board_border",
        "Circuit board border",
        "Adds a PCB circuit board border with copper traces, vias, and pads on a dark substrate.",
        "image-effect/circuit-board",
        Filters,
        params![
            Param::int_number("border_size", "Border size", 20, 300, 64),
            Param::color("board_color", "Board color", [12, 58, 32, 255]),
            Param::color("trace_color", "Trace color", [184, 115, 51, 255]),
            Param::slider("trace_density", "Trace density", 10.0, 100.0, 55.0),
            Param::toggle("glow", "Trace glow", true),
            Param::toggle("inner_line", "Inner line", true),
        ],
        circuit_board_border,
    )
}

/// A stroke drawn with `SKMaskFilter.CreateBlur(Normal, sigma)`: its coverage blurred, then `color` drawn through it,
/// source over, inside the clip rectangle (`clip`, whole pixels: left, top, right, bottom).
fn draw_blurred_stroke(canvas: &mut Pixmap, path: &tiny_skia::Path, stroke: &tiny_skia::Stroke, sigma: f32, color: Px, clip: (i32, i32, i32, i32)) {
    let Some(outline) = path.stroke(stroke, 1.0) else { return };
    let reach = super::super::skia::blur_reach(sigma) as i32 + 1;
    let b = outline.bounds();
    let x0 = (b.left().floor() as i32 - reach).max(clip.0);
    let y0 = (b.top().floor() as i32 - reach).max(clip.1);
    let x1 = (b.right().ceil() as i32 + reach).min(clip.2);
    let y1 = (b.bottom().ceil() as i32 + reach).min(clip.3);
    // The blur reads coverage past the clip, so rasterize the whole reach and cut after blurring.
    let (mx0, my0) = (b.left().floor() as i32 - reach, b.top().floor() as i32 - reach);
    let (mw, mh) = ((b.right().ceil() as i32 + reach - mx0).max(1) as u32, (b.bottom().ceil() as i32 + reach - my0).max(1) as u32);
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    let Some(mut mask) = tiny_skia::Mask::new(mw, mh) else { return };
    mask.fill_path(&outline, tiny_skia::FillRule::Winding, true, tiny_skia::Transform::from_translate(-mx0 as f32, -my0 as f32));
    super::super::skia::blur_alpha(mask.data_mut(), mw as usize, mh as usize, sigma, sigma);
    let data = mask.data();
    let cw = canvas.width() as i32;
    let pixels = canvas.pixels_mut();
    let ca = color[3] as f32 / 255.0;
    for y in y0..y1 {
        for x in x0..x1 {
            let m = data[((y - my0) as u32 * mw + (x - mx0) as u32) as usize];
            if m == 0 {
                continue;
            }
            let sa = ca * m as f32 / 255.0;
            let d = pixels[(y * cw + x) as usize];
            let blend = |s: u8, dc: u8| (s as f32 * sa + dc as f32 * (1.0 - sa)).round().clamp(0.0, 255.0) as u8;
            let a = (sa * 255.0 + d.alpha() as f32 * (1.0 - sa)).round().clamp(0.0, 255.0) as u8;
            let (r, g, bl) = (blend(color[0], d.red()), blend(color[1], d.green()), blend(color[2], d.blue()));
            if let Some(p) = tiny_skia::PremultipliedColorU8::from_rgba(r.min(a), g.min(a), bl.min(a), a) {
                pixels[(y * cw + x) as usize] = p;
            }
        }
    }
}

fn line(x1: f32, y1: f32, x2: f32, y2: f32) -> Option<tiny_skia::Path> {
    let mut pb = PathBuilder::new();
    pb.move_to(x1, y1);
    pb.line_to(x2, y2);
    pb.finish()
}

fn circuit_board_border(source: &RgbaImage, v: &Values) -> RgbaImage {
    const SEED: i32 = 8157;
    let border = clamp_i(v.int("border_size"), 20, 300);
    let density = v.f32("trace_density").clamp(10.0, 100.0) / 100.0;
    let board = v.color("board_color");
    let trace = v.color("trace_color");
    let glow = v.bool("glow");
    let (sw, sh) = (source.width() as i32, source.height() as i32);
    let (nw, nh) = (sw + border * 2, sh + border * 2);
    let mut canvas = Pixmap::new(nw as u32, nh as u32).expect("non-empty size");
    let b = border as f32;
    let (fw, fh, fsh) = (nw as f32, nh as f32, sh as f32);
    let mut board_paint = super::super::skia::paint(board);
    board_paint.anti_alias = false;
    for (x, y, w, h) in [(0.0, 0.0, fw, b), (0.0, fh - b, fw, b), (0.0, b, b, fsh), (fw - b, b, b, fsh)] {
        if let Some(r) = tiny_skia::Rect::from_xywh(x, y, w, h) {
            canvas.fill_rect(r, &board_paint, tiny_skia::Transform::identity(), None);
        }
    }
    let trace_w = (b * 0.045).max(1.5);
    let pad_r = trace_w * 1.8;
    let grid_step = (b * 0.22).max(6.0) as i32;
    let glow_color = [trace[0], trace[1], trace[2], 45];
    let glow_stroke = tiny_skia::Stroke { width: trace_w * 3.5, ..Default::default() };
    let trace_stroke = round_stroke(trace_w);
    let trace_paint = super::super::skia::paint(trace);
    let hole_paint = super::super::skia::paint(board);
    let bands = [
        (0.0, 0.0, fw, b, true, SEED ^ 0x1A),
        (0.0, fh - b, fw, b, true, SEED ^ 0x2B),
        (0.0, b, b, fsh, false, SEED ^ 0x3C),
        (fw - b, b, b, fsh, false, SEED ^ 0x4D),
    ];
    let id = tiny_skia::Transform::identity();
    for (rx, ry, rw, rh, horizontal, seed) in bands {
        let mask = clip_mask(nw as u32, nh as u32, rx, ry, rw, rh);
        let clip = (rx as i32, ry as i32, (rx + rw) as i32, (ry + rh) as i32);
        let primary = if horizontal { rw } else { rh };
        let cross_len = if horizontal { rh } else { rw };
        let num = (primary / grid_step as f32 * density) as i32 + 1;
        let circle = |canvas: &mut Pixmap, x: f32, y: f32, r: f32, paint: &tiny_skia::Paint| {
            if let Some(p) = circle_path(x, y, r) {
                canvas.fill_path(&p, paint, tiny_skia::FillRule::Winding, id, mask.as_ref());
            }
        };
        for i in 0..num {
            let h1 = hash01(i, seed, seed ^ 0x7F);
            let h2 = hash01(i, seed ^ 0x13, seed);
            let h3 = hash01(i, seed ^ 0x31, seed ^ 0x55);
            let along = h1 * primary;
            let across = h2 * cross_len * 0.85 + cross_len * 0.05;
            let t_len = (0.15 + h3 * 0.65) * primary * 0.5;
            let t_end = (along + t_len).min(primary - 1.0);
            let (x1, y1, x2, y2) = if horizontal { (rx + along, ry + across, rx + t_end, ry + across) } else { (rx + across, ry + along, rx + across, ry + t_end) };
            if let Some(path) = line(x1, y1, x2, y2) {
                if glow {
                    draw_blurred_stroke(&mut canvas, &path, &glow_stroke, trace_w * 1.5, glow_color, clip);
                }
                canvas.stroke_path(&path, &trace_paint, &trace_stroke, id, mask.as_ref());
            }
            circle(&mut canvas, x1, y1, pad_r, &trace_paint);
            let via_r = pad_r * 0.85;
            circle(&mut canvas, x2, y2, via_r * 1.5, &trace_paint);
            circle(&mut canvas, x2, y2, via_r * 0.65, &hole_paint);
            let h4 = hash01(i, seed ^ 0x9A, seed ^ 0xCF);
            if h4 < 0.4 && t_len > grid_step as f32 * 1.5 {
                let elbow_at = along + t_len * 0.5;
                let elbow_cross = across + (if h4 < 0.2 { -1.0 } else { 1.0 }) * grid_step as f32 * (0.5 + h3 * 0.8);
                let (ex, ey, ex2, ey2) = if horizontal {
                    (rx + elbow_at, ry + across, rx + elbow_at, ry + elbow_cross)
                } else {
                    (rx + across, ry + elbow_at, rx + elbow_cross, ry + elbow_at)
                };
                if let Some(path) = line(ex, ey, ex2, ey2) {
                    canvas.stroke_path(&path, &trace_paint, &trace_stroke, id, mask.as_ref());
                }
                circle(&mut canvas, ex2, ey2, pad_r * 0.9, &trace_paint);
            }
        }
    }
    draw_image(&mut canvas, source, border, border);
    if v.bool("inner_line") {
        stroke_rect(&mut canvas, b - trace_w * 0.4, b - trace_w * 0.4, sw as f32 + trace_w * 0.8, fsh + trace_w * 0.8, [trace[0], trace[1], trace[2], 200], trace_w * 0.8);
    }
    from_pixmap(&canvas)
}

fn chrome_definition() -> EffectDefinition {
    effect(
        "chrome_metallic_border",
        "Chrome metallic border",
        "Adds a shiny chrome metallic border with realistic specular highlights and reflections.",
        "app/sparkles",
        Filters,
        params![
            Param::int_number("border_size", "Border size", 4, 300, 36),
            Param::color("tint_color", "Tint color", [200, 205, 210, 255]),
            Param::slider("reflectivity", "Reflectivity", 0.0, 100.0, 80.0),
            Param::slider("bevel_strength", "Bevel strength", 0.0, 100.0, 70.0),
            Param::toggle("inner_line", "Inner line", true),
            Param::toggle("outer_line", "Outer line", true),
        ],
        chrome_metallic_border,
    )
}

const CHROME_STOPS: [(f32, f32); 9] =
    [(0.00, 0.15), (0.10, 0.80), (0.22, 0.48), (0.38, 0.12), (0.52, 0.72), (0.68, 0.90), (0.80, 0.55), (0.90, 0.22), (1.00, 0.35)];

fn chrome_gradient(t: f32, reflectivity: f32) -> f32 {
    for i in 1..CHROME_STOPS.len() {
        let (p0, v0) = CHROME_STOPS[i - 1];
        let (p1, v1) = CHROME_STOPS[i];
        if t <= p1 {
            let local = (t - p0) / (p1 - p0);
            return lerp(0.5, lerp(v0, v1, local), reflectivity);
        }
    }
    0.5
}

fn chrome_metallic_border(source: &RgbaImage, v: &Values) -> RgbaImage {
    let border = clamp_i(v.int("border_size"), 4, 300);
    let reflectivity = v.f32("reflectivity").clamp(0.0, 100.0) / 100.0;
    let bevel = v.f32("bevel_strength").clamp(0.0, 100.0) / 100.0;
    let tint = v.color("tint_color");
    let (sw, sh) = (source.width() as i32, source.height() as i32);
    let (nw, nh) = (sw + border * 2, sh + border * 2);
    let (tr, tg, tb) = (tint[0] as f32 / 200.0, tint[1] as f32 / 200.0, tint[2] as f32 / 200.0);
    let b = border as f32;
    let (inner_r, inner_b) = ((border + sw) as f32, (border + sh) as f32);
    let px = par_rows(nw as usize, nh as usize, |y, row| {
        let y = y as i32;
        let top = y < border;
        let bottom = y >= border + sh;
        for (x, d) in row.iter_mut().enumerate() {
            let x = x as i32;
            let left = x < border;
            let right = x >= border + sw;
            if !top && !bottom && !left && !right {
                continue;
            }
            let (fx, fy) = (x as f32, y as f32);
            let cx = fx.clamp(b, inner_r - 1.0);
            let cy = fy.clamp(b, inner_b - 1.0);
            let cross = (((fx - cx) * (fx - cx) + (fy - cy) * (fy - cy)).sqrt() / b).clamp(0.0, 1.0);
            let mut value = chrome_gradient(cross, reflectivity);
            let in_x = x >= border && x < border + sw;
            let in_y = y >= border && y < border + sh;
            let side = if top && in_x {
                bevel * 0.5
            } else if bottom && in_x {
                bevel * -0.4
            } else if left && in_y {
                bevel * 0.2
            } else if right && in_y {
                bevel * -0.2
            } else {
                0.0
            };
            value = (value + side * 0.12).clamp(0.0, 1.0);
            let brightness = value * 255.0;
            *d = [to_byte(brightness * tr), to_byte(brightness * tg), to_byte(brightness * tb), 255];
        }
    });
    let mut canvas = to_pixmap(&px);
    draw_image(&mut canvas, source, border, border);
    if v.bool("inner_line") {
        stroke_rect(&mut canvas, b - 0.5, b - 0.5, sw as f32 + 1.0, sh as f32 + 1.0, [40, 40, 45, 255], 1.0);
    }
    if v.bool("outer_line") {
        stroke_rect(&mut canvas, 0.75, 0.75, nw as f32 - 1.5, nh as f32 - 1.5, [20, 20, 22, 255], 1.5);
    }
    from_pixmap(&canvas)
}

/// `canvas.ClipRect(rect)` (not antialiased) as a mask of the canvas size.
fn clip_mask(w: u32, h: u32, x: f32, y: f32, rw: f32, rh: f32) -> Option<tiny_skia::Mask> {
    let mut mask = tiny_skia::Mask::new(w, h)?;
    let rect = tiny_skia::Rect::from_xywh(x, y, rw, rh)?;
    mask.fill_path(&PathBuilder::from_rect(rect), tiny_skia::FillRule::Winding, false, tiny_skia::Transform::identity());
    Some(mask)
}

fn round_stroke(width: f32) -> tiny_skia::Stroke {
    tiny_skia::Stroke { width, line_cap: tiny_skia::LineCap::Round, line_join: tiny_skia::LineJoin::Round, ..Default::default() }
}

fn celtic_knot_definition() -> EffectDefinition {
    effect(
        "celtic_knot_border",
        "Celtic knot border",
        "Adds an interweaving Celtic knot pattern border inspired by Insular art manuscripts.",
        "image-effect/clover",
        Filters,
        params![
            Param::int_number("border_size", "Border size", 16, 200, 52),
            Param::color("knot_color", "Knot color", [180, 140, 60, 255]),
            Param::color("bg_color", "Background color", [35, 55, 25, 255]),
            Param::slider("strand_width", "Strand width", 10.0, 80.0, 35.0),
            Param::toggle("outline_strands", "Outline strands", true),
            Param::toggle("inner_line", "Inner line", true),
        ],
        celtic_knot_border,
    )
}

fn celtic_knot_border(source: &RgbaImage, v: &Values) -> RgbaImage {
    let border = clamp_i(v.int("border_size"), 16, 200);
    let strand_frac = v.f32("strand_width").clamp(10.0, 80.0) / 100.0;
    let knot = v.color("knot_color");
    let bg = v.color("bg_color");
    let outline = v.bool("outline_strands");
    let (sw, sh) = (source.width() as i32, source.height() as i32);
    let (nw, nh) = (sw + border * 2, sh + border * 2);
    let mut canvas = Pixmap::new(nw as u32, nh as u32).expect("non-empty size");
    let b = border as f32;
    let (fw, fh, fsh) = (nw as f32, nh as f32, sh as f32);
    let mut bg_paint = super::super::skia::paint(bg);
    bg_paint.anti_alias = false;
    for (x, y, w, h) in [(0.0, 0.0, fw, b), (0.0, fh - b, fw, b), (0.0, b, b, fsh), (fw - b, b, b, fsh)] {
        if let Some(r) = tiny_skia::Rect::from_xywh(x, y, w, h) {
            canvas.fill_rect(r, &bg_paint, tiny_skia::Transform::identity(), None);
        }
    }
    let strand_w = b * strand_frac;
    // DarkenColor: (byte)(int)(c * 0.7), truncated.
    let dark = |c: u8| (c as f32 * (1.0 - 0.3)) as i32 as u8;
    let outline_color = [dark(bg[0]), dark(bg[1]), dark(bg[2]), bg[3]];
    let cell = b * 1.2;
    let knot_paint = super::super::skia::paint(knot);
    let outline_paint = super::super::skia::paint(outline_color);
    let bands = [(0.0, 0.0, fw, b, true), (0.0, fh - b, fw, b, true), (0.0, b, b, fsh, false), (fw - b, b, b, fsh, false)];
    for (rx, ry, rw, rh, horizontal) in bands {
        let mask = clip_mask(nw as u32, nh as u32, rx, ry, rw, rh);
        let primary = if horizontal { rw } else { rh };
        let mid = if horizontal { ry + rh * 0.5 } else { rx + rw * 0.5 };
        let amplitude = if horizontal { rh * 0.25 } else { rw * 0.25 };
        let cells = 2.max((primary / cell) as i32 + 1);
        for strand in 0..2 {
            let phase = strand as f32 * PI;
            let segments = cells * 8;
            let seg_len = primary / segments as f32;
            let mut pb = PathBuilder::new();
            for s in 0..=segments {
                let along = s as f32 * seg_len;
                let angle = (along / cell) * PI * 2.0 + phase;
                let wave = angle.sin() * amplitude;
                let (px, py) = if horizontal { (rx + along, mid + wave) } else { (mid + wave, ry + along) };
                if s == 0 {
                    pb.move_to(px, py);
                } else {
                    pb.line_to(px, py);
                }
            }
            if let Some(path) = pb.finish() {
                if outline {
                    canvas.stroke_path(&path, &outline_paint, &round_stroke(strand_w + 3.0), tiny_skia::Transform::identity(), mask.as_ref());
                }
                canvas.stroke_path(&path, &knot_paint, &round_stroke(strand_w), tiny_skia::Transform::identity(), mask.as_ref());
            }
        }
    }
    draw_image(&mut canvas, source, border, border);
    if v.bool("inner_line") {
        stroke_rect(&mut canvas, b - 1.25, b - 1.25, sw as f32 + 2.5, fsh + 2.5, knot, 2.5);
    }
    stroke_rect(&mut canvas, 1.0, 1.0, fw - 2.0, fh - 2.0, knot, 2.0);
    from_pixmap(&canvas)
}

fn chain_link_definition() -> EffectDefinition {
    effect(
        "chain_link_border",
        "Chain link border",
        "Adds a metallic chain-link fence border with interlocking wire loops and highlights.",
        "image-effect/fence",
        Filters,
        params![
            Param::int_number("border_size", "Border size", 16, 250, 52),
            Param::color("wire_color", "Wire color", [170, 175, 180, 255]),
            Param::color("bg_color", "Background color", [35, 40, 48, 255]),
            Param::slider("cell_size", "Cell size", 8.0, 60.0, 20.0),
            Param::slider("wire_width", "Wire width", 1.0, 8.0, 2.5),
            Param::toggle("highlight", "Wire highlight", true),
        ],
        chain_link_border,
    )
}

fn chain_link_border(source: &RgbaImage, v: &Values) -> RgbaImage {
    let border = clamp_i(v.int("border_size"), 16, 250);
    let cell = v.f32("cell_size").clamp(8.0, 60.0);
    let wire_w = v.f32("wire_width").clamp(1.0, 8.0);
    let wire = v.color("wire_color");
    let highlight = v.bool("highlight");
    let (sw, sh) = (source.width() as i32, source.height() as i32);
    let (nw, nh) = (sw + border * 2, sh + border * 2);
    let mut canvas = filled_pixmap(nw as u32, nh as u32, v.color("bg_color"));
    let half = cell * 0.5;
    let light = |c: u8| to_byte(c as f32 + (255 - c) as f32 * 0.4);
    let dark = |c: u8| to_byte(c as f32 * (1.0 - 0.3));
    let wire_paint = super::super::skia::paint(wire);
    let hl_paint = super::super::skia::paint([light(wire[0]), light(wire[1]), light(wire[2]), wire[3]]);
    let wire_stroke = tiny_skia::Stroke { width: wire_w, line_cap: tiny_skia::LineCap::Round, ..Default::default() };
    let hl_stroke = tiny_skia::Stroke { width: wire_w * 0.5, line_cap: tiny_skia::LineCap::Round, ..Default::default() };
    let b = border as f32;
    let bands = [
        (0.0, 0.0, nw as f32, b),
        (0.0, b + sh as f32, nw as f32, b),
        (0.0, b, b, sh as f32),
        (b + sw as f32, b, b, sh as f32),
    ];
    for (bx, by, bw, bh) in bands {
        let mask = clip_mask(nw as u32, nh as u32, bx, by, bw, bh);
        let (start_x, start_y) = (bx - cell * 2.0, by - cell * 2.0);
        let (end_x, end_y) = (bx + bw + cell * 2.0, by + bh + cell * 2.0);
        let mut y = start_y;
        while y <= end_y {
            let mut x = start_x;
            while x <= end_x {
                let mut pb = PathBuilder::new();
                pb.move_to(x, y - half);
                pb.line_to(x + half, y);
                pb.line_to(x, y + half);
                pb.line_to(x - half, y);
                pb.line_to(x, y - half);
                if let Some(path) = pb.finish() {
                    canvas.stroke_path(&path, &wire_paint, &wire_stroke, tiny_skia::Transform::identity(), mask.as_ref());
                }
                if highlight {
                    let mut pb = PathBuilder::new();
                    pb.move_to(x - half, y);
                    pb.line_to(x, y - half);
                    pb.line_to(x + half, y);
                    if let Some(path) = pb.finish() {
                        canvas.stroke_path(&path, &hl_paint, &hl_stroke, tiny_skia::Transform::identity(), mask.as_ref());
                    }
                }
                x += cell;
            }
            y += cell;
        }
    }
    stroke_rect(&mut canvas, b - 1.0, b - 1.0, sw as f32 + 2.0, sh as f32 + 2.0, [dark(wire[0]), dark(wire[1]), dark(wire[2]), wire[3]], wire_w * 1.5);
    draw_image(&mut canvas, source, border, border);
    from_pixmap(&canvas)
}

fn candy_cane_definition() -> EffectDefinition {
    effect(
        "candy_cane_border",
        "Candy Cane Border",
        "Adds a candy cane striped border around the image.",
        "image-effect/candy-cane",
        Drawings,
        params![
            Param::int_slider("border_width", "Border Width", 1, 200, 10),
            Param::slider("stripe_width", "Stripe Width", 2.0, 60.0, 12.0),
            Param::color("color_a", "Color A", [220, 20, 20, 255]),
            Param::color("color_b", "Color B", [255, 255, 255, 255]),
            Param::slider("gloss", "Gloss", 0.0, 100.0, 50.0),
            Param::toggle("rounded_corners", "Rounded Corners", true),
        ],
        candy_cane_border,
    )
}

fn candy_cane_border(source: &RgbaImage, v: &Values) -> RgbaImage {
    let bw = clamp_i(v.int("border_width"), 1, 500);
    let sw = v.f32("stripe_width").clamp(1.0, 200.0);
    let gloss = v.f32("gloss").clamp(0.0, 100.0) / 100.0;
    let rounded = v.bool("rounded_corners");
    let (ca, cb) = (v.color("color_a"), v.color("color_b"));
    let (iw, ih) = (source.width() as i32, source.height() as i32);
    let (nw, nh) = (iw + bw * 2, ih + bw * 2);
    let f = |c: u8| c as f32 / 255.0;
    let corner = if rounded { bw as f32 * 0.4 } else { 0.0 };
    let fbw = bw as f32;
    let (inner_l, inner_t) = (fbw, fbw);
    let inner_r = (bw + iw - 1) as f32;
    let inner_b = (bw + ih - 1) as f32;
    let (img_w, img_h) = (iw as f32, ih as f32);
    let px = par_rows(nw as usize, nh as usize, |y, row| {
        let y = y as i32;
        let in_top = y < bw;
        let in_bottom = y >= bw + ih;
        for (x, d) in row.iter_mut().enumerate() {
            let x = x as i32;
            if !in_top && !in_bottom && x >= bw && x < bw + iw {
                continue;
            }
            let (fx, fy) = (x as f32, y as f32);
            let cx = fx.clamp(inner_l, inner_r);
            let cy = fy.clamp(inner_t, inner_b);
            let dist = ((fx - cx) * (fx - cx) + (fy - cy) * (fy - cy)).sqrt();
            let cross = (dist / fbw).clamp(0.0, 1.0);
            let along = if cy == inner_t && cx > inner_l {
                cx - inner_l
            } else if cx == inner_r && cy > inner_t {
                img_w + (cy - inner_t)
            } else if cy == inner_b && cx < inner_r {
                img_w + img_h + (inner_r - cx)
            } else if cx == inner_l && cy < inner_b {
                img_w * 2.0 + img_h + (inner_b - cy)
            } else if cx == inner_r && cy == inner_t {
                img_w
            } else if cx == inner_r && cy == inner_b {
                img_w + img_h
            } else if cx == inner_l && cy == inner_b {
                img_w * 2.0 + img_h
            } else {
                0.0
            };
            if rounded && corner > 0.0 {
                let in_cx = fx < corner || fx > (nw - 1) as f32 - corner;
                let in_cy = fy < corner || fy > (nh - 1) as f32 - corner;
                if in_cx && in_cy {
                    let ocx = if fx < corner { corner } else { (nw - 1) as f32 - corner };
                    let ocy = if fy < corner { corner } else { (nh - 1) as f32 - corner };
                    if ((fx - ocx) * (fx - ocx) + (fy - ocy) * (fy - ocy)).sqrt() > corner {
                        *d = TRANSPARENT;
                        continue;
                    }
                }
            }
            let phase = (along + cross * fbw) / sw;
            let mut t = ((phase * std::f32::consts::PI * 2.0).sin() + 1.0) * 0.5;
            t = if t < 0.5 { smooth_step(0.15, 0.45, t) } else { 1.0 - smooth_step(0.55, 0.85, 1.0 - t) };
            let mut r = lerp(f(ca[0]), f(cb[0]), t);
            let mut g = lerp(f(ca[1]), f(cb[1]), t);
            let mut b = lerp(f(ca[2]), f(cb[2]), t);
            if gloss > 0.001 {
                let centered = (cross - 0.5) * 2.0;
                let highlight = (-3.0 * centered * centered).exp();
                let dark_edge = 1.0 - 0.15 * (1.0 - highlight);
                let combined = dark_edge + highlight * 0.25 * gloss;
                r = (r * combined).clamp(0.0, 1.0);
                g = (g * combined).clamp(0.0, 1.0);
                b = (b * combined).clamp(0.0, 1.0);
            }
            *d = [round_half_even(r * 255.0) as u8, round_half_even(g * 255.0) as u8, round_half_even(b * 255.0) as u8, 255];
        }
    });
    let mut canvas = to_pixmap(&px);
    draw_image(&mut canvas, source, bw, bw);
    from_pixmap(&canvas)
}

fn border_definition() -> EffectDefinition {
    effect(
        "border",
        "Border",
        "Adds a border to the image.",
        "image-effect/frame",
        Drawings,
        params![
            Param::choice("type", "Type", &["Outside", "Inside"], 0),
            Param::int_slider("size", "Size", 1, 100, 5),
            Param::choice("dash_style", "Dash style", &["Solid", "Dash", "Dot", "Dash Dot"], 0),
            Param::color("color", "Color", [0, 0, 0, 255]),
        ],
        border,
    )
}

fn brick_wall_definition() -> EffectDefinition {
    effect(
        "brick_wall_border",
        "Brick wall border",
        "Adds a procedural brick wall texture border with mortar lines, shading, and color variation.",
        "image-effect/brick-wall",
        Filters,
        params![
            Param::int_number("border_size", "Border size", 10, 300, 56),
            Param::color("brick_color", "Brick color", [178, 90, 62, 255]),
            Param::color("mortar_color", "Mortar color", [195, 188, 175, 255]),
            Param::slider("mortar_thickness", "Mortar thickness", 1.0, 20.0, 4.0),
            Param::slider("color_variation", "Color variation", 0.0, 100.0, 40.0),
            Param::slider("bevel_strength", "Bevel strength", 0.0, 100.0, 50.0),
        ],
        brick_wall_border,
    )
}

fn border(source: &RgbaImage, v: &Values) -> RgbaImage {
    let size = v.int("size");
    if size <= 0 {
        return source.clone();
    }
    let outside = v.choice("type") == 0;
    let (sw, sh) = (source.width() as i32, source.height() as i32);
    let (nw, nh) = if outside { (sw + size * 2, sh + size * 2) } else { (sw, sh) };
    let mut canvas = Pixmap::new(nw as u32, nh as u32).expect("non-empty size");
    let offset = if outside { size } else { 0 };
    draw_image(&mut canvas, source, offset, offset);
    let s = size as f32;
    let intervals: Option<Vec<f32>> = match v.choice("dash_style") {
        1 => Some(vec![s * 3.0, s]),
        2 => Some(vec![s, s]),
        3 => Some(vec![s * 3.0, s, s, s]),
        _ => None,
    };
    let half = s / 2.0;
    let rect = if outside {
        tiny_skia::Rect::from_ltrb(half, half, nw as f32 - half, nh as f32 - half)
    } else {
        tiny_skia::Rect::from_ltrb(half, half, sw as f32 - half, sh as f32 - half)
    };
    if let Some(rect) = rect {
        let path = PathBuilder::from_rect(rect);
        let stroke = tiny_skia::Stroke { width: s, dash: intervals.and_then(|i| tiny_skia::StrokeDash::new(i, 0.0)), ..Default::default() };
        canvas.stroke_path(&path, &super::super::skia::paint(v.color("color")), &stroke, tiny_skia::Transform::identity(), None);
    }
    from_pixmap(&canvas)
}

fn brick_wall_border(source: &RgbaImage, v: &Values) -> RgbaImage {
    const SEED: i32 = 3271;
    let border = clamp_i(v.int("border_size"), 10, 300);
    let mortar_t = v.f32("mortar_thickness").clamp(1.0, 20.0);
    let color_var = v.f32("color_variation").clamp(0.0, 100.0) / 100.0;
    let bevel = v.f32("bevel_strength").clamp(0.0, 100.0) / 100.0;
    let brick = v.color("brick_color");
    let mortar = v.color("mortar_color");
    let (sw, sh) = (source.width() as i32, source.height() as i32);
    let (nw, nh) = (sw + border * 2, sh + border * 2);
    let brick_h = (border as f32 * 0.45).max(mortar_t * 2.0 + 4.0);
    let brick_w = brick_h * 2.4;
    let mortar_h = mortar_t / brick_h;
    let mortar_w = mortar_t / brick_w;

    let px = par_rows(nw as usize, nh as usize, |py, row| {
        let py = py as i32;
        let top = py < border;
        let bottom = py >= border + sh;
        for (px, d) in row.iter_mut().enumerate() {
            let px = px as i32;
            let left = px < border;
            let right = px >= border + sw;
            if !top && !bottom && !left && !right {
                continue;
            }
            let (lx, ly) = if top {
                (px as f32, py as f32)
            } else if bottom {
                ((nw - 1 - px) as f32, (nh - 1 - py) as f32)
            } else if left {
                (py as f32, px as f32)
            } else {
                ((nh - 1 - py) as f32, (nw - 1 - px) as f32)
            };
            let brow = (ly / brick_h) as i32;
            let row_frac = (ly % brick_h) / brick_h;
            let offset = if brow % 2 == 0 { 0.0 } else { brick_w * 0.5 };
            let col = ((lx + offset) / brick_w) as i32;
            let col_frac = ((lx + offset) % brick_w) / brick_w;
            if row_frac < mortar_h || col_frac < mortar_w {
                *d = mortar;
                continue;
            }
            let var1 = hash01(col, brow ^ (brow.wrapping_mul(31).wrapping_add(SEED)), SEED);
            let var2 = hash01(col ^ col.wrapping_mul(13), brow, SEED ^ 0x5A);
            let red_var = (var1 - 0.5) * color_var * 0.5;
            let green_var = (var2 - 0.5) * color_var * 0.25;
            let bevel_frac = (row_frac - mortar_h).min(1.0 - row_frac).min((col_frac - mortar_w).min(1.0 - col_frac));
            let bevel_shade = if bevel > 0.0 { (1.0 - smooth_step(0.0, 0.18, bevel_frac)) * bevel * 0.35 } else { 0.0 };
            let surface = hash01((lx * 2.0) as i32, (ly * 2.0) as i32, SEED ^ 0x99) * 0.08 - 0.04;
            let r = brick[0] as f32 / 255.0 + red_var + surface - bevel_shade;
            let g = brick[1] as f32 / 255.0 + green_var * 0.5 + surface * 0.4 - bevel_shade;
            let b = brick[2] as f32 / 255.0 - red_var * 0.2 - bevel_shade;
            *d = [to_byte(r * 255.0), to_byte(g * 255.0), to_byte(b * 255.0), 255];
        }
    });
    let mut canvas = to_pixmap(&px);
    draw_image(&mut canvas, source, border, border);
    if let Some(r) = tiny_skia::Rect::from_xywh(border as f32 - mortar_t * 0.5, border as f32 - mortar_t * 0.5, sw as f32 + mortar_t, sh as f32 + mortar_t) {
        let mut paint = super::super::skia::paint(mortar);
        paint.anti_alias = false;
        let s = tiny_skia::Stroke { width: mortar_t, ..Default::default() };
        canvas.stroke_path(&PathBuilder::from_rect(r), &paint, &s, tiny_skia::Transform::identity(), None);
    }
    from_pixmap(&canvas)
}

fn art_deco_definition() -> EffectDefinition {
    effect(
        "art_deco_border",
        "Art deco border",
        "Adds a bold Art Deco border with geometric fan motifs, stepped lines, and metallic gold accents.",
        "app/trophy",
        Filters,
        params![
            Param::int_number("border_size", "Border size", 20, 300, 64),
            Param::color("bg_color", "Background color", [15, 15, 25, 255]),
            Param::color("accent_color", "Accent color", [212, 175, 55, 255]),
            Param::slider("fan_spacing", "Fan spacing", 30.0, 200.0, 80.0),
            Param::int_slider("fan_rays", "Fan rays", 3, 12, 7),
            Param::toggle("inner_lines", "Inner stepped lines", true),
        ],
        art_deco_border,
    )
}

fn art_deco_border(source: &RgbaImage, v: &Values) -> RgbaImage {
    let border = clamp_i(v.int("border_size"), 20, 300);
    let spacing = v.f32("fan_spacing").clamp(30.0, 200.0);
    let rays = clamp_i(v.int("fan_rays"), 3, 12);
    let bg = v.color("bg_color");
    let accent = v.color("accent_color");
    let (sw, sh) = (source.width() as i32, source.height() as i32);
    let (nw, nh) = (sw + border * 2, sh + border * 2);
    let mut canvas = filled_pixmap(nw as u32, nh as u32, bg);
    let accent_fill = [accent[0], accent[1], accent[2], 40];
    let b = border as f32;
    let (fw, fh) = (nw as f32, nh as f32);
    let radius = b * 0.65;

    let fan = |canvas: &mut Pixmap, cx: f32, cy: f32, angle0: f32, arc_start: f32| {
        let mut pb = PathBuilder::new();
        for i in 0..=rays {
            let a = angle0 + PI * i as f32 / rays as f32;
            pb.move_to(cx, cy);
            pb.line_to(cx + a.cos() * radius, cy + a.sin() * radius);
        }
        arc_to(&mut pb, cx, cy, radius, radius, arc_start, 180.0, true);
        if let Some(path) = pb.finish() {
            fill(canvas, &path, accent_fill);
            stroke(canvas, &path, accent, 1.5);
        }
    };
    // Fans along the top and bottom edges.
    for (cy, flip) in [(b * 0.5, false), (fh - b * 0.5, true)] {
        let mut cx = b;
        while cx <= fw - b {
            fan(&mut canvas, cx, cy, if flip { 0.0 } else { PI }, if flip { 0.0 } else { 180.0 });
            cx += spacing;
        }
    }
    // Along the left and right edges.
    for (cx, flip) in [(b * 0.5, false), (fw - b * 0.5, true)] {
        let mut cy = b;
        while cy <= fh - b {
            fan(&mut canvas, cx, cy, if flip { -PI / 2.0 } else { PI / 2.0 }, if flip { 270.0 } else { 90.0 });
            cy += spacing;
        }
    }

    stroke_rect(&mut canvas, 2.0, 2.0, fw - 4.0, fh - 4.0, accent, 2.0);
    stroke_rect(&mut canvas, 6.0, 6.0, fw - 12.0, fh - 12.0, accent, 2.0);
    stroke_rect(&mut canvas, b - 2.0, b - 2.0, sw as f32 + 4.0, sh as f32 + 4.0, accent, 2.0);
    if v.bool("inner_lines") {
        let thin = [accent[0], accent[1], accent[2], 100];
        let inset = b * 0.25;
        stroke_rect(&mut canvas, inset, inset, fw - inset * 2.0, fh - inset * 2.0, thin, 1.0);
        let inset2 = b * 0.75;
        stroke_rect(&mut canvas, inset2, inset2, fw - inset2 * 2.0, fh - inset2 * 2.0, thin, 1.0);
    }
    let size = b * 0.3;
    for (cx, cy) in [(4.0, 4.0), (fw - 4.0, 4.0), (4.0, fh - 4.0), (fw - 4.0, fh - 4.0)] {
        let mut pb = PathBuilder::new();
        pb.move_to(cx, cy - size);
        pb.line_to(cx + size, cy);
        pb.line_to(cx, cy + size);
        pb.line_to(cx - size, cy);
        pb.close();
        if let Some(path) = pb.finish() {
            stroke(&mut canvas, &path, accent, 1.5);
        }
    }
    draw_image(&mut canvas, source, border, border);
    from_pixmap(&canvas)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn art_deco_adds_the_border_and_keeps_the_image_inside() {
        let d = &definitions()[0];
        let src = RgbaImage::from_pixel(10, 8, image::Rgba([1, 2, 3, 255]));
        let out = d.apply(&src, &d.defaults());
        assert_eq!((out.width(), out.height()), (10 + 128, 8 + 128));
        assert_eq!(out.get_pixel(64 + 5, 64 + 4).0, [1, 2, 3, 255]);
    }

    #[test]
    fn border_outside_grows_and_inside_keeps_the_size() {
        let d = border_definition();
        let src = RgbaImage::from_pixel(10, 8, image::Rgba([200, 0, 0, 255]));
        let out = d.apply(&src, &d.defaults());
        assert_eq!((out.width(), out.height()), (20, 18));
        assert_eq!(out.get_pixel(0, 0).0, [0, 0, 0, 255]);
        assert_eq!(out.get_pixel(10, 9).0, [200, 0, 0, 255]);
        let mut v = d.defaults();
        v.set_key("type", super::super::super::Value::Choice(1));
        let inside = d.apply(&src, &v);
        assert_eq!((inside.width(), inside.height()), (10, 8));
        assert_eq!(inside.get_pixel(0, 0).0, [0, 0, 0, 255]);
        // A 5px inside border covers all of a 10 x 8 image, as in the C# editor.
        assert_eq!(inside.get_pixel(5, 4).0, [0, 0, 0, 255]);
    }

    #[test]
    fn brick_wall_starts_with_a_mortar_row() {
        let d = brick_wall_definition();
        let src = RgbaImage::from_pixel(10, 8, image::Rgba([1, 2, 3, 255]));
        let out = d.apply(&src, &d.defaults());
        assert_eq!((out.width(), out.height()), (122, 120));
        assert_eq!(out.get_pixel(30, 0).0, [195, 188, 175, 255]);
        assert_eq!(out.get_pixel(61, 60).0, [1, 2, 3, 255]);
    }
}
