//! Tilt-shift, Torn edge, Triangle pixelate, Unsharp mask, VHS tape damage.

use super::prelude::*;
use tiny_skia::{FillRule, FilterQuality, Paint, PathBuilder, Pattern, Pixmap, Point, SpreadMode, Transform};

pub(super) fn definitions() -> Vec<EffectDefinition> {
    vec![
        effect(
            "tilt_shift",
            "Tilt-shift",
            "Simulates a tilt-shift lens with selective focus.",
            "image-editor/blur",
            Filters,
            params![
                Param::choice("mode", "Mode", &["Linear", "Radial"], 0),
                Param::slider("blur_radius", "Blur radius", 0.0, 30.0, 12.0),
                Param::slider("focus_size", "Focus size", 5.0, 90.0, 30.0),
                Param::slider("focus_position_x", "Focus position X", 0.0, 100.0, 50.0),
                Param::slider("focus_position_y", "Focus position Y", 0.0, 100.0, 50.0),
                Param::slider("falloff", "Falloff", 1.0, 60.0, 24.0),
                Param::slider("saturation_boost", "Saturation boost", 0.0, 100.0, 35.0),
            ],
            tilt_shift,
        ),
        effect(
            "torn_edge",
            "Torn edge",
            "Adds a torn edge border effect.",
            "image-effect/torn-edge",
            Filters,
            params![
                Param::int_slider("depth", "Depth", 1, 100, 20).ticks(1.0, false),
                Param::int_slider("range", "Range", 1, 100, 20).ticks(1.0, false),
                Param::toggle("top", "Top", true),
                Param::toggle("right", "Right", true),
                Param::toggle("bottom", "Bottom", true),
                Param::toggle("left", "Left", true),
                Param::toggle("curved", "Curved edges", false),
            ],
            torn_edge,
        ),
        effect(
            "triangle_pixelate",
            "Triangle pixelate",
            "Pixelates the image using triangular tiles.",
            "image-effect/triangle",
            Filters,
            params![Param::int_slider("size", "Size", 8, 100, 24)],
            triangle_pixelate,
        ),
        effect(
            "unsharp_mask",
            "Unsharp mask",
            "Sharpens the image using an unsharp mask technique.",
            "app/magic-wand",
            Filters,
            params![
                Param::slider("radius", "Radius", 1.0, 100.0, 5.0),
                Param::slider("amount", "Amount", 0.0, 500.0, 150.0),
                Param::int_slider("threshold", "Threshold", 0, 255, 0),
            ],
            unsharp_mask,
        ),
        effect(
            "vhs_tape_damage",
            "VHS tape damage",
            "Simulates VHS tape degradation with distortion, noise, and color bleeding.",
            "image-effect/videotape",
            Filters,
            params![
                Param::slider("distortion", "Distortion", 0.0, 100.0, 55.0),
                Param::slider("noise", "Noise", 0.0, 100.0, 28.0),
                Param::slider("color_bleed", "Color bleed", 0.0, 100.0, 30.0),
                Param::slider("tracking", "Tracking", 0.0, 100.0, 24.0),
                Param::slider("scanlines", "Scanlines", 0.0, 100.0, 48.0),
            ],
            vhs_tape_damage,
        ),
    ]
}

// ---------------------------------------------------------------------------------------------------------------------
// Tilt-shift

fn tilt_shift(source: &RgbaImage, v: &Values) -> RgbaImage {
    let radial = v.choice("mode") == 1;
    let blur_radius = v.f32("blur_radius").clamp(0.0, 30.0);
    let focus_size = v.f32("focus_size").clamp(5.0, 90.0) / 100.0;
    let focus_x = v.f32("focus_position_x").clamp(0.0, 100.0) / 100.0;
    let focus_y = v.f32("focus_position_y").clamp(0.0, 100.0) / 100.0;
    let falloff = v.f32("falloff").clamp(1.0, 60.0) / 100.0;
    let saturation = v.f32("saturation_boost").clamp(0.0, 100.0) / 100.0;
    let blurred = if blur_radius > 0.01 { blur(source, blur_radius, blur_radius) } else { source.clone() };
    let s = Src::new(source);
    let b = Src::new(&blurred);
    let (w, h) = (s.w as f32, s.h as f32);
    let cx = focus_x * (w - 1.0);
    let cy = focus_y * (h - 1.0);
    let min_dim = w.min(h);
    let half_linear = h * focus_size * 0.5;
    let radius_radial = min_dim * focus_size * 0.5;
    let falloff_linear = (h * falloff).max(1.0);
    let falloff_radial = (min_dim * falloff).max(1.0);
    par_rows(s.w, s.h, |y, row| {
        let fy = y as f32;
        for (x, out) in row.iter_mut().enumerate() {
            let mask = if radial {
                let (dx, dy) = (x as f32 - cx, fy - cy);
                smooth_step(radius_radial, radius_radial + falloff_radial, (dx * dx + dy * dy).sqrt())
            } else {
                smooth_step(half_linear, half_linear + falloff_linear, (fy - cy).abs())
            };
            let src = px_at(&s, x, y);
            let bc = px_at(&b, x, y);
            let mut r = lerp(src[0] as f32, bc[0] as f32, mask);
            let mut g = lerp(src[1] as f32, bc[1] as f32, mask);
            let mut bl = lerp(src[2] as f32, bc[2] as f32, mask);
            let amount = saturation * (1.0 - mask * 0.7);
            if amount > 0.0 {
                let gray = (r + g + bl) / 3.0;
                let factor = 1.0 + amount;
                r = gray + (r - gray) * factor;
                g = gray + (g - gray) * factor;
                bl = gray + (bl - gray) * factor;
            }
            *out = [to_byte(r), to_byte(g), to_byte(bl), src[3]];
        }
    })
}

// ---------------------------------------------------------------------------------------------------------------------
// Torn edge

fn torn_edge(source: &RgbaImage, v: &Values) -> RgbaImage {
    let (depth, range) = (v.int("depth"), v.int("range"));
    let (top, right, bottom, left) = (v.bool("top"), v.bool("right"), v.bool("bottom"), v.bool("left"));
    if depth < 1 || range < 1 || (!top && !right && !bottom && !left) {
        return source.clone();
    }
    let (w, h) = (source.width() as i32, source.height() as i32);
    let h_count = w / range;
    let v_count = h / range;
    if h_count < 2 && v_count < 2 {
        return source.clone();
    }
    let mut rand = DotNetRandom::shared();
    let mut points: Vec<(f32, f32)> = Vec::new();
    let (has_top, has_right) = (top && h_count > 1, right && v_count > 1);
    let (has_bottom, has_left) = (bottom && h_count > 1, left && v_count > 1);
    if has_top {
        let start = if has_left { depth } else { 0 };
        let end = if has_right { w - depth } else { w };
        let mut x = start;
        while x < end {
            points.push((x as f32, rand.next_range(0, depth + 1) as f32));
            x += range;
        }
    } else {
        points.push((0.0, 0.0));
        points.push((w as f32, 0.0));
    }
    if has_right {
        let start = if has_top { depth } else { 0 };
        let end = if has_bottom { h - depth } else { h };
        let mut y = start;
        while y < end {
            points.push(((w - depth + rand.next_range(0, depth + 1)) as f32, y as f32));
            y += range;
        }
    } else {
        points.push((w as f32, 0.0));
        points.push((w as f32, h as f32));
    }
    if has_bottom {
        let start = if has_right { w - depth } else { w };
        let end = if has_left { depth } else { 0 };
        let mut x = start;
        while x >= end {
            points.push((x as f32, (h - depth + rand.next_range(0, depth + 1)) as f32));
            x -= range;
        }
    } else {
        points.push((w as f32, h as f32));
        points.push((0.0, h as f32));
    }
    if has_left {
        let start = if has_bottom { h - depth } else { h };
        let end = if has_top { depth } else { 0 };
        let mut y = start;
        while y >= end {
            points.push((rand.next_range(0, depth + 1) as f32, y as f32));
            y -= range;
        }
    } else {
        points.push((0.0, h as f32));
        points.push((0.0, 0.0));
    }
    let mut pts: Vec<(f32, f32)> = Vec::with_capacity(points.len());
    for p in points {
        if pts.last() != Some(&p) {
            pts.push(p);
        }
    }
    if pts.len() > 1 && pts.last() == pts.first() {
        pts.pop();
    }
    let mut canvas = Pixmap::new(w as u32, h as u32).expect("non-empty size");
    if pts.len() > 2 {
        let mut pb = PathBuilder::new();
        if v.bool("curved") {
            let (last, first) = (pts[pts.len() - 1], pts[0]);
            pb.move_to((last.0 + first.0) / 2.0, (last.1 + first.1) / 2.0);
            for i in 0..pts.len() {
                let cur = pts[i];
                let next = pts[(i + 1) % pts.len()];
                pb.quad_to(cur.0, cur.1, (cur.0 + next.0) / 2.0, (cur.1 + next.1) / 2.0);
            }
        } else {
            pb.move_to(pts[0].0, pts[0].1);
            for p in &pts[1..] {
                pb.line_to(p.0, p.1);
            }
        }
        pb.close();
        if let Some(path) = pb.finish() {
            let src = to_pixmap(source);
            let shader = Pattern::new(src.as_ref(), SpreadMode::Pad, FilterQuality::Nearest, 1.0, Transform::identity());
            let paint = Paint { shader, anti_alias: true, ..Default::default() };
            canvas.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
        }
    }
    from_pixmap(&canvas)
}

// ---------------------------------------------------------------------------------------------------------------------
// Triangle pixelate

fn triangle_pixelate(source: &RgbaImage, v: &Values) -> RgbaImage {
    let size = v.int("size").max(8);
    let s = Src::new(source);
    let (w, h) = (s.w as i32, s.h as i32);
    let mut canvas = Pixmap::new(w as u32, h as u32).expect("non-empty size");
    let sizef = size as f32;
    let half = sizef / 2.0;
    let mut row = 0i32;
    while (row as f32) * half < (h + size) as f32 {
        let mut col = 0i32;
        while col * size < w + size {
            let x = (col * size) as f32;
            let y = row as f32 * half;
            let (p1, p2, p3) = if (row + col) % 2 == 0 {
                (Point::from_xy(x, y), Point::from_xy(x + sizef, y), Point::from_xy(x + sizef / 2.0, y + half))
            } else {
                (Point::from_xy(x, y + half), Point::from_xy(x + sizef, y + half), Point::from_xy(x + sizef / 2.0, y))
            };
            let cx = (p1.x + p2.x + p3.x) / 3.0;
            let cy = (p1.y + p2.y + p3.y) / 3.0;
            let sx = (cx as i32).clamp(0, w - 1);
            let sy = (cy as i32).clamp(0, h - 1);
            let mut p = paint(px_at(&s, sx as usize, sy as usize));
            p.anti_alias = false;
            let mut pb = PathBuilder::new();
            pb.move_to(p1.x, p1.y);
            pb.line_to(p2.x, p2.y);
            pb.line_to(p3.x, p3.y);
            pb.close();
            if let Some(path) = pb.finish() {
                canvas.fill_path(&path, &p, FillRule::Winding, Transform::identity(), None);
            }
            col += 1;
        }
        row += 1;
    }
    from_pixmap(&canvas)
}

// ---------------------------------------------------------------------------------------------------------------------
// Unsharp mask

fn unsharp_mask(source: &RgbaImage, v: &Values) -> RgbaImage {
    let radius = v.f32("radius").clamp(1.0, 100.0);
    let amount = v.f32("amount").clamp(0.0, 500.0) / 100.0;
    let threshold = v.int("threshold").clamp(0, 255);
    if amount <= 0.0 {
        return source.clone();
    }
    let blurred = blur(source, radius / 3.0, radius / 3.0);
    let b = Src::new(&blurred);
    let s = Src::new(source);
    let sharpen = |o: u8, bl: u8| -> u8 {
        let diff = o as i32 - bl as i32;
        if diff.abs() < threshold {
            return o;
        }
        to_byte(o as f32 + diff as f32 * amount)
    };
    par_rows(s.w, s.h, |y, row| {
        for (x, out) in row.iter_mut().enumerate() {
            let o = px_at(&s, x, y);
            let bl = px_at(&b, x, y);
            *out = [sharpen(o[0], bl[0]), sharpen(o[1], bl[1]), sharpen(o[2], bl[2]), o[3]];
        }
    })
}

// ---------------------------------------------------------------------------------------------------------------------
// VHS tape damage

fn vhs_tape_damage(source: &RgbaImage, v: &Values) -> RgbaImage {
    let distortion = v.f32("distortion").clamp(0.0, 100.0) / 100.0;
    let noise = v.f32("noise").clamp(0.0, 100.0) / 100.0;
    let color_bleed = v.f32("color_bleed").clamp(0.0, 100.0) / 100.0;
    let tracking = v.f32("tracking").clamp(0.0, 100.0) / 100.0;
    let scanlines = v.f32("scanlines").clamp(0.0, 100.0) / 100.0;
    if distortion <= 0.0001 && noise <= 0.0001 && color_bleed <= 0.0001 && tracking <= 0.0001 && scanlines <= 0.0001 {
        return source.clone();
    }
    let s = Src::new(source);
    par_rows(s.w, s.h, |y, row| {
        let yi = y as i32;
        let fy = y as f32;
        let row_noise = hash01(yi, 0, 1703) * 2.0 - 1.0;
        let shift = ((fy * 0.085 + 0.7).sin() * 0.55 + (fy * 0.024 - 1.6).cos() * 0.45 + row_noise * 0.65) * distortion * 10.0;
        let dropout = if hash01(yi / 3, 4, 4201) > 0.987 { 0.35 + tracking * 0.45 } else { 0.0 };
        let tracking_wave = (fy * 0.022 + 1.1).sin().max(0.0).powf(10.0) * tracking;
        let scan_mask = 1.0 - scanlines * 0.18 * (0.5 + 0.5 * (fy * std::f32::consts::PI).sin());
        for (x, out) in row.iter_mut().enumerate() {
            let xi = x as i32;
            let bleed = 0.5 + color_bleed * 4.5;
            let sx = x as f32 + shift;
            let rs = s.bilinear(sx + bleed, fy);
            let gs = s.bilinear(sx, fy);
            let bs = s.bilinear(sx - bleed, fy);
            let (mut r, mut g, mut b, a) = (rs[0] as f32, gs[1] as f32, bs[2] as f32, gs[3] as f32);
            let line_noise = (hash01(xi, yi, 6113) * 2.0 - 1.0) * noise * 28.0;
            r += line_noise * 1.05;
            g += line_noise;
            b += line_noise * 0.95;
            if tracking_wave > 0.0001 {
                let lift = tracking_wave * 42.0;
                r = lerp(r, 255.0, tracking_wave * 0.18);
                g += lift * 0.22;
                b += lift * 0.30;
            }
            if dropout > 0.0001 && hash01(xi / 4, yi, 7001) > 0.35 {
                r *= 1.0 - dropout;
                g *= 1.0 - dropout * 0.95;
                b *= 1.0 - dropout * 0.90;
            }
            *out = [to_byte(r * scan_mask), to_byte(g * scan_mask), to_byte(b * scan_mask), to_byte(a)];
        }
    })
}
