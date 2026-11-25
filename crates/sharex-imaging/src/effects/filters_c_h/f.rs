//! FakeHair to FrostedGlassIceEdges.

use super::common::*;
use crate::effects::helpers::*;
use crate::effects::skia::*;
use crate::effects::{effect, params, EffectCategory::*, EffectDefinition, Param, Values};
use image::RgbaImage;
use tiny_skia::{BlendMode, FillRule, LineCap, LineJoin, PathBuilder, Pixmap, Stroke, Transform};

pub(super) fn definitions() -> Vec<EffectDefinition> {
    vec![
        effect(
            "fake_hair",
            "Fake Hair",
            "Scatters realistic hair strands over the image to annoy your friends.",
            "app/scissors",
            Drawings,
            params![
                Param::int_slider("count", "Hair Count", 1, 100, 1),
                Param::slider("length", "Length", 20.0, 600.0, 180.0),
                Param::slider("thickness", "Thickness", 0.5, 4.0, 1.0).ticks(0.1, false).format("{0:0.0}"),
                Param::slider("curliness", "Curliness", 0.0, 100.0, 30.0),
                Param::color("hair_color", "Hair Color", [20, 15, 10, 220]),
            ],
            fake_hair,
        ),
        effect(
            "film_grain",
            "Film grain",
            "Adds organic film-like grain texture.",
            "app/film",
            Filters,
            params![Param::int_slider("amount", "Amount", 1, 100, 30), Param::toggle("monochrome", "Monochrome", true)],
            film_grain,
        ),
        effect(
            "film_strip_frame",
            "Film strip frame",
            "Wraps the image in a cinema film strip frame with sprocket holes.",
            "app/film",
            Filters,
            params![
                Param::int_slider("border_size", "Border size", 10, 120, 40),
                Param::slider("hole_size", "Hole size", 20.0, 80.0, 55.0),
                Param::color("frame_color", "Frame color", [15, 15, 15, 255]),
                Param::toggle("side_strips", "Side strips", false),
                Param::toggle("scratches", "Scratches", true),
            ],
            film_strip_frame,
        ),
        effect(
            "frost_ice_border",
            "Frost ice border",
            "Adds a frosted ice crystal border with rime buildup and icy blue highlights.",
            "image-effect/snowflake",
            Filters,
            params![
                Param::int_number("border_size", "Border size", 10, 300, 55),
                Param::color("ice_color", "Ice color", [200, 225, 255, 255]),
                Param::slider("crystallization", "Crystallization", 0.0, 100.0, 65.0),
                Param::slider("transparency", "Transparency", 0.0, 80.0, 25.0),
                Param::toggle("sparkle", "Ice sparkle", true),
            ],
            frost_ice_border,
        ),
        effect(
            "frosted_glass_ice_edges",
            "Frosted glass + ice edges",
            "Combines frosted glass distortion with icy edge highlights and cool tinting.",
            "image-effect/snowflake",
            Filters,
            params![
                Param::slider("distortion", "Distortion", 0.0, 30.0, 10.0),
                Param::slider("blur", "Blur", 0.0, 100.0, 35.0),
                Param::int_slider("edge_threshold", "Edge threshold", 1, 120, 28),
                Param::slider("ice_strength", "Ice strength", 0.0, 100.0, 75.0),
                Param::slider("tint", "Tint", 0.0, 100.0, 35.0),
            ],
            frosted_glass_ice_edges,
        ),
        effect(
            "frosted_glass",
            "Frosted glass",
            "Simulates looking through frosted glass by randomizing nearby pixels.",
            "image-effect/snowflake",
            Filters,
            params![Param::int_slider("radius", "Radius", 1, 20, 5)],
            frosted_glass,
        ),
//DEFS
    ]
}

/// The xorshift `FakeHairImageEffect.NextFloat` draws from.
fn next_float(state: &mut i32) -> f32 {
    *state ^= *state << 13;
    *state ^= *state >> 17;
    *state ^= *state << 5;
    (*state & 0x7FFF_FFFF) as f32 / i32::MAX as f32
}

fn fake_hair(s: &RgbaImage, v: &Values) -> RgbaImage {
    // Seeded from `Environment.TickCount` in C#: a new pattern every time.
    let ticks = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_millis() as i32);
    fake_hair_seeded(s, v, if ticks == 0 { 1 } else { ticks })
}

fn fake_hair_seeded(s: &RgbaImage, v: &Values, mut rng: i32) -> RgbaImage {
    let count = v.int("count").clamp(0, 1000);
    if count == 0 {
        return s.clone();
    }
    let length = v.f32("length").clamp(5.0, 2000.0);
    let thickness = v.f32("thickness").clamp(0.2, 20.0);
    let curliness = v.f32("curliness").clamp(0.0, 100.0) / 100.0;
    let (w, h) = (s.width() as f32, s.height() as f32);
    let hair = v.color("hair_color");
    let mut pm = to_pixmap(s);
    for _ in 0..count {
        let start_x = next_float(&mut rng) * w;
        let start_y = next_float(&mut rng) * h;
        let base_angle = next_float(&mut rng) * std::f32::consts::PI * 2.0;
        let variation = (next_float(&mut rng) - 0.5) * 0.3;
        let vary = |c: u8| to_byte(c as f32 + c as f32 * variation);
        let (hr, hg, hb) = (vary(hair[0]), vary(hair[1]), vary(hair[2]));
        let ha = to_byte(180.0 + next_float(&mut rng) * 75.0);
        let hair_thickness = thickness * (0.6 + next_float(&mut rng) * 0.8);
        let hair_length = length * (0.5 + next_float(&mut rng) * 0.7);
        let segments = 8.max((hair_length / 6.0) as i32);
        let seg_len = hair_length / segments as f32;
        let max_turn = curliness * 0.35;
        let mut pb = PathBuilder::new();
        let (mut px, mut py) = (start_x, start_y);
        pb.move_to(px, py);
        let mut angle = base_angle;
        for _ in 1..=segments {
            angle += (next_float(&mut rng) - 0.5) * 2.0 * max_turn;
            px += angle.cos() * seg_len;
            py += angle.sin() * seg_len;
            pb.line_to(px, py);
        }
        let Some(path) = pb.finish() else { continue };
        let stroke = Stroke { width: hair_thickness, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() };
        pm.stroke_path(&path, &paint([hr, hg, hb, ha]), &stroke, Transform::identity(), None);
        if hair_thickness > 0.8 {
            let sheen = [to_byte(hr as f32 + 60.0), to_byte(hg as f32 + 50.0), to_byte(hb as f32 + 40.0), ha / 4];
            let stroke = Stroke { width: hair_thickness * 0.3, ..stroke };
            pm.stroke_path(&path, &paint(sheen), &stroke, Transform::from_translate(0.3, -0.3), None);
        }
    }
    from_pixmap(&pm)
}

fn film_grain(s: &RgbaImage, v: &Values) -> RgbaImage {
    let px = pixels(s);
    let mut rng = DotNetRandom::new(42);
    let range = (v.int("amount") as f32 * 2.55) as i32;
    let clamp = |v: i32| v.clamp(0, 255) as u8;
    let mono = v.bool("monochrome");
    let out: Vec<Px> = px
        .iter()
        .map(|c| {
            if mono {
                let n = rng.next_range(-range, range + 1);
                [clamp(c[0] as i32 + n), clamp(c[1] as i32 + n), clamp(c[2] as i32 + n), c[3]]
            } else {
                let r = clamp(c[0] as i32 + rng.next_range(-range, range + 1));
                let g = clamp(c[1] as i32 + rng.next_range(-range, range + 1));
                let b = clamp(c[2] as i32 + rng.next_range(-range, range + 1));
                [r, g, b, c[3]]
            }
        })
        .collect();
    from_pixels(s.width(), s.height(), out)
}

fn film_strip_frame(s: &RgbaImage, v: &Values) -> RgbaImage {
    let border = v.int("border_size").clamp(10, 120);
    let hole_fraction = v.f32("hole_size").clamp(20.0, 80.0) / 100.0;
    let (sw, sh) = (s.width() as i32, s.height() as i32);
    let (nw, nh) = (sw + border * 2, sh + border * 2);
    let (nwf, nhf, bf) = (nw as f32, nh as f32, border as f32);
    let mut pm = Pixmap::new(nw as u32, nh as u32).expect("non-empty size");
    let mut frame = paint(v.color("frame_color"));
    frame.anti_alias = false;
    fill_rect(&mut pm, 0.0, 0.0, nwf, bf, &frame);
    fill_rect(&mut pm, 0.0, nhf - bf, nwf, bf, &frame);
    fill_rect(&mut pm, 0.0, bf, bf, sh as f32, &frame);
    fill_rect(&mut pm, nwf - bf, bf, bf, sh as f32, &frame);
    draw_image(&mut pm, s, border, border);
    if v.bool("scratches") {
        let mut seed: i32 = 7391;
        let line = Stroke { width: 0.7, ..Default::default() };
        for _ in 0..10 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let x = ((seed as u32) % (nw as u32)) as f32 / nwf * nwf;
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let alpha = ((seed as u32) % 100) as f32 / 100.0 * 0.35 + 0.07;
            let mut p = paint([140, 140, 140, byte(alpha * 255.0)]);
            p.anti_alias = false;
            draw_line(&mut pm, x, 0.0, x, nhf, &line, &p);
        }
    }
    let hole_h = bf * hole_fraction;
    let hole_w = hole_h;
    let radius = hole_h * 0.15;
    let margin_v = (bf - hole_h) / 2.0;
    let step = hole_w * 1.75;
    let mut holes = PathBuilder::new();
    let mut x = step * 0.4;
    while x + hole_w <= nwf - step * 0.2 {
        push_round_rect(&mut holes, x, margin_v, hole_w, hole_h, radius);
        push_round_rect(&mut holes, x, nhf - bf + margin_v, hole_w, hole_h, radius);
        x += step;
    }
    if v.bool("side_strips") {
        let margin_h = (bf - hole_w) / 2.0;
        let mut y = bf + step * 0.4;
        while y + hole_h <= nhf - bf - step * 0.2 {
            push_round_rect(&mut holes, margin_h, y, hole_w, hole_h, radius);
            push_round_rect(&mut holes, nwf - bf + margin_h, y, hole_w, hole_h, radius);
            y += step;
        }
    }
    if let Some(path) = holes.finish() {
        // Clear with no antialiasing: the holes do not overlap, so one path clears them all.
        let clear = tiny_skia::Paint { blend_mode: BlendMode::Clear, anti_alias: false, ..Default::default() };
        pm.fill_path(&path, &clear, FillRule::Winding, Transform::identity(), None);
    }
    stroke_rect(&mut pm, bf - 0.6, bf - 0.6, sw as f32 + 1.2, sh as f32 + 1.2, 1.2, &paint([60, 60, 60, 255]));
    from_pixmap(&pm)
}

fn frost_ice_border(s: &RgbaImage, v: &Values) -> RgbaImage {
    const SEED: i32 = 4519;
    let border = v.int("border_size").clamp(10, 300);
    let crystal = v.f32("crystallization").clamp(0.0, 100.0) / 100.0;
    let transparency = v.f32("transparency").clamp(0.0, 80.0) / 100.0;
    let (sw, sh) = (s.width() as i32, s.height() as i32);
    let (nw, nh) = (sw + border * 2, sh + border * 2);
    let ice = v.color("ice_color");
    let (ice_r, ice_g, ice_b) = (ice[0] as f32 / 255.0, ice[1] as f32 / 255.0, ice[2] as f32 / 255.0);
    let bf = border as f32;
    let (inner_l, inner_t, inner_r, inner_b) = (bf, bf, (border + sw) as f32, (border + sh) as f32);
    let frame = par_rows(nw as usize, nh as usize, |y, row| {
        let y = y as i32;
        let (top, bottom) = (y < border, y >= border + sh);
        for (x, out) in row.iter_mut().enumerate() {
            let x = x as i32;
            let (left, right) = (x < border, x >= border + sw);
            if !top && !bottom && !left && !right {
                continue;
            }
            let (xf, yf) = (x as f32, y as f32);
            let cx = xf.clamp(inner_l, inner_r - 1.0);
            let cy = yf.clamp(inner_t, inner_b - 1.0);
            let cross = (((xf - cx) * (xf - cx) + (yf - cy) * (yf - cy)).sqrt() / bf).clamp(0.0, 1.0);
            let thickness = smooth_step(0.0, 0.5, cross);
            let coarse = fractal_noise(xf * 0.02, yf * 0.02, 4, 2.5, 0.45, SEED);
            let fine = fractal_noise(xf * 0.08, yf * 0.08, 3, 2.0, 0.5, SEED ^ 0x3F);
            let pattern = coarse + fine * 0.5;
            let crystallized = if crystal > 0.0 { pattern.clamp(0.0, 1.0).powf(1.0 - crystal * 0.7) } else { pattern };
            let highlight = smooth_step(0.55, 0.75, crystallized);
            let mut r = lerp(ice_r, 1.0, highlight * 0.6);
            let mut g = lerp(ice_g, 1.0, highlight * 0.5);
            let b = lerp(ice_b, 1.0, highlight * 0.35);
            let vein = smooth_step(0.2, 0.35, pattern);
            r -= vein * 0.12;
            g -= vein * 0.06;
            let mut alpha = lerp(1.0 - transparency, 1.0, thickness);
            alpha *= 0.85 + crystallized * 0.15;
            let alpha = alpha.clamp(0.0, 1.0);
            *out = [to_byte(r * 255.0), to_byte(g * 255.0), to_byte(b * 255.0), to_byte(alpha * 255.0)];
        }
    });
    let mut pm = to_pixmap(&frame);
    draw_image(&mut pm, s, border, border);
    if v.bool("sparkle") {
        let count = (nw + nh) / 12;
        let star = Stroke { width: 0.5, ..Default::default() };
        for i in 0..count {
            let hx = hash01(i, SEED ^ 0xAA, SEED);
            let hy = hash01(i, SEED ^ 0xBB, SEED ^ 0x11);
            let hs = hash01(i, SEED ^ 0xCC, SEED ^ 0x22);
            let sx = (hx * nw as f32) as i32;
            let sy = (hy * nh as f32) as i32;
            if !(sx < border || sx >= border + sw || sy < border || sy >= border + sh) {
                continue;
            }
            let radius = 0.8 + hs * 2.2;
            let (sxf, syf) = (sx as f32, sy as f32);
            fill_circle(&mut pm, sxf, syf, radius, &paint([255, 255, 255, byte(140.0 + hs * 115.0)]));
            if hs > 0.5 {
                let len = radius * 2.5;
                let p = paint([255, 255, 255, byte(80.0 + hs * 80.0)]);
                draw_line(&mut pm, sxf - len, syf, sxf + len, syf, &star, &p);
                draw_line(&mut pm, sxf, syf - len, sxf, syf + len, &star, &p);
            }
        }
    }
    from_pixmap(&pm)
}

fn frosted_glass_ice_edges(s: &RgbaImage, v: &Values) -> RgbaImage {
    const SEED: i32 = 1337;
    let distortion = v.f32("distortion").clamp(0.0, 30.0);
    let blur_mix = v.f32("blur").clamp(0.0, 100.0) / 100.0;
    let threshold = v.int("edge_threshold").clamp(1, 120) as f32;
    let ice = v.f32("ice_strength").clamp(0.0, 100.0) / 100.0;
    let tint = v.f32("tint").clamp(0.0, 100.0) / 100.0;
    let (w, h) = (s.width() as usize, s.height() as usize);
    let px = pixels(s);
    let src = Src { px: &px, w, h };
    let lum: Vec<f32> = px.iter().map(|c| luminance(*c) / 255.0).collect();
    par_rows(w, h, |y, row| {
        let yi = y as i32;
        let (up, down) = (y.saturating_sub(1), (y + 1).min(h - 1));
        for (x, out) in row.iter_mut().enumerate() {
            let xi = x as i32;
            let coarse_x = hash01(xi / 9, yi / 9, SEED) * 2.0 - 1.0;
            let coarse_y = hash01(xi / 9, yi / 9, SEED ^ 977) * 2.0 - 1.0;
            let fine = hash01(xi, yi, SEED ^ 4099) * 2.0 - 1.0;
            let sx = x as f32 + (coarse_x * 0.75 + fine * 0.25) * distortion;
            let sy = y as f32 + (coarse_y * 0.75 - fine * 0.25) * distortion;
            let c = src.bilinear(sx, sy);
            let (mut r, mut g, mut b, mut a) = (c[0] as f32, c[1] as f32, c[2] as f32, c[3] as f32);
            if blur_mix > 0.001 {
                let s1 = src.bilinear(sx - 1.0, sy);
                let s2 = src.bilinear(sx + 1.0, sy);
                let s3 = src.bilinear(sx, sy - 1.0);
                let s4 = src.bilinear(sx, sy + 1.0);
                let avg = |i: usize| (s1[i] as i32 + s2[i] as i32 + s3[i] as i32 + s4[i] as i32) as f32 * 0.25;
                r = lerp(r, avg(0), blur_mix * 0.85);
                g = lerp(g, avg(1), blur_mix * 0.85);
                b = lerp(b, avg(2), blur_mix * 0.85);
                a = lerp(a, avg(3), blur_mix * 0.6);
            }
            let (left, right) = (x.saturating_sub(1), (x + 1).min(w - 1));
            let grad_x = (lum[y * w + right] - lum[y * w + left]).abs();
            let grad_y = (lum[down * w + x] - lum[up * w + x]).abs();
            let metric = (grad_x + grad_y) * 255.0;
            let edge = clamp01((metric - threshold) / (255.0 - threshold).max(1.0)) * ice;
            let cool = tint * 0.45 + edge * 0.55;
            r = lerp(r, r * 0.82 + 16.0, cool);
            g = lerp(g, g * 0.95 + 24.0, cool);
            b = lerp(b, b * 1.08 + 56.0, cool);
            if edge > 0.001 {
                let spec = hash01(xi, yi, SEED ^ 12345).powf(18.0) * edge;
                let glow = edge * (0.55 + spec * 0.8);
                r += 120.0 * glow;
                g += 142.0 * glow;
                b += 175.0 * glow;
            }
            *out = [to_byte(r), to_byte(g), to_byte(b), to_byte(a)];
        }
    })
}

fn frosted_glass(s: &RgbaImage, v: &Values) -> RgbaImage {
    let radius = v.int("radius").max(1);
    let (w, h) = (s.width() as i32, s.height() as i32);
    let px = pixels(s);
    let mut rng = DotNetRandom::new(42);
    let mut out = Vec::with_capacity(px.len());
    for y in 0..h {
        for x in 0..w {
            let ox = (x + rng.next_range(-radius, radius + 1)).clamp(0, w - 1);
            let oy = (y + rng.next_range(-radius, radius + 1)).clamp(0, h - 1);
            out.push(px[(oy * w + ox) as usize]);
        }
    }
    from_pixels(w as u32, h as u32, out)
}

//FNS

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hair_is_drawn_from_its_seed() {
        let d = definitions().into_iter().find(|d| d.id == "fake_hair").unwrap();
        let src = RgbaImage::from_pixel(64, 64, image::Rgba([255, 255, 255, 255]));
        let a = fake_hair_seeded(&src, &d.defaults(), 1234);
        assert_eq!(a, fake_hair_seeded(&src, &d.defaults(), 1234));
        assert!(a.pixels().any(|p| p.0[0] < 200), "a dark strand is drawn");
    }

    #[test]
    fn xorshift_matches_the_csharp_sequence() {
        // state = 1: 1 ^ (1 << 13) = 8193; ^ (8193 >> 17) = 8193; ^ (8193 << 5) = 270369.
        let mut s = 1;
        let f = next_float(&mut s);
        assert_eq!(s, 270_369);
        assert_eq!(f, 270_369.0 / i32::MAX as f32);
    }
}
