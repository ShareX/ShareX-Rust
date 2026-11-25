//! Starfield border, Stripe overlay, Surface blur, TV static, Thermal vision.

use super::draw::*;
use super::prelude::*;
use tiny_skia::{PathBuilder, Pixmap, Rect, Transform};

pub(super) fn definitions() -> Vec<EffectDefinition> {
    vec![
        effect(
            "starfield_border",
            "Starfield border",
            "Adds a cosmic starfield border with scattered stars, nebula wisps, and subtle color tints.",
            "image-effect/orbit",
            Filters,
            params![
                Param::int_number("border_size", "Border size", 12, 300, 60),
                Param::color("bg_color", "Background color", [5, 5, 18, 255]),
                Param::color("nebula_color", "Nebula tint", [40, 10, 80, 255]),
                Param::slider("star_density", "Star density", 10.0, 100.0, 65.0),
                Param::slider("nebula_intensity", "Nebula intensity", 0.0, 100.0, 45.0),
                Param::toggle("bright_stars", "Bright star glow", true),
            ],
            starfield_border,
        ),
        effect(
            "stripe_overlay",
            "Stripe overlay",
            "Overlays diagonal stripes on the image.",
            "image-effect/blinds",
            Filters,
            params![
                Param::int_slider("width", "Stripe width", 2, 50, 10),
                Param::int_slider("gap", "Gap width", 2, 50, 10),
                Param::int_slider("angle", "Angle", 0, 180, 45),
                Param::slider("opacity", "Opacity", 0.0, 100.0, 40.0),
                Param::color("color", "Color", [0, 0, 0, 255]),
            ],
            stripe_overlay,
        ),
        effect(
            "surface_blur",
            "Surface blur",
            "Blurs while preserving edges based on color similarity.",
            "image-effect/waves",
            Filters,
            params![Param::int_slider("radius", "Radius", 1, 8, 3), Param::int_slider("threshold", "Threshold", 1, 100, 24)],
            surface_blur,
        ),
        effect(
            "tv_static",
            "TV static",
            "Blends black-and-white TV static noise over the image.",
            "image-effect/tv",
            Filters,
            params![Param::slider("amount", "Amount", 0.0, 100.0, 40.0)],
            tv_static,
        ),
        effect(
            "thermal_vision",
            "Thermal vision",
            "Maps image luminance to a thermal color gradient.",
            "image-effect/thermometer-sun",
            Filters,
            params![
                Param::int_slider("levels", "Levels", 3, 16, 8),
                Param::slider("contrast", "Contrast", 50.0, 200.0, 135.0),
                Param::slider("glow", "Glow", 0.0, 100.0, 28.0),
                Param::slider("blend", "Blend", 0.0, 100.0, 100.0),
                Param::toggle("invert", "Invert", false),
            ],
            thermal_vision,
        ),
    ]
}

// ---------------------------------------------------------------------------------------------------------------------
// Starfield border

const STAR_SEED: i32 = 4207;

fn starfield_border(source: &RgbaImage, v: &Values) -> RgbaImage {
    let border = v.int("border_size").clamp(12, 300);
    let star_dens = v.f32("star_density").clamp(10.0, 100.0) / 100.0;
    let nebula_str = v.f32("nebula_intensity").clamp(0.0, 100.0) / 100.0;
    let bg = v.color("bg_color");
    let neb = v.color("nebula_color");
    let (sw, sh) = (source.width() as i32, source.height() as i32);
    let (nw, nh) = (sw + border * 2, sh + border * 2);
    let scale = 0.012f32;
    let base = [bg[0] as f32 / 255.0, bg[1] as f32 / 255.0, bg[2] as f32 / 255.0];
    let tint = [neb[0] as f32 / 255.0, neb[1] as f32 / 255.0, neb[2] as f32 / 255.0];
    let star_threshold = 1.0 - star_dens * 0.015;
    let bands = par_rows(nw as usize, nh as usize, |y, row| {
        let y = y as i32;
        let vertical_band = y < border || y >= border + sh;
        for (x, out) in row.iter_mut().enumerate() {
            let x = x as i32;
            if !vertical_band && x >= border && x < border + sw {
                continue;
            }
            let (fx, fy) = (x as f32, y as f32);
            let neb1 = fractal_noise(fx * scale, fy * scale, 4, 2.0, 0.5, STAR_SEED);
            let neb2 = fractal_noise(fx * scale * 0.7 + 300.0, fy * scale * 0.7 + 500.0, 3, 2.0, 0.5, STAR_SEED ^ 0x33);
            let mask = clamp01((neb1 + 0.3) * 0.7) * nebula_str;
            let mask2 = clamp01((neb2 + 0.2) * 0.5) * nebula_str * 0.5;
            let mut r = base[0] + tint[0] * mask + 0.1 * mask2;
            let mut g = base[1] + tint[1] * mask + 0.15 * mask2;
            let mut b = base[2] + tint[2] * mask + 0.25 * mask2;
            let star_hash = hash01(x, y, STAR_SEED ^ 0xAA);
            if star_hash > star_threshold {
                let mut bright = (star_hash - star_threshold) / (1.0 - star_threshold);
                bright *= bright;
                let hue_shift = hash01(x ^ 0x55, y ^ 0x33, STAR_SEED ^ 0xBB);
                r += bright * (0.7 + hue_shift * 0.3);
                g += bright * (0.7 + (1.0 - hue_shift) * 0.3);
                b += bright * 0.9;
            }
            *out = [to_byte(r * 255.0), to_byte(g * 255.0), to_byte(b * 255.0), 255];
        }
    });
    let mut canvas = to_pixmap(&bands);
    if v.bool("bright_stars") {
        let count = ((nw + nh) as f32 * 0.15 * star_dens) as i32;
        for i in 0..count {
            let sx = hash01(i, 0, STAR_SEED ^ 0xDE) * nw as f32;
            let sy = hash01(0, i, STAR_SEED ^ 0xEF) * nh as f32;
            let in_border = sx < border as f32 || sx >= (border + sw) as f32 || sy < border as f32 || sy >= (border + sh) as f32;
            if !in_border {
                continue;
            }
            let brightness = hash01(i, i, STAR_SEED ^ 0xF1);
            let size = 0.8 + brightness * 2.5;
            let temp = hash01(i ^ 0x77, i ^ 0x99, STAR_SEED ^ 0xF2);
            let sr = to_byte(200.0 + 55.0 * brightness);
            let sg = to_byte(190.0 + 55.0 * brightness * (0.9 + temp * 0.1));
            let sb = to_byte(180.0 + 75.0 * brightness * (0.5 + temp * 0.5));
            let alpha = to_byte(160.0 + 95.0 * brightness);
            if let Some(glow) = PathBuilder::from_circle(sx, sy, size * 2.5) {
                fill_path_blurred(&mut canvas, &glow, [sr, sg, sb, alpha / 2], 3.0, Transform::identity());
            }
            if let Some(star) = PathBuilder::from_circle(sx, sy, size) {
                canvas.fill_path(&star, &paint([sr, sg, sb, alpha]), tiny_skia::FillRule::Winding, Transform::identity(), None);
            }
        }
    }
    draw_layer(&mut canvas, &to_pixmap(source), border, border, Blend::SrcOver, 1.0);
    from_pixmap(&canvas)
}

// ---------------------------------------------------------------------------------------------------------------------
// Stripe overlay

fn stripe_overlay(source: &RgbaImage, v: &Values) -> RgbaImage {
    let alpha = (v.f32("opacity") / 100.0).clamp(0.0, 1.0);
    if alpha <= 0.0 {
        return source.clone();
    }
    let stripe = v.int("width");
    let period = (stripe + v.int("gap")).max(4);
    let (w, h) = (source.width() as f32, source.height() as f32);
    let mut canvas: Pixmap = to_pixmap(source);
    let c = v.color("color");
    let p = paint(with_alpha(c, (c[3] as f32 * alpha) as u8));
    let diagonal = (w * w + h * h).sqrt();
    let count = (diagonal / period as f32) as i32 + 2;
    let transform = Transform::from_rotate_at(v.int("angle") as f32, w / 2.0, h / 2.0);
    let start_x = -diagonal / 2.0 + w / 2.0;
    let start_y = -diagonal / 2.0 + h / 2.0;
    for i in 0..count {
        let x = start_x + (i * period) as f32;
        if let Some(r) = Rect::from_xywh(x, start_y, stripe as f32, diagonal * 2.0) {
            canvas.fill_rect(r, &p, transform, None);
        }
    }
    from_pixmap(&canvas)
}

// ---------------------------------------------------------------------------------------------------------------------
// Surface blur

fn surface_blur(source: &RgbaImage, v: &Values) -> RgbaImage {
    let radius = v.int("radius").clamp(1, 8);
    let threshold_sum = v.int("threshold").clamp(1, 100) * 3;
    let weight_scale = 0.65 / threshold_sum.max(1) as f32;
    let s = Src::new(source);
    let px: Vec<Px> = s.px.iter().map(|&c| skia_px(c)).collect();
    let (w, h) = (s.w as i32, s.h as i32);
    let mut offsets = Vec::new();
    for ky in -radius..=radius {
        for kx in -radius..=radius {
            if kx != 0 || ky != 0 {
                offsets.push((kx, ky));
            }
        }
    }
    par_rows(s.w, s.h, |y, row| {
        let y = y as i32;
        for (x, out) in row.iter_mut().enumerate() {
            let x = x as i32;
            let center = px[(y * w + x) as usize];
            let mut sum = [center[0] as f32, center[1] as f32, center[2] as f32, center[3] as f32];
            let mut sum_w = 1f32;
            for &(kx, ky) in &offsets {
                let sx = (x + kx).clamp(0, w - 1);
                let sy = (y + ky).clamp(0, h - 1);
                let c = px[(sy * w + sx) as usize];
                let delta = (c[0] as i32 - center[0] as i32).abs() + (c[1] as i32 - center[1] as i32).abs() + (c[2] as i32 - center[2] as i32).abs();
                if delta > threshold_sum {
                    continue;
                }
                let wt = 1.0 - delta as f32 * weight_scale;
                for i in 0..4 {
                    sum[i] += c[i] as f32 * wt;
                }
                sum_w += wt;
            }
            let inv = 1.0 / sum_w.max(0.0001);
            *out = std::array::from_fn(|i| to_byte(sum[i] * inv));
        }
    })
}

// ---------------------------------------------------------------------------------------------------------------------
// TV static

fn tv_static(source: &RgbaImage, v: &Values) -> RgbaImage {
    let blend = (v.f32("amount") / 100.0).clamp(0.0, 1.0);
    if blend <= 0.0 {
        return source.clone();
    }
    let mut rng = DotNetRandom::new(42);
    let px: Vec<Px> = Src::new(source)
        .px
        .iter()
        .map(|&c| {
            let noise = rng.next_max(256) as u8 as f32;
            let c = skia_px(c);
            let f = |v: u8| (v as f32 + (noise - v as f32) * blend) as u8;
            [f(c[0]), f(c[1]), f(c[2]), c[3]]
        })
        .collect();
    from_pixels(source.width(), source.height(), px)
}

// ---------------------------------------------------------------------------------------------------------------------
// Thermal vision

fn thermal_vision(source: &RgbaImage, v: &Values) -> RgbaImage {
    let levels = v.int("levels").clamp(3, 16);
    let contrast = v.f32("contrast").clamp(50.0, 200.0) / 100.0;
    let glow = v.f32("glow").clamp(0.0, 100.0) / 100.0;
    let blend = v.f32("blend").clamp(0.0, 100.0) / 100.0;
    let invert = v.bool("invert");
    map_pixels(source, |c| {
        let src = skia_px(c);
        let mut lum = luminance(src) / 255.0;
        lum = ((lum - 0.5) * contrast + 0.5).clamp(0.0, 1.0);
        if invert {
            lum = 1.0 - lum;
        }
        let q = round_half_even(lum * (levels - 1) as f32) / ((levels - 1) as f32).max(1.0);
        let t = thermal_gradient(q);
        let boost = glow * q.powf(2.2);
        let tr = t[0] as f32 + t[0] as f32 * boost * 0.20;
        let tg = t[1] as f32 + t[1] as f32 * boost * 0.25;
        let tb = t[2] as f32 + t[2] as f32 * boost * 0.35;
        [to_byte(lerp(src[0] as f32, tr, blend)), to_byte(lerp(src[1] as f32, tg, blend)), to_byte(lerp(src[2] as f32, tb, blend)), src[3]]
    })
}

fn thermal_gradient(t: f32) -> Px {
    let t = t.clamp(0.0, 1.0);
    let l = |a: [u8; 3], b: [u8; 3], t: f32| -> Px {
        [to_byte(lerp(a[0] as f32, b[0] as f32, t)), to_byte(lerp(a[1] as f32, b[1] as f32, t)), to_byte(lerp(a[2] as f32, b[2] as f32, t)), 255]
    };
    if t <= 0.20 {
        l([0, 0, 52], [0, 34, 170], t / 0.20)
    } else if t <= 0.40 {
        l([0, 34, 170], [0, 160, 255], (t - 0.20) / 0.20)
    } else if t <= 0.60 {
        l([0, 160, 255], [0, 255, 210], (t - 0.40) / 0.20)
    } else if t <= 0.76 {
        l([0, 255, 210], [255, 255, 0], (t - 0.60) / 0.16)
    } else if t <= 0.90 {
        l([255, 255, 0], [255, 80, 0], (t - 0.76) / 0.14)
    } else {
        l([255, 80, 0], [255, 255, 255], (t - 0.90) / 0.10)
    }
}
