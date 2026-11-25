//! `BlockGlitchImageEffect`, `BloodSplashImageEffect`, `BloomImageEffect`.

use super::super::helpers::*;
use super::super::skia::*;
use super::super::{effect, params, EffectCategory::*, EffectDefinition, Param, Values};
use super::common::*;
use image::RgbaImage;
use std::f32::consts::TAU;

pub(super) fn definitions() -> Vec<EffectDefinition> {
    vec![
        effect(
            "block_glitch",
            "Block glitch / Databending",
            "Simulates digital glitch artifacts with displaced color blocks.",
            "image-effect/cpu",
            Filters,
            params![
                Param::int_slider("block_count", "Block count", 1, 240, 36),
                Param::int_slider("min_block_width", "Min block width", 4, 400, 24),
                Param::int_slider("max_block_width", "Max block width", 4, 900, 200),
                Param::int_slider("min_block_height", "Min block height", 2, 200, 6),
                Param::int_slider("max_block_height", "Max block height", 2, 500, 50),
                Param::int_slider("max_displacement", "Max displacement", 0, 500, 50),
                Param::int_slider("channel_shift", "Channel shift", 0, 64, 4),
                Param::slider("noise_amount", "Noise amount", 0.0, 100.0, 10.0),
            ],
            block_glitch,
        ),
        effect(
            "blood_splash",
            "Blood splash",
            "Overlays procedural blood splash and drip effects.",
            "image-effect/droplet",
            Filters,
            params![
                Param::slider("splash_amount", "Splash amount", 0.0, 100.0, 52.0),
                Param::slider("drip_length", "Drip length", 0.0, 100.0, 48.0),
                Param::slider("spread", "Spread", 0.0, 100.0, 42.0),
                Param::slider("darkness", "Darkness", 0.0, 100.0, 58.0),
                Param::slider("wet_shine", "Wet shine", 0.0, 100.0, 30.0),
            ],
            |s, v| blood_splash(s, v, DotNetRandom::shared().next_range(1, i32::MAX)),
        ),
        effect(
            "bloom",
            "Bloom",
            "Adds a soft glow bloom effect to bright areas.",
            "image-effect/sparkle",
            Filters,
            params![
                Param::slider("threshold", "Threshold", 0.0, 100.0, 65.0),
                Param::slider("soft_knee", "Soft knee", 0.0, 100.0, 35.0),
                Param::slider("radius", "Radius", 1.0, 100.0, 24.0),
                Param::slider("intensity", "Intensity", 0.0, 200.0, 85.0),
            ],
            bloom,
        ),
    ]
}

fn block_glitch(source: &RgbaImage, v: &Values) -> RgbaImage {
    let (width, height) = (source.width() as i32, source.height() as i32);
    let block_count = clamp_i(v.int("block_count"), 1, 240);
    let min_w = clamp_i(v.int("min_block_width"), 4, 400);
    let max_w = clamp_i(v.int("max_block_width"), min_w, 900);
    let min_h = clamp_i(v.int("min_block_height"), 2, 200);
    let max_h = clamp_i(v.int("max_block_height"), min_h, 500);
    let max_shift = clamp_i(v.int("max_displacement"), 0, 500);
    let channel_shift = clamp_i(v.int("channel_shift"), 0, 64);
    let noise = v.f32("noise_amount").clamp(0.0, 100.0) / 100.0;

    let src = skia_pixels(source);
    let mut dst = src.clone();
    let mut random = DotNetRandom::new(1945);
    for _ in 0..block_count {
        let bw = random.next_range(min_w, max_w + 1);
        let bh = random.next_range(min_h, max_h + 1);
        let x = random.next_range(0, (width - 1).max(1));
        let y = random.next_range(0, (height - 1).max(1));
        let right = width.min(x + bw);
        let bottom = height.min(y + bh);
        if right <= x || bottom <= y {
            continue;
        }
        let dx = random.next_range(-max_shift, max_shift + 1);
        let dy = random.next_range(-(max_shift / 6).max(1), ((max_shift / 6) + 1).max(2));
        let red_shift = random.next_range(-channel_shift, channel_shift + 1);
        let blue_shift = random.next_range(-channel_shift, channel_shift + 1);
        for py in y..bottom {
            for px in x..right {
                let sx = clamp_i(px + dx, 0, width - 1);
                let sy = clamp_i(py + dy, 0, height - 1);
                let sr = clamp_i(sx + red_shift, 0, width - 1);
                let sb = clamp_i(sx - blue_shift, 0, width - 1);
                let base = src[(sy * width + sx) as usize];
                let rc = src[(sy * width + sr) as usize];
                let bc = src[(sy * width + sb) as usize];
                let mut n = || if noise > 0.0 { (random.next_double() as f32 * 2.0 - 1.0) * noise * 48.0 } else { 0.0 };
                let (nr, ng, nb) = (n(), n(), n());
                dst[(py * width + px) as usize] = [to_byte(rc[0] as f32 + nr), to_byte(base[1] as f32 + ng), to_byte(bc[2] as f32 + nb), base[3]];
            }
        }
    }
    from_pixels(width as u32, height as u32, dst)
}

fn sample_droplet(x: f32, y: f32, cx: f32, cy: f32, radius: f32, seed: i32) -> f32 {
    let dx = x - cx;
    let dy = y - cy;
    let dist = ((dx * dx) + (dy * dy)).sqrt();
    let edge = hash01((cx * 0.25) as i32, (cy * 0.25) as i32, seed);
    let r = radius * (0.78 + (edge * 0.34));
    1.0 - smooth_step(r * 0.22, r, dist)
}

fn sample_splash_mask(x: i32, y: i32, cell: f32, radius: f32, density: f32, seed: i32) -> f32 {
    let cell_x = (x as f32 / cell).floor() as i32;
    let cell_y = (y as f32 / cell).floor() as i32;
    let (fx, fy) = (x as f32, y as f32);
    let mut strongest = 0f32;
    for oy in -1..=1 {
        for ox in -1..=1 {
            let nx = cell_x + ox;
            let ny = cell_y + oy;
            if hash01(nx, ny, seed) > density {
                continue;
            }
            let cx = (nx as f32 + hash01(nx, ny, seed ^ 157)) * cell;
            let cy = (ny as f32 + hash01(nx, ny, seed ^ 389)) * cell;
            let local = radius * (0.48 + (hash01(nx, ny, seed ^ 701) * 0.92));
            strongest = strongest.max(sample_droplet(fx, fy, cx, cy, local, seed ^ 911));
            for i in 0..3 {
                let chance = hash01((nx * 17) + i, (ny * 19) - i, seed ^ 1237);
                if chance > 0.82 {
                    continue;
                }
                let angle = hash01((nx * 23) + i, (ny * 29) + i, seed ^ 1601) * TAU;
                let orbit = local * (0.32 + (hash01((nx * 31) + i, (ny * 37) + i, seed ^ 1907) * 1.12));
                let sat_x = cx + (angle.cos() * orbit);
                let sat_y = cy + (angle.sin() * orbit * (0.72 + (chance * 0.55)));
                let sat_r = local * (0.16 + (chance * 0.32));
                strongest = strongest.max(sample_droplet(fx, fy, sat_x, sat_y, sat_r, seed ^ (2401 + i)));
            }
        }
    }
    strongest
}

fn sample_droplet_field(x: i32, y: i32, cell: f32, radius: f32, density: f32, seed: i32) -> f32 {
    let cell_x = (x as f32 / cell).floor() as i32;
    let cell_y = (y as f32 / cell).floor() as i32;
    let mut strongest = 0f32;
    for oy in -1..=1 {
        for ox in -1..=1 {
            let nx = cell_x + ox;
            let ny = cell_y + oy;
            if hash01(nx, ny, seed) > density {
                continue;
            }
            let cx = (nx as f32 + hash01(nx, ny, seed ^ 223)) * cell;
            let cy = (ny as f32 + hash01(nx, ny, seed ^ 521)) * cell;
            let local = radius * (0.65 + (hash01(nx, ny, seed ^ 883) * 0.9));
            strongest = strongest.max(sample_droplet(x as f32, y as f32, cx, cy, local, seed ^ 1291));
        }
    }
    strongest
}

#[allow(clippy::too_many_arguments)]
fn sample_drip_mask(x: i32, y: i32, height: i32, cell_w: f32, probability: f32, drip_length: f32, spread: f32, seed: i32) -> f32 {
    let column = (x as f32 / cell_w).floor() as i32;
    let (fx, fy) = (x as f32, y as f32);
    let mut strongest = 0f32;
    for c in column - 2..=column + 2 {
        if hash01(c, 0, seed) > probability {
            continue;
        }
        let base_x = (c as f32 + hash01(c, 1, seed ^ 191)) * cell_w;
        let start_y = hash01(c, 2, seed ^ 487) * height as f32 * 0.58;
        let length = (0.12 + (drip_length * 0.9)) * (0.36 + (hash01(c, 3, seed ^ 761) * 0.88)) * height as f32;
        let thickness = (1.15 + (spread * 3.8)) * (0.68 + (hash01(c, 4, seed ^ 1033) * 0.85));
        let dy = fy - start_y;
        if dy < 0.0 || dy > length {
            continue;
        }
        let sway = ((hash01(c, 5, seed ^ 1327) * 2.0) - 1.0) * spread * 5.5;
        let frequency = 0.012 + (hash01(c, 6, seed ^ 1607) * 0.035);
        let phase = hash01(c, 7, seed ^ 1931) * TAU;
        let lane_x = base_x + ((dy * frequency) + phase).sin() * sway + (dy * sway * 0.018);
        let dx = (fx - lane_x).abs();
        let line = 1.0 - smooth_step(thickness * 0.45, thickness, dx);
        if line <= 0.0 {
            continue;
        }
        let fade = 1.0 - smooth_step(0.0, length, dy);
        let drip = line * (0.48 + (0.52 * fade));
        let tip_y = start_y + length;
        let tdx = fx - lane_x;
        let tdy = fy - tip_y;
        let tip_dist = ((tdx * tdx) + ((tdy * tdy) * 0.52)).sqrt();
        let tip = 1.0 - smooth_step(thickness * 0.24, thickness * 1.75, tip_dist);
        let sdx = fx - base_x;
        let sdy = fy - start_y;
        let shoulder_dist = ((sdx * sdx) + ((sdy * sdy) * 0.7)).sqrt();
        let shoulder = 1.0 - smooth_step(thickness * 0.20, thickness * 1.9, shoulder_dist);
        strongest = strongest.max(drip.max((tip * 0.92).max(shoulder * 0.38)));
    }
    strongest
}

fn blood_splash(source: &RgbaImage, v: &Values, seed: i32) -> RgbaImage {
    let amount = v.f32("splash_amount").clamp(0.0, 100.0) / 100.0;
    let drip_length = v.f32("drip_length").clamp(0.0, 100.0) / 100.0;
    let spread = v.f32("spread").clamp(0.0, 100.0) / 100.0;
    let darkness = v.f32("darkness").clamp(0.0, 100.0) / 100.0;
    let wet_shine = v.f32("wet_shine").clamp(0.0, 100.0) / 100.0;
    if amount <= 0.0001 {
        return source.clone();
    }
    let (w, h) = (source.width() as usize, source.height() as usize);
    let splash_cell = 18.0 + ((1.0 - spread) * 20.0);
    let splash_radius = 5.5 + (spread * 15.5);
    let splash_density = 0.025 + (amount * 0.16);
    let spray_cell = 10.0 + ((1.0 - spread) * 10.0);
    let spray_radius = 0.85 + (spread * 2.5);
    let spray_density = 0.035 + (amount * 0.22);
    let drip_cell = 16.0 + ((1.0 - spread) * 18.0);
    let drip_probability = 0.08 + (amount * 0.26);
    let px = skia_pixels(source);
    par_rows(w, h, |y, row| {
        let yi = y as i32;
        for (x, d) in row.iter_mut().enumerate() {
            let xi = x as i32;
            let c = px[y * w + x];
            let (mut r, mut g, mut b, a) = (c[0] as f32, c[1] as f32, c[2] as f32, c[3] as f32);
            let splash = sample_splash_mask(xi, yi, splash_cell, splash_radius, splash_density, seed ^ 991);
            let spray = sample_droplet_field(xi, yi, spray_cell, spray_radius, spray_density, seed ^ 2081);
            let drips = sample_drip_mask(xi, yi, h as i32, drip_cell, drip_probability, drip_length, spread, seed ^ 4201);
            let mist = hash01(xi, yi, seed ^ 6311).powf(24.0) * amount * (0.18 + (spread * 0.45));
            let mask = ((splash * 0.98) + (spray * 0.58) + (drips * 0.88) + (mist * 0.32)).clamp(0.0, 1.0) * (0.52 + (amount * 0.48));
            if mask > 0.0001 {
                let clot = (splash - 0.32).max(0.0) * (0.85 + (darkness * 0.35));
                let pooled = clot.max(drips * 0.28);
                let dark_mix = ((darkness * 0.72) + (pooled * 0.55)).clamp(0.0, 1.0);
                let tr = lerp(198.0, 78.0, dark_mix);
                let tg = lerp(24.0, 6.0, dark_mix);
                let tb = lerp(26.0, 10.0, dark_mix);
                let coverage = (mask + (splash * 0.12)).clamp(0.0, 1.0);
                r = lerp(r, tr, coverage);
                g = lerp(g, tg, coverage);
                b = lerp(b, tb, coverage);
                let absorb = ((pooled * 0.24) + (darkness * mask * 0.16)).clamp(0.0, 0.42);
                r *= 1.0 - (absorb * 0.18);
                g *= 1.0 - (absorb * 0.34);
                b *= 1.0 - (absorb * 0.38);
                if wet_shine > 0.0001 {
                    let shine_noise = hash01((x as f32 * 0.28) as i32, (y as f32 * 0.28) as i32, seed ^ 7607);
                    let shine_mask = smooth_step(0.76, 0.985, shine_noise) * smooth_step(0.22, 0.82, splash.max(drips));
                    let shine = shine_mask * wet_shine * (0.25 + (0.75 * splash.max(drips)));
                    if shine > 0.0001 {
                        r = lerp(r, 255.0, shine * 0.24);
                        g = lerp(g, 132.0, shine * 0.20);
                        b = lerp(b, 122.0, shine * 0.14);
                    }
                }
            }
            *d = [to_byte(r), to_byte(g), to_byte(b), to_byte(a)];
        }
    })
}

fn bloom_channel(source: u8, bloom: u8, intensity: f32) -> u8 {
    let src = source as f32 / 255.0;
    let bloom = (bloom as f32 / 255.0) * intensity;
    let mut screened = 1.0 - ((1.0 - src) * (1.0 - bloom.clamp(0.0, 1.0)));
    if bloom > 1.0 {
        screened += (bloom - 1.0) * 0.40;
    }
    to_byte(screened * 255.0)
}

fn bloom(source: &RgbaImage, v: &Values) -> RgbaImage {
    let threshold = v.f32("threshold").clamp(0.0, 100.0) / 100.0;
    let soft_knee = v.f32("soft_knee").clamp(0.0, 100.0) / 100.0;
    let radius = v.f32("radius").clamp(1.0, 100.0);
    let intensity = v.f32("intensity").clamp(0.0, 200.0) / 100.0;
    if intensity <= 0.0 {
        return source.clone();
    }
    let half_knee = soft_knee * 0.5;
    let low = (threshold - half_knee).clamp(0.0, 1.0);
    let high = (threshold + half_knee).clamp(0.0, 1.0);
    let bright = map_pixels(source, |c| {
        let c = skia_px(c);
        let lum = luminance(c) / 255.0;
        let mask = if soft_knee > 0.0 { smooth_step(low, high, lum) } else if lum >= threshold { 1.0 } else { 0.0 };
        if mask <= 0.0 {
            return TRANSPARENT;
        }
        let gain = mask * (0.35 + (0.65 * lum));
        [to_byte(c[0] as f32 * gain), to_byte(c[1] as f32 * gain), to_byte(c[2] as f32 * gain), to_byte(c[3] as f32 * gain)]
    });
    // `new SKBitmap { Pixels = ... }` stores the bright pass premultiplied.
    let bright = from_pixmap(&to_pixmap(&bright));
    let blurred = blurred_clamp(&bright, radius);
    let src = Src::new(source);
    let bl = Src::new(&blurred);
    par_rows(src.w, src.h, |y, row| {
        for (x, d) in row.iter_mut().enumerate() {
            let s = skia_px(src.at(x, y));
            let b = bl.at(x, y);
            *d = [bloom_channel(s[0], b[0], intensity), bloom_channel(s[1], b[1], intensity), bloom_channel(s[2], b[2], intensity), s[3]];
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blood_splash_is_the_same_for_the_same_seed() {
        let d = &definitions()[1];
        let src = RgbaImage::from_pixel(60, 40, image::Rgba([200, 200, 200, 255]));
        let a = blood_splash(&src, &d.defaults(), 1234);
        assert_eq!(a, blood_splash(&src, &d.defaults(), 1234));
        assert!(a.pixels().any(|p| p[0] > p[1] + 40), "some red splash at the defaults");
    }

    #[test]
    fn bloom_channel_screens_and_overdrives() {
        assert_eq!(bloom_channel(0, 0, 1.0), 0);
        assert_eq!(bloom_channel(128, 255, 1.0), 255);
        assert_eq!(bloom_channel(0, 255, 0.5), 128);
    }

    #[test]
    fn block_glitch_is_deterministic() {
        let d = &definitions()[0];
        let src = RgbaImage::from_fn(80, 60, |x, y| image::Rgba([(x * 3) as u8, (y * 4) as u8, 50, 255]));
        assert_eq!(d.apply(&src, &d.defaults()), d.apply(&src, &d.defaults()));
    }
}
