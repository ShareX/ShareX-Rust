//! Filters effects (`Core/ImageEffects/Filters`), files OldCameraFlashBurn to SnowfallDepthFog (and Remove background,
//! a Manipulations effect whose file is in Filters).

use super::helpers::*;
use super::skia::*;
use super::{effect, params, EffectCategory::*, EffectDefinition, Param, Values};
use image::RgbaImage;

mod remove_background;

pub(super) fn definitions() -> Vec<EffectDefinition> {
    vec![
        effect(
            "remove_background",
            "Remove background",
            "Removes border-connected background colors and turns them transparent.",
            "app/scissors",
            Manipulations,
            params![
                Param::slider("sensitivity", "Sensitivity (%)", 0.0, 100.0, 60.0),
                Param::slider("center_protection", "Center protection (%)", 0.0, 100.0, 65.0),
                Param::slider("edge_feather", "Edge feather (px)", 0.0, 24.0, 4.0).ticks(0.5, false).format("{0:0.#}"),
            ],
            remove_background::remove_background,
        ),
        effect(
            "old_camera_flash_burn",
            "Old camera flash burn",
            "Simulates an old camera flash burn with warm glow and edge burn effects.",
            "image-effect/flashlight",
            Filters,
            params![
                Param::slider("flash_strength", "Flash strength", 0.0, 100.0, 70.0),
                Param::slider("flash_radius", "Flash radius", 20.0, 100.0, 68.0),
                Param::slider("edge_burn", "Edge burn", 0.0, 100.0, 45.0),
                Param::slider("warmth", "Warmth", 0.0, 100.0, 35.0),
                Param::slider("grain", "Grain", 0.0, 100.0, 20.0),
                Param::slider("center_x", "Center X", 0.0, 100.0, 50.0),
                Param::slider("center_y", "Center Y", 0.0, 100.0, 50.0),
            ],
            old_camera_flash_burn,
        ),
        effect(
            "ornate_scroll_border",
            "Ornate scroll border",
            "Adds an elegant Victorian-style ornate border with decorative corner scrollwork and double-line detailing.",
            "image-effect/scroll",
            Filters,
            params![
                Param::int_number("border_size", "Border size", 10, 200, 48),
                Param::color("frame_color", "Frame color", [245, 240, 220, 255]),
                Param::color("ornament_color", "Ornament color", [160, 130, 60, 255]),
                Param::slider("line_thickness", "Line thickness", 0.5, 6.0, 2.0),
                Param::toggle("fill_background", "Fill background", true),
                Param::toggle("shadow", "Shadow", true),
            ],
            ornate_scroll_border,
        ),
        effect(
            "palette_map",
            "Palette map",
            "Reduces the image to a limited color palette by quantization.",
            "app/swatches",
            Filters,
            params![Param::int_slider("levels", "Color levels", 2, 32, 6)],
            palette_map,
        ),
        effect(
            "paper_stencil_mask",
            "Paper stencil mask",
            "Applies a paper stencil mask effect with adjustable threshold and edge strength.",
            "app/stamp",
            Filters,
            params![
                Param::slider("threshold", "Threshold", 0.0, 255.0, 140.0),
                Param::slider("feather_radius", "Feather radius", 0.0, 200.0, 8.0),
                Param::slider("edge_strength", "Edge strength", 0.0, 100.0, 70.0),
                Param::slider("background_dim", "Background dim", 0.0, 100.0, 35.0),
                Param::toggle("invert_mask", "Invert mask", false),
                Param::color("stencil_color", "Stencil color", [0, 0, 0, 220]),
            ],
            paper_stencil_mask,
        ),
        effect(
            "pencil_sketch",
            "Pencil sketch",
            "Converts the image to a pencil sketch style drawing.",
            "app/edit",
            Filters,
            params![
                Param::int_slider("blur_radius", "Blur radius", 1, 24, 8),
                Param::slider("edge_strength", "Edge strength", 0.0, 160.0, 65.0),
                Param::slider("pencil_darkness", "Pencil darkness", 0.0, 100.0, 70.0),
                Param::slider("paper_brightness", "Paper brightness", 40.0, 130.0, 100.0),
            ],
            pencil_sketch,
        ),
        effect(
            "perlin_noise",
            "Perlin noise",
            "Generates a Perlin noise pattern and blends it with the image.",
            "image-effect/waves",
            Filters,
            params![
                Param::slider("scale", "Scale", 1.0, 500.0, 64.0).ticks(1.0, false),
                Param::int_slider("octaves", "Octaves", 1, 8, 4),
                Param::slider("persistence", "Persistence", 0.0, 1.0, 0.5).ticks(0.01, false).format("{0:0.00}"),
                Param::slider("strength", "Strength", 0.0, 100.0, 50.0).ticks(1.0, false),
                Param::toggle("monochrome", "Monochrome", true),
            ],
            perlin_noise,
        ),
        effect(
            "pixel_sorting",
            "Pixel sorting",
            "Sorts pixels along rows or columns based on brightness or hue thresholds.",
            "image-effect/sort-descending",
            Filters,
            params![
                Param::choice("direction", "Direction", &["Horizontal", "Vertical"], 1),
                Param::choice("metric", "Metric", &["Brightness", "Hue"], 0),
                Param::slider("threshold_low", "Threshold low", 0.0, 100.0, 12.0),
                Param::slider("threshold_high", "Threshold high", 0.0, 100.0, 85.0),
                Param::int_slider("min_span_length", "Min span length", 2, 256, 8),
                Param::int_slider("max_span_length", "Max span length", 2, 512, 120),
                Param::slider("sort_probability", "Sort probability", 0.0, 100.0, 85.0),
            ],
            pixel_sorting,
        ),
        effect(
            "plasma_energy_arcs",
            "Plasma energy arcs",
            "Generates plasma-like energy arcs overlaid on the image.",
            "app/zap",
            Filters,
            params![
                Param::slider("energy", "Energy", 0.0, 100.0, 65.0),
                Param::slider("arc_density", "Arc density", 0.0, 100.0, 46.0),
                Param::slider("glow", "Glow", 0.0, 100.0, 70.0),
                Param::slider("turbulence", "Turbulence", 0.0, 100.0, 52.0),
                Param::slider("thickness", "Thickness", 0.0, 100.0, 38.0),
            ],
            plasma_energy_arcs,
        ),
        effect(
            "pointillism",
            "Pointillism",
            "Renders the image as a pointillist painting with colored dots.",
            "image-effect/circle-dot",
            Filters,
            params![
                Param::int_slider("dot_size", "Dot size", 2, 24, 7),
                Param::slider("density", "Density", 10.0, 100.0, 72.0),
                Param::slider("jitter", "Jitter", 0.0, 100.0, 65.0),
                Param::slider("color_boost", "Color boost", 0.0, 100.0, 20.0),
                Param::slider("background_mix", "Background mix", 0.0, 100.0, 20.0),
            ],
            pointillism,
        ),
        effect(
            "polaroid_frame",
            "Polaroid frame",
            "Wraps the image in a Polaroid-style instant photo frame.",
            "app/camera",
            Filters,
            params![
                Param::int_slider("border_size", "Border size", 5, 100, 30),
                Param::int_slider("bottom_size", "Bottom size", 20, 200, 80),
                Param::slider("rotation", "Rotation", -30.0, 30.0, 0.0),
                Param::color("frame_color", "Frame color", [250, 249, 245, 255]),
                Param::text("caption", "Caption", ""),
                Param::int_slider("shadow_size", "Shadow size", 0, 60, 15),
            ],
            polaroid_frame,
        ),
        effect(
            "pop_art_grid",
            "Pop art grid",
            "Creates an Andy Warhol-style 2\u{d7}2 pop art grid with color variations.",
            "app/split",
            Filters,
            params![
                Param::color("color1", "Color 1", [255, 50, 50, 255]),
                Param::color("color2", "Color 2", [50, 200, 50, 255]),
                Param::color("color3", "Color 3", [50, 50, 255, 255]),
                Param::color("color4", "Color 4", [255, 200, 50, 255]),
                Param::slider("strength", "Color strength", 0.0, 100.0, 60.0),
            ],
            pop_art_grid,
        ),
        effect(
            "rgb_split",
            "RGB split",
            "Splits and offsets the red, green, and blue color channels.",
            "image-effect/rgb-split",
            Filters,
            params![
                Param::int_slider("offset_red_x", "Offset red X", -100, 100, -5),
                Param::int_slider("offset_red_y", "Offset red Y", -100, 100, 0),
                Param::int_slider("offset_green_x", "Offset green X", -100, 100, 0),
                Param::int_slider("offset_green_y", "Offset green Y", -100, 100, 0),
                Param::int_slider("offset_blue_x", "Offset blue X", -100, 100, 5),
                Param::int_slider("offset_blue_y", "Offset blue Y", -100, 100, 0),
            ],
            rgb_split,
        ),
        effect(
            "rainbow_border",
            "Rainbow border",
            "Adds a vivid rainbow gradient border that cycles through the full color spectrum.",
            "image-effect/rainbow",
            Filters,
            params![
                Param::int_number("border_size", "Border size", 2, 300, 24),
                Param::slider("saturation", "Saturation", 0.0, 100.0, 100.0),
                Param::slider("brightness", "Brightness", 0.0, 100.0, 95.0),
                Param::slider("hue_offset", "Hue offset", 0.0, 360.0, 0.0),
                Param::slider("glow_strength", "Glow", 0.0, 100.0, 40.0),
                Param::toggle("inner_line", "Inner line", true),
            ],
            rainbow_border,
        ),
        effect(
            "rainy_window",
            "Rainy window",
            "Simulates looking through a rain-streaked window with distortion and mist.",
            "image-effect/cloud-rain",
            Filters,
            params![
                Param::slider("distortion", "Distortion", 0.0, 30.0, 8.0),
                Param::slider("streak_density", "Streak density", 0.0, 100.0, 45.0),
                Param::slider("mist_amount", "Mist amount", 0.0, 100.0, 25.0),
                Param::slider("droplet_amount", "Droplet amount", 0.0, 100.0, 35.0),
            ],
            rainy_window,
        ),
        effect(
            "reflection",
            "Reflection",
            "Adds a reflection to the bottom of the image.",
            "image-effect/flip-vertical",
            Filters,
            params![
                Param::int_slider("percentage", "Percentage", 1, 100, 20).ticks(1.0, false).format("{0:0}%"),
                Param::int_slider("max_alpha", "Max Alpha", 0, 255, 255).ticks(1.0, false),
                Param::int_slider("min_alpha", "Min Alpha", 0, 255, 0).ticks(1.0, false),
                Param::int_slider("offset", "Offset", 0, 100, 0).ticks(1.0, false),
                Param::toggle("skew", "Skew", false),
                Param::int_slider("skew_size", "Skew Size", 1, 100, 25).ticks(1.0, false),
            ],
            reflection,
        ),
        effect(
            "retro_sunset",
            "Retro sunset",
            "Overlays retro 80s-style sunset gradient bands.",
            "image-effect/sunset",
            Filters,
            params![Param::slider("strength", "Strength", 0.0, 100.0, 50.0), Param::toggle("horizontal_lines", "Horizontal lines", true)],
            retro_sunset,
        ),
        effect(
            "riso_print",
            "Riso print",
            "Simulates a risograph print with halftone dots and ink colors.",
            "app/printer",
            Filters,
            params![
                Param::slider("ink_strength", "Ink strength", 0.0, 100.0, 70.0),
                Param::slider("paper_fade", "Paper fade", 0.0, 100.0, 25.0),
                Param::slider("offset", "Offset", -200.0, 200.0, 3.0),
                Param::slider("dot_scale", "Dot scale", 0.0, 100.0, 18.0),
                Param::slider("ink_noise", "Ink noise", 0.0, 100.0, 35.0),
                Param::color("ink_color_a", "Ink color A", [220, 70, 70, 255]),
                Param::color("ink_color_b", "Ink color B", [70, 200, 210, 255]),
            ],
            riso_print,
        ),
        effect(
            "rope_border",
            "Rope border",
            "Adds a twisted rope/cord border with braided fiber detail and shading.",
            "app/link",
            Filters,
            params![
                Param::int_number("border_size", "Border size", 12, 200, 40),
                Param::color("rope_color", "Rope color", [180, 145, 90, 255]),
                Param::color("bg_color", "Background color", [60, 45, 30, 255]),
                Param::slider("twist_density", "Twist density", 10.0, 100.0, 50.0),
                Param::slider("fiber_detail", "Fiber detail", 0.0, 100.0, 55.0),
            ],
            rope_border,
        ),
        effect(
            "rust_corrosion",
            "Rust / corrosion",
            "Simulates rust and corrosion effects with pitting and streaks.",
            "app/clear-all",
            Filters,
            params![
                Param::slider("corrosion", "Corrosion", 0.0, 100.0, 58.0),
                Param::slider("pitting", "Pitting", 0.0, 100.0, 44.0),
                Param::slider("streaks", "Streaks", 0.0, 100.0, 36.0),
                Param::slider("dirt", "Dirt", 0.0, 100.0, 26.0),
                Param::slider("edge_wear", "Edge wear", 0.0, 100.0, 52.0),
            ],
            rust_corrosion,
        ),
        effect(
            "shadow",
            "Shadow",
            "Adds a drop shadow to the image.",
            "image-effect/cloud-moon",
            Filters,
            params![
                Param::slider("opacity", "Opacity", 0.0, 100.0, 80.0).ticks(1.0, false).format("{0:0}%"),
                Param::int_slider("size", "Size", 0, 100, 20).ticks(1.0, false),
                Param::int_number("offset_x", "Offset X", -1000, 1000, 5),
                Param::int_number("offset_y", "Offset Y", -1000, 1000, 5),
                Param::color("color", "Color", [0, 0, 0, 255]),
                Param::toggle("auto_resize", "Auto resize", true),
            ],
            shadow,
        ),
        effect(
            "slice",
            "Slice",
            "Slices the image.",
            "image-effect/slice",
            Filters,
            params![
                Param::int_slider("min_height", "Min Height", 1, 100, 10).ticks(1.0, false),
                Param::int_slider("max_height", "Max Height", 1, 200, 100).ticks(1.0, false),
                Param::int_slider("min_shift", "Min Shift", 0, 100, 0).ticks(1.0, false),
                Param::int_slider("max_shift", "Max Shift", 0, 100, 10).ticks(1.0, false),
            ],
            slice,
        ),
        effect(
            "smoke_overlay",
            "Smoke overlay",
            "Adds a soft procedural smoke overlay to the image.",
            "image-effect/fog",
            Filters,
            params![
                Param::slider("density", "Density", 0.0, 100.0, 42.0),
                Param::slider("scale", "Scale", 0.0, 100.0, 68.0),
                Param::slider("drift", "Drift", -100.0, 100.0, 18.0),
                Param::slider("softness", "Softness", 0.0, 100.0, 55.0),
                Param::slider("contrast", "Contrast", 0.0, 100.0, 48.0),
            ],
            smoke_overlay,
        ),
        effect(
            "snowfall_depth_fog",
            "Snowfall + depth fog",
            "Simulates snowfall with depth-based fog.",
            "image-effect/cloud-snow",
            Filters,
            params![
                Param::slider("snow_amount", "Snow amount", 0.0, 100.0, 55.0),
                Param::slider("flake_size", "Flake size", 1.0, 14.0, 5.0),
                Param::slider("wind", "Wind", -100.0, 100.0, 20.0),
                Param::slider("fog_amount", "Fog amount", 0.0, 100.0, 40.0),
                Param::slider("fog_height", "Fog height", 10.0, 100.0, 65.0),
            ],
            snowfall_depth_fog,
        ),
        effect(
            "pixelate",
            "Pixelate",
            "Pixelates the image.",
            "app/split",
            Filters,
            params![Param::int_slider("size", "Size", 1, 200, 10)],
            pixelate,
        ),
        effect(
            "radial_rainbow",
            "Radial rainbow",
            "Applies a rainbow hue shift based on angle from center.",
            "image-effect/rainbow",
            Filters,
            params![Param::slider("strength", "Strength", 0.0, 100.0, 50.0), Param::int_slider("rotations", "Rotations", 1, 5, 1)],
            radial_rainbow,
        ),
        effect(
            "scanline",
            "Scanlines",
            "Adds retro CRT-style horizontal scanlines.",
            "app/scan-line",
            Filters,
            params![Param::int_slider("spacing", "Line spacing", 2, 20, 4), Param::slider("opacity", "Opacity", 0.0, 100.0, 50.0)],
            scanline,
        ),
        effect("smooth", "Smooth", "Applies a smoothing effect.", "image-effect/waves", Filters, params![], |s, _| {
            convolve_3x3(s, &[1.0 / 9.0; 9], 1.0, 0.0, false)
        }),
        effect(
            "outline",
            "Outline",
            "Applies an outline effect.",
            "image-effect/square-dashed",
            Filters,
            params![
                Param::int_slider("size", "Size", 1, 50, 3).ticks(1.0, false),
                Param::int_slider("padding", "Padding", 0, 100, 0).ticks(1.0, false),
                Param::toggle("outline_only", "Outline only", false),
                Param::color("color", "Color", [0, 0, 0, 255]),
            ],
            outline,
        ),
        effect(
            "sharpen",
            "Sharpen",
            "Sharpens the image.",
            "app/crosshair",
            Filters,
            params![Param::int_slider("strength", "Strength", 0, 100, 50)],
            |s, v| {
                let strength = v.int("strength");
                if strength <= 0 {
                    return s.clone();
                }
                let k = (strength as f32 / 100.0).clamp(0.0, 1.0);
                let (center, edge) = (1.0 + 4.0 * k, -k);
                convolve_3x3(s, &[0.0, edge, 0.0, edge, center, edge, 0.0, edge, 0.0], 1.0, 0.0, true)
            },
        ),
    ]
}

fn outline(source: &RgbaImage, v: &Values) -> RgbaImage {
    let size = v.int("size");
    let padding = v.int("padding").max(0);
    if size <= 0 {
        return source.clone();
    }
    let color = v.color("color");
    let expand = (size + padding) as u32;
    let (w, h) = (source.width() + expand * 2, source.height() + expand * 2);
    let mut canvas = tiny_skia::Pixmap::new(w, h).expect("non-empty size");
    // SKImageFilter.CreateDilate draws the dilated source, which reaches past the bitmap: dilate on the padded image.
    let padded = crop_rect_signed(source, -(expand as i32), -(expand as i32), w, h);
    let tinted = map_pixels(&dilate(&padded, expand, expand), |c| blend_color_filter_px(c, color, Blend::SrcIn));
    draw_layer(&mut canvas, &to_pixmap(&tinted), 0, 0, Blend::SrcOver, 1.0);
    if padding > 0 {
        let gap = dilate(&padded, padding as u32, padding as u32);
        draw_layer(&mut canvas, &to_pixmap(&gap), 0, 0, Blend::DstOut, 1.0);
    }
    let src = to_pixmap(source);
    let mode = if v.bool("outline_only") { Blend::DstOut } else { Blend::SrcOver };
    draw_layer(&mut canvas, &src, expand as i32, expand as i32, mode, 1.0);
    from_pixmap(&canvas)
}

// ---------------------------------------------------------------------------------------------------------------------
// `ProceduralEffectHelper` noise and pixel access

/// `ProceduralEffectHelper.Hash01`: an FNV-style hash of a cell, in 0..=1.
fn hash01(x: i32, y: i32, seed: i32) -> f32 {
    let mut h: u32 = 2_166_136_261;
    h = (h ^ x as u32).wrapping_mul(16_777_619);
    h = (h ^ y as u32).wrapping_mul(16_777_619);
    h = (h ^ seed as u32).wrapping_mul(16_777_619);
    h ^= h >> 13;
    h = h.wrapping_mul(1_274_126_177);
    h ^= h >> 16;
    (h & 0x00FF_FFFF) as f32 / 16_777_215.0
}

fn fade(t: f32) -> f32 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

/// `ProceduralEffectHelper.ValueNoise`.
fn value_noise(x: f32, y: f32, seed: i32) -> f32 {
    let x0 = x.floor() as i32;
    let y0 = y.floor() as i32;
    let (x1, y1) = (x0.wrapping_add(1), y0.wrapping_add(1));
    let tx = fade(x - x0 as f32);
    let ty = fade(y - y0 as f32);
    let v00 = hash01(x0, y0, seed);
    let v10 = hash01(x1, y0, seed);
    let v01 = hash01(x0, y1, seed);
    let v11 = hash01(x1, y1, seed);
    lerp(lerp(v00, v10, tx), lerp(v01, v11, tx), ty)
}

/// `ProceduralEffectHelper.FractalNoise`.
fn fractal_noise(x: f32, y: f32, octaves: i32, lacunarity: f32, gain: f32, seed: i32) -> f32 {
    let (mut value, mut amplitude, mut frequency, mut normalization) = (0.0f32, 1.0f32, 1.0f32, 0.0f32);
    for i in 0..octaves {
        value += value_noise(x * frequency, y * frequency, seed.wrapping_add(i.wrapping_mul(1619))) * amplitude;
        normalization += amplitude;
        frequency *= lacunarity;
        amplitude *= gain;
    }
    if normalization > 0.0 { value / normalization } else { 0.0 }
}

/// `AnalogEffectHelper.Luminance`.
fn luminance(c: Px) -> f32 {
    0.2126 * c[0] as f32 + 0.7152 * c[1] as f32 + 0.0722 * c[2] as f32
}

/// The source as `SKBitmap.Pixels` gives it: straight colors, black under zero alpha.
fn pixels(src: &RgbaImage) -> Vec<Px> {
    Src::new(src).px.iter().map(|&c| skia_px(c)).collect()
}

/// A `Parallel.For` over the rows of an output of the source's size, `f` given each source pixel as `Pixels` has it.
fn per_pixel(src: &RgbaImage, f: impl Fn(usize, usize, Px) -> Px + Sync) -> RgbaImage {
    let s = Src::new(src);
    par_rows(s.w, s.h, |y, row| {
        for (x, d) in row.iter_mut().enumerate() {
            *d = f(x, y, skia_px(s.px[y * s.w + x]));
        }
    })
}

// ---------------------------------------------------------------------------------------------------------------------

fn old_camera_flash_burn(source: &RgbaImage, v: &Values) -> RgbaImage {
    let flash_strength = v.f32("flash_strength").clamp(0.0, 100.0) / 100.0;
    let flash_radius = v.f32("flash_radius").clamp(20.0, 100.0) / 100.0;
    let edge_burn = v.f32("edge_burn").clamp(0.0, 100.0) / 100.0;
    let warmth = v.f32("warmth").clamp(0.0, 100.0);
    let grain = v.f32("grain").clamp(0.0, 100.0) / 100.0;
    if flash_strength <= 0.0001 && edge_burn <= 0.0001 && grain <= 0.0001 {
        return source.clone();
    }
    let right = (source.width() as i32 - 1).max(1) as f32;
    let bottom = (source.height() as i32 - 1).max(1) as f32;
    let cx = (v.f32("center_x").clamp(0.0, 100.0) / 100.0) * right;
    let cy = (v.f32("center_y").clamp(0.0, 100.0) / 100.0) * bottom;
    let inv_width = 1.0 / right;
    let inv_height = 1.0 / bottom;
    let sigma = 0.06 + flash_radius * 0.38;
    let sigma_inv = 1.0 / (2.0 * sigma * sigma).max(0.0001);
    per_pixel(source, |x, y, src| {
        let (mut r, mut g, mut b, a) = (src[0] as f32, src[1] as f32, src[2] as f32, src[3] as f32);
        let (xf, yf) = (x as f32, y as f32);
        let dx = (xf - cx) * inv_width;
        let dy = (yf - cy) * inv_height;
        let dist = (dx * dx + dy * dy).sqrt();
        let flash = flash_strength * (-(dist * dist) * sigma_inv).exp();
        if flash > 0.0001 {
            let shoulder = flash.powf(0.72);
            let warm_g = 242.0 + warmth * 0.10;
            let warm_b = 218.0 - warmth * 0.08;
            r = lerp(r, 255.0, shoulder);
            g = lerp(g, warm_g, shoulder * 0.94);
            b = lerp(b, warm_b, shoulder * 0.82);
        }
        if edge_burn > 0.0001 {
            let burn_ring = smooth_step(0.54, 1.05, dist);
            if burn_ring > 0.0001 {
                let na = hash01((xf * 0.12) as i32, (yf * 0.12) as i32, 611);
                let nb = hash01((xf * 0.032) as i32, (yf * 0.032) as i32, 1201);
                let burn = burn_ring * edge_burn * (0.68 + 0.32 * (na * 0.6 + nb * 0.4));
                let burn_r = 220.0 + warmth * 0.22;
                let burn_g = 98.0 + warmth * 0.18;
                let burn_b = 36.0 + warmth * 0.12;
                r = lerp(r, burn_r, burn * 0.44);
                g = lerp(g, burn_g, burn * 0.38);
                b = lerp(b, burn_b, burn * 0.30);
                let dark = burn * 0.45;
                r *= 1.0 - dark * 0.60;
                g *= 1.0 - dark * 0.68;
                b *= 1.0 - dark * 0.78;
            }
        }
        if grain > 0.0001 {
            let noise = (hash01(x as i32, y as i32, 1703) * 2.0 - 1.0) * grain * 18.0;
            r += noise * 1.05;
            g += noise;
            b += noise * 0.9;
        }
        [to_byte(r), to_byte(g), to_byte(b), to_byte(a)]
    })
}

fn palette_map(source: &RgbaImage, v: &Values) -> RgbaImage {
    let levels = v.int("levels").clamp(2, 32);
    let step = 255.0 / (levels - 1) as f32;
    let quantize = |value: u8| -> u8 {
        let index = (round_half_even(value as f32 / step) as i32).clamp(0, levels - 1);
        ((index as f32 * step) as i32).clamp(0, 255) as u8
    };
    per_pixel(source, |_, _, c| [quantize(c[0]), quantize(c[1]), quantize(c[2]), c[3]])
}

fn pixelate(source: &RgbaImage, v: &Values) -> RgbaImage {
    let size = v.int("size");
    if size <= 1 {
        return source.clone();
    }
    let (w, h) = (source.width(), source.height());
    let sw = (w / size as u32).max(1);
    let sh = (h / size as u32).max(1);
    // Both draws sample the nearest pixel (SkiaSharp's default sampling), so pixelation is two nearest resamples.
    let s = Src::new(source);
    let mut small = Vec::with_capacity((sw * sh) as usize);
    for y in 0..sh as usize {
        for x in 0..sw as usize {
            small.push(s.at(nearest(x, sw, w), nearest(y, sh, h)));
        }
    }
    par_rows(w as usize, h as usize, |y, row| {
        let sy = nearest(y, h, sh);
        for (x, d) in row.iter_mut().enumerate() {
            *d = small[sy * sw as usize + nearest(x, w, sw)];
        }
    })
}

/// The source index a nearest-pixel resample of `src_len` pixels onto `dst_len` reads for destination pixel `i`: the
/// pixel under the destination pixel's center, mapped back, nudged down a hair as Skia's fixed-point mapper does, so
/// a center that lands exactly between two pixels takes the lower one (measured against SkiaSharp).
fn nearest(i: usize, dst_len: u32, src_len: u32) -> usize {
    let num = (2 * i as u64 + 1) * src_len as u64;
    let den = 2 * dst_len as u64;
    let mut p = num / den;
    if num % den == 0 && p > 0 {
        p -= 1;
    }
    (p as usize).min(src_len as usize - 1)
}

fn radial_rainbow(source: &RgbaImage, v: &Values) -> RgbaImage {
    let s = (v.f32("strength") / 100.0).clamp(0.0, 1.0);
    if s <= 0.0 {
        return source.clone();
    }
    let (cx, cy) = (source.width() as f32 / 2.0, source.height() as f32 / 2.0);
    let rots = v.int("rotations").max(1) as f32;
    let pi = std::f32::consts::PI;
    per_pixel(source, |x, y, c| {
        let angle = (y as f32 - cy).atan2(x as f32 - cx);
        let hue_shift = ((angle + pi) / (2.0 * pi)) * 360.0 * rots;
        let (hue, sat, lum) = to_hsl(c);
        let mut new_hue = (hue + hue_shift * s) % 360.0;
        if new_hue < 0.0 {
            new_hue += 360.0;
        }
        from_hsl(new_hue, sat, lum, c[3])
    })
}

fn scanline(source: &RgbaImage, v: &Values) -> RgbaImage {
    let alpha = (v.f32("opacity") / 100.0).clamp(0.0, 1.0);
    if alpha <= 0.0 {
        return source.clone();
    }
    let line = [0, 0, 0, (255.0 * alpha) as u8];
    let step = v.int("spacing").max(2) as usize;
    let s = Src::new(source);
    par_rows(s.w, s.h, |y, row| {
        let src = &s.px[y * s.w..(y + 1) * s.w];
        for (d, c) in row.iter_mut().zip(src) {
            *d = if y % step == 0 { blend_px(Blend::SrcOver, line, *c) } else { *c };
        }
    })
}

fn paper_stencil_mask(source: &RgbaImage, v: &Values) -> RgbaImage {
    const SEED: i32 = 1337;
    let threshold01 = v.f32("threshold").clamp(0.0, 255.0) / 255.0;
    let feather_px = v.f32("feather_radius").clamp(0.0, 200.0);
    let feather = feather_px.clamp(0.0, 30.0) / 30.0;
    let feather_range = 0.02 + 0.13 * feather;
    let edge_strength01 = v.f32("edge_strength").clamp(0.0, 100.0) / 100.0;
    let background_dim = v.f32("background_dim");
    if edge_strength01 <= 0.0 && background_dim <= 0.0 {
        return source.clone();
    }
    let dim_factor = clamp01(1.0 - background_dim.clamp(0.0, 100.0) / 100.0);
    let stencil = v.color("stencil_color");
    let stencil_mix_cap = (stencil[3] as f32 / 255.0) * edge_strength01;
    let (sr, sg, sb) = (stencil[0] as f32 / 255.0, stencil[1] as f32 / 255.0, stencil[2] as f32 / 255.0);
    let invert = v.bool("invert_mask");
    per_pixel(source, |x, y, src| {
        let lum01 = (0.2126 * src[0] as f32 + 0.7152 * src[1] as f32 + 0.0722 * src[2] as f32) / 255.0;
        let jitter = (hash01(x as i32, y as i32, SEED ^ 0xCAFE) * 2.0 - 1.0) * 0.003;
        let t0 = threshold01 - feather_range + jitter;
        let t1 = threshold01 + feather_range + jitter;
        let mut mask_alpha = smooth_step(t0, t1, lum01);
        if invert {
            mask_alpha = 1.0 - mask_alpha;
        }
        let mix = clamp01(mask_alpha * stencil_mix_cap);
        let out_r = lerp((src[0] as f32 / 255.0) * dim_factor, sr, mix);
        let out_g = lerp((src[1] as f32 / 255.0) * dim_factor, sg, mix);
        let out_b = lerp((src[2] as f32 / 255.0) * dim_factor, sb, mix);
        [to_byte(out_r * 255.0), to_byte(out_g * 255.0), to_byte(out_b * 255.0), src[3]]
    })
}

fn pencil_sketch(source: &RgbaImage, v: &Values) -> RgbaImage {
    let (w, h) = (source.width() as usize, source.height() as usize);
    let blur_radius = v.int("blur_radius").clamp(1, 24) as usize;
    let edge_strength = v.f32("edge_strength").clamp(0.0, 160.0) / 100.0;
    let darkness = v.f32("pencil_darkness").clamp(0.0, 100.0) / 100.0;
    let paper = v.f32("paper_brightness").clamp(40.0, 130.0) / 100.0;
    let src = pixels(source);
    let gray: Vec<f32> = src.iter().map(|c| (0.2126 * c[0] as f32 + 0.7152 * c[1] as f32 + 0.0722 * c[2] as f32) / 255.0).collect();
    let inverse: Vec<f32> = gray.iter().map(|g| 1.0 - g).collect();
    let blurred_inverse = box_blur_clamped(&inverse, w, h, blur_radius);
    let edges = sobel(&gray, w, h);
    par_rows(w, h, |y, row| {
        for (x, d) in row.iter_mut().enumerate() {
            let i = y * w + x;
            let dodge = gray[i] / (1.0 - blurred_inverse[i]).max(0.03);
            let sketch = dodge.clamp(0.0, 1.0);
            let edge_darken = edges[i] * edge_strength * 0.85;
            let mut value = (sketch - edge_darken).clamp(0.0, 1.0);
            let gamma = 1.0 + darkness * 1.75;
            value = value.powf(gamma);
            value = lerp(value, 1.0, (paper - 1.0).clamp(0.0, 0.6));
            let g = to_byte(value * 255.0);
            *d = [g, g, g, src[i][3]];
        }
    })
}

/// `PencilSketchImageEffect.BoxBlur`: a running-sum box blur of `2 radius + 1`, edges clamped, rows then columns.
fn box_blur_clamped(source: &[f32], w: usize, h: usize, radius: usize) -> Vec<f32> {
    let r = radius as i64;
    let window = (radius * 2 + 1) as f32;
    let (right, bottom) = (w as i64 - 1, h as i64 - 1);
    let mut horizontal = vec![0f32; source.len()];
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
    let band = h.div_ceil(threads).max(1);
    std::thread::scope(|s| {
        for (bi, chunk) in horizontal.chunks_mut(band * w).enumerate() {
            s.spawn(move || {
                for (ri, out) in chunk.chunks_mut(w).enumerate() {
                    let row = &source[(bi * band + ri) * w..][..w];
                    let mut acc = 0f32;
                    for k in -r..=r {
                        acc += row[k.clamp(0, right) as usize];
                    }
                    for x in 0..w as i64 {
                        out[x as usize] = acc / window;
                        let remove = (x - r).clamp(0, right) as usize;
                        let add = (x + r + 1).clamp(0, right) as usize;
                        acc += row[add] - row[remove];
                    }
                }
            });
        }
    });
    let mut vertical = vec![0f32; source.len()];
    // Columns are independent: compute them in bands of columns, each written through its own transposed buffer.
    let col_band = w.div_ceil(threads).max(1);
    let horizontal = &horizontal;
    let cols: Vec<Vec<f32>> = std::thread::scope(|s| {
        let handles: Vec<_> = (0..w.div_ceil(col_band))
            .map(|bi| {
                s.spawn(move || {
                    let x0 = bi * col_band;
                    let x1 = (x0 + col_band).min(w);
                    let mut out = vec![0f32; (x1 - x0) * h];
                    for x in x0..x1 {
                        let col = &mut out[(x - x0) * h..][..h];
                        let mut acc = 0f32;
                        for k in -r..=r {
                            acc += horizontal[k.clamp(0, bottom) as usize * w + x];
                        }
                        for y in 0..h as i64 {
                            col[y as usize] = acc / window;
                            let remove = (y - r).clamp(0, bottom) as usize;
                            let add = (y + r + 1).clamp(0, bottom) as usize;
                            acc += horizontal[add * w + x] - horizontal[remove * w + x];
                        }
                    }
                    out
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().expect("blur thread")).collect()
    });
    for (bi, out) in cols.iter().enumerate() {
        let x0 = bi * col_band;
        for (ci, col) in out.chunks(h).enumerate() {
            for (y, v) in col.iter().enumerate() {
                vertical[y * w + x0 + ci] = *v;
            }
        }
    }
    vertical
}

/// `PencilSketchImageEffect.Sobel`: the gradient magnitude / 4, edges clamped, in 0..1.
fn sobel(gray: &[f32], w: usize, h: usize) -> Vec<f32> {
    let mut edges = vec![0f32; gray.len()];
    for y in 0..h {
        let y0 = y.saturating_sub(1);
        let y2 = (y + 1).min(h - 1);
        for x in 0..w {
            let x0 = x.saturating_sub(1);
            let x2 = (x + 1).min(w - 1);
            let g = |xx: usize, yy: usize| gray[yy * w + xx];
            let (tl, tc, tr) = (g(x0, y0), g(x, y0), g(x2, y0));
            let (ml, mr) = (g(x0, y), g(x2, y));
            let (bl, bc, br) = (g(x0, y2), g(x, y2), g(x2, y2));
            let gx = (-tl + tr) + (-2.0 * ml + 2.0 * mr) + (-bl + br);
            let gy = (-tl - 2.0 * tc - tr) + (bl + 2.0 * bc + br);
            edges[y * w + x] = ((gx * gx + gy * gy).sqrt() / 4.0).clamp(0.0, 1.0);
        }
    }
    edges
}

/// Ken Perlin's permutation table (`PerlinNoiseImageEffect.Perm`).
const PERM: [u8; 256] = [
    151, 160, 137, 91, 90, 15, 131, 13, 201, 95, 96, 53, 194, 233, 7, 225, 140, 36, 103, 30, 69, 142, 8, 99, 37, 240, 21, 10,
    23, 190, 6, 148, 247, 120, 234, 75, 0, 26, 197, 62, 94, 252, 219, 203, 117, 35, 11, 32, 57, 177, 33, 88, 237, 149, 56, 87,
    174, 20, 125, 136, 171, 168, 68, 175, 74, 165, 71, 134, 139, 48, 27, 166, 77, 146, 158, 231, 83, 111, 229, 122, 60, 211,
    133, 230, 220, 105, 92, 41, 55, 46, 245, 40, 244, 102, 143, 54, 65, 25, 63, 161, 1, 216, 80, 73, 209, 76, 132, 187, 208,
    89, 18, 169, 200, 196, 135, 130, 116, 188, 159, 86, 164, 100, 109, 198, 173, 186, 3, 64, 52, 217, 226, 250, 124, 123, 5,
    202, 38, 147, 118, 126, 255, 82, 85, 212, 207, 206, 59, 227, 47, 16, 58, 17, 182, 189, 28, 42, 223, 183, 170, 213, 119,
    248, 152, 2, 44, 154, 163, 70, 221, 153, 101, 155, 167, 43, 172, 9, 129, 22, 39, 253, 19, 98, 108, 110, 79, 113, 224, 232,
    178, 185, 112, 104, 218, 246, 97, 228, 251, 34, 242, 193, 238, 210, 144, 12, 191, 179, 162, 241, 81, 51, 145, 235, 249,
    14, 239, 107, 49, 192, 214, 31, 181, 199, 106, 157, 184, 84, 204, 176, 115, 121, 50, 45, 127, 4, 150, 254, 138, 236, 205,
    93, 222, 114, 67, 29, 24, 72, 243, 141, 128, 195, 78, 66, 215, 61, 156, 180,
];

fn perlin(x: f32, y: f32) -> f32 {
    let xi = (x.floor() as i32 & 255) as usize;
    let yi = (y.floor() as i32 & 255) as usize;
    let xf = x - x.floor();
    let yf = y - y.floor();
    let u = fade(xf);
    let v = fade(yf);
    let p = |i: usize| PERM[i & 255] as usize;
    let aa = p(p(xi) + yi);
    let ab = p(p(xi) + yi + 1);
    let ba = p(p((xi + 1) & 255) + yi);
    let bb = p(p((xi + 1) & 255) + yi + 1);
    let grad = |hash: usize, x: f32, y: f32| match hash & 3 {
        0 => x + y,
        1 => -x + y,
        2 => x - y,
        _ => -x - y,
    };
    let g00 = grad(aa, xf, yf);
    let g10 = grad(ba, xf - 1.0, yf);
    let g01 = grad(ab, xf, yf - 1.0);
    let g11 = grad(bb, xf - 1.0, yf - 1.0);
    lerp(lerp(g00, g10, u), lerp(g01, g11, u), v)
}

fn fractal_perlin(x: f32, y: f32, octaves: i32, persistence: f32, seed: i32) -> f32 {
    let (mut value, mut amplitude, mut frequency, mut max_amplitude) = (0.0f32, 1.0f32, 1.0f32, 0.0f32);
    for i in 0..octaves {
        let ox = seed as f32 * 137.3 + i as f32 * 47.7;
        let oy = seed as f32 * 251.1 + i as f32 * 89.3;
        value += perlin(x * frequency + ox, y * frequency + oy) * amplitude;
        max_amplitude += amplitude;
        frequency *= 2.0;
        amplitude *= persistence;
    }
    if max_amplitude > 0.0 { value / max_amplitude } else { 0.0 }
}

fn perlin_noise(source: &RgbaImage, v: &Values) -> RgbaImage {
    let strength = v.f32("strength").clamp(0.0, 100.0) / 100.0;
    if strength <= 0.0 {
        return source.clone();
    }
    let scale = v.f32("scale").max(1.0);
    let octaves = v.int("octaves").clamp(1, 8);
    let persistence = v.f32("persistence").clamp(0.0, 1.0);
    let monochrome = v.bool("monochrome");
    let inv_scale = 1.0 / scale;
    per_pixel(source, |x, y, src| {
        let (fx, fy) = (x as f32 * inv_scale, y as f32 * inv_scale);
        let n = |seed| (fractal_perlin(fx, fy, octaves, persistence, seed) + 1.0) * 0.5;
        let (nr, ng, nb) = if monochrome {
            let n = n(0);
            (n, n, n)
        } else {
            (n(0), n(1), n(2))
        };
        let r = lerp(src[0] as f32 / 255.0, nr, strength);
        let g = lerp(src[1] as f32 / 255.0, ng, strength);
        let b = lerp(src[2] as f32 / 255.0, nb, strength);
        [to_byte(r * 255.0), to_byte(g * 255.0), to_byte(b * 255.0), src[3]]
    })
}

fn pixel_sorting(source: &RgbaImage, v: &Values) -> RgbaImage {
    const SEED: i32 = 3110;
    let (w, h) = (source.width() as usize, source.height() as usize);
    let mut low = v.f32("threshold_low").clamp(0.0, 100.0) / 100.0;
    let mut high = v.f32("threshold_high").clamp(0.0, 100.0) / 100.0;
    if high < low {
        std::mem::swap(&mut low, &mut high);
    }
    let min_span = v.int("min_span_length").clamp(2, 256) as usize;
    let max_span = v.int("max_span_length").clamp(min_span as i32, 512) as usize;
    let probability = v.f32("sort_probability").clamp(0.0, 100.0) / 100.0;
    let hue = v.choice("metric") == 1;
    let horizontal = v.choice("direction") == 0;
    let metric = move |c: Px| if hue { pixel_hue(c) } else { (0.2126 * c[0] as f32 + 0.7152 * c[1] as f32 + 0.0722 * c[2] as f32) / 255.0 };
    let px = pixels(source);
    // Rows (or columns) are sorted independently, so each is a line of its own: sort the lines in parallel.
    let (lines, len) = if horizontal { (h, w) } else { (w, h) };
    let line_of = |i: usize| -> Vec<Px> { (0..len).map(|j| if horizontal { px[i * w + j] } else { px[j * w + i] }).collect() };
    let sort_line = |i: usize| -> Vec<Px> {
        let mut line = line_of(i);
        let out_of_range = |c: Px| {
            let m = metric(c);
            m < low || m > high
        };
        let mut p = 0;
        while p < len {
            if out_of_range(line[p]) {
                p += 1;
                continue;
            }
            let start = p;
            p += 1;
            while p < len && !out_of_range(line[p]) {
                p += 1;
            }
            if p - start < min_span {
                continue;
            }
            let mut cursor = start;
            while cursor < p {
                let length = (p - cursor).min(max_span);
                if length < min_span {
                    break;
                }
                let selector = if horizontal { hash01(cursor as i32, i as i32, SEED ^ 1187) } else { hash01(i as i32, cursor as i32, SEED ^ 7723) };
                if selector <= probability {
                    let mut segment: Vec<(f32, Px)> = line[cursor..cursor + length].iter().map(|&c| (metric(c), c)).collect();
                    dotnet_sort(&mut segment, |a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
                    for (d, s) in line[cursor..cursor + length].iter_mut().zip(&segment) {
                        *d = s.1;
                    }
                }
                cursor += length;
            }
        }
        line
    };
    let sorted: Vec<Vec<Px>> = parallel_map(lines, sort_line);
    let mut out = vec![TRANSPARENT; w * h];
    for (i, line) in sorted.iter().enumerate() {
        for (j, c) in line.iter().enumerate() {
            if horizontal {
                out[i * w + j] = *c;
            } else {
                out[j * w + i] = *c;
            }
        }
    }
    from_pixels(w as u32, h as u32, out)
}

/// `PixelSortingImageEffect.ComputeHue`: the hue in 0..1.
fn pixel_hue(c: Px) -> f32 {
    let (r, g, b) = (c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0);
    let max = r.max(g.max(b));
    let min = r.min(g.min(b));
    let delta = max - min;
    if delta <= 0.0001 {
        return 0.0;
    }
    let mut hue = if max == r {
        ((g - b) / delta) % 6.0
    } else if max == g {
        (b - r) / delta + 2.0
    } else {
        (r - g) / delta + 4.0
    };
    hue /= 6.0;
    if hue < 0.0 {
        hue += 1.0;
    }
    hue
}

/// `f(0..n)` computed over the CPU cores, in order.
fn parallel_map<T: Send>(n: usize, f: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let threads = std::thread::available_parallelism().map_or(1, |t| t.get()).min(n.max(1));
    if threads <= 1 {
        return (0..n).map(f).collect();
    }
    let per = n.div_ceil(threads);
    let f = &f;
    std::thread::scope(|s| {
        let handles: Vec<_> = (0..threads).map(|t| s.spawn(move || (t * per..((t + 1) * per).min(n)).map(f).collect::<Vec<T>>())).collect();
        handles.into_iter().flat_map(|h| h.join().expect("worker thread")).collect()
    })
}

/// .NET's `Array.Sort(T[], Comparison<T>)` (`ArraySortHelper<T>.IntrospectiveSort`): unstable, so equal keys end up
/// in the same order as the C# editor leaves them only with the same algorithm.
fn dotnet_sort<T: Copy>(keys: &mut [T], cmp: impl Fn(&T, &T) -> std::cmp::Ordering + Copy) {
    if keys.len() > 1 {
        let depth = 2 * ((keys.len() as u32).ilog2() as i32 + 1);
        intro_sort(keys, depth, cmp);
    }
}

fn intro_sort<T: Copy>(keys: &mut [T], mut depth_limit: i32, cmp: impl Fn(&T, &T) -> std::cmp::Ordering + Copy) {
    use std::cmp::Ordering::*;
    let mut size = keys.len();
    let swap_if_greater = |k: &mut [T], i: usize, j: usize| {
        if cmp(&k[i], &k[j]) == Greater {
            k.swap(i, j);
        }
    };
    while size > 1 {
        let k = &mut keys[..size];
        if size <= 16 {
            if size == 2 {
                swap_if_greater(k, 0, 1);
                return;
            }
            if size == 3 {
                swap_if_greater(k, 0, 1);
                swap_if_greater(k, 0, 2);
                swap_if_greater(k, 1, 2);
                return;
            }
            for i in 0..size - 1 {
                let t = k[i + 1];
                let mut j = i as isize;
                while j >= 0 && cmp(&t, &k[j as usize]) == Less {
                    k[j as usize + 1] = k[j as usize];
                    j -= 1;
                }
                k[(j + 1) as usize] = t;
            }
            return;
        }
        if depth_limit == 0 {
            heap_sort(k, cmp);
            return;
        }
        depth_limit -= 1;
        // PickPivotAndPartition
        let hi = size - 1;
        let middle = hi >> 1;
        swap_if_greater(k, 0, middle);
        swap_if_greater(k, 0, hi);
        swap_if_greater(k, middle, hi);
        let pivot = k[middle];
        k.swap(middle, hi - 1);
        let (mut left, mut right) = (0usize, hi - 1);
        while left < right {
            left += 1;
            while cmp(&k[left], &pivot) == Less {
                left += 1;
            }
            right -= 1;
            while cmp(&pivot, &k[right]) == Less {
                right -= 1;
            }
            if left >= right {
                break;
            }
            k.swap(left, right);
        }
        if left != hi - 1 {
            k.swap(left, hi - 1);
        }
        intro_sort(&mut k[left + 1..], depth_limit, cmp);
        size = left;
    }
}

fn heap_sort<T: Copy>(keys: &mut [T], cmp: impl Fn(&T, &T) -> std::cmp::Ordering + Copy) {
    let n = keys.len();
    let down_heap = |k: &mut [T], mut i: usize, n: usize| {
        let d = k[i - 1];
        while i <= n >> 1 {
            let mut child = 2 * i;
            if child < n && cmp(&k[child - 1], &k[child]) == std::cmp::Ordering::Less {
                child += 1;
            }
            if cmp(&d, &k[child - 1]) != std::cmp::Ordering::Less {
                break;
            }
            k[i - 1] = k[child - 1];
            i = child;
        }
        k[i - 1] = d;
    };
    for i in (1..=n >> 1).rev() {
        down_heap(keys, i, n);
    }
    for i in (2..=n).rev() {
        keys.swap(0, i - 1);
        down_heap(keys, 1, i - 1);
    }
}

fn luminance01(c: Px) -> f32 {
    (0.2126 * c[0] as f32 + 0.7152 * c[1] as f32 + 0.0722 * c[2] as f32) / 255.0
}

fn plasma_energy_arcs(source: &RgbaImage, v: &Values) -> RgbaImage {
    let energy = v.f32("energy").clamp(0.0, 100.0) / 100.0;
    let arc_density = v.f32("arc_density").clamp(0.0, 100.0) / 100.0;
    let glow = v.f32("glow").clamp(0.0, 100.0) / 100.0;
    let turbulence = v.f32("turbulence").clamp(0.0, 100.0) / 100.0;
    let thickness = v.f32("thickness").clamp(0.0, 100.0) / 100.0;
    if energy <= 0.0001 {
        return source.clone();
    }
    let (w, h) = (source.width() as usize, source.height() as usize);
    let inv_width = 1.0 / (w as i32 - 1).max(1) as f32;
    let inv_height = 1.0 / (h as i32 - 1).max(1) as f32;
    let px = pixels(source);
    let line_width = 0.020 + (1.0 - thickness) * 0.10;
    let density_freq = 16.0 + arc_density * 18.0;
    let turbulence_freq = 2.0 + turbulence * 6.0;
    let screen = |s: f32, o: f32| 1.0 - (1.0 - s) * (1.0 - clamp01(o));
    par_rows(w, h, |y, row| {
        let vv = y as f32 * inv_height;
        for (x, d) in row.iter_mut().enumerate() {
            let src = px[y * w + x];
            let (sr, sg, sb) = (src[0] as f32 / 255.0, src[1] as f32 / 255.0, src[2] as f32 / 255.0);
            let u = x as f32 * inv_width;
            let field_a = (u * density_freq + ((vv * turbulence_freq * 2.4) + 0.7).sin() * (1.8 + turbulence * 4.5) + 0.8).sin();
            let field_b = (vv * (density_freq * 0.92) - ((u * turbulence_freq * 1.6) - 1.1).sin() * (1.4 + turbulence * 4.2) - 1.3).cos();
            let field_c = ((u + vv) * (10.0 + arc_density * 12.0) + 2.1).sin();
            let core_field = field_a * 0.46 + field_b * 0.34 + field_c * 0.20;
            let branch_field = field_a * 0.28 - field_b * 0.44 + field_c * 0.28;
            let core = 1.0 - smooth_step(line_width, line_width + 0.08, core_field.abs());
            let branch = 1.0 - smooth_step(line_width * 0.70, line_width * 0.70 + 0.09, branch_field.abs());
            let mut arc = core.max(branch * 0.72);
            // SampleEdge
            let (l, r) = (x.saturating_sub(1), (x + 1).min(w - 1));
            let (t, b) = (y.saturating_sub(1), (y + 1).min(h - 1));
            let edge = clamp01(
                ((luminance01(px[y * w + r]) - luminance01(px[y * w + l])).abs() + (luminance01(px[b * w + x]) - luminance01(px[t * w + x])).abs()) * 1.1,
            );
            arc *= 0.72 + edge * 0.28;
            let glow_mask = arc.max(0.0).powf(0.34) * glow;
            let core_mask = arc * energy;
            let out_r = lerp(screen(sr, core_mask * 0.20 + glow_mask * 0.10), 1.0, core_mask * 0.18);
            let out_g = lerp(screen(sg, core_mask * 0.70 + glow_mask * 0.26), 1.0, core_mask * 0.22);
            let out_b = lerp(screen(sb, core_mask * 1.00 + glow_mask * 0.34), 1.0, core_mask * 0.28);
            *d = [to_byte(out_r * 255.0), to_byte(out_g * 255.0), to_byte(out_b * 255.0), src[3]];
        }
    })
}

fn pointillism(source: &RgbaImage, v: &Values) -> RgbaImage {
    const SEED: i32 = 2026;
    let dot_size = v.int("dot_size").clamp(2, 24);
    let density = v.f32("density").clamp(10.0, 100.0) / 100.0;
    let jitter = v.f32("jitter").clamp(0.0, 100.0) / 100.0;
    let boost = v.f32("color_boost").clamp(0.0, 100.0) / 100.0;
    let background_mix = v.f32("background_mix").clamp(0.0, 100.0) / 100.0;
    let (w, h) = (source.width(), source.height());
    let s = Src::new(source);
    let mut canvas = tiny_skia::Pixmap::new(w, h).expect("non-empty size");
    if background_mix > 0.0 {
        draw_layer(&mut canvas, &to_pixmap(source), 0, 0, Blend::SrcOver, to_byte(background_mix * 255.0) as f32 / 255.0);
    }
    let step = dot_size.max(2);
    let jitter_amount = jitter * step as f32 * 0.6;
    let boost_saturation = |c: Px| -> Px {
        let (r, g, b) = (c[0] as f32, c[1] as f32, c[2] as f32);
        let gray = (r + g + b) / 3.0;
        let factor = 1.0 + boost;
        [to_byte(gray + (r - gray) * factor), to_byte(gray + (g - gray) * factor), to_byte(gray + (b - gray) * factor), c[3]]
    };
    for gy in (0..h as i32).step_by(step as usize) {
        for gx in (0..w as i32).step_by(step as usize) {
            let (cell_x, cell_y) = (gx / step, gy / step);
            if hash01(cell_x, cell_y, SEED) > density {
                continue;
            }
            let jx = (hash01(cell_x, cell_y, SEED ^ 111) * 2.0 - 1.0) * jitter_amount;
            let jy = (hash01(cell_x, cell_y, SEED ^ 257) * 2.0 - 1.0) * jitter_amount;
            let cx = (gx as f32 + step as f32 * 0.5 + jx).clamp(0.0, w as f32 - 1.0);
            let cy = (gy as f32 + step as f32 * 0.5 + jy).clamp(0.0, h as f32 - 1.0);
            let mut sample = bilinear_skia(&s, cx, cy);
            if boost > 0.0 {
                sample = boost_saturation(sample);
            }
            let radius_jitter = 0.6 + hash01(cell_x, cell_y, SEED ^ 509) * 0.9;
            let radius = (dot_size as f32 * 0.36 * radius_jitter).max(1.0);
            fill_circle(&mut canvas, cx, cy, radius, &paint(sample));
        }
    }
    from_pixmap(&canvas)
}

/// `ProceduralEffectHelper.BilinearSample` over the pixels as `SKBitmap.Pixels` gives them (no color under zero alpha).
fn bilinear_skia(s: &Src, x: f32, y: f32) -> Px {
    let right = (s.w - 1) as f32;
    let bottom = (s.h - 1) as f32;
    let x = x.clamp(0.0, right);
    let y = y.clamp(0.0, bottom);
    let x0 = x.floor() as usize;
    let y0 = y.floor() as usize;
    let x1 = if x0 < s.w - 1 { x0 + 1 } else { s.w - 1 };
    let y1 = if y0 < s.h - 1 { y0 + 1 } else { s.h - 1 };
    let (tx, ty) = (x - x0 as f32, y - y0 as f32);
    let (c00, c10, c01, c11) = (skia_px(s.at(x0, y0)), skia_px(s.at(x1, y0)), skia_px(s.at(x0, y1)), skia_px(s.at(x1, y1)));
    std::array::from_fn(|i| {
        let top = lerp(c00[i] as f32, c10[i] as f32, tx);
        let bot = lerp(c01[i] as f32, c11[i] as f32, tx);
        to_byte(lerp(top, bot, ty))
    })
}

/// `SKCanvas.DrawCircle(cx, cy, r, paint)` filled.
fn fill_circle(canvas: &mut tiny_skia::Pixmap, cx: f32, cy: f32, r: f32, paint: &tiny_skia::Paint) {
    if let Some(path) = tiny_skia::PathBuilder::from_circle(cx, cy, r) {
        canvas.fill_path(&path, paint, tiny_skia::FillRule::Winding, tiny_skia::Transform::identity(), None);
    }
}

/// Fills `path` (under `transform`) with an antialiased solid `color` through `SKMaskFilter.CreateBlur(Normal, sigma)`:
/// the coverage mask is blurred, then the color is drawn through it, source over.
fn fill_blurred(canvas: &mut tiny_skia::Pixmap, path: &tiny_skia::Path, transform: tiny_skia::Transform, sigma: f32, color: Px) {
    let (w, h) = (canvas.width(), canvas.height());
    let mut mask = tiny_skia::Pixmap::new(w, h).expect("non-empty size");
    mask.fill_path(path, &paint([255, 255, 255, 255]), tiny_skia::FillRule::Winding, transform, None);
    let mut cov: Vec<u8> = mask.pixels().iter().map(|p| p.alpha()).collect();
    blur_alpha(&mut cov, w as usize, h as usize, sigma, sigma);
    let mut layer = tiny_skia::Pixmap::new(w, h).expect("non-empty size");
    for (d, &c) in layer.pixels_mut().iter_mut().zip(&cov) {
        let a = ((color[3] as u32 * c as u32 + 127) / 255) as u8;
        let pm = |v: u8| ((v as u32 * a as u32 + 127) / 255) as u8;
        *d = tiny_skia::PremultipliedColorU8::from_rgba(pm(color[0]), pm(color[1]), pm(color[2]), a).unwrap_or(tiny_skia::PremultipliedColorU8::TRANSPARENT);
    }
    draw_layer(canvas, &layer, 0, 0, Blend::SrcOver, 1.0);
}

fn rect_path(x: f32, y: f32, w: f32, h: f32) -> Option<tiny_skia::Path> {
    tiny_skia::Rect::from_xywh(x, y, w, h).map(tiny_skia::PathBuilder::from_rect)
}

/// `SKCanvas.DrawRect` stroked with an antialiased `width` line of `color` and miter joins: Skia draws it as the
/// frame between the rectangle grown and shrunk by half the width (`SkScan::AntiFrameRect`), filled here the same way
/// (tiny-skia's stroker left the outer corner pixels out).
fn stroke_rect(canvas: &mut tiny_skia::Pixmap, x: f32, y: f32, w: f32, h: f32, width: f32, color: Px, transform: tiny_skia::Transform) {
    let r = width / 2.0;
    let mut pb = tiny_skia::PathBuilder::new();
    if let Some(outer) = tiny_skia::Rect::from_xywh(x - r, y - r, w + width, h + width) {
        pb.push_rect(outer);
    }
    if let Some(inner) = tiny_skia::Rect::from_xywh(x + r, y + r, w - width, h - width) {
        pb.push_rect(inner);
    }
    if let Some(path) = pb.finish() {
        canvas.fill_path(&path, &paint(color), tiny_skia::FillRule::EvenOdd, transform, None);
    }
}

/// `SKCanvas.DrawBitmap(bitmap, x, y)` under `transform`: the default (nearest) sampling, no antialiasing.
fn draw_bitmap(canvas: &mut tiny_skia::Pixmap, src: &tiny_skia::Pixmap, x: f32, y: f32, transform: tiny_skia::Transform) {
    let paint = tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Nearest, ..Default::default() };
    canvas.draw_pixmap(0, 0, src.as_ref(), &paint, transform.pre_translate(x, y), None);
}

fn polaroid_frame(source: &RgbaImage, v: &Values) -> RgbaImage {
    let border = v.int("border_size").clamp(5, 100);
    let bottom = v.int("bottom_size").clamp(20, 200);
    let shadow_size = v.int("shadow_size").clamp(0, 60);
    let rotation = v.f32("rotation").clamp(-30.0, 30.0);
    let (sw, sh) = (source.width() as i32, source.height() as i32);
    let polaroid_width = sw + border * 2;
    let polaroid_height = sh + border + bottom;
    let radians = rotation.abs() * std::f32::consts::PI / 180.0;
    let (cos, sin) = (radians.cos(), radians.sin());
    let rotated_width = (polaroid_width as f32 * cos + polaroid_height as f32 * sin).ceil() as i32;
    let rotated_height = (polaroid_width as f32 * sin + polaroid_height as f32 * cos).ceil() as i32;
    let canvas_width = rotated_width.max(polaroid_width) + shadow_size * 2 + 20;
    let canvas_height = rotated_height.max(polaroid_height) + shadow_size * 2 + 20;
    let mut canvas = tiny_skia::Pixmap::new(canvas_width as u32, canvas_height as u32).expect("non-empty size");
    let (cx, cy) = (canvas_width as f32 / 2.0, canvas_height as f32 / 2.0);
    let (pw, ph) = (polaroid_width as f32, polaroid_height as f32);
    let t = tiny_skia::Transform::from_translate(cx, cy).pre_rotate(rotation).pre_translate(-pw / 2.0, -ph / 2.0);
    if shadow_size > 0 {
        if let Some(path) = rect_path(0.0, 0.0, pw, ph) {
            fill_blurred(&mut canvas, &path, t, shadow_size as f32 / 2.0, [0, 0, 0, 50]);
        }
    }
    if let Some(path) = rect_path(0.0, 0.0, pw, ph) {
        canvas.fill_path(&path, &paint(v.color("frame_color")), tiny_skia::FillRule::Winding, t, None);
    }
    stroke_rect(&mut canvas, 0.0, 0.0, pw, ph, 1.0, [200, 198, 190, 255], t);
    draw_bitmap(&mut canvas, &to_pixmap(source), border as f32, border as f32, t);
    stroke_rect(&mut canvas, border as f32, border as f32, sw as f32, sh as f32, 1.0, [180, 175, 165, 100], t);
    let caption = v.text("caption");
    if !caption.trim().is_empty() {
        let font_size = (bottom as f32 * 0.3).max(12.0);
        let text = text_path(caption, "Segoe Script", font_size, false, false);
        let text_x = pw / 2.0 - measure_text(caption, "Segoe Script", font_size, false, false) / 2.0;
        let text_y = (sh + border) as f32 + bottom as f32 / 2.0 + font_size / 3.0;
        if let Some(path) = &text.path {
            canvas.fill_path(path, &paint([60, 55, 50, 255]), tiny_skia::FillRule::Winding, t.pre_translate(text_x, text_y - text.baseline), None);
        }
    }
    from_pixmap(&canvas)
}

fn pop_art_grid(source: &RgbaImage, v: &Values) -> RgbaImage {
    let (w, h) = (source.width(), source.height());
    let (half_w, half_h) = (w / 2, h / 2);
    let s = (v.f32("strength") / 100.0).clamp(0.0, 1.0);
    let k = 0.33;
    let gray = color_matrix(source, &[k, k, k, 0.0, 0.0, k, k, k, 0.0, 0.0, k, k, k, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0]);
    let g = Src::new(&gray);
    let tint_alpha = (255.0 * s) as u8;
    let tints = [v.color("color1"), v.color("color2"), v.color("color3"), v.color("color4")];
    par_rows(w as usize, h as usize, |y, row| {
        let y = y as u32;
        let (top, y0, ch) = if y < half_h { (true, 0, half_h) } else { (false, half_h, h - half_h) };
        for (x, d) in row.iter_mut().enumerate() {
            let x = x as u32;
            let (left, x0, cw) = if x < half_w { (true, 0, half_w) } else { (false, half_w, w - half_w) };
            let cell = match (top, left) {
                (true, true) => 0,
                (true, false) => 1,
                (false, true) => 2,
                (false, false) => 3,
            };
            let sample = g.at(nearest((x - x0) as usize, cw, w), nearest((y - y0) as usize, ch, h));
            *d = blend_px(Blend::Modulate, with_alpha(tints[cell], tint_alpha), sample);
        }
    })
}

fn rgb_split(source: &RgbaImage, v: &Values) -> RgbaImage {
    let (w, h) = (source.width() as i32, source.height() as i32);
    let px = pixels(source);
    let off = |k: &str| v.int(k);
    let (rx, ry, gx, gy, bx, by) = (off("offset_red_x"), off("offset_red_y"), off("offset_green_x"), off("offset_green_y"), off("offset_blue_x"), off("offset_blue_y"));
    let at = |x: i32, y: i32, dx: i32, dy: i32| px[((y - dy).clamp(0, h - 1) * w + (x - dx).clamp(0, w - 1)) as usize];
    par_rows(w as usize, h as usize, |y, row| {
        let y = y as i32;
        for (x, d) in row.iter_mut().enumerate() {
            let x = x as i32;
            let (cr, cg, cb) = (at(x, y, rx, ry), at(x, y, gx, gy), at(x, y, bx, by));
            let red = (cr[0] as u32 * cr[3] as u32 / 255) as u8;
            let green = (cg[1] as u32 * cg[3] as u32 / 255) as u8;
            let blue = (cb[2] as u32 * cb[3] as u32 / 255) as u8;
            let alpha = ((cr[3] as u32 + cg[3] as u32 + cb[3] as u32) / 3) as u8;
            *d = [red, green, blue, alpha];
        }
    })
}

fn rainbow_border(source: &RgbaImage, v: &Values) -> RgbaImage {
    let border = v.int("border_size").clamp(2, 300);
    let sat = v.f32("saturation").clamp(0.0, 100.0);
    let brightness = v.f32("brightness").clamp(0.0, 100.0);
    let hue_off = v.f32("hue_offset") % 360.0;
    let glow = v.f32("glow_strength").clamp(0.0, 100.0) / 100.0;
    let (sw, sh) = (source.width() as i32, source.height() as i32);
    let (new_w, new_h) = (sw + border * 2, sh + border * 2);
    let perim_w = sw as f32 + border as f32 * 2.0;
    let perim_h = sh as f32 + border as f32 * 2.0;
    let total_perim = 2.0 * (perim_w + perim_h - 4.0);
    let frame = par_rows(new_w as usize, new_h as usize, |y, row| {
        let y = y as i32;
        let (top_band, bottom_band) = (y < border, y >= border + sh);
        for (x, d) in row.iter_mut().enumerate() {
            let x = x as i32;
            if !top_band && !bottom_band && x >= border && x < border + sw {
                continue;
            }
            // ComputePerimeterHue
            let clamp_x = (x as f32).clamp(0.0, (new_w - 1) as f32);
            let clamp_y = (y as f32).clamp(0.0, (new_h - 1) as f32);
            let dist_top = clamp_y;
            let dist_bottom = (new_h - 1) as f32 - clamp_y;
            let dist_left = clamp_x;
            let dist_right = (new_w - 1) as f32 - clamp_x;
            let min_dist = dist_top.min(dist_bottom).min(dist_left.min(dist_right));
            let along = if min_dist == dist_top {
                clamp_x
            } else if min_dist == dist_right {
                perim_w + clamp_y
            } else if min_dist == dist_bottom {
                perim_w + perim_h + ((new_w - 1) as f32 - clamp_x)
            } else {
                perim_w + perim_h + (new_w - 1) as f32 + ((new_h - 1) as f32 - clamp_y)
            };
            let hue = ((along / total_perim) * 360.0 + hue_off) % 360.0;
            // ComputeCrossRatio
            let cx = (x as f32).clamp(border as f32, (border + sw) as f32 - 1.0);
            let cy = (y as f32).clamp(border as f32, (border + sh) as f32 - 1.0);
            let dist_inner = ((x as f32 - cx) * (x as f32 - cx) + (y as f32 - cy) * (y as f32 - cy)).sqrt();
            let cross_ratio = (dist_inner / border as f32).clamp(0.0, 1.0);
            let scale = if glow > 0.0 { 1.0 - smooth_step(0.6, 1.0, cross_ratio) * glow * 0.5 } else { 1.0 };
            *d = from_hsv(hue, sat, brightness * scale, 255);
        }
    });
    let mut canvas = to_pixmap(&frame);
    draw_layer(&mut canvas, &to_pixmap(source), border, border, Blend::SrcOver, 1.0);
    if v.bool("inner_line") {
        let b = border as f32;
        stroke_rect(&mut canvas, b - 0.75, b - 0.75, sw as f32 + 1.5, sh as f32 + 1.5, 1.5, [255, 255, 255, 120], tiny_skia::Transform::identity());
    }
    from_pixmap(&canvas)
}

fn rainy_window(source: &RgbaImage, v: &Values) -> RgbaImage {
    const SEED: i32 = 8723;
    let distortion_px = v.f32("distortion").clamp(0.0, 30.0);
    let streak_density = v.f32("streak_density").clamp(0.0, 100.0) / 100.0;
    let mist = v.f32("mist_amount").clamp(0.0, 100.0) / 100.0;
    let droplets = v.f32("droplet_amount").clamp(0.0, 100.0) / 100.0;
    if distortion_px <= 0.0 && streak_density <= 0.0 && mist <= 0.0 && droplets <= 0.0 {
        return source.clone();
    }
    let s = Src::new(source);
    let droplet_cell_size = (30.0 - droplets * 22.0).max(8.0);
    let two_pi = std::f32::consts::PI * 2.0;
    let blend_c = |a: Px, b: Px, t: f32| -> Px {
        let t = clamp01(t);
        std::array::from_fn(|i| to_byte(lerp(a[i] as f32, b[i] as f32, t)))
    };
    par_rows(s.w, s.h, |y, row| {
        let yf = y as f32;
        let y_wave = yf * 0.09;
        for (x, d) in row.iter_mut().enumerate() {
            let xf = x as f32;
            let column_phase = hash01(x as i32 / 8, 3, SEED) * two_pi;
            let wave_a = (yf * 0.075 + column_phase).sin();
            let wave_b = (xf * 0.022 + yf * 0.15 + column_phase * 0.5).sin();
            let offset_x = distortion_px * (0.38 * wave_a + 0.18 * wave_b);
            let offset_y = distortion_px * 0.08 * (xf * 0.08 + column_phase * 1.3).sin();
            let (sx, sy) = (xf + offset_x, yf + offset_y);
            let mut base = bilinear_skia(&s, sx, sy);
            if mist > 0.0 {
                let b0 = bilinear_skia(&s, sx - 1.25, sy);
                let b1 = bilinear_skia(&s, sx + 1.25, sy);
                let b2 = bilinear_skia(&s, sx, sy - 1.25);
                let b3 = bilinear_skia(&s, sx, sy + 1.25);
                let blur: Px = std::array::from_fn(|i| ((b0[i] as u32 + b1[i] as u32 + b2[i] as u32 + b3[i] as u32) / 4) as u8);
                base = blend_c(base, blur, mist * 0.45);
            }
            let column_noise = hash01(x as i32 / 6, 11, SEED);
            let mut streak = 0.0;
            if column_noise > 1.0 - 0.72 * streak_density {
                let signal = (y_wave + column_noise * 18.0).sin();
                streak = signal.max(0.0).powf(3.0) * streak_density;
            }
            let mut droplet_mask = 0.0;
            let cell_x = (xf / droplet_cell_size) as i32;
            let cell_y = (yf / droplet_cell_size) as i32;
            let cell_noise = hash01(cell_x, cell_y, SEED ^ 0x2A31);
            if cell_noise > 0.93 - 0.55 * droplets {
                let cx = (cell_x as f32 + hash01(cell_x, cell_y, SEED ^ 193)) * droplet_cell_size;
                let cy = (cell_y as f32 + hash01(cell_x, cell_y, SEED ^ 431)) * droplet_cell_size;
                let radius = droplet_cell_size * (0.12 + 0.24 * hash01(cell_x, cell_y, SEED ^ 997));
                let (dx, dy) = (xf - cx, yf - cy);
                let radial = (dx * dx + dy * dy).sqrt() / radius.max(0.001);
                droplet_mask = 1.0 - smooth_step(0.2, 1.0, radial);
            }
            let lum = luminance01(base);
            let fog = [186, 196, 206, base[3]];
            let mist_color = blend_c(base, fog, mist * (0.2 + (1.0 - lum) * 0.8));
            let wet_shade = 1.0 - (0.08 * mist + 0.06 * streak);
            let highlight = droplet_mask * 0.50 + streak * 0.20;
            let r = mist_color[0] as f32 * wet_shade + highlight * 88.0;
            let g = mist_color[1] as f32 * wet_shade + highlight * 96.0;
            let b = mist_color[2] as f32 * wet_shade + highlight * 116.0;
            *d = [to_byte(r), to_byte(g), to_byte(b), mist_color[3]];
        }
    })
}

fn reflection(source: &RgbaImage, v: &Values) -> RgbaImage {
    let percentage = v.int("percentage");
    if percentage <= 0 {
        return source.clone();
    }
    let (sw, sh) = (source.width() as i32, source.height() as i32);
    let offset = v.int("offset");
    let (skew, skew_size) = (v.bool("skew"), v.int("skew_size"));
    let reflection_height = ((sh * percentage) as f32 / 100.0) as i32;
    let new_height = sh + offset + reflection_height;
    let mut new_width = sw;
    if skew && skew_size > 0 {
        new_width += (reflection_height as f32 * (skew_size as f32 / 100.0)) as i32;
    }
    let mut canvas = tiny_skia::Pixmap::new(new_width as u32, new_height as u32).expect("non-empty size");
    let src = to_pixmap(source);
    draw_layer(&mut canvas, &src, 0, 0, Blend::SrcOver, 1.0);
    if reflection_height <= 0 {
        // `new SKBitmap(width, 0)` has no pixels: nothing is drawn below the image.
        return from_pixmap(&canvas);
    }
    // The flipped bottom rows, faded by a vertical gradient drawn with DstIn.
    let mut reflected = tiny_skia::Pixmap::new(sw as u32, reflection_height as u32).expect("non-empty size");
    {
        let flipped = &mut reflected;
        let (rw, rh) = (sw as usize, reflection_height as usize);
        let data = src.pixels();
        for (y, row) in flipped.pixels_mut().chunks_mut(rw).enumerate().take(rh) {
            let sy = sh as usize - 1 - y;
            row.copy_from_slice(&data[sy * rw..(sy + 1) * rw]);
        }
    }
    let stops = vec![
        tiny_skia::GradientStop::new(0.0, color([255, 255, 255, v.int("max_alpha") as u8])),
        tiny_skia::GradientStop::new(1.0, color([255, 255, 255, v.int("min_alpha") as u8])),
    ];
    if let Some(shader) = tiny_skia::LinearGradient::new(
        tiny_skia::Point::from_xy(0.0, 0.0),
        tiny_skia::Point::from_xy(0.0, reflection_height as f32),
        stops,
        tiny_skia::SpreadMode::Pad,
        tiny_skia::Transform::identity(),
    ) {
        let paint = tiny_skia::Paint { shader, blend_mode: tiny_skia::BlendMode::DestinationIn, anti_alias: false, ..Default::default() };
        if let Some(rect) = tiny_skia::Rect::from_xywh(0.0, 0.0, sw as f32, reflection_height as f32) {
            reflected.fill_rect(rect, &paint, tiny_skia::Transform::identity(), None);
        }
    }
    let base = tiny_skia::Transform::from_translate(0.0, (sh + offset) as f32);
    if skew && skew_size > 0 {
        draw_bitmap(&mut canvas, &reflected, 0.0, 0.0, base.pre_concat(tiny_skia::Transform::from_skew(skew_size as f32 / 100.0, 0.0)));
    } else {
        draw_layer(&mut canvas, &reflected, 0, sh + offset, Blend::SrcOver, 1.0);
    }
    from_pixmap(&canvas)
}

/// `DrawLine(0, y, w, y)` with a 1-pixel, non-antialiased paint of `color`: row `y` drawn source over.
fn fill_row(canvas: &mut tiny_skia::Pixmap, y: u32, color: Px) {
    if let Some(rect) = tiny_skia::Rect::from_xywh(0.0, y as f32, canvas.width() as f32, 1.0) {
        let mut p = paint(color);
        p.anti_alias = false;
        canvas.fill_rect(rect, &p, tiny_skia::Transform::identity(), None);
    }
}

fn retro_sunset(source: &RgbaImage, v: &Values) -> RgbaImage {
    let alpha = (v.f32("strength") / 100.0).clamp(0.0, 1.0);
    if alpha <= 0.0 {
        return source.clone();
    }
    let h = source.height();
    let ga = (200.0 * alpha) as u8 as f32 / 255.0;
    let colors: [[f32; 3]; 4] = [[120.0, 0.0, 180.0], [220.0, 20.0, 80.0], [255.0, 100.0, 0.0], [255.0, 200.0, 0.0]];
    let positions = [0.0f32, 0.33, 0.66, 1.0];
    // The vertical gradient's premultiplied color for each row (sampled at the pixel center, stops interpolated
    // unpremultiplied as Skia does), drawn with SKBlendMode.Overlay. tiny-skia's own Overlay overflows in its
    // low-precision pipeline, so the blend is done here in float.
    let rows: Vec<[f32; 4]> = (0..h)
        .map(|y| {
            let t = ((y as f32 + 0.5) / h as f32).clamp(0.0, 1.0);
            let i = (1..4).find(|&i| t <= positions[i]).unwrap_or(3);
            let f = (t - positions[i - 1]) / (positions[i] - positions[i - 1]);
            let c: [f32; 3] = std::array::from_fn(|k| lerp(colors[i - 1][k], colors[i][k], f) / 255.0);
            [c[0] * ga, c[1] * ga, c[2] * ga, ga]
        })
        .collect();
    let blended = per_pixel(source, |_, y, d| {
        let s = rows[y];
        let da = d[3] as f32 / 255.0;
        let dc: [f32; 3] = std::array::from_fn(|k| d[k] as f32 / 255.0 * da);
        let sa = s[3];
        let out_a = sa + da - sa * da;
        if out_a <= 0.0 {
            return TRANSPARENT;
        }
        let ch = |k: usize| {
            let (sc, dcv) = (s[k], dc[k]);
            let base = sc * (1.0 - da) + dcv * (1.0 - sa);
            let v = if 2.0 * dcv <= da { base + 2.0 * sc * dcv } else { base + sa * da - 2.0 * (da - dcv) * (sa - sc) };
            v.clamp(0.0, out_a)
        };
        // Stored premultiplied, as Skia keeps it, then read back straight.
        let a8 = to_byte(out_a * 255.0);
        if a8 == 0 {
            return TRANSPARENT;
        }
        let pm: [u8; 3] = std::array::from_fn(|k| to_byte(ch(k) * 255.0).min(a8));
        let un = |p: u8| to_byte(p as f32 * 255.0 / a8 as f32);
        [un(pm[0]), un(pm[1]), un(pm[2]), a8]
    });
    let mut canvas = to_pixmap(&blended);
    if v.bool("horizontal_lines") {
        let line = [0, 0, 0, (60.0 * alpha) as u8];
        let spacing = (h as i32 / 80).max(3) as usize;
        for y in (0..h).step_by(spacing) {
            fill_row(&mut canvas, y, line);
        }
    }
    from_pixmap(&canvas)
}

fn riso_print(source: &RgbaImage, v: &Values) -> RgbaImage {
    const SEED: i32 = 2026;
    let ink_strength01 = v.f32("ink_strength").clamp(0.0, 100.0) / 100.0;
    if ink_strength01 <= 0.0 {
        return source.clone();
    }
    let paper_fade01 = v.f32("paper_fade").clamp(0.0, 100.0) / 100.0;
    let dot_scale01 = v.f32("dot_scale").clamp(0.0, 100.0) / 100.0;
    let ink_noise01 = v.f32("ink_noise").clamp(0.0, 100.0) / 100.0;
    let misreg_px = v.f32("offset").clamp(-200.0, 200.0) * 0.30;
    let cell = (round_half_even(4.0 + dot_scale01 * 20.0) as i32).clamp(3, 28);
    let (ink_a, ink_b) = (v.color("ink_color_a"), v.color("ink_color_b"));
    let a_weight = (ink_a[3] as f32 / 255.0) * ink_strength01;
    let b_weight = (ink_b[3] as f32 / 255.0) * ink_strength01;
    let paper_keep = clamp01(1.0 - paper_fade01 * 0.90);
    let unit = |c: Px| (c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0);
    let ((ar, ag, ab), (br, bg, bb)) = (unit(ink_a), unit(ink_b));
    let dot_mask = |x: i32, y: i32, coverage: f32, noise_seed: i32| -> f32 {
        let cx = (x / cell) * cell + cell / 2;
        let cy = (y / cell) * cell + cell / 2;
        let (dx, dy) = ((x - cx) as f32, (y - cy) as f32);
        let dist = (dx * dx + dy * dy).sqrt();
        let max_r = cell as f32 * 0.45;
        let mut r = max_r * coverage.max(0.0).sqrt();
        let jitter = (hash01(x, y, SEED ^ noise_seed) * 2.0 - 1.0) * ink_noise01;
        r *= 1.0 + 0.25 * jitter;
        let edge = 1.0 + 0.8 * ink_noise01;
        1.0 - smooth_step(r, r + edge, dist)
    };
    per_pixel(source, |x, y, src| {
        let (x, y) = (x as i32, y as i32);
        let lum01 = (0.2126 * src[0] as f32 + 0.7152 * src[1] as f32 + 0.0722 * src[2] as f32) / (255.0 * 1.0);
        let coverage = clamp01(1.0 - lum01);
        let dot_a = dot_mask(x, y, coverage, 0xA11);
        let x_b = round_half_even(x as f32 + misreg_px) as i32;
        let dot_b = dot_mask(x_b, y, coverage, 0xB22);
        let a = clamp01(dot_a * a_weight * paper_keep);
        let b = clamp01(dot_b * b_weight * paper_keep);
        let (mut r, mut g, mut bl) = (1.0f32, 1.0f32, 1.0f32);
        r = r * (1.0 - a) + ar * a;
        g = g * (1.0 - a) + ag * a;
        bl = bl * (1.0 - a) + ab * a;
        r = r * (1.0 - b) + br * b;
        g = g * (1.0 - b) + bg * b;
        bl = bl * (1.0 - b) + bb * b;
        if ink_noise01 > 0.001 {
            let n = hash01(x, y, SEED ^ 0x99) * 2.0 - 1.0;
            let grain = n * ink_noise01 * 0.06;
            r = (r + grain).max(0.0);
            g = (g + grain * 0.92).max(0.0);
            bl = (bl + grain * 1.06).max(0.0);
        }
        [to_byte(r * 255.0), to_byte(g * 255.0), to_byte(bl * 255.0), src[3]]
    })
}

fn rope_border(source: &RgbaImage, v: &Values) -> RgbaImage {
    const SEED: i32 = 8271;
    let border = v.int("border_size").clamp(12, 200);
    let twist_freq = v.f32("twist_density").clamp(10.0, 100.0) / 1000.0;
    let fiber = v.f32("fiber_detail").clamp(0.0, 100.0) / 100.0;
    let (sw, sh) = (source.width() as i32, source.height() as i32);
    let (new_w, new_h) = (sw + border * 2, sh + border * 2);
    let rope = v.color("rope_color");
    let bg = v.color("bg_color");
    let (r_r, r_g, r_b) = (rope[0] as f32 / 255.0, rope[1] as f32 / 255.0, rope[2] as f32 / 255.0);
    let rope_radius = border as f32 * 0.42;
    let pi = std::f32::consts::PI;
    let frame = par_rows(new_w as usize, new_h as usize, |y, row| {
        let y = y as i32;
        let (top_band, bottom_band) = (y < border, y >= border + sh);
        for (x, d) in row.iter_mut().enumerate() {
            let x = x as i32;
            let (left_band, right_band) = (x < border, x >= border + sw);
            if !top_band && !bottom_band && !left_band && !right_band {
                continue;
            }
            let center_cross = border as f32 * 0.5;
            let (along, across, board_seed) = if top_band {
                (x as f32, y as f32 - center_cross, SEED ^ 0x1A)
            } else if bottom_band {
                (( new_w - x) as f32, -(((y - (new_h - border)) as f32) - (border as f32 - center_cross)), SEED ^ 0x2B)
            } else if left_band {
                ((new_h - y) as f32, x as f32 - center_cross, SEED ^ 0x3C)
            } else {
                (y as f32, -(((x - (new_w - border)) as f32) - (border as f32 - center_cross)), SEED ^ 0x4D)
            };
            let (mut best_dist, mut best_shade) = (f32::MAX, 0.0f32);
            for s in 0..3 {
                let phase = s as f32 * (pi * 2.0 / 3.0);
                let offset = (along * twist_freq * pi * 2.0 + phase).sin() * rope_radius * 0.45;
                let dist = (across - offset).abs();
                let strand_radius = rope_radius * 0.38;
                if dist < strand_radius && dist < best_dist {
                    best_dist = dist;
                    let n = dist / strand_radius;
                    best_shade = 1.0 - n * n;
                }
            }
            *d = if best_dist < rope_radius * 0.38 {
                let fiber_noise =
                    if fiber > 0.0 { (hash01((along * 1.5) as i32, (across * 3.0) as i32, board_seed) * 2.0 - 1.0) * fiber * 0.18 } else { 0.0 };
                let twist_highlight = (along * twist_freq * pi * 2.0).cos() * 0.08;
                let shade = best_shade * 0.35 + twist_highlight + fiber_noise;
                [to_byte((r_r + shade) * 255.0), to_byte((r_g + shade * 0.8) * 255.0), to_byte((r_b + shade * 0.5) * 255.0), 255]
            } else {
                bg
            };
        }
    });
    let mut canvas = to_pixmap(&frame);
    draw_layer(&mut canvas, &to_pixmap(source), border, border, Blend::SrcOver, 1.0);
    from_pixmap(&canvas)
}

fn rust_corrosion(source: &RgbaImage, v: &Values) -> RgbaImage {
    let corrosion = v.f32("corrosion").clamp(0.0, 100.0) / 100.0;
    let pitting = v.f32("pitting").clamp(0.0, 100.0) / 100.0;
    let streaks = v.f32("streaks").clamp(0.0, 100.0) / 100.0;
    let dirt = v.f32("dirt").clamp(0.0, 100.0) / 100.0;
    let edge_wear = v.f32("edge_wear").clamp(0.0, 100.0) / 100.0;
    if corrosion <= 0.0001 {
        return source.clone();
    }
    let (w, h) = (source.width() as usize, source.height() as usize);
    let px = pixels(source);
    par_rows(w, h, |y, row| {
        let vv = y as f32 / (h as i32 - 1).max(1) as f32;
        let yf = y as f32;
        for (x, d) in row.iter_mut().enumerate() {
            let src = px[y * w + x];
            let (mut r, mut g, mut b) = (src[0] as f32, src[1] as f32, src[2] as f32);
            let (l, rt) = (x.saturating_sub(1), (x + 1).min(w - 1));
            let (t, bt) = (y.saturating_sub(1), (y + 1).min(h - 1));
            let lum = |c: Px| luminance(c) / 255.0;
            let edge = clamp01(((lum(px[y * w + rt]) - lum(px[y * w + l])).abs() + (lum(px[bt * w + x]) - lum(px[t * w + x])).abs()) * 1.1);
            let xf = x as f32;
            let warp_scale = 3.5 + corrosion * 12.0;
            let warp_x = (fractal_noise(xf * 0.010, yf * 0.010, 3, 2.05, 0.55, 541) * 2.0 - 1.0) * warp_scale;
            let warp_y = (fractal_noise((xf + 91.7) * 0.010, (yf - 63.4) * 0.010, 3, 2.00, 0.55, 887) * 2.0 - 1.0) * warp_scale * 0.75;
            let (sx, sy) = (xf + warp_x, yf + warp_y);
            let coarse = fractal_noise(sx * 0.016, sy * 0.016, 3, 2.00, 0.56, 701);
            let medium = fractal_noise(sx * 0.040, sy * 0.040, 3, 2.15, 0.52, 1301);
            let fine = fractal_noise(sx * 0.105, sy * 0.105, 2, 2.30, 0.60, 1907);
            let streak_source = fractal_noise(xf * 0.012 + 17.2, yf * 0.0035 + 4.1, 3, 2.00, 0.58, 2203);
            let mut streak = smooth_step(0.70 - streaks * 0.08, 0.98, streak_source) * streaks * vv;
            streak *= 0.42 + 0.58 * fractal_noise((xf - 41.3) * 0.022, (yf + 18.7) * 0.060, 2, 2.20, 0.62, 3251);
            let mut mask = coarse * 0.52 + medium * 0.32 + fine * 0.16;
            mask = smooth_step(0.48 - corrosion * 0.18, 0.94, mask);
            mask = mask.max(edge * edge_wear * 0.72);
            mask = clamp01(mask * corrosion + streak);
            if mask > 0.0001 {
                let tone = coarse * 0.56 + medium * 0.32 + fine * 0.12;
                let warmth = fractal_noise((sx + 37.1) * 0.030, (sy - 22.4) * 0.030, 2, 2.10, 0.60, 4783);
                let rust_r = lerp(126.0, 214.0, tone * 0.72 + warmth * 0.28);
                let rust_g = lerp(44.0, 108.0, tone);
                let rust_b = lerp(12.0, 40.0, tone * 0.88);
                r = lerp(r, rust_r, mask * 0.86);
                g = lerp(g, rust_g, mask * 0.82);
                b = lerp(b, rust_b, mask * 0.78);
                let pit_noise = fractal_noise(sx * 0.150, sy * 0.150, 2, 2.35, 0.58, 6121);
                let pit = smooth_step(0.72, 0.96, pit_noise) * pitting * mask;
                r *= 1.0 - pit * 0.26;
                g *= 1.0 - pit * 0.34;
                b *= 1.0 - pit * 0.38;
            }
            if dirt > 0.0001 {
                let grime = (fractal_noise(xf * 0.028, yf * 0.028, 3, 2.20, 0.55, 4021) * 2.0 - 1.0) * dirt * 14.0;
                r += grime * 0.80;
                g += grime * 0.70;
                b += grime * 0.55;
            }
            *d = [to_byte(r), to_byte(g), to_byte(b), src[3]];
        }
    })
}

fn shadow(source: &RgbaImage, v: &Values) -> RgbaImage {
    let size = v.int("size");
    let (offset_x, offset_y) = (v.int("offset_x"), v.int("offset_y"));
    let auto_resize = v.bool("auto_resize");
    let pad = size;
    let (expand_left, expand_right, expand_top, expand_bottom) = if auto_resize {
        ((-offset_x).max(0) + pad, offset_x.max(0) + pad, (-offset_y).max(0) + pad, offset_y.max(0) + pad)
    } else {
        (0, 0, 0, 0)
    };
    let (sw, sh) = (source.width() as i32, source.height() as i32);
    let new_w = sw + expand_left + expand_right;
    let new_h = sh + expand_top + expand_bottom;
    let mut canvas = tiny_skia::Pixmap::new(new_w.max(1) as u32, new_h.max(1) as u32).expect("non-empty size");
    let (image_x, image_y) = (expand_left, expand_top);
    let (shadow_x, shadow_y) = (image_x + offset_x, image_y + offset_y);
    let c = v.color("color");
    let shadow_color = [c[0], c[1], c[2], (255.0 * v.f32("opacity") / 100.0) as u8];
    // The blur reaches past the image: blur it on a canvas grown by the blur's reach, then tint it (SrcIn).
    let sigma = size as f32 / 2.0;
    let reach = blur_reach(sigma) as i32 + 1;
    let padded = crop_rect_signed(source, -reach, -reach, (sw + reach * 2) as u32, (sh + reach * 2) as u32);
    let blurred = if sigma > 0.0 { blur(&padded, sigma, sigma) } else { padded };
    let tinted = map_pixels(&blurred, |p| blend_color_filter_px(p, shadow_color, Blend::SrcIn));
    draw_layer(&mut canvas, &to_pixmap(&tinted), shadow_x - reach, shadow_y - reach, Blend::SrcOver, 1.0);
    draw_layer(&mut canvas, &to_pixmap(source), image_x, image_y, Blend::SrcOver, 1.0);
    from_pixmap(&canvas)
}

fn slice(source: &RgbaImage, v: &Values) -> RgbaImage {
    slice_with(source, v, &mut DotNetRandom::shared())
}

fn slice_with(source: &RgbaImage, v: &Values, rand: &mut DotNetRandom) -> RgbaImage {
    let (min_height, max_height) = (v.int("min_height"), v.int("max_height"));
    if min_height <= 0 && max_height <= 0 {
        return source.clone();
    }
    let min_slice_height = min_height.min(max_height).max(1);
    let max_slice_height = min_slice_height.max(min_height.max(max_height));
    let (min_shift, max_shift) = (v.int("min_shift").abs(), v.int("max_shift").abs());
    let (min_slice_shift, max_slice_shift) = (min_shift.min(max_shift), min_shift.max(max_shift));
    let (sw, sh) = (source.width() as i32, source.height() as i32);
    let new_w = sw + max_slice_shift * 2;
    let s = Src::new(source);
    let mut out = vec![TRANSPARENT; (new_w * sh) as usize];
    let mut y = 0;
    while y < sh {
        let slice_height = rand.next_range(min_slice_height, max_slice_height + 1).min(sh - y);
        let shift = if rand.next_max(2) == 0 {
            rand.next_range(-max_slice_shift, -min_slice_shift + 1)
        } else {
            rand.next_range(min_slice_shift, max_slice_shift + 1)
        };
        let dx = max_slice_shift + shift;
        for row in y..y + slice_height {
            for x in 0..sw {
                let tx = dx + x;
                if tx >= 0 && tx < new_w {
                    out[(row * new_w + tx) as usize] = s.at(x as usize, row as usize);
                }
            }
        }
        y += slice_height;
    }
    from_pixels(new_w as u32, sh as u32, out)
}

fn smoke_overlay(source: &RgbaImage, v: &Values) -> RgbaImage {
    let density = v.f32("density").clamp(0.0, 100.0) / 100.0;
    let scale = v.f32("scale").clamp(0.0, 100.0) / 100.0;
    let drift = v.f32("drift").clamp(-100.0, 100.0) / 100.0;
    let softness = v.f32("softness").clamp(0.0, 100.0) / 100.0;
    let contrast = v.f32("contrast").clamp(0.0, 100.0) / 100.0;
    if density <= 0.0001 {
        return source.clone();
    }
    let coarse_freq = 0.012 + (1.0 - scale) * 0.035;
    let medium_freq = coarse_freq * 2.2;
    let fine_freq = coarse_freq * 4.4;
    per_pixel(source, |x, y, src| {
        let (xf, yf) = (x as f32, y as f32);
        let drift_offset = drift * yf * 0.014;
        let (sr, sg, sb) = (src[0] as f32 / 255.0, src[1] as f32 / 255.0, src[2] as f32 / 255.0);
        let px = xf + drift_offset;
        let noise_x = px * coarse_freq;
        let noise_y = yf * coarse_freq;
        let warp_x = (fractal_noise(noise_x * 0.85 + 7.2, noise_y * 0.85 - 3.1, 3, 2.05, 0.56, 911) * 2.0 - 1.0) * (0.75 + scale * 1.45);
        let warp_y = (fractal_noise(noise_x * 0.90 - 5.4, noise_y * 0.90 + 11.8, 3, 2.00, 0.56, 1201) * 2.0 - 1.0) * (0.60 + scale * 1.15);
        let (sx, sy) = (noise_x + warp_x, noise_y + warp_y);
        let coarse = fractal_noise(sx, sy, 4, 2.00, 0.55, 1559);
        let (mr, fr) = (medium_freq / coarse_freq, fine_freq / coarse_freq);
        let medium = fractal_noise(sx * mr + 13.1, sy * mr - 7.6, 3, 2.10, 0.52, 2081);
        let fine = fractal_noise(sx * fr - 9.4, sy * fr + 4.7, 2, 2.20, 0.58, 2593);
        let flow_a = (xf * coarse_freq * 16.0 + yf * coarse_freq * 6.0 + 0.7).sin();
        let flow_b = (xf * coarse_freq * 9.0 - yf * coarse_freq * 13.0 - 1.4).cos();
        let wisps = 1.0 - (medium * 2.0 - 1.0).abs();
        let mut smoke = coarse * 0.58 + wisps * 0.24 + fine * 0.18;
        smoke = clamp01(smoke + flow_a * 0.08 + flow_b * 0.06);
        smoke = clamp01((smoke - 0.5) * (0.92 + contrast * 1.5) + 0.5);
        let threshold = 0.44 - density * 0.16;
        let mut alpha = smooth_step(threshold, 0.96, smoke);
        alpha = alpha.powf(1.55 - softness * 1.10) * density * 0.68;
        let out_r = lerp(sr, 0.82 + smoke * 0.10, alpha);
        let out_g = lerp(sg, 0.84 + smoke * 0.10, alpha);
        let out_b = lerp(sb, 0.86 + smoke * 0.12, alpha);
        [to_byte(out_r * 255.0), to_byte(out_g * 255.0), to_byte(out_b * 255.0), src[3]]
    })
}

fn snowfall_depth_fog(source: &RgbaImage, v: &Values) -> RgbaImage {
    let seed = DotNetRandom::shared().next_range(1, i32::MAX);
    snowfall_depth_fog_seeded(source, v, seed)
}

fn snowfall_depth_fog_seeded(source: &RgbaImage, v: &Values, seed: i32) -> RgbaImage {
    let snow_amount = v.f32("snow_amount").clamp(0.0, 100.0) / 100.0;
    let flake_size = v.f32("flake_size").clamp(1.0, 14.0);
    let wind = v.f32("wind").clamp(-100.0, 100.0) / 100.0;
    let fog_amount = v.f32("fog_amount").clamp(0.0, 100.0) / 100.0;
    let fog_height = v.f32("fog_height").clamp(10.0, 100.0) / 100.0;
    if snow_amount <= 0.0001 && fog_amount <= 0.0001 {
        return source.clone();
    }
    let bottom = source.height() as i32 - 1;
    let inv_height = 1.0 / bottom.max(1) as f32;
    let layer_one_cell = (22.0 - flake_size * 0.9).clamp(8.0, 24.0);
    let layer_two_cell = (layer_one_cell * 0.58).max(6.0);
    let layer_one_radius = 0.9 + flake_size * 0.22;
    let layer_two_radius = 0.55 + flake_size * 0.14;
    let layer_one_density = 0.015 + snow_amount * 0.22;
    let layer_two_density = 0.04 + snow_amount * 0.30;
    let fog_start_depth = 1.0 - fog_height;
    per_pixel(source, |x, y, src| {
        let (xi, yi) = (x as i32, y as i32);
        let (xf, yf) = (x as f32, y as f32);
        let norm_y = yf * inv_height;
        let depth = 1.0 - norm_y;
        let perspective = 0.55 + norm_y * 0.45;
        let wind_offset = wind * yf * 0.38;
        let (mut r, mut g, mut b, a) = (src[0] as f32, src[1] as f32, src[2] as f32, src[3] as f32);
        if fog_amount > 0.0001 {
            let fog_mask = smooth_step(fog_start_depth, 1.0, depth);
            if fog_mask > 0.0001 {
                let coarse = hash01((xf * 0.06) as i32, (yf * 0.06) as i32, seed ^ 191);
                let broad = hash01((xf * 0.018) as i32, (yf * 0.018) as i32, seed ^ 379);
                let fog_noise = coarse * 0.65 + broad * 0.35;
                let fog = fog_amount * fog_mask * (0.75 + 0.25 * fog_noise) * (0.62 + 0.38 * depth);
                r = lerp(r, 226.0, fog);
                g = lerp(g, 236.0, fog);
                b = lerp(b, 248.0, fog);
            }
        }
        if snow_amount > 0.0001 {
            let one = flake_layer(xi, yi, layer_one_cell, layer_one_radius, layer_one_density, wind_offset, seed ^ 911);
            let two = flake_layer(xi, yi, layer_two_cell, layer_two_radius, layer_two_density, wind_offset * 1.3, seed ^ 3001);
            let sparkle = hash01(xi, yi, seed ^ 4451).powf(20.0) * snow_amount * 0.9;
            let snow = ((one * 0.72 + two * 0.48 + sparkle) * perspective).clamp(0.0, 1.0);
            if snow > 0.0001 {
                r = lerp(r, 255.0, snow);
                g = lerp(g, 255.0, snow);
                b = lerp(b, 255.0, snow);
            }
        }
        [to_byte(r), to_byte(g), to_byte(b), to_byte(a)]
    })
}

/// `SnowfallDepthFogImageEffect.SampleFlakeLayer`: the strongest flake of the 3 x 3 cells around the pixel.
fn flake_layer(x: i32, y: i32, cell_size: f32, radius: f32, density: f32, wind_offset: f32, seed: i32) -> f32 {
    let px = x as f32 + wind_offset;
    let py = y as f32;
    let cell_x = (px / cell_size).floor() as i32;
    let cell_y = (py / cell_size).floor() as i32;
    let mut strongest = 0.0f32;
    for oy in -1..=1 {
        for ox in -1..=1 {
            let (nx, ny) = (cell_x + ox, cell_y + oy);
            if hash01(nx, ny, seed) > density {
                continue;
            }
            let cx = (nx as f32 + hash01(nx, ny, seed ^ 1777)) * cell_size;
            let cy = (ny as f32 + hash01(nx, ny, seed ^ 3907)) * cell_size;
            let (dx, dy) = (px - cx, py - cy);
            let dist_sq = dx * dx + dy * dy;
            let flake_radius = radius * (0.6 + hash01(nx, ny, seed ^ 727) * 0.9);
            if dist_sq >= flake_radius * flake_radius {
                continue;
            }
            let alpha = 1.0 - smooth_step(flake_radius * 0.3, flake_radius, dist_sq.sqrt());
            if alpha > strongest {
                strongest = alpha;
            }
        }
    }
    strongest
}

fn ornate_scroll_border(source: &RgbaImage, v: &Values) -> RgbaImage {
    use tiny_skia::{FillRule, LineCap, LineJoin, PathBuilder, Stroke, Transform};
    let border = v.int("border_size").clamp(10, 200);
    let line_thick = v.f32("line_thickness").clamp(0.5, 6.0);
    let (sw, sh) = (source.width() as i32, source.height() as i32);
    let (new_w, new_h) = (sw + border * 2, sh + border * 2);
    let mut canvas = tiny_skia::Pixmap::new(new_w as u32, new_h as u32).expect("non-empty size");
    let (w, h, b) = (new_w as f32, new_h as f32, border as f32);
    let id = Transform::identity();
    if v.bool("shadow") {
        if let Some(path) = rect_path(b + 3.0, b + 4.0, sw as f32, sh as f32) {
            fill_blurred(&mut canvas, &path, id, b * 0.18, [0, 0, 0, 40]);
        }
    }
    if v.bool("fill_background") {
        if let Some(path) = rect_path(0.0, 0.0, w, h) {
            canvas.fill_path(&path, &paint(v.color("frame_color")), FillRule::Winding, id, None);
        }
    }
    draw_layer(&mut canvas, &to_pixmap(source), border, border, Blend::SrcOver, 1.0);
    // The subtle inner shadow over the image's top-left edge.
    let stops = vec![tiny_skia::GradientStop::new(0.0, color([0, 0, 0, 45])), tiny_skia::GradientStop::new(1.0, color(TRANSPARENT))];
    if let (Some(shader), Some(path)) = (
        tiny_skia::LinearGradient::new(
            tiny_skia::Point::from_xy(b, b),
            tiny_skia::Point::from_xy(b + b * 0.15, b + b * 0.15),
            stops,
            tiny_skia::SpreadMode::Pad,
            id,
        ),
        rect_path(b, b, sw as f32, sh as f32),
    ) {
        let p = tiny_skia::Paint { shader, anti_alias: true, ..Default::default() };
        canvas.fill_path(&path, &p, FillRule::Winding, id, None);
    }
    let ornament = paint(v.color("ornament_color"));
    let stroke = |width: f32| Stroke { width, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() };
    let mut stroke_frame = |canvas: &mut tiny_skia::Pixmap, x: f32, y: f32, rw: f32, rh: f32, width: f32| {
        if let Some(path) = rect_path(x, y, rw, rh) {
            canvas.stroke_path(&path, &ornament, &stroke(width), id, None);
        }
    };
    stroke_frame(&mut canvas, line_thick / 2.0, line_thick / 2.0, w - line_thick, h - line_thick, line_thick);
    let inset = b * 0.30;
    stroke_frame(&mut canvas, inset, inset, w - inset * 2.0, h - inset * 2.0, line_thick);
    let inset2 = b * 0.70;
    stroke_frame(&mut canvas, inset2, inset2, w - inset2 * 2.0, h - inset2 * 2.0, line_thick);
    let inset_mid = b * 0.50;
    stroke_frame(&mut canvas, inset_mid, inset_mid, w - inset_mid * 2.0, h - inset_mid * 2.0, line_thick * 0.5);
    // Corner and mid-side ornaments: a filled diamond with a dot (the shared paint is already in fill style).
    let ornament_at = |canvas: &mut tiny_skia::Pixmap, cx: f32, cy: f32, size: f32| {
        let mut pb = PathBuilder::new();
        pb.move_to(cx, cy - size);
        pb.line_to(cx + size * 0.55, cy);
        pb.line_to(cx, cy + size);
        pb.line_to(cx - size * 0.55, cy);
        pb.close();
        if let Some(path) = pb.finish() {
            canvas.fill_path(&path, &ornament, FillRule::Winding, id, None);
        }
        fill_circle(canvas, cx, cy, size * 0.18, &ornament);
    };
    let orn_size = (b * 0.35).min(18.0);
    for (cx, cy) in [(inset, inset), (w - inset, inset), (inset, h - inset), (w - inset, h - inset)] {
        ornament_at(&mut canvas, cx, cy, orn_size);
    }
    let orn_small = orn_size * 0.65;
    for (cx, cy) in [(w * 0.5, inset), (w * 0.5, h - inset), (inset, h * 0.5), (w - inset, h * 0.5)] {
        ornament_at(&mut canvas, cx, cy, orn_small);
    }
    // Corner scrollwork: two S-curves from each corner.
    let scroll_stroke = stroke(line_thick * 0.9);
    let size = b * 0.40;
    let half = line_thick * 0.5;
    for (corner, (x, y)) in [(half, half), (w - half, half), (half, h - half), (w - half, h - half)].into_iter().enumerate() {
        let sx = if corner == 0 || corner == 2 { 1.0 } else { -1.0 };
        let sy = if corner == 0 || corner == 1 { 1.0 } else { -1.0 };
        let mut hs = PathBuilder::new();
        hs.move_to(x, y);
        hs.cubic_to(x + sx * size * 0.4, y, x + sx * size * 0.7, y + sy * size * 0.2, x + sx * size * 0.8, y + sy * size * 0.5);
        hs.cubic_to(x + sx * size * 0.85, y + sy * size * 0.7, x + sx * size * 0.65, y + sy * size * 0.85, x + sx * size * 0.45, y + sy * size * 0.75);
        let mut vs = PathBuilder::new();
        vs.move_to(x, y);
        vs.cubic_to(x, y + sy * size * 0.4, x + sx * size * 0.2, y + sy * size * 0.7, x + sx * size * 0.5, y + sy * size * 0.8);
        vs.cubic_to(x + sx * size * 0.7, y + sy * size * 0.85, x + sx * size * 0.85, y + sy * size * 0.65, x + sx * size * 0.75, y + sy * size * 0.45);
        for path in [hs.finish(), vs.finish()].into_iter().flatten() {
            canvas.stroke_path(&path, &ornament, &scroll_stroke, id, None);
        }
    }
    from_pixmap(&canvas)
}

/// The `w` x `h` window of `src` whose top-left is at (`x`, `y`) in `src`, transparent outside.
fn crop_rect_signed(src: &RgbaImage, x: i32, y: i32, w: u32, h: u32) -> RgbaImage {
    RgbaImage::from_fn(w, h, |cx, cy| {
        let (sx, sy) = (x + cx as i32, y + cy as i32);
        if sx >= 0 && sy >= 0 && (sx as u32) < src.width() && (sy as u32) < src.height() {
            *src.get_pixel(sx as u32, sy as u32)
        } else {
            image::Rgba(TRANSPARENT)
        }
    })
}
