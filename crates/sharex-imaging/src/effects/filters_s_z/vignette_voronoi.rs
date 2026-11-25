//! Vignette, Vintage print damage, Voronoi mosaic, Watercolor border.

use super::prelude::*;

pub(super) fn definitions() -> Vec<EffectDefinition> {
    vec![
        effect(
            "vignette",
            "Vignette",
            "Applies a vignette effect.",
            "app/circle-dashed",
            Filters,
            params![
                Param::slider("strength", "Strength", 0.0, 1.0, 0.5).ticks(0.05, false).format("{0:0.00}"),
                Param::slider("radius", "Radius", 0.05, 0.999, 0.75).ticks(0.01, false).format("{0:0.00}"),
            ],
            vignette,
        ),
        effect(
            "vintage_print_damage",
            "Vintage print damage",
            "Simulates aged print damage with sepia toning, grain, scratches, and dust.",
            "image-effect/newspaper",
            Filters,
            params![
                Param::slider("sepia_amount", "Sepia amount", 0.0, 100.0, 65.0),
                Param::slider("fade_amount", "Fade amount", 0.0, 100.0, 30.0),
                Param::slider("grain_amount", "Grain amount", 0.0, 100.0, 25.0),
                Param::slider("scratch_amount", "Scratch amount", 0.0, 100.0, 25.0),
                Param::slider("dust_amount", "Dust amount", 0.0, 100.0, 20.0),
            ],
            vintage_print_damage,
        ),
        effect(
            "voronoi_mosaic",
            "Voronoi Mosaic",
            "Divides the image into Voronoi cells colored by average region color.",
            "image-effect/hexagon",
            Filters,
            params![
                Param::int_slider("cell_count", "Cell Count", 10, 2000, 300),
                Param::toggle("draw_edges", "Draw Edges", true),
                Param::slider("edge_thickness", "Edge Thickness", 0.5, 5.0, 1.0).ticks(0.5, false).format("{0:0.0}"),
                Param::color("edge_color", "Edge Color", [0, 0, 0, 255]),
            ],
            voronoi_mosaic,
        ),
        effect(
            "watercolor_border",
            "Watercolor border",
            "Adds a soft watercolor wash border with organic, painted edges that bleed into the image.",
            "image-effect/droplets",
            Filters,
            params![
                Param::int_number("border_size", "Border size", 10, 300, 60),
                Param::color("wash_color", "Wash color", [185, 160, 130, 255]),
                Param::slider("edge_roughness", "Edge roughness", 0.0, 100.0, 65.0),
                Param::slider("bleed_amount", "Bleed amount", 0.0, 100.0, 40.0),
                Param::slider("opacity", "Opacity", 10.0, 100.0, 90.0),
            ],
            watercolor_border,
        ),
    ]
}

const INV_SQRT2: f32 = std::f32::consts::FRAC_1_SQRT_2;

// ---------------------------------------------------------------------------------------------------------------------
// Vignette

fn vignette(source: &RgbaImage, v: &Values) -> RgbaImage {
    let strength = v.f32("strength").clamp(0.0, 1.0);
    let radius = v.f32("radius").clamp(0.05, 0.999);
    if strength <= 0.0 {
        return source.clone();
    }
    let s = Src::new(source);
    let cx = (s.w as f32 - 1.0) * 0.5;
    let cy = (s.h as f32 - 1.0) * 0.5;
    let inv_cx = if cx > 0.0 { 1.0 / cx } else { 1.0 };
    let inv_cy = if cy > 0.0 { 1.0 / cy } else { 1.0 };
    par_rows(s.w, s.h, |y, row| {
        let dy = (y as f32 - cy) * inv_cy;
        for (x, out) in row.iter_mut().enumerate() {
            let dx = (x as f32 - cx) * inv_cx;
            let d = (dx * dx + dy * dy).sqrt() * INV_SQRT2;
            let t = ((d - radius) / (1.0 - radius)).clamp(0.0, 1.0);
            let factor = 1.0 - strength * (t * t * (3.0 - 2.0 * t));
            let c = px_at(&s, x, y);
            *out = [to_byte(c[0] as f32 * factor), to_byte(c[1] as f32 * factor), to_byte(c[2] as f32 * factor), c[3]];
        }
    })
}

// ---------------------------------------------------------------------------------------------------------------------
// Vintage print damage

const PRINT_SEED: i32 = 1947;

fn vintage_print_damage(source: &RgbaImage, v: &Values) -> RgbaImage {
    let sepia = v.f32("sepia_amount").clamp(0.0, 100.0) / 100.0;
    let fade = v.f32("fade_amount").clamp(0.0, 100.0) / 100.0;
    let grain = v.f32("grain_amount").clamp(0.0, 100.0) / 100.0;
    let scratches = v.f32("scratch_amount").clamp(0.0, 100.0) / 100.0;
    let dust = v.f32("dust_amount").clamp(0.0, 100.0) / 100.0;
    if sepia <= 0.0 && fade <= 0.0 && grain <= 0.0 && scratches <= 0.0 && dust <= 0.0 {
        return source.clone();
    }
    let s = Src::new(source);
    let cx = (s.w as f32 - 1.0) * 0.5;
    let cy = (s.h as f32 - 1.0) * 0.5;
    let inv_cx = if cx > 0.0 { 1.0 / cx } else { 1.0 };
    let inv_cy = if cy > 0.0 { 1.0 / cy } else { 1.0 };
    let dust_cell = (26.0 - dust * 18.0).max(8.0);
    let seed = PRINT_SEED;
    par_rows(s.w, s.h, |y, row| {
        let yi = y as i32;
        let fy = y as f32;
        let dy_norm = (fy - cy) * inv_cy;
        for (x, out) in row.iter_mut().enumerate() {
            let xi = x as i32;
            let fx = x as f32;
            let src = px_at(&s, x, y);
            let (mut r, mut g, mut b) = (src[0] as f32 / 255.0, src[1] as f32 / 255.0, src[2] as f32 / 255.0);
            let sr = r * 0.393 + g * 0.769 + b * 0.189;
            let sg = r * 0.349 + g * 0.686 + b * 0.168;
            let sb = r * 0.272 + g * 0.534 + b * 0.131;
            r = lerp(r, sr, sepia);
            g = lerp(g, sg, sepia);
            b = lerp(b, sb, sepia);
            let contrast = 1.0 - fade * 0.35;
            let lift = fade * 0.045;
            r = (r - 0.5) * contrast + 0.5 + lift;
            g = (g - 0.5) * contrast + 0.5 + lift;
            b = (b - 0.5) * contrast + 0.5 + lift;
            let paper = 0.08 + fade * 0.10;
            r = lerp(r, 0.93, paper);
            g = lerp(g, 0.86, paper);
            b = lerp(b, 0.74, paper);
            if grain > 0.0 {
                let amp = grain * 0.12;
                r += (hash01(xi, yi, seed) * 2.0 - 1.0) * amp;
                g += (hash01(xi, yi, seed ^ 193) * 2.0 - 1.0) * amp;
                b += (hash01(xi, yi, seed ^ 761) * 2.0 - 1.0) * amp;
            }
            if scratches > 0.0 {
                let column = xi / 2;
                let chance = hash01(column, 0, seed ^ 71);
                if chance > 0.985 - scratches * 0.12 {
                    let center = column as f32 * 2.0
                        + (hash01(column, 1, seed ^ 97) - 0.5) * 2.0
                        + (fy * 0.03 + chance * 12.0).sin() * (0.5 + scratches * 2.0);
                    let width_px = 0.5 + hash01(column, 2, seed ^ 131) * 1.8;
                    let distance = (fx - center).abs() / width_px.max(0.001);
                    let intensity = (1.0 - smooth_step(0.1, 1.0, distance)) * scratches;
                    if hash01(column, 3, seed ^ 173) > 0.55 {
                        r += intensity * 0.25;
                        g += intensity * 0.23;
                        b += intensity * 0.20;
                    } else {
                        r -= intensity * 0.22;
                        g -= intensity * 0.22;
                        b -= intensity * 0.22;
                    }
                }
            }
            if dust > 0.0 {
                let cell_x = (fx / dust_cell) as i32;
                let cell_y = (fy / dust_cell) as i32;
                let chance = hash01(cell_x, cell_y, seed ^ 521);
                if chance > 0.988 - dust * 0.23 {
                    let spot_x = (cell_x as f32 + hash01(cell_x, cell_y, seed ^ 577)) * dust_cell;
                    let spot_y = (cell_y as f32 + hash01(cell_x, cell_y, seed ^ 653)) * dust_cell;
                    let radius = dust_cell * (0.10 + 0.24 * hash01(cell_x, cell_y, seed ^ 997));
                    let (dx, dy) = (fx - spot_x, fy - spot_y);
                    let radial = (dx * dx + dy * dy).sqrt() / radius.max(0.001);
                    let strength = (1.0 - smooth_step(0.15, 1.0, radial)) * dust;
                    if hash01(cell_x, cell_y, seed ^ 733) > 0.60 {
                        r += strength * 0.18;
                        g += strength * 0.16;
                        b += strength * 0.14;
                    } else {
                        r -= strength * 0.20;
                        g -= strength * 0.19;
                        b -= strength * 0.18;
                    }
                }
            }
            let dx_norm = (fx - cx) * inv_cx;
            let d = (dx_norm * dx_norm + dy_norm * dy_norm).sqrt() * INV_SQRT2;
            let burn = smooth_step(0.62, 1.0, d) * (0.10 + fade * 0.32 + scratches * 0.18);
            r *= 1.0 - burn;
            g *= 1.0 - burn;
            b *= 1.0 - burn;
            *out = [to_byte(r * 255.0), to_byte(g * 255.0), to_byte(b * 255.0), src[3]];
        }
    })
}

// ---------------------------------------------------------------------------------------------------------------------
// Voronoi mosaic

fn voronoi_mosaic(source: &RgbaImage, v: &Values) -> RgbaImage {
    let s = Src::new(source);
    let (w, h) = (s.w, s.h);
    let cell_count = v.int("cell_count").clamp(2, 5000) as usize;
    let mut seeds = Vec::with_capacity(cell_count);
    let mut state = 42i32;
    for _ in 0..cell_count {
        state = xorshift(state);
        let x = (state & 0x7FFF_FFFF) as f32 / i32::MAX as f32 * w as f32;
        state = xorshift(state);
        let y = (state & 0x7FFF_FFFF) as f32 / i32::MAX as f32 * h as f32;
        seeds.push((x, y));
    }
    let cell_size = ((w * h) as f32 / cell_count as f32).sqrt() * 2.0;
    let cols = ((w as f32 / cell_size).ceil() as i32).max(1);
    let rows = ((h as f32 / cell_size).ceil() as i32).max(1);
    let mut grid: Vec<Vec<usize>> = vec![Vec::new(); (cols * rows) as usize];
    for (i, &(x, y)) in seeds.iter().enumerate() {
        let gc = ((x / cell_size) as i32).clamp(0, cols - 1);
        let gr = ((y / cell_size) as i32).clamp(0, rows - 1);
        grid[(gr * cols + gc) as usize].push(i);
    }
    // The nearest seed of each pixel, stored in the red/green/blue bytes of a scratch image so rows run in parallel.
    let assigned = par_rows(w, h, |y, row| {
        let gr = ((y as f32 / cell_size) as i32).clamp(0, rows - 1);
        for (x, out) in row.iter_mut().enumerate() {
            let gc = ((x as f32 / cell_size) as i32).clamp(0, cols - 1);
            let mut best = f32::MAX;
            let mut best_seed = 0usize;
            for r in (gr - 2).max(0)..=(gr + 2).min(rows - 1) {
                for c in (gc - 2).max(0)..=(gc + 2).min(cols - 1) {
                    for &si in &grid[(r * cols + c) as usize] {
                        let dx = x as f32 - seeds[si].0;
                        let dy = y as f32 - seeds[si].1;
                        let d = dx * dx + dy * dy;
                        if d < best {
                            best = d;
                            best_seed = si;
                        }
                    }
                }
            }
            *out = (best_seed as u32).to_le_bytes();
        }
    });
    let assignment: Vec<usize> = Src::new(&assigned).px.iter().map(|p| u32::from_le_bytes(*p) as usize).collect();
    let mut sums = vec![[0i64; 3]; cell_count];
    let mut counts = vec![0i64; cell_count];
    for (i, &a) in assignment.iter().enumerate() {
        let p = skia_px(s.px[i]);
        sums[a][0] += p[0] as i64;
        sums[a][1] += p[1] as i64;
        sums[a][2] += p[2] as i64;
        counts[a] += 1;
    }
    let colors: Vec<[u8; 3]> = sums
        .iter()
        .zip(&counts)
        .map(|(s, &n)| if n > 0 { [(s[0] / n) as u8, (s[1] / n) as u8, (s[2] / n) as u8] } else { [0; 3] })
        .collect();
    let draw_edges = v.bool("draw_edges");
    let edge_color = v.color("edge_color");
    let edge_dist = ((v.f32("edge_thickness").ceil()) as i32).max(1) as usize;
    par_rows(w, h, |y, row| {
        for (x, out) in row.iter_mut().enumerate() {
            let idx = y * w + x;
            let mine = assignment[idx];
            if draw_edges {
                let mut edge = false;
                for d in 1..=edge_dist {
                    if (x + d < w && assignment[idx + d] != mine) || (y + d < h && assignment[idx + d * w] != mine) {
                        edge = true;
                        break;
                    }
                }
                if edge {
                    *out = edge_color;
                    continue;
                }
            }
            let c = colors[mine];
            *out = [c[0], c[1], c[2], s.px[idx][3]];
        }
    })
}

// ---------------------------------------------------------------------------------------------------------------------
// Watercolor border

fn watercolor_border(source: &RgbaImage, v: &Values) -> RgbaImage {
    let border = v.int("border_size").clamp(10, 300);
    let roughness = v.f32("edge_roughness").clamp(0.0, 100.0) / 100.0;
    let bleed = v.f32("bleed_amount").clamp(0.0, 100.0) / 100.0;
    let opacity = v.f32("opacity").clamp(10.0, 100.0) / 100.0;
    let bleed_px = (border as f32 * bleed * 0.5) as i32;
    let s = Src::new(source);
    let (sw, sh) = (s.w as i32, s.h as i32);
    let (nw, nh) = (sw + border * 2, sh + border * 2);
    let wash = v.color("wash_color");
    let (wr, wg, wb) = (wash[0] as f32 / 255.0, wash[1] as f32 / 255.0, wash[2] as f32 / 255.0);
    par_rows(nw as usize, nh as usize, |y, row| {
        let y = y as i32;
        for (x, out) in row.iter_mut().enumerate() {
            let x = x as i32;
            let (src_x, src_y) = (x - border, y - border);
            let dist_l = (border - x + bleed_px) as f32;
            let dist_t = (border - y + bleed_px) as f32;
            let dist_r = (x - (border + sw - 1 - bleed_px)) as f32;
            let dist_b = (y - (border + sh - 1 - bleed_px)) as f32;
            let max_dist = dist_l.max(dist_t).max(dist_r.max(dist_b));
            if max_dist <= 0.0 {
                *out = px_at(&s, src_x as usize, src_y as usize);
                continue;
            }
            let cross = (max_dist / (border + bleed_px) as f32).clamp(0.0, 1.0);
            let (fx, fy) = (x as f32, y as f32);
            let noise = fractal_noise(fx * 0.015, fy * 0.015, 4, 2.0, 0.55, 37);
            let t = (cross + roughness * (noise * 2.0 - 1.0) * 0.35).clamp(0.0, 1.0);
            let mut wash_alpha = smooth_step(0.0, 0.7, t) * opacity;
            let paper = fractal_noise(fx * 0.04, fy * 0.04, 3, 2.0, 0.4, 99);
            wash_alpha *= 0.85 + paper * 0.3;
            wash_alpha = wash_alpha.clamp(0.0, 1.0);
            let inside = src_x >= 0 && src_x < sw && src_y >= 0 && src_y < sh;
            *out = if wash_alpha >= 0.999 {
                let shade = paper * 0.12 - 0.06;
                [to_byte((wr + shade) * 255.0), to_byte((wg + shade) * 255.0), to_byte((wb + shade) * 255.0), 255]
            } else if inside {
                let c = px_at(&s, src_x as usize, src_y as usize);
                let src_alpha = c[3] as f32 / 255.0 * (1.0 - wash_alpha);
                let shade = paper * 0.10 - 0.05;
                let r = lerp(c[0] as f32 / 255.0, wr + shade, wash_alpha);
                let g = lerp(c[1] as f32 / 255.0, wg + shade, wash_alpha);
                let b = lerp(c[2] as f32 / 255.0, wb + shade, wash_alpha);
                [to_byte(r * 255.0), to_byte(g * 255.0), to_byte(b * 255.0), to_byte((src_alpha + wash_alpha) * 255.0)]
            } else {
                let shade = paper * 0.12 - 0.06;
                [to_byte((wr + shade) * 255.0), to_byte((wg + shade) * 255.0), to_byte((wb + shade) * 255.0), to_byte(wash_alpha * 255.0)]
            };
        }
    })
}
