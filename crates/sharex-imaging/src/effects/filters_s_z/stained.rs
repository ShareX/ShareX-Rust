//! Stained glass, Stained glass border.

use super::draw::*;
use super::prelude::*;
use tiny_skia::Pixmap;

pub(super) fn definitions() -> Vec<EffectDefinition> {
    vec![
        effect(
            "stained_glass",
            "Stained glass",
            "Creates a stained glass mosaic effect with lead borders.",
            "image-effect/hexagon",
            Filters,
            params![
                Param::int_slider("tile_size", "Tile size", 6, 120, 22),
                Param::slider("irregularity", "Irregularity", 0.0, 100.0, 55.0),
                Param::slider("lead_width", "Lead width", 0.0, 12.0, 1.8),
                Param::slider("lead_opacity", "Lead opacity", 0.0, 100.0, 85.0),
                Param::slider("color_boost", "Color boost", 0.0, 100.0, 20.0),
            ],
            stained_glass,
        ),
        effect(
            "stained_glass_border",
            "Stained glass border",
            "Adds a stained glass border with jewel-toned glass panels divided by dark lead came lines.",
            "app/palette",
            Filters,
            params![
                Param::int_number("border_size", "Border size", 20, 300, 60),
                Param::slider("panel_width", "Panel width", 10.0, 120.0, 40.0),
                Param::slider("lead_thickness", "Lead thickness", 1.0, 12.0, 3.5),
                Param::slider("glass_brightness", "Glass brightness", 30.0, 100.0, 75.0),
                Param::toggle("glow", "Glass glow", true),
                Param::toggle("inner_line", "Inner line", true),
            ],
            stained_glass_border,
        ),
    ]
}

// ---------------------------------------------------------------------------------------------------------------------
// Stained glass

const SEED: i32 = 1337;

fn sg_hash(x: u32) -> u32 {
    let mut x = x;
    x ^= x >> 16;
    x = x.wrapping_mul(0x7FEB_352D);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846C_A68B);
    x ^= x >> 16;
    x
}

fn sg_hash01(x: i32, y: i32, seed: u32) -> f32 {
    let mut h = x as u32;
    h = h.wrapping_mul(374_761_393).wrapping_add(y.wrapping_mul(668_265_263) as u32);
    h ^= seed;
    h = sg_hash(h);
    (h & 0xFF_FFFF) as f32 / 16_777_215.0
}

fn clamp_int_byte(v: i32) -> u8 {
    v.clamp(0, 255) as u8
}

fn boost_saturation(c: Px, amount: f32) -> Px {
    let (r, g, b) = (c[0] as f32, c[1] as f32, c[2] as f32);
    let gray = (r + g + b) / 3.0;
    let factor = 1.0 + amount;
    let f = |v: f32| clamp_int_byte(round_half_even(gray + (v - gray) * factor) as i32);
    [f(r), f(g), f(b), c[3]]
}

fn lerp_to_black(c: Px, alpha: f32) -> Px {
    let keep = 1.0 - alpha.clamp(0.0, 1.0);
    let f = |v: u8| clamp_int_byte(round_half_even(v as f32 * keep) as i32);
    [f(c[0]), f(c[1]), f(c[2]), c[3]]
}

fn stained_glass(source: &RgbaImage, v: &Values) -> RgbaImage {
    let tile = v.int("tile_size").clamp(6, 120);
    let irregularity = v.f32("irregularity").clamp(0.0, 100.0) / 100.0;
    let lead_width = v.f32("lead_width").clamp(0.0, 12.0);
    let lead_opacity = v.f32("lead_opacity").clamp(0.0, 100.0) / 100.0;
    let color_boost = v.f32("color_boost").clamp(0.0, 100.0) / 100.0;
    let s = Src::new(source);
    let (w, h) = (s.w, s.h);
    let (right, bottom) = (w as i32 - 1, h as i32 - 1);
    let grid_w = (w as f32 / tile as f32).ceil() as usize + 2;
    let grid_h = (h as f32 / tile as f32).ceil() as usize + 2;
    let jitter = tile as f32 * 0.5 * irregularity;
    let base_seed = (SEED as u32).wrapping_mul(2_246_822_519);
    let mut grid = Vec::with_capacity(grid_w * grid_h);
    for gy in 0..grid_h as i32 {
        for gx in 0..grid_w as i32 {
            let base_x = ((gx - 1) as f32 + 0.5) * tile as f32;
            let base_y = ((gy - 1) as f32 + 0.5) * tile as f32;
            let ox = (sg_hash01(gx, gy, base_seed ^ 0x9E37_79B9) * 2.0 - 1.0) * jitter;
            let oy = (sg_hash01(gx, gy, base_seed ^ 0x85EB_CA6B) * 2.0 - 1.0) * jitter;
            let cx = (base_x + ox).clamp(0.0, right as f32);
            let cy = (base_y + oy).clamp(0.0, bottom as f32);
            let sx = (round_half_even(cx) as i32).clamp(0, right) as usize;
            let sy = (round_half_even(cy) as i32).clamp(0, bottom) as usize;
            let mut sampled = px_at(&s, sx, sy);
            if color_boost > 0.0 {
                sampled = boost_saturation(sampled, color_boost);
            }
            grid.push((cx, cy, sampled));
        }
    }
    par_rows(w, h, |y, row| {
        let gy = y / tile as usize + 1;
        for (x, out) in row.iter_mut().enumerate() {
            let gx = x / tile as usize + 1;
            let mut nearest = f32::MAX;
            let mut second = f32::MAX;
            let mut color = px_at(&s, x, y);
            for ny in gy - 1..=gy + 1 {
                for nx in gx - 1..=gx + 1 {
                    let (cx, cy, c) = grid[ny * grid_w + nx];
                    let dx = x as f32 - cx;
                    let dy = y as f32 - cy;
                    let d2 = dx * dx + dy * dy;
                    if d2 < nearest {
                        second = nearest;
                        nearest = d2;
                        color = c;
                    } else if d2 < second {
                        second = d2;
                    }
                }
            }
            if lead_width > 0.0 && second < f32::MAX {
                let edge = (second.sqrt() - nearest.sqrt()) * 0.5;
                if edge < lead_width {
                    color = lerp_to_black(color, lead_opacity * (1.0 - edge / lead_width));
                }
            }
            *out = color;
        }
    })
}

// ---------------------------------------------------------------------------------------------------------------------
// Stained glass border

const JEWEL_HUES: [f32; 9] = [0.0, 30.0, 60.0, 120.0, 180.0, 210.0, 270.0, 300.0, 340.0];
const LEAD: Px = [14, 10, 8, 255];

fn stained_glass_border(source: &RgbaImage, v: &Values) -> RgbaImage {
    let border = v.int("border_size").clamp(20, 300);
    let panel_w = v.f32("panel_width").clamp(10.0, 120.0);
    let lead_t = v.f32("lead_thickness").clamp(1.0, 12.0);
    let brightness = v.f32("glass_brightness").clamp(30.0, 100.0);
    let glow = v.bool("glow");
    let (sw, sh) = (source.width() as i32, source.height() as i32);
    let (nw, nh) = (sw + border * 2, sh + border * 2);
    let mut canvas = Pixmap::new(nw as u32, nh as u32).expect("non-empty size");
    let mut lead = paint(LEAD);
    lead.anti_alias = false;
    let (b, nwf, nhf) = (border as f32, nw as f32, nh as f32);
    fill_rect_xywh(&mut canvas, 0.0, 0.0, nwf, b, &lead);
    fill_rect_xywh(&mut canvas, 0.0, nhf - b, nwf, b, &lead);
    fill_rect_xywh(&mut canvas, 0.0, b, b, sh as f32, &lead);
    fill_rect_xywh(&mut canvas, nwf - b, b, b, sh as f32, &lead);
    let sides = [
        (0, 0, nw, border, true, 0x1A),
        (0, nh - border, nw, border, true, 0x2B),
        (0, border, border, sh, false, 0x3C),
        (nw - border, border, border, sh, false, 0x4D),
    ];
    for (rx, ry, rw, rh, horizontal, seed) in sides {
        with_clip(&mut canvas, rx, ry, rw, rh, |layer| {
            draw_glass_panels(layer, rx as f32, ry as f32, rw as f32, rh as f32, horizontal, panel_w, lead_t, brightness, seed, glow);
        });
    }
    draw_layer(&mut canvas, &to_pixmap(source), border, border, Blend::SrcOver, 1.0);
    if v.bool("inner_line") {
        let mut p = paint(LEAD);
        p.anti_alias = false;
        stroke_rect_xywh(&mut canvas, b, b, sw as f32, sh as f32, lead_t * 1.5, &p);
    }
    from_pixmap(&canvas)
}

#[allow(clippy::too_many_arguments)]
fn draw_glass_panels(layer: &mut ClipLayer, rx: f32, ry: f32, rw: f32, rh: f32, horizontal: bool, panel_w: f32, lead_t: f32, brightness: f32, seed: i32, glow: bool) {
    let primary = if horizontal { rw } else { rh };
    let cross = if horizontal { rh } else { rw };
    let rows = (cross / panel_w).max(1.0);
    let panel_h = cross / rows;
    let mut index: i32 = 0;
    let mut cr = 0f32;
    while cr < rows {
        let cross_start = cr * panel_h;
        let cross_end = cross_start + panel_h;
        let mut along = 0f32;
        while along < primary {
            let wid_var = hash01(index, seed, seed ^ 0x7F);
            let len = panel_w * (0.65 + wid_var * 0.75);
            let end = (along + len).min(primary);
            let hue_hash = hash01(index ^ index.wrapping_mul(7), seed ^ 0x33, seed);
            let hue = JEWEL_HUES[((hue_hash * JEWEL_HUES.len() as f32) as i32 % JEWEL_HUES.len() as i32) as usize];
            let saturation = 70.0 + hash01(index, seed ^ 0x55, seed) * 30.0;
            let half = lead_t * 0.5;
            let (x1, y1, x2, y2) = if horizontal {
                (rx + along + half, ry + cross_start + half, rx + end - half, ry + cross_end - half)
            } else {
                (rx + cross_start + half, ry + along + half, rx + cross_end - half, ry + end - half)
            };
            if x2 > x1 + 1.0 && y2 > y1 + 1.0 {
                draw_glass_panel(layer, x1, y1, x2, y2, from_hsv(hue, saturation, brightness, 255), lead_t, glow);
            }
            along = end;
            index = index.wrapping_add(1);
        }
        cr += 1.0;
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_glass_panel(layer: &mut ClipLayer, x1: f32, y1: f32, x2: f32, y2: f32, base: Px, lead_t: f32, glow: bool) {
    let (w, h) = (x2 - x1, y2 - y1);
    if w < 1.0 || h < 1.0 {
        return;
    }
    if glow {
        layer.fill_rect_blurred(x1, y1, w, h, with_alpha(base, 60), lead_t * 1.8);
    }
    let light = with_alpha(lighten(base, 0.25), 245);
    let dark = with_alpha(darken(base, 0.15), 235);
    if let Some(shader) = linear_gradient(layer.local(x1, y1), layer.local(x2, y2), &[light, dark]) {
        layer.fill_rect_shader(x1, y1, w, h, shader);
    }
    let center = layer.local(x1 + w * 0.2, y1 + h * 0.2);
    if let Some(shader) = radial_gradient(center, w.min(h) * 0.4, &[[255, 255, 255, 90], TRANSPARENT]) {
        layer.fill_rect_shader(x1, y1, w, h, shader);
    }
}

fn lighten(c: Px, amount: f32) -> Px {
    let a = (amount * 255.0) as i32;
    [(c[0] as i32 + a).min(255) as u8, (c[1] as i32 + a).min(255) as u8, (c[2] as i32 + a).min(255) as u8, c[3]]
}

fn darken(c: Px, amount: f32) -> Px {
    let a = (amount * 255.0) as i32;
    [(c[0] as i32 - a).max(0) as u8, (c[1] as i32 - a).max(0) as u8, (c[2] as i32 - a).max(0) as u8, c[3]]
}
