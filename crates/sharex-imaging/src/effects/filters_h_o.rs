//! Filters effects (`Core/ImageEffects/Filters`), files HexagonalPixelate to OilSlickInterference.

mod h_i;
mod i_l;
mod l_m;
mod m_m;
mod m_n;
mod n_o;

use super::helpers::*;
use super::skia::*;
use super::{effect, params, EffectCategory::*, EffectDefinition, Param};

pub(super) fn definitions() -> Vec<EffectDefinition> {
    vec![
        effect(
            "hexagonal_pixelate",
            "Hexagonal pixelate",
            "Pixelates the image using hexagonal tiles.",
            "image-effect/hexagon",
            Filters,
            params![Param::int_slider("size", "Size", 4, 100, 16)],
            h_i::hexagonal_pixelate,
        ),
        effect(
            "hologram_scan",
            "Hologram scan",
            "Applies a holographic scanline effect with glitch and glow.",
            "image-effect/scan-face",
            Filters,
            params![
                Param::slider("scanline_strength", "Scanline strength", 0.0, 100.0, 45.0),
                Param::slider("glitch_amount", "Glitch amount", 0.0, 100.0, 25.0),
                Param::int_slider("chroma_shift", "Chroma shift", 0, 12, 2),
                Param::slider("glow_amount", "Glow amount", 0.0, 100.0, 30.0),
            ],
            h_i::hologram_scan,
        ),
        effect(
            "holographic_foil_shimmer",
            "Holographic foil shimmer",
            "Overlays a rainbow holographic foil shimmer effect.",
            "image-effect/rainbow",
            Filters,
            params![
                Param::slider("intensity", "Intensity", 0.0, 100.0, 65.0),
                Param::slider("scale", "Scale", 40.0, 300.0, 120.0),
                Param::slider("shift", "Shift", 0.0, 360.0, 0.0),
                Param::slider("specular", "Specular", 0.0, 100.0, 45.0),
                Param::slider("grain", "Grain", 0.0, 100.0, 20.0),
            ],
            h_i::holographic_foil_shimmer,
        ),
        effect(
            "infrared_false_color",
            "Infrared false color",
            "Simulates infrared false color photography.",
            "image-effect/flame",
            Filters,
            params![
                Param::slider("intensity", "Intensity", 0.0, 100.0, 68.0),
                Param::slider("foliage_shift", "Foliage shift", 0.0, 100.0, 78.0),
                Param::slider("sky_darkening", "Sky darkening", 0.0, 100.0, 44.0),
                Param::slider("glow", "Glow", 0.0, 100.0, 20.0),
                Param::slider("contrast", "Contrast", 50.0, 200.0, 118.0),
            ],
            h_i::infrared_false_color,
        ),
        effect(
            "ink_splatter_drips",
            "Ink splatter + drips",
            "Adds ink splatter blobs and vertical drip marks.",
            "image-effect/paint-brush",
            Filters,
            params![
                Param::slider("ink_amount", "Ink amount", 0.0, 100.0, 55.0),
                Param::slider("drip_length", "Drip length", 0.0, 100.0, 45.0),
                Param::slider("spread", "Spread", 0.0, 100.0, 35.0),
                Param::slider("paper_fade", "Paper fade", 0.0, 100.0, 20.0),
            ],
            i_l::ink_splatter_drips,
        ),
        effect(
            "inner_shadow",
            "Inner shadow",
            "Adds an inner shadow along the edges of opaque regions.",
            "image-effect/square-dashed",
            Filters,
            params![
                Param::slider("opacity", "Opacity", 0.0, 100.0, 70.0),
                Param::int_slider("size", "Size", 0, 300, 20),
                Param::color("color", "Color", [0, 0, 0, 255]),
                Param::int_number("offset_x", "Offset X", -300, 300, 0),
                Param::int_number("offset_y", "Offset Y", -300, 300, 0),
            ],
            i_l::inner_shadow,
        ),
        effect(
            "jpeg_artifact",
            "JPEG artifact",
            "Simulates JPEG compression artifacts with blocking and ringing.",
            "app/file-image",
            Filters,
            params![
                Param::slider("compression", "Compression", 0.0, 100.0, 62.0),
                Param::int_slider("block_size", "Block size", 4, 32, 8),
                Param::slider("chroma_bleed", "Chroma bleed", 0.0, 100.0, 45.0),
                Param::slider("ringing", "Ringing", 0.0, 100.0, 28.0),
            ],
            i_l::jpeg_artifact,
        ),
        effect(
            "lava_molten_border",
            "Lava molten border",
            "Adds a volcanic border with dark cracked rock and glowing molten lava seams.",
            "image-effect/flame",
            Filters,
            params![
                Param::int_number("border_size", "Border size", 12, 300, 56),
                Param::color("rock_color", "Rock color", [30, 25, 22, 255]),
                Param::color("lava_color", "Lava color", [255, 80, 10, 255]),
                Param::slider("crack_density", "Crack density", 10.0, 100.0, 60.0),
                Param::slider("glow_intensity", "Glow intensity", 10.0, 100.0, 70.0),
                Param::toggle("ember_sparks", "Ember sparks", true),
            ],
            i_l::lava_molten_border,
        ),
        effect(
            "lens_blur",
            "Lens blur (bokeh)",
            "Applies a disc-shaped lens blur with highlight boost.",
            "image-effect/aperture",
            Filters,
            params![
                Param::int_slider("radius", "Radius", 1, 15, 8),
                Param::slider("highlight_threshold", "Highlight threshold", 0.0, 100.0, 70.0),
                Param::slider("highlight_boost", "Highlight boost", 0.0, 200.0, 85.0),
            ],
            i_l::lens_blur,
        ),
        effect(
            "light_leak",
            "Light leak",
            "Adds a warm film light leak effect.",
            "app/sun",
            Filters,
            params![
                Param::slider("intensity", "Intensity", 0.0, 100.0, 50.0),
                Param::color("color", "Color", [255, 160, 50, 255]),
                Param::choice("position", "Position", &["Top left", "Top right", "Bottom left", "Bottom right", "Left", "Right"], 1),
            ],
            i_l::light_leak,
        ),
        effect(
            "liquid_glass",
            "Liquid glass",
            "Distorts the image as if viewed through liquid glass.",
            "image-effect/glass",
            Filters,
            params![
                Param::slider("distortion", "Distortion", 0.0, 35.0, 9.0),
                Param::slider("refraction", "Refraction", 0.0, 100.0, 45.0),
                Param::int_slider("chroma_shift", "Chroma shift", 0, 8, 1),
                Param::slider("gloss", "Gloss", 0.0, 100.0, 40.0),
                Param::slider("flow_scale", "Flow scale", 40.0, 220.0, 100.0),
            ],
            l_m::liquid_glass,
        ),
        effect(
            "liquid_mercury",
            "Liquid mercury",
            "Transforms the image into a reflective liquid mercury surface.",
            "image-effect/droplet",
            Filters,
            params![
                Param::slider("reflection", "Reflection", 0.0, 100.0, 78.0),
                Param::slider("ripple", "Ripple", 0.0, 100.0, 42.0),
                Param::slider("shine", "Shine", 0.0, 100.0, 82.0),
                Param::slider("fluidity", "Fluidity", 0.0, 100.0, 55.0),
                Param::slider("depth", "Depth", 0.0, 100.0, 65.0),
            ],
            l_m::liquid_mercury,
        ),
        effect(
            "luminance_contour_lines",
            "Luminance contour lines",
            "Draws contour lines based on luminance quantization levels.",
            "image-effect/contours",
            Filters,
            params![
                Param::int_slider("levels", "Levels", 2, 64, 12),
                Param::slider("line_width", "Line width", 0.0, 200.0, 6.0),
                Param::slider("line_strength", "Line strength", 0.0, 100.0, 65.0),
                Param::slider("background_strength", "Background strength", 0.0, 100.0, 20.0),
                Param::slider("threshold", "Threshold", 0.0, 255.0, 0.0),
                Param::toggle("invert", "Invert", false),
                Param::color("line_color", "Line color", [0, 0, 0, 255]),
            ],
            l_m::luminance_contour_lines,
        ),
        effect(
            "macos_window",
            "macOS",
            "Wraps the image in a macOS-style window frame with a title bar and traffic light buttons.",
            "app/monitor",
            Filters,
            params![
                Param::text("title", "Title", ""),
                Param::int_slider("corner_radius", "Corner radius", 0, 30, 10),
                Param::toggle("dark_mode", "Dark mode", false),
                Param::int_slider("shadow_size", "Shadow size", 0, 60, 20),
                Param::int_slider("padding", "Padding", 0, 100, 20),
            ],
            l_m::macos_window,
        ),
        effect(
            "marble_border",
            "Marble border",
            "Adds a procedural marble-veined texture border around the image.",
            "image-effect/gem",
            Filters,
            params![
                Param::int_number("border_size", "Border size", 2, 300, 50),
                Param::color("base_color", "Base color", [235, 230, 220, 255]),
                Param::color("vein_color", "Vein color", [90, 80, 70, 255]),
                Param::slider("vein_strength", "Vein strength", 0.0, 100.0, 60.0),
                Param::slider("vein_scale", "Vein scale", 5.0, 100.0, 30.0),
                Param::toggle("inner_bevel", "Inner bevel", true),
            ],
            l_m::marble_border,
        ),
        effect(
            "matrix_digital_rain",
            "Matrix digital rain",
            "Overlays a Matrix-style digital rain effect using source luminance.",
            "app/terminal",
            Filters,
            params![
                Param::int_slider("cell_size", "Cell size", 6, 24, 12),
                Param::slider("density", "Density", 0.0, 100.0, 85.0),
                Param::int_slider("trail_length", "Trail length", 3, 50, 12),
                Param::slider("glow_amount", "Glow amount", 0.0, 100.0, 40.0),
                Param::slider("source_blend", "Source blend", 0.0, 100.0, 22.0),
                Param::slider("rain_offset", "Rain offset", 0.0, 100.0, 0.0),
                Param::slider("luminance_influence", "Luminance influence", 0.0, 100.0, 65.0),
                Param::text("character_set", "Character set", r"01<>[]{}*+-/\=#$%&"),
            ],
            m_m::matrix_digital_rain,
        ),
        effect("mean_removal", "Mean removal", "Removes the mean value from colors.", "image-effect/sigma", Filters, params![], m_m::mean_removal),
        effect(
            "median_filter",
            "Median filter",
            "Applies a median filter to reduce noise while preserving edges.",
            "app/filter",
            Filters,
            params![Param::int_slider("radius", "Radius", 1, 5, 1)],
            m_m::median_filter,
        ),
        effect(
            "minecraft_grass",
            "Minecraft grass",
            "Adds a Minecraft-style pixelated grass border to the top or bottom of the image.",
            "image-effect/grass",
            Filters,
            params![
                Param::int_slider("block_size", "Block size", 4, 64, 16),
                Param::int_slider("grass_rows", "Grass rows", 1, 8, 2),
                Param::int_slider("dirt_rows", "Dirt rows", 1, 16, 4),
                Param::toggle("top_edge", "Top edge", false),
                Param::int_slider("overlap", "Overlap", 0, 8, 1),
                Param::color("grass_color", "Grass color", [89, 176, 48, 255]),
                Param::color("dirt_color", "Dirt color", [134, 96, 67, 255]),
            ],
            m_m::minecraft_grass,
        ),
        effect(
            "miniature",
            "Miniature",
            "Creates a toy miniature look by blurring top and bottom with boosted saturation.",
            "image-effect/cube",
            Filters,
            params![
                Param::int_slider("blur_radius", "Blur radius", 2, 40, 15),
                Param::slider("focus_position", "Focus position %", 10.0, 90.0, 50.0),
                Param::slider("focus_band", "Focus band %", 5.0, 50.0, 20.0),
                Param::slider("saturation", "Saturation boost", 0.0, 50.0, 20.0),
            ],
            m_m::miniature,
        ),
        effect(
            "mosaic_polygon",
            "Mosaic polygon",
            "Creates a mosaic using hexagonal or triangular polygon tiles.",
            "image-effect/hexagon",
            Filters,
            params![
                Param::int_slider("cell_size", "Cell size", 8, 80, 24),
                Param::choice("shape", "Shape", &["Hexagon", "Triangle"], 0),
                Param::slider("border_width", "Border width", 0.0, 6.0, 1.0),
                Param::slider("border_opacity", "Border opacity", 0.0, 100.0, 45.0),
                Param::slider("randomness", "Randomness", 0.0, 100.0, 18.0),
            ],
            m_m::mosaic_polygon,
        ),
        effect(
            "mosaic_tile_border",
            "Mosaic tile border",
            "Adds a colorful mosaic tile border with individual square tiles, grout lines, and subtle per-tile variation.",
            "app/grid",
            Filters,
            params![
                Param::int_number("border_size", "Border size", 12, 300, 48),
                Param::slider("tile_size", "Tile size", 4.0, 60.0, 14.0),
                Param::color("grout_color", "Grout color", [210, 205, 195, 255]),
                Param::slider("grout_width", "Grout width", 0.5, 8.0, 2.0),
                Param::slider("color_variety", "Color variety", 0.0, 100.0, 70.0),
                Param::slider("saturation", "Saturation", 0.0, 100.0, 85.0),
            ],
            m_n::mosaic_tile_border,
        ),
        effect(
            "motion_blur",
            "Motion blur",
            "Applies a directional motion blur at a specified angle.",
            "app/move-horizontal",
            Filters,
            params![Param::int_slider("distance", "Distance", 1, 200, 12), Param::slider("angle", "Angle", 0.0, 360.0, 0.0)],
            m_n::motion_blur,
        ),
        effect(
            "nebula_starfield",
            "Nebula starfield",
            "Generates a procedural nebula and starfield overlay.",
            "app/sparkles",
            Filters,
            params![
                Param::slider("intensity", "Intensity", 0.0, 100.0, 70.0),
                Param::slider("scale", "Scale", 0.0, 100.0, 80.0),
                Param::slider("hue_shift", "Hue shift", -180.0, 180.0, -15.0),
                Param::slider("star_density", "Star density", 0.0, 100.0, 55.0),
                Param::slider("star_size", "Star size", 0.0, 200.0, 10.0),
                Param::slider("twinkle", "Twinkle", 0.0, 100.0, 40.0),
                Param::slider("vignette_strength", "Vignette strength", 0.0, 100.0, 18.0),
            ],
            m_n::nebula_starfield,
        ),
        effect(
            "neon_edge_glow",
            "Neon edge glow",
            "Detects edges and applies a neon glow effect.",
            "app/zap",
            Filters,
            params![
                Param::slider("edge_strength", "Edge strength", 0.1, 6.0, 2.2),
                Param::int_slider("threshold", "Threshold", 0, 255, 36),
                Param::slider("glow_radius", "Glow radius", 0.0, 40.0, 8.0),
                Param::slider("glow_intensity", "Glow intensity", 0.0, 250.0, 120.0),
                Param::slider("base_dim", "Base dim", 0.0, 100.0, 30.0),
                Param::color("neon_color", "Neon color", [0, 240, 255, 255]),
            ],
            n_o::neon_edge_glow,
        ),
        effect(
            "neon_glow_border",
            "Neon glow border",
            "Adds a vibrant neon light tube border with a diffused outer glow on a dark background.",
            "app/zap",
            Filters,
            params![
                Param::int_number("border_size", "Border size", 10, 200, 50),
                Param::color("neon_color", "Neon color", [0, 255, 200, 255]),
                Param::slider("glow_intensity", "Glow intensity", 10.0, 100.0, 75.0),
                Param::slider("tube_width", "Tube width", 1.0, 20.0, 4.0),
                Param::color("bg_color", "Background color", [10, 10, 18, 255]),
                Param::toggle("double_tube", "Double tube", false),
            ],
            n_o::neon_glow_border,
        ),
        effect(
            "night_vision",
            "Night vision",
            "Simulates a night vision green phosphor display effect.",
            "app/scan-eye",
            Filters,
            params![
                Param::slider("intensity", "Intensity", 0.0, 100.0, 78.0),
                Param::slider("glow", "Glow", 0.0, 100.0, 42.0),
                Param::slider("noise", "Noise", 0.0, 100.0, 18.0),
                Param::slider("vignette", "Vignette", 0.0, 100.0, 45.0),
                Param::slider("scanlines", "Scanlines", 0.0, 100.0, 35.0),
            ],
            n_o::night_vision,
        ),
        effect(
            "oil_paint",
            "Oil paint",
            "Simulates an oil painting by quantizing color intensity levels.",
            "image-effect/paint-brush",
            Filters,
            params![Param::int_slider("radius", "Radius", 1, 6, 3), Param::int_slider("levels", "Levels", 8, 64, 24)],
            n_o::oil_paint,
        ),
        effect(
            "oil_slick_interference",
            "Oil slick interference",
            "Simulates iridescent oil slick interference patterns.",
            "image-effect/rainbow",
            Filters,
            params![
                Param::slider("intensity", "Intensity", 0.0, 100.0, 58.0),
                Param::slider("scale", "Scale", 0.0, 100.0, 70.0),
                Param::slider("darkness", "Darkness", 0.0, 100.0, 45.0),
                Param::slider("gloss", "Gloss", 0.0, 100.0, 60.0),
                Param::slider("shift", "Shift", 0.0, 360.0, 0.0),
            ],
            n_o::oil_slick_interference,
        ),
    ]
}

// ---------------------------------------------------------------------------------------------------------------------
// `ProceduralEffectHelper` and `AnalogEffectHelper` functions the shared helpers do not have yet.

/// `ProceduralEffectHelper.Hash01`: an FNV-style hash of a cell to 0..1.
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
    let (mut value, mut amplitude, mut frequency, mut norm) = (0.0f32, 1.0f32, 1.0f32, 0.0f32);
    for i in 0..octaves {
        value += value_noise(x * frequency, y * frequency, seed.wrapping_add(i.wrapping_mul(1619))) * amplitude;
        norm += amplitude;
        frequency *= lacunarity;
        amplitude *= gain;
    }
    if norm > 0.0 { value / norm } else { 0.0 }
}

/// `AnalogEffectHelper.Luminance` (0..255).
fn luminance(c: Px) -> f32 {
    0.2126 * c[0] as f32 + 0.7152 * c[1] as f32 + 0.0722 * c[2] as f32
}

/// `AnalogEffectHelper.Luminance01`.
fn luminance01(c: Px) -> f32 {
    luminance(c) / 255.0
}

/// `AnalogEffectHelper.ApplyContrast`.
fn apply_contrast(value: f32, contrast: f32) -> f32 {
    clamp01((value - 0.5) * contrast + 0.5)
}

/// `AnalogEffectHelper.Screen`.
fn screen(base: f32, blend: f32) -> f32 {
    let (b, s) = (clamp01(base), clamp01(blend));
    1.0 - (1.0 - b) * (1.0 - s)
}

/// `AnalogEffectHelper.FromHsl`: the hue wrapped into 0..360, saturation and lightness clamped.
fn analog_from_hsl(mut h: f32, s: f32, l: f32, a: u8) -> Px {
    if !h.is_finite() {
        h = 0.0;
    }
    while h < 0.0 {
        h += 360.0;
    }
    while h >= 360.0 {
        h -= 360.0;
    }
    from_hsl(h, s.clamp(0.0, 100.0), l.clamp(0.0, 100.0), a)
}

/// `SKColors.Transparent`: transparent WHITE (0x00FFFFFF) in SkiaSharp, which matters where a gradient fades to it
/// (Skia interpolates gradient colors unpremultiplied, so the color shifts toward white as it fades).
const SK_TRANSPARENT: Px = [255, 255, 255, 0];

/// `new SKColor(r, g, b, a)` from 0..1 floats through `ClampToByte(v * 255)`.
fn rgb01(r: f32, g: f32, b: f32, a: u8) -> Px {
    [to_byte(r * 255.0), to_byte(g * 255.0), to_byte(b * 255.0), a]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::effects::{Value, Values};
    use image::{Rgba, RgbaImage};

    fn sample(w: u32, h: u32) -> RgbaImage {
        RgbaImage::from_fn(w, h, |x, y| {
            Rgba([(x * 255 / w.max(1)) as u8, (y * 255 / h.max(1)) as u8, ((x + y) * 7 % 256) as u8, if x > w * 3 / 4 { 128 } else { 255 }])
        })
    }

    fn def(id: &str) -> EffectDefinition {
        definitions().into_iter().find(|d| d.id == id).expect("effect")
    }

    fn run(id: &str, src: &RgbaImage, values: &[(&str, Value)]) -> RgbaImage {
        let d = def(id);
        let mut v = d.defaults();
        for (k, val) in values {
            assert!(v.index_of(k).is_some(), "{id} has no {k}");
            v.set_key(k, val.clone());
        }
        d.apply(src, &v)
    }

    /// The size each effect gives a 48 x 32 image at its defaults: the border effects grow it.
    fn expected_size(id: &str) -> (u32, u32) {
        match id {
            "lava_molten_border" => (48 + 112, 32 + 112),
            "macos_window" => (48 + 80, 32 + 38 + 80),
            "marble_border" | "neon_glow_border" => (48 + 100, 32 + 100),
            "minecraft_grass" => (48, 32 + 96 - 16),
            "mosaic_tile_border" => (48 + 96, 32 + 96),
            _ => (48, 32),
        }
    }

    #[test]
    fn every_effect_runs_at_its_defaults_on_tiny_images() {
        for d in definitions() {
            for (w, h) in [(1, 1), (2, 3), (5, 1)] {
                let out = d.apply(&sample(w, h), &d.defaults());
                assert!(out.width() >= w && out.height() >= 1, "{} on {w}x{h}", d.id);
            }
        }
    }

    #[test]
    fn effects_keep_or_grow_the_size_as_the_csharp_does_and_change_the_image() {
        let src = sample(48, 32);
        for d in definitions() {
            let out = d.apply(&src, &d.defaults());
            assert_eq!(out.dimensions(), expected_size(d.id), "{}", d.id);
            if out.dimensions() == src.dimensions() {
                assert_ne!(out, src, "{} leaves the image as it was", d.id);
            }
        }
    }

    #[test]
    fn border_effects_keep_the_image_in_the_middle() {
        let src = RgbaImage::from_pixel(20, 10, Rgba([200, 40, 90, 255]));
        for (id, border) in [("lava_molten_border", 56u32), ("marble_border", 50), ("mosaic_tile_border", 48), ("neon_glow_border", 50)] {
            let out = run(id, &src, &[]);
            assert_eq!(out.get_pixel(border + 10, border + 5).0, [200, 40, 90, 255], "{id}");
        }
    }

    #[test]
    fn hash_matches_the_csharp_helper() {
        // ProceduralEffectHelper.Hash01, computed with the C# integer math.
        assert_eq!(hash01(0, 0, 0), 10_206_123.0 / 16_777_215.0);
        assert_eq!(hash01(3, 4, 5), 2_456_268.0 / 16_777_215.0);
        assert_eq!(hash01(-7, 12, 6006), 2_914_861.0 / 16_777_215.0);
        assert!((value_noise(2.0, 3.0, 7) - hash01(2, 3, 7)).abs() < 1e-6, "noise at a lattice point is the hash");
        let f = fractal_noise(1.3, 2.7, 4, 2.0, 0.5, 42);
        assert!((0.0..=1.0).contains(&f));
    }

    #[test]
    fn effects_without_strength_return_the_source() {
        let src = sample(16, 12);
        assert_eq!(run("hologram_scan", &src, &[("scanline_strength", Value::Number(0.0)), ("glitch_amount", Value::Number(0.0)), ("chroma_shift", Value::Number(0.0)), ("glow_amount", Value::Number(0.0))]), src);
        assert_eq!(run("holographic_foil_shimmer", &src, &[("intensity", Value::Number(0.0))]), src);
        assert_eq!(run("motion_blur", &src, &[("distance", Value::Number(1.0))]), src);
        assert_eq!(run("light_leak", &src, &[("intensity", Value::Number(0.0))]), src);
        assert_eq!(run("inner_shadow", &src, &[("opacity", Value::Number(0.0))]), src);
        assert_eq!(run("night_vision", &src, &[("intensity", Value::Number(0.0))]), src);
    }

    #[test]
    fn motion_blur_averages_the_nearest_pixels_along_the_line() {
        let src = crate::effects::helpers::from_pixels(4, 1, vec![[0, 0, 0, 255], [0, 0, 0, 255], [255, 0, 0, 255], [255, 0, 0, 255]]);
        let out = run("motion_blur", &src, &[("distance", Value::Number(3.0))]);
        // x = 1 averages x = 0, 1, 2 with integer division: 255 / 3 = 85.
        assert_eq!(out.get_pixel(1, 0).0, [85, 0, 0, 255]);
        assert_eq!(out.get_pixel(2, 0).0, [170, 0, 0, 255]);
    }

    #[test]
    fn median_filter_removes_a_lone_outlier() {
        let mut src = RgbaImage::from_pixel(5, 5, Rgba([50, 60, 70, 255]));
        src.put_pixel(2, 2, Rgba([255, 255, 255, 255]));
        assert_eq!(run("median_filter", &src, &[]).get_pixel(2, 2).0, [50, 60, 70, 255]);
    }

    #[test]
    fn oil_paint_and_mean_removal_keep_a_flat_image() {
        let src = RgbaImage::from_pixel(9, 9, Rgba([120, 130, 140, 255]));
        assert_eq!(run("oil_paint", &src, &[]), src);
        // 9 x center - 8 neighbours = center; the edges read transparent outside, as Skia's convolution does.
        assert_eq!(run("mean_removal", &src, &[]).get_pixel(4, 4).0, [120, 130, 140, 255]);
    }

    #[test]
    fn jpeg_artifact_quantizes_a_flat_gray() {
        // Y = 128 quantized by 1 + 0.62 * 22 and Cb = Cr = 128 by 2 + 0.62 * 38: (131.76, 127.8, 127.8) back to RGB.
        let src = RgbaImage::from_pixel(8, 8, Rgba([128, 128, 128, 255]));
        let out = run("jpeg_artifact", &src, &[("ringing", Value::Number(0.0))]);
        assert_eq!(out.get_pixel(3, 3).0, [131, 132, 131, 255]);
    }

    #[test]
    fn inner_shadow_darkens_the_edges_only() {
        let src = RgbaImage::from_pixel(60, 60, Rgba([200, 200, 200, 255]));
        let out = run("inner_shadow", &src, &[]);
        assert_eq!(out.get_pixel(30, 30).0, [200, 200, 200, 255]);
        assert!(out.get_pixel(0, 30)[0] < 150);
    }

    #[test]
    fn light_leak_fades_out_by_the_far_corner() {
        let src = RgbaImage::from_pixel(40, 30, Rgba([20, 20, 20, 255]));
        let out = run("light_leak", &src, &[]);
        assert!(out.get_pixel(39, 0)[0] > 100, "bright at the top right");
        assert_eq!(out.get_pixel(0, 29).0, [20, 20, 20, 255], "past the gradient radius");
    }

    #[test]
    fn ink_splatter_is_repeatable_for_a_seed() {
        let src = sample(40, 40);
        let d = def("ink_splatter_drips");
        let v: Values = d.defaults();
        assert_eq!(i_l::ink_splatter_drips_seeded(&src, &v, 77), i_l::ink_splatter_drips_seeded(&src, &v, 77));
    }

    #[test]
    fn minecraft_grass_on_top_moves_the_image_down() {
        let src = RgbaImage::from_pixel(32, 20, Rgba([1, 2, 3, 255]));
        let out = run("minecraft_grass", &src, &[("top_edge", Value::Bool(true)), ("overlap", Value::Number(0.0))]);
        assert_eq!(out.dimensions(), (32, 20 + 96));
        assert_eq!(out.get_pixel(5, 96 + 10).0, [1, 2, 3, 255]);
    }
}
