//! The Manipulations effects (`Core/ImageEffects/Manipulations`). Rotate 3D and 3D Box are commented out in the C#
//! editor (a SkiaSharp bug), so they are not here either.

use super::helpers::*;
use super::{EffectCategory, EffectDefinition, EffectKind, Operation, Param, Values};
use image::RgbaImage;
use std::f32::consts::PI;
use tiny_skia::Transform;

/// A parameter list as a `'static` slice.
macro_rules! params {
    ($($p:expr),* $(,)?) => {{
        const P: &[Param] = &[$($p),*];
        P
    }};
}

const ORIENTATIONS: &[&str] = &["Vertical", "Horizontal"];

pub(super) fn definitions() -> Vec<EffectDefinition> {
    use EffectKind::{Image, Operation as Op};
    let def = |id, name, description, icon, kind, params: &'static [Param], apply| EffectDefinition {
        id,
        name,
        description,
        icon,
        category: EffectCategory::Manipulations,
        immediate: params.is_empty(),
        kind,
        params,
        apply,
    };
    vec![
        def("auto_crop_image", "Auto crop image", "Automatically crops the image using tolerance on edge pixels.", "app/region",
            Op(Operation::AutoCrop), params![Param::int_slider("tolerance", "Tolerance", 0, 255, 0)],
            |s, v| auto_crop(s, v.int("tolerance").clamp(0, 255) as u8).0),
        def("crop_image", "Crop image", "Crops the image.", "app/crop", Op(Operation::Crop),
            params![
                Param::int_number("x", "X", 0, 100_000, 0),
                Param::int_number("y", "Y", 0, 100_000, 0),
                Param::int_number("width", "Width", 1, 100_000, 100),
                Param::int_number("height", "Height", 1, 100_000, 100),
            ],
            |s, v| crop(s, v.int("x"), v.int("y"), v.int("width"), v.int("height"))),
        def("flip_horizontal", "Flip horizontal", "Flips the image horizontally.", "image-effect/flip-horizontal",
            Op(Operation::FlipHorizontal), &[], |s, _| flip(s, true, false)),
        def("flip", "Flip", "Flips the image horizontally or vertically.", "image-effect/flip-horizontal", Image,
            params![Param::toggle("horizontally", "Horizontally", false), Param::toggle("vertically", "Vertically", false)],
            |s, v| flip(s, v.bool("horizontally"), v.bool("vertically"))),
        def("flip_vertical", "Flip vertical", "Flips the image vertically.", "image-effect/flip-vertical",
            Op(Operation::FlipVertical), &[], |s, _| flip(s, false, true)),
        def("rotate_180", "Rotate 180\u{b0}", "Rotates the image by 180 degrees.", "image-effect/rotate-clockwise",
            Op(Operation::Rotate180), &[], |s, _| rotate_180(s)),
        def("rotate_90_clockwise", "Rotate 90\u{b0} clockwise", "Rotates the image 90 degrees clockwise.",
            "image-effect/rotate-clockwise", Op(Operation::Rotate90Clockwise), &[], |s, _| rotate_90_clockwise(s)),
        def("rotate_90_counter_clockwise", "Rotate 90\u{b0} counter clockwise", "Rotates the image 90 degrees counter-clockwise.",
            "app/reset", Op(Operation::Rotate90CounterClockwise), &[], |s, _| rotate_90_counter_clockwise(s)),
        def("rotate_custom_angle", "Rotate", "Rotates the image by a custom angle.", "image-effect/rotate-clockwise",
            Op(Operation::RotateCustomAngle),
            params![Param::slider("angle", "Angle", -360.0, 360.0, 0.0), Param::toggle("auto_resize", "Auto resize", true)],
            |s, v| rotate(s, v.f32("angle"), v.bool("auto_resize"))),
        def("resize_canvas", "Resize canvas", "Resizes the canvas.", "app/expand", Op(Operation::ResizeCanvas),
            params![
                Param::int_number("top", "Top", -10_000, 10_000, 0),
                Param::int_number("right", "Right", -10_000, 10_000, 0),
                Param::int_number("bottom", "Bottom", -10_000, 10_000, 0),
                Param::int_number("left", "Left", -10_000, 10_000, 0),
                Param::color("background_color", "Background color", [0, 0, 0, 0]),
            ],
            |s, v| resize_canvas(s, v.int("top"), v.int("right"), v.int("bottom"), v.int("left"), v.color("background_color"))),
        def("resize_image", "Resize image", "Resizes the image.", "app/resize", Op(Operation::ResizeImage),
            params![
                Param::int_number("width", "Width", 0, 10_000, 0),
                Param::int_number("height", "Height", 0, 10_000, 0),
                Param::toggle("maintain_aspect_ratio", "Maintain aspect ratio", false),
            ],
            |s, v| {
                let (w, h) = resize_size_for(s, v);
                resize_image(s, w, h)
            }),
        def("scale", "Scale", "Scales the image by width and height percentages.", "app/resize", Image,
            params![Param::slider("width_percentage", "Width %", 0.0, 500.0, 100.0), Param::slider("height_percentage", "Height %", 0.0, 500.0, 0.0)],
            |s, v| scale(s, v.f32("width_percentage"), v.f32("height_percentage"))),
        def("rounded_corners", "Rounded Corners", "Rounds the corners of the image.", "image-effect/rounded-corner", Image,
            params![Param::int_slider("corner_radius", "Corner radius", 0, 500, 20)], |s, v| rounded_corners(s, v.int("corner_radius"))),
        def("cylinder_wrap", "Cylinder wrap", "Wraps the image around a cylindrical surface.", "image-effect/cylinder", Image,
            params![
                Param::choice("orientation", "Orientation", ORIENTATIONS, 0),
                Param::slider("curvature", "Curvature", 0.0, 100.0, 65.0),
                Param::slider("edge_shading", "Edge shading", 0.0, 100.0, 35.0),
            ],
            cylinder_wrap),
        def("displacement_map", "Displacement map", "Displaces pixels using a map image.", "image-effect/map", Image,
            params![
                Param::file_path("map_file_path", "Map file path"),
                Param::slider("amount_x", "Amount X", -200.0, 200.0, 20.0),
                Param::slider("amount_y", "Amount Y", -200.0, 200.0, 20.0),
            ],
            displacement_map),
        def("fisheye_lens", "Fisheye lens", "Applies a fisheye lens distortion effect.", "image-effect/gauge", Image,
            params![
                Param::slider("strength", "Strength", 0.0, 100.0, 58.0),
                Param::slider("radius_percentage", "Radius percentage", 1.0, 100.0, 100.0),
                Param::slider("center_x_percentage", "Center X percentage", 0.0, 100.0, 50.0),
                Param::slider("center_y_percentage", "Center Y percentage", 0.0, 100.0, 50.0),
            ],
            fisheye_lens),
        def("fold_crease_warp", "Fold crease warp", "Simulates a folded paper crease distortion.", "image-effect/newspaper", Image,
            params![
                Param::choice("orientation", "Orientation", ORIENTATIONS, 0),
                Param::int_slider("fold_count", "Fold count", 1, 10, 3),
                Param::slider("fold_depth", "Fold depth", 0.0, 100.0, 30.0),
                Param::slider("shadow_strength", "Shadow strength", 0.0, 100.0, 40.0),
            ],
            fold_crease_warp),
        def("glass_sphere", "Glass sphere", "Applies a spherical glass lens distortion at the center.", "image-effect/sphere", Image,
            params![
                Param::slider("radius", "Radius %", 10.0, 100.0, 50.0),
                Param::new("refraction", "Refraction", super::ParamKind::Slider { min: 0.1, max: 2.0, default: 1.5, tick: 0.05, snap: false }),
            ],
            glass_sphere),
        def("kaleidoscope", "Kaleidoscope", "Creates a kaleidoscope mirror pattern.", "image-effect/pinwheel", Image,
            params![
                Param::int_slider("segments", "Segments", 2, 24, 8),
                Param::slider("rotation", "Rotation", 0.0, 360.0, 0.0),
                Param::slider("zoom", "Zoom", 20.0, 300.0, 100.0),
                Param::slider("center_x_percentage", "Center X percentage", 0.0, 100.0, 50.0),
                Param::slider("center_y_percentage", "Center Y percentage", 0.0, 100.0, 50.0),
            ],
            kaleidoscope),
        def("liquify_push_smudge", "Liquify push / smudge", "Pushes and smudges pixels in a direction.", "image-effect/droplet", Image,
            params![
                Param::slider("angle", "Angle", 0.0, 360.0, 0.0),
                Param::slider("distance", "Distance", -200.0, 200.0, 40.0),
                Param::slider("radius_percentage", "Radius percentage", 1.0, 100.0, 25.0),
                Param::slider("smudge", "Smudge", 0.0, 100.0, 35.0),
                Param::slider("center_x_percentage", "Center X percentage", 0.0, 100.0, 50.0),
                Param::slider("center_y_percentage", "Center Y percentage", 0.0, 100.0, 50.0),
            ],
            liquify_push_smudge),
        def("mirror_tiles", "Mirror tiles", "Tiles the image with alternating mirrored reflections.", "image-effect/flip-horizontal", Image,
            params![
                Param::int_slider("columns", "Columns", 1, 16, 3),
                Param::int_slider("rows", "Rows", 1, 16, 3),
                Param::toggle("mirror_alternate_columns", "Mirror alternate columns", true),
                Param::toggle("mirror_alternate_rows", "Mirror alternate rows", true),
            ],
            mirror_tiles),
        def("page_curl", "Page curl", "Simulates a page curl at a corner of the image.", "image-effect/page-curl", Image,
            params![
                Param::choice("corner", "Corner", &["Top left", "Top right", "Bottom right", "Bottom left"], 2),
                Param::slider("curl_size", "Curl size", 5.0, 80.0, 28.0),
                Param::slider("curl_depth", "Curl depth", 0.0, 100.0, 55.0),
                Param::slider("shadow_strength", "Shadow strength", 0.0, 100.0, 60.0),
                Param::color("back_color", "Back color", [248, 244, 236, 255]),
            ],
            page_curl),
        def("perspective_warp", "Perspective warp", "Applies a perspective warp transformation.", "image-effect/move-diagonal", Image,
            params![
                Param::int_number("top_left_x", "Top left X", -500, 500, 0),
                Param::int_number("top_left_y", "Top left Y", -500, 500, 0),
                Param::int_number("top_right_x", "Top right X", -500, 500, 0),
                Param::int_number("top_right_y", "Top right Y", -500, 500, 0),
                Param::int_number("bottom_right_x", "Bottom right X", -500, 500, 0),
                Param::int_number("bottom_right_y", "Bottom right Y", -500, 500, 0),
                Param::int_number("bottom_left_x", "Bottom left X", -500, 500, 0),
                Param::int_number("bottom_left_y", "Bottom left Y", -500, 500, 0),
            ],
            perspective_warp),
        def("pinch_bulge", "Pinch / bulge", "Applies a pinch or bulge distortion to the image.", "app/expand", Image,
            params![
                Param::slider("strength", "Strength", -100.0, 100.0, 35.0),
                Param::slider("radius_percentage", "Radius %", 1.0, 100.0, 50.0),
                Param::slider("center_x_percentage", "Center X %", 0.0, 100.0, 50.0),
                Param::slider("center_y_percentage", "Center Y %", 0.0, 100.0, 50.0),
            ],
            pinch_bulge),
        def("polar_warp", "Polar warp", "Converts between Cartesian and polar coordinate systems.", "image-effect/orbit", Image,
            params![
                Param::choice("mode", "Mode", &["Cartesian to polar", "Polar to Cartesian"], 0),
                Param::slider("rotation", "Rotation", -360.0, 360.0, 0.0),
                Param::slider("radius_scale", "Radius scale", 20.0, 200.0, 100.0),
                Param::slider("center_x_percentage", "Center X %", 0.0, 100.0, 50.0),
                Param::slider("center_y_percentage", "Center Y %", 0.0, 100.0, 50.0),
            ],
            polar_warp),
        def("ripple_refraction", "Ripple refraction", "Applies a ripple refraction distortion effect.", "image-effect/waves", Image,
            params![
                Param::slider("amplitude", "Amplitude", 0.0, 80.0, 12.0),
                Param::slider("wavelength", "Wavelength", 4.0, 400.0, 32.0),
                Param::slider("phase", "Phase", -360.0, 360.0, 0.0),
                Param::slider("refraction", "Refraction", 0.0, 100.0, 35.0),
                Param::slider("center_x_percentage", "Center X %", 0.0, 100.0, 50.0),
                Param::slider("center_y_percentage", "Center Y %", 0.0, 100.0, 50.0),
            ],
            ripple_refraction),
        def("skew", "Skew", "Skews the image horizontally and vertically.", "image-effect/move-diagonal", Image,
            params![
                Param::slider("horizontally", "Horizontally", -89.0, 89.0, 0.0),
                Param::slider("vertically", "Vertically", -89.0, 89.0, 0.0),
                Param::toggle("auto_resize", "Auto resize", true),
            ],
            |s, v| skew(s, v.f32("horizontally"), v.f32("vertically"), v.bool("auto_resize"))),
        def("symmetry", "Symmetry", "Creates bilateral symmetry by mirroring one half of the image.", "image-effect/flip-horizontal", Image,
            params![Param::choice("direction", "Direction", &["Left \u{2192} Right", "Right \u{2192} Left", "Top \u{2192} Bottom", "Bottom \u{2192} Top"], 0)],
            |s, v| symmetry(s, v.choice("direction"))),
        def("tile_repeat", "Tile repeat", "Tiles the image into a grid of smaller copies.", "app/split", Image,
            params![Param::int_slider("columns", "Columns", 2, 10, 3), Param::int_slider("rows", "Rows", 2, 10, 3)],
            |s, v| tile_repeat(s, v.int("columns"), v.int("rows"))),
        def("tile_shuffle", "Tile Shuffle", "Divides the image into a grid and randomly rearranges the tiles.", "image-effect/shuffle", Image,
            params![
                Param::int_slider("columns", "Columns", 2, 20, 4),
                Param::int_slider("rows", "Rows", 2, 20, 4),
                Param::slider("gap", "Gap", 0.0, 10.0, 0.0),
                Param::color("gap_color", "Gap Color", [0, 0, 0, 255]),
            ],
            |s, v| tile_shuffle(s, v.int("columns"), v.int("rows"), 42, v.f32("gap"), v.color("gap_color"))),
        def("twirl", "Twirl", "Applies a twirl distortion to the image.", "image-effect/pinwheel", Image,
            params![
                Param::slider("angle", "Angle", -360.0, 360.0, 90.0),
                Param::slider("radius_percentage", "Radius %", 1.0, 100.0, 50.0),
                Param::slider("center_x_percentage", "Center X %", 0.0, 100.0, 50.0),
                Param::slider("center_y_percentage", "Center Y %", 0.0, 100.0, 50.0),
            ],
            twirl),
        def("wave_distortion", "Wave distortion", "Applies a sine wave distortion to the image.", "image-effect/waves", Image,
            params![
                Param::int_slider("amplitude", "Amplitude", 1, 100, 20),
                Param::int_slider("wavelength", "Wavelength", 10, 500, 100),
                Param::choice("direction", "Direction", &["Horizontal", "Vertical", "Both"], 0),
            ],
            |s, v| wave_distortion(s, v.int("amplitude"), v.int("wavelength"), v.choice("direction"))),
    ]
}

// ----- editor operations -----

/// `AutoCropImageEffect` with the top-left pixel as the background (`EditorCore.AutoCrop`): the image cropped to
/// the pixels that differ from it by more than `tolerance` in a channel, and the offset of the crop. A uniform
/// image becomes 1 x 1 transparent pixel.
pub fn auto_crop(source: &RgbaImage, tolerance: u8) -> (RgbaImage, (u32, u32)) {
    let s = Src::new(source);
    let background = s.at(0, 0);
    let t = tolerance as i32;
    let differs = |p: Px| (0..4).any(|i| (p[i] as i32 - background[i] as i32).abs() > t);
    let (mut min_x, mut min_y, mut max_x, mut max_y) = (s.w, s.h, 0usize, 0usize);
    let mut any = false;
    for y in 0..s.h {
        for x in 0..s.w {
            if differs(s.at(x, y)) {
                any = true;
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
        }
    }
    if !any {
        return (transparent(1, 1), (0, 0));
    }
    let image = image::imageops::crop_imm(source, min_x as u32, min_y as u32, (max_x - min_x + 1) as u32, (max_y - min_y + 1) as u32).to_image();
    (image, (min_x as u32, min_y as u32))
}

/// `CropImageEffect`: the rectangle clamped to the image; an empty one gives a copy.
pub fn crop(source: &RgbaImage, x: i32, y: i32, width: i32, height: i32) -> RgbaImage {
    let (w, h) = (source.width() as i32, source.height() as i32);
    let cx = x.clamp(0, w);
    let cy = y.clamp(0, h);
    let cw = width.clamp(0, w - cx);
    let ch = height.clamp(0, h - cy);
    if cw <= 0 || ch <= 0 {
        return source.clone();
    }
    image::imageops::crop_imm(source, cx as u32, cy as u32, cw as u32, ch as u32).to_image()
}

pub fn flip(source: &RgbaImage, horizontally: bool, vertically: bool) -> RgbaImage {
    match (horizontally, vertically) {
        (true, true) => image::imageops::rotate180(source),
        (true, false) => image::imageops::flip_horizontal(source),
        (false, true) => image::imageops::flip_vertical(source),
        (false, false) => source.clone(),
    }
}

pub fn rotate_90_clockwise(source: &RgbaImage) -> RgbaImage {
    image::imageops::rotate90(source)
}

pub fn rotate_90_counter_clockwise(source: &RgbaImage) -> RgbaImage {
    image::imageops::rotate270(source)
}

pub fn rotate_180(source: &RgbaImage) -> RgbaImage {
    image::imageops::rotate180(source)
}

/// `RotateImageEffect`: clockwise by `angle` degrees about the center. With `auto_resize` the canvas grows to hold
/// the turned image (a multiple of 90 degrees turns the pixels exactly), else it keeps its size and clips.
pub fn rotate(source: &RgbaImage, angle: f32, auto_resize: bool) -> RgbaImage {
    if angle % 90.0 == 0.0 && auto_resize {
        return match (angle as i32).rem_euclid(360) {
            90 => rotate_90_clockwise(source),
            180 => rotate_180(source),
            270 => rotate_90_counter_clockwise(source),
            _ => source.clone(),
        };
    }
    let (w, h) = (source.width() as f32, source.height() as f32);
    let (nw, nh) = if auto_resize { rotated_size(w, h, angle) } else { (source.width(), source.height()) };
    let mut target = filled_pixmap(nw, nh, TRANSPARENT);
    let transform = Transform::from_translate(-w / 2.0, -h / 2.0).post_rotate(angle).post_translate(nw as f32 / 2.0, nh as f32 / 2.0);
    draw(&mut target, &to_pixmap(source), transform);
    from_pixmap(&target)
}

/// The size of a `w` x `h` image turned by `angle` degrees: its turned bounds, rounded up.
pub fn rotated_size(w: f32, h: f32, angle: f32) -> (u32, u32) {
    let (sin, cos) = angle.to_radians().sin_cos();
    let bw = (w * cos).abs() + (h * sin).abs();
    let bh = (w * sin).abs() + (h * cos).abs();
    // Rounding noise (1e-5 off a whole number) must not add a pixel.
    let up = |v: f32| ((v - 1e-3).ceil().max(1.0)) as u32;
    (up(bw), up(bh))
}

/// `ImageHelpers.ResizeCanvas`: `left`, `top`, `right` and `bottom` pixels added (negative ones cut), filled
/// with `background` under the image.
pub fn resize_canvas(source: &RgbaImage, top: i32, right: i32, bottom: i32, left: i32, background: Px) -> RgbaImage {
    let nw = source.width() as i64 + left as i64 + right as i64;
    let nh = source.height() as i64 + top as i64 + bottom as i64;
    if nw <= 0 || nh <= 0 {
        return source.clone();
    }
    let s = Src::new(source);
    par_rows(nw as usize, nh as usize, |y, row| {
        let sy = y as i64 - top as i64;
        for (x, p) in row.iter_mut().enumerate() {
            let sx = x as i64 - left as i64;
            *p = if sy >= 0 && sy < s.h as i64 && sx >= 0 && sx < s.w as i64 {
                over(background, s.at(sx as usize, sy as usize))
            } else {
                background
            };
        }
    })
}

/// Which side a resize with "Maintain aspect ratio" keeps when both are given
/// (`ResizeImageEffectAspectRatioAnchor`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResizeAnchor {
    /// Scales so the image covers both sizes.
    LargestDimension,
    Width,
    Height,
}

/// `ResizeImageEffect.ResolveTargetSize`: 0 means "keep" (or "from the other side" with the aspect ratio).
pub fn resize_target_size(sw: u32, sh: u32, width: i32, height: i32, maintain: bool, anchor: ResizeAnchor) -> (u32, u32) {
    let (sw, sh) = (sw.max(1) as f64, sh.max(1) as f64);
    let w = width.max(0) as f64;
    let h = height.max(0) as f64;
    let round = |v: f64| round_half_even_f64(v).max(1.0) as u32;
    if !maintain {
        return (if w > 0.0 { w as u32 } else { sw as u32 }, if h > 0.0 { h as u32 } else { sh as u32 });
    }
    match (w > 0.0, h > 0.0) {
        (false, false) => (sw as u32, sh as u32),
        (false, true) => (round(h / sh * sw), h as u32),
        (true, false) => (w as u32, round(w / sw * sh)),
        (true, true) => match anchor {
            ResizeAnchor::Width => (w as u32, round(w / sw * sh)),
            ResizeAnchor::Height => (round(h / sh * sw), h as u32),
            ResizeAnchor::LargestDimension => {
                let scale = (w / sw).max(h / sh);
                (round(sw * scale), round(sh * scale))
            }
        },
    }
}

/// The target size of the Resize image effect: the side the user changed last anchors the aspect ratio
/// (`EffectDefinition.ResolveResizeImageAspectRatioAnchor`).
pub(super) fn resize_size_for(source: &RgbaImage, v: &Values) -> (u32, u32) {
    let anchor = match v.changed_last("width", "height") {
        std::cmp::Ordering::Equal => ResizeAnchor::LargestDimension,
        std::cmp::Ordering::Less => ResizeAnchor::Width,
        std::cmp::Ordering::Greater => ResizeAnchor::Height,
    };
    resize_target_size(source.width(), source.height(), v.int("width"), v.int("height"), v.bool("maintain_aspect_ratio"), anchor)
}

/// Resizes with a Catmull-Rom filter (`SKCubicResampler.CatmullRom`), on premultiplied colors so transparent
/// pixels do not bleed their color into the edges.
pub fn resize_image(source: &RgbaImage, width: u32, height: u32) -> RgbaImage {
    let (width, height) = (width.max(1), height.max(1));
    if (width, height) == source.dimensions() {
        return source.clone();
    }
    let premultiplied = image::Rgba32FImage::from_fn(source.width(), source.height(), |x, y| {
        let [r, g, b, a] = source.get_pixel(x, y).0;
        let a = a as f32 / 255.0;
        image::Rgba([r as f32 / 255.0 * a, g as f32 / 255.0 * a, b as f32 / 255.0 * a, a])
    });
    let resized = image::imageops::resize(&premultiplied, width, height, image::imageops::FilterType::CatmullRom);
    RgbaImage::from_fn(width, height, |x, y| {
        let [r, g, b, a] = resized.get_pixel(x, y).0;
        let a = a.clamp(0.0, 1.0);
        if a <= 0.0 {
            return image::Rgba([0, 0, 0, 0]);
        }
        let c = |v: f32| ((v / a).clamp(0.0, 1.0) * 255.0).round() as u8;
        image::Rgba([c(r), c(g), c(b), (a * 255.0).round() as u8])
    })
}

// ----- image effects -----

/// `ScaleImageEffect`: a percentage of 0 follows the other side.
fn scale(source: &RgbaImage, width_percentage: f32, height_percentage: f32) -> RgbaImage {
    if width_percentage <= 0.0 && height_percentage <= 0.0 {
        return source.clone();
    }
    let (sw, sh) = (source.width() as f64, source.height() as f64);
    let mut w = round_half_even_f64((width_percentage / 100.0 * source.width() as f32) as f64) as i64;
    let mut h = round_half_even_f64((height_percentage / 100.0 * source.height() as f32) as f64) as i64;
    if w == 0 {
        w = round_half_even_f64((h as f32 / sh as f32 * sw as f32) as f64) as i64;
    } else if h == 0 {
        h = round_half_even_f64((w as f32 / sw as f32 * sh as f32) as f64) as i64;
    }
    if w <= 0 || h <= 0 {
        return source.clone();
    }
    resize_image(source, w as u32, h as u32)
}

/// `RoundedCornersImageEffect`: the image clipped to an antialiased rounded rectangle.
fn rounded_corners(source: &RgbaImage, radius: i32) -> RgbaImage {
    if radius <= 0 {
        return source.clone();
    }
    let (w, h) = (source.width() as f32, source.height() as f32);
    let r = (radius as f32).min(w / 2.0).min(h / 2.0);
    const K: f32 = 0.552_284_8;
    let mut pb = tiny_skia::PathBuilder::new();
    pb.move_to(r, 0.0);
    pb.line_to(w - r, 0.0);
    pb.cubic_to(w - r + r * K, 0.0, w, r - r * K, w, r);
    pb.line_to(w, h - r);
    pb.cubic_to(w, h - r + r * K, w - r + r * K, h, w - r, h);
    pb.line_to(r, h);
    pb.cubic_to(r - r * K, h, 0.0, h - r + r * K, 0.0, h - r);
    pb.line_to(0.0, r);
    pb.cubic_to(0.0, r - r * K, r - r * K, 0.0, r, 0.0);
    pb.close();
    let Some(path) = pb.finish() else { return source.clone() };
    let Some(mut mask) = tiny_skia::Mask::new(source.width(), source.height()) else { return source.clone() };
    mask.fill_path(&path, tiny_skia::FillRule::Winding, true, Transform::identity());
    let mut out = source.clone();
    for (p, m) in out.pixels_mut().zip(mask.data()) {
        p.0[3] = ((p.0[3] as u32 * *m as u32 + 127) / 255) as u8;
    }
    out
}

fn cylinder_wrap(source: &RgbaImage, v: &Values) -> RgbaImage {
    let curvature = v.f32("curvature").clamp(0.0, 100.0) / 100.0;
    if curvature <= 0.0 {
        return source.clone();
    }
    let vertical = v.choice("orientation") == 0;
    let shading = v.f32("edge_shading").clamp(0.0, 100.0) / 100.0;
    let max_angle = 0.12 + curvature * 1.28;
    let sin_max = max_angle.sin();
    let s = Src::new(source);
    let width_range = (s.w as f32 - 1.0).max(1.0);
    let height_range = (s.h as f32 - 1.0).max(1.0);
    par_rows(s.w, s.h, |y, row| {
        for (x, p) in row.iter_mut().enumerate() {
            let (sample_x, sample_y, angle);
            if vertical {
                let projected = (x as f32 / width_range) * 2.0 - 1.0;
                angle = (projected * sin_max).clamp(-1.0, 1.0).asin();
                sample_x = ((angle / max_angle) + 1.0) * 0.5 * width_range;
                sample_y = y as f32;
            } else {
                let projected = (y as f32 / height_range) * 2.0 - 1.0;
                angle = (projected * sin_max).clamp(-1.0, 1.0).asin();
                sample_x = x as f32;
                sample_y = ((angle / max_angle) + 1.0) * 0.5 * height_range;
            }
            let shade = 1.0 - shading * (1.0 - angle.cos()) * 0.65;
            *p = multiply_rgb(s.bilinear(sample_x, sample_y), shade);
        }
    })
}

/// `DisplacementMapImageEffect`: red moves pixels along X and green along Y, from the map file or, without one,
/// from the image itself.
fn displacement_map(source: &RgbaImage, v: &Values) -> RgbaImage {
    let (ax, ay) = (v.f32("amount_x"), v.f32("amount_y"));
    if ax.abs() < 0.0001 && ay.abs() < 0.0001 {
        return source.clone();
    }
    let map_image = load_map(v.text("map_file_path"));
    let map = map_image.as_ref().map_or_else(|| Src::new(source), Src::new);
    let s = Src::new(source);
    let scale = |c: usize, from: usize, to: usize| -> usize {
        if to <= 1 || from <= 1 {
            return 0;
        }
        (round_half_even(c as f32 * (to - 1) as f32 / (from - 1) as f32) as i64).clamp(0, to as i64 - 1) as usize
    };
    par_rows(s.w, s.h, |y, row| {
        let my = scale(y, s.h, map.h);
        for (x, p) in row.iter_mut().enumerate() {
            let m = map.at(scale(x, s.w, map.w), my);
            let dx = (m[0] as f32 / 255.0 - 0.5) * 2.0 * ax;
            let dy = (m[1] as f32 / 255.0 - 0.5) * 2.0 * ay;
            let sx = (round_half_even(x as f32 + dx) as i64).clamp(0, s.w as i64 - 1) as usize;
            let sy = (round_half_even(y as f32 + dy) as i64).clamp(0, s.h as i64 - 1) as usize;
            *p = s.at(sx, sy);
        }
    })
}

fn load_map(path: &str) -> Option<RgbaImage> {
    let path = expand_env_vars(path);
    if path.trim().is_empty() {
        return None;
    }
    crate::load_image(std::path::Path::new(&path)).ok().filter(|m| m.width() > 0 && m.height() > 0)
}

/// `Environment.ExpandEnvironmentVariables`: `%NAME%` replaced by the variable, left as it is when unset.
fn expand_env_vars(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find('%') {
            Some(end) => match std::env::var(&after[..end]) {
                Ok(value) if end > 0 => {
                    out.push_str(&value);
                    rest = &after[end + 1..];
                }
                _ => {
                    out.push('%');
                    rest = after;
                }
            },
            None => {
                out.push('%');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

fn fisheye_lens(source: &RgbaImage, v: &Values) -> RgbaImage {
    let strength = v.f32("strength").clamp(0.0, 100.0) / 100.0;
    if strength <= 0.0 {
        return source.clone();
    }
    let s = Src::new(source);
    let radius = (s.w.min(s.h) as f32 * v.f32("radius_percentage").clamp(1.0, 100.0) / 100.0).max(1.0);
    let cx = percentage_to(s.w as u32, v.f32("center_x_percentage"));
    let cy = percentage_to(s.h as u32, v.f32("center_y_percentage"));
    let exponent = 1.0 + strength * 2.4;
    par_rows(s.w, s.h, |y, row| {
        for (x, p) in row.iter_mut().enumerate() {
            let dx = x as f32 - cx;
            let dy = y as f32 - cy;
            let distance = (dx * dx + dy * dy).sqrt();
            if distance <= 0.0001 || distance >= radius {
                *p = s.at(x, y);
                continue;
            }
            let sample_distance = (distance / radius).powf(exponent) * radius;
            let k = sample_distance / distance;
            *p = s.bilinear(cx + dx * k, cy + dy * k);
        }
    })
}

fn fold_crease_warp(source: &RgbaImage, v: &Values) -> RgbaImage {
    let folds = v.int("fold_count").clamp(1, 10) as f32;
    let depth = v.f32("fold_depth").clamp(0.0, 100.0) / 100.0;
    if depth <= 0.0 {
        return source.clone();
    }
    let vertical = v.choice("orientation") == 0;
    let shadow = v.f32("shadow_strength").clamp(0.0, 100.0) / 100.0;
    let s = Src::new(source);
    let span = (if vertical { s.w } else { s.h } as f32 - 1.0).max(1.0) / folds;
    let displacement = span * (0.06 + depth * 0.22);
    par_rows(s.w, s.h, |y, row| {
        for (x, p) in row.iter_mut().enumerate() {
            let primary = if vertical { x } else { y } as f32;
            let phase = (primary / span.max(1.0)) * PI;
            let offset = phase.sin() * displacement;
            let (sx, sy) = if vertical { (x as f32 + offset, y as f32) } else { (x as f32, y as f32 + offset) };
            let curvature = phase.sin().abs();
            let slope = phase.cos();
            let shade = 1.0 - shadow * curvature * 0.22 + shadow * slope * 0.08;
            *p = multiply_rgb(s.bilinear(sx, sy), shade);
        }
    })
}

fn glass_sphere(source: &RgbaImage, v: &Values) -> RgbaImage {
    let s = Src::new(source);
    let refraction = v.f32("refraction");
    let (cx, cy) = (s.w as f32 / 2.0, s.h as f32 / 2.0);
    let radius = s.w.min(s.h) as f32 * v.f32("radius") / 200.0;
    let radius2 = radius * radius;
    par_rows(s.w, s.h, |y, row| {
        for (x, p) in row.iter_mut().enumerate() {
            *p = s.at(x, y);
            let dx = x as f32 - cx;
            let dy = y as f32 - cy;
            let dist2 = dx * dx + dy * dy;
            if dist2 >= radius2 {
                continue;
            }
            let dist = dist2.sqrt();
            let theta = (dist / radius).asin();
            let new_dist = radius * (theta * refraction).sin() / (theta + 0.0001).sin();
            let ratio = if dist > 0.0001 { new_dist / dist } else { 1.0 };
            // `(int)` truncates toward zero.
            let sx = (cx + dx * ratio) as i64;
            let sy = (cy + dy * ratio) as i64;
            if sx >= 0 && (sx as usize) < s.w && sy >= 0 && (sy as usize) < s.h {
                *p = s.at(sx as usize, sy as usize);
            }
        }
    })
}

fn kaleidoscope(source: &RgbaImage, v: &Values) -> RgbaImage {
    let segments = v.int("segments").clamp(2, 24);
    let zoom = v.f32("zoom").clamp(20.0, 300.0) / 100.0;
    let rotation = v.f32("rotation").to_radians();
    let s = Src::new(source);
    let cx = percentage_to(s.w as u32, v.f32("center_x_percentage"));
    let cy = percentage_to(s.h as u32, v.f32("center_y_percentage"));
    let segment_angle = (PI * 2.0) / segments as f32;
    par_rows(s.w, s.h, |y, row| {
        for (x, p) in row.iter_mut().enumerate() {
            let dx = (x as f32 - cx) / zoom;
            let dy = (y as f32 - cy) / zoom;
            let distance = (dx * dx + dy * dy).sqrt();
            let angle = wrap_angle(dy.atan2(dx) - rotation);
            let index = (angle / segment_angle).floor() as i32;
            let mut local = angle - index as f32 * segment_angle;
            if index & 1 == 1 {
                local = segment_angle - local;
            }
            let sample_angle = local + rotation;
            *p = s.bilinear(cx + sample_angle.cos() * distance, cy + sample_angle.sin() * distance);
        }
    })
}

fn liquify_push_smudge(source: &RgbaImage, v: &Values) -> RgbaImage {
    let distance = v.f32("distance").clamp(-200.0, 200.0);
    if distance.abs() <= 0.01 {
        return source.clone();
    }
    let s = Src::new(source);
    let radius = (s.w.min(s.h) as f32 * v.f32("radius_percentage").clamp(1.0, 100.0) / 100.0).max(1.0);
    let smudge = v.f32("smudge").clamp(0.0, 100.0) / 100.0;
    let samples = 1 + round_half_even(smudge * 5.0) as i32;
    let (dir_y, dir_x) = v.f32("angle").to_radians().sin_cos();
    let cx = percentage_to(s.w as u32, v.f32("center_x_percentage"));
    let cy = percentage_to(s.h as u32, v.f32("center_y_percentage"));
    par_rows(s.w, s.h, |y, row| {
        for (x, p) in row.iter_mut().enumerate() {
            let dx = x as f32 - cx;
            let dy = y as f32 - cy;
            let point_distance = (dx * dx + dy * dy).sqrt();
            if point_distance >= radius {
                *p = s.at(x, y);
                continue;
            }
            let mut influence = 1.0 - smooth_step(0.0, 1.0, point_distance / radius);
            influence *= influence;
            let push = distance * influence;
            if samples <= 1 {
                *p = s.bilinear(x as f32 - dir_x * push, y as f32 - dir_y * push);
                continue;
            }
            let mut sum = [0f32; 4];
            for i in 0..samples {
                let t = i as f32 / (samples - 1) as f32;
                let offset = push * (1.0 - t * smudge);
                let c = s.bilinear(x as f32 - dir_x * offset, y as f32 - dir_y * offset);
                for k in 0..4 {
                    sum[k] += c[k] as f32;
                }
            }
            let inv = 1.0 / samples as f32;
            *p = std::array::from_fn(|k| to_byte(sum[k] * inv));
        }
    })
}

fn mirror_tiles(source: &RgbaImage, v: &Values) -> RgbaImage {
    let columns = v.int("columns").clamp(1, 16);
    let rows = v.int("rows").clamp(1, 16);
    let (mirror_columns, mirror_rows) = (v.bool("mirror_alternate_columns"), v.bool("mirror_alternate_rows"));
    if columns == 1 && rows == 1 && !mirror_columns && !mirror_rows {
        return source.clone();
    }
    let s = Src::new(source);
    let local = |i: usize, len: usize, count: i32, mirror: bool| -> f32 {
        let tiled = ((i as f32 + 0.5) / len as f32) * count as f32;
        let tile = (tiled.floor() as i32).clamp(0, count - 1);
        let mut l = tiled - tile as f32;
        if tile == count - 1 {
            l = l.min(1.0);
        }
        if mirror && tile & 1 == 1 {
            l = 1.0 - l;
        }
        l * len.saturating_sub(1) as f32
    };
    par_rows(s.w, s.h, |y, row| {
        let sy = local(y, s.h, rows, mirror_rows);
        for (x, p) in row.iter_mut().enumerate() {
            *p = s.bilinear(local(x, s.w, columns, mirror_columns), sy);
        }
    })
}

fn page_curl(source: &RgbaImage, v: &Values) -> RgbaImage {
    let s = Src::new(source);
    let (w, h) = (s.w as f32, s.h as f32);
    let corner = v.choice("corner");
    let curl_size = (w.min(h) * v.f32("curl_size").clamp(5.0, 80.0) / 100.0).max(12.0);
    let depth = v.f32("curl_depth").clamp(0.0, 100.0) / 100.0;
    let shadow = v.f32("shadow_strength").clamp(0.0, 100.0) / 100.0;
    let back = v.color("back_color");
    let fold_line = curl_size * (0.78 + depth * 0.22);
    let shadow_width = (curl_size * (0.08 + shadow * 0.20 + depth * 0.10)).max(4.0);
    // To and from the coordinates of the curled corner (`ToCornerLocal`, `FromCornerLocal`); the map is its own inverse.
    let local = move |x: f32, y: f32| -> (f32, f32) {
        match corner {
            0 => (x, y),
            1 => ((w - 1.0) - x, y),
            2 => ((w - 1.0) - x, (h - 1.0) - y),
            _ => (x, (h - 1.0) - y),
        }
    };
    par_rows(s.w, s.h, |y, row| {
        for (x, p) in row.iter_mut().enumerate() {
            let original = s.at(x, y);
            let (lx, ly) = local(x as f32, y as f32);
            if lx > curl_size + shadow_width || ly > curl_size + shadow_width {
                *p = original;
                continue;
            }
            let diagonal = lx + ly;
            *p = if diagonal <= fold_line {
                let (sx, sy) = local(fold_line - ly, fold_line - lx);
                let reflected = s.bilinear(sx, sy);
                let mix = 0.28 + depth * 0.28 + (1.0 - diagonal / fold_line) * 0.18;
                let curled = blend(reflected, back, mix);
                let highlight = (0.05 + depth * 0.09) * smooth_step(fold_line * 0.55, 0.0, diagonal);
                blend(curled, [255, 255, 255, curled[3]], highlight)
            } else if diagonal < fold_line + shadow_width {
                let fade = 1.0 - (diagonal - fold_line) / shadow_width;
                multiply_rgb(original, 1.0 - shadow * fade * 0.42)
            } else {
                original
            };
        }
    })
}

fn perspective_warp(source: &RgbaImage, v: &Values) -> RgbaImage {
    let keys = ["top_left_x", "top_left_y", "top_right_x", "top_right_y", "bottom_right_x", "bottom_right_y", "bottom_left_x", "bottom_left_y"];
    let o: Vec<f64> = keys.iter().map(|k| v.int(k) as f64).collect();
    if o.iter().all(|&d| d == 0.0) {
        return source.clone();
    }
    let s = Src::new(source);
    let (right, bottom) = ((s.w - 1) as f64, (s.h - 1) as f64);
    let src_quad = [(0.0, 0.0), (right, 0.0), (right, bottom), (0.0, bottom)];
    let dst_quad = [(o[0], o[1]), (right + o[2], o[3]), (right + o[4], bottom + o[5]), (o[6], bottom + o[7])];
    // Maps output pixels back to the source.
    let Some(m) = homography(&dst_quad, &src_quad) else { return source.clone() };
    par_rows(s.w, s.h, |y, row| {
        for (x, p) in row.iter_mut().enumerate() {
            let (xf, yf) = (x as f64, y as f64);
            let wd = m[6] * xf + m[7] * yf + m[8];
            if wd.abs() < 1e-8 {
                *p = TRANSPARENT;
                continue;
            }
            let sx = ((m[0] * xf + m[1] * yf + m[2]) / wd) as f32;
            let sy = ((m[3] * xf + m[4] * yf + m[5]) / wd) as f32;
            if !(sx >= 0.0 && sy >= 0.0 && sx as f64 <= right && sy as f64 <= bottom) {
                *p = TRANSPARENT;
                continue;
            }
            let ix = (round_half_even_f64(sx as f64) as i64).clamp(0, right as i64) as usize;
            let iy = (round_half_even_f64(sy as f64) as i64).clamp(0, bottom as i64) as usize;
            *p = s.at(ix, iy);
        }
    })
}

/// The projective map taking each `src` corner to its `dst` corner (`TryComputeHomography`), row-major 3 x 3.
fn homography(src: &[(f64, f64); 4], dst: &[(f64, f64); 4]) -> Option<[f64; 9]> {
    let mut a = [[0f64; 9]; 8];
    for i in 0..4 {
        let (x, y) = src[i];
        let (u, w) = dst[i];
        a[i * 2] = [x, y, 1.0, 0.0, 0.0, 0.0, -u * x, -u * y, u];
        a[i * 2 + 1] = [0.0, 0.0, 0.0, x, y, 1.0, -w * x, -w * y, w];
    }
    // Gauss-Jordan elimination with partial pivoting.
    for col in 0..8 {
        let pivot = (col..8).max_by(|&r1, &r2| a[r1][col].abs().total_cmp(&a[r2][col].abs()))?;
        if a[pivot][col].abs() < 1e-12 {
            return None;
        }
        a.swap(col, pivot);
        let div = a[col][col];
        for value in &mut a[col][col..] {
            *value /= div;
        }
        for r in 0..8 {
            if r == col {
                continue;
            }
            let factor = a[r][col];
            if factor.abs() < 1e-12 {
                continue;
            }
            for j in col..9 {
                a[r][j] -= factor * a[col][j];
            }
        }
    }
    let mut h = [0f64; 9];
    for i in 0..8 {
        h[i] = a[i][8];
    }
    h[8] = 1.0;
    Some(h)
}

fn pinch_bulge(source: &RgbaImage, v: &Values) -> RgbaImage {
    let s = Src::new(source);
    let (right, bottom) = (s.w as i64 - 1, s.h as i64 - 1);
    let radius = (s.w.min(s.h) as f32 * v.f32("radius_percentage").clamp(1.0, 100.0) / 100.0).max(1.0);
    let cx = v.f32("center_x_percentage").clamp(0.0, 100.0) / 100.0 * right as f32;
    let cy = v.f32("center_y_percentage").clamp(0.0, 100.0) / 100.0 * bottom as f32;
    let strength = v.f32("strength").clamp(-100.0, 100.0) / 100.0;
    if strength.abs() < 0.0001 {
        return source.clone();
    }
    par_rows(s.w, s.h, |y, row| {
        for (x, p) in row.iter_mut().enumerate() {
            let dx = x as f32 - cx;
            let dy = y as f32 - cy;
            let dist = (dx * dx + dy * dy).sqrt();
            if dist >= radius || dist <= 0.0001 {
                *p = s.at(x, y);
                continue;
            }
            let n = dist / radius;
            let amount = (1.0 + strength * (1.0 - n * n)).max(0.05);
            let k = (dist / amount) / dist;
            let sx = (round_half_even(cx + dx * k) as i64).clamp(0, right) as usize;
            let sy = (round_half_even(cy + dy * k) as i64).clamp(0, bottom) as usize;
            *p = s.at(sx, sy);
        }
    })
}

fn polar_warp(source: &RgbaImage, v: &Values) -> RgbaImage {
    let s = Src::new(source);
    let to_polar = v.choice("mode") == 0;
    let radius_scale = v.f32("radius_scale").clamp(20.0, 200.0) / 100.0;
    let rotation = v.f32("rotation").to_radians();
    let cx = percentage_to(s.w as u32, v.f32("center_x_percentage"));
    let cy = percentage_to(s.h as u32, v.f32("center_y_percentage"));
    let max_radius = ((s.w as f32 - 1.0).min(s.h as f32 - 1.0) * 0.5) * radius_scale;
    if max_radius <= 0.5 {
        return source.clone();
    }
    let width_range = (s.w as f32 - 1.0).max(1.0);
    let height_range = (s.h as f32 - 1.0).max(1.0);
    par_rows(s.w, s.h, |y, row| {
        for (x, p) in row.iter_mut().enumerate() {
            if to_polar {
                let angle = (x as f32 / width_range) * PI * 2.0 + rotation;
                let r = (y as f32 / height_range) * max_radius;
                *p = s.bilinear_or_transparent(cx + angle.cos() * r, cy + angle.sin() * r);
                continue;
            }
            let dx = x as f32 - cx;
            let dy = y as f32 - cy;
            let distance = (dx * dx + dy * dy).sqrt();
            if distance > max_radius {
                *p = TRANSPARENT;
                continue;
            }
            let angle = wrap_angle(dy.atan2(dx) - rotation);
            *p = s.bilinear((angle / (PI * 2.0)) * width_range, (distance / max_radius) * height_range);
        }
    })
}

fn ripple_refraction(source: &RgbaImage, v: &Values) -> RgbaImage {
    let amplitude = v.f32("amplitude").clamp(0.0, 80.0);
    if amplitude <= 0.01 {
        return source.clone();
    }
    let s = Src::new(source);
    let wavelength = v.f32("wavelength").clamp(4.0, 400.0);
    let phase = v.f32("phase").to_radians();
    let refraction = v.f32("refraction").clamp(0.0, 100.0) / 100.0;
    let cx = percentage_to(s.w as u32, v.f32("center_x_percentage"));
    let cy = percentage_to(s.h as u32, v.f32("center_y_percentage"));
    let wave_scale = (PI * 2.0) / wavelength;
    par_rows(s.w, s.h, |y, row| {
        for (x, p) in row.iter_mut().enumerate() {
            let dx = x as f32 - cx;
            let dy = y as f32 - cy;
            let distance = (dx * dx + dy * dy).sqrt();
            if distance <= 0.0001 {
                *p = s.at(x, y);
                continue;
            }
            let wave = distance * wave_scale + phase;
            let sample_distance = distance + wave.sin() * amplitude + wave.cos() * amplitude * refraction * 0.35;
            let k = sample_distance / distance;
            *p = s.bilinear(cx + dx * k, cy + dy * k);
        }
    })
}

/// `SkewImageEffect`: shears by the tangents of the angles; with `auto_resize` the canvas grows to hold it.
fn skew(source: &RgbaImage, horizontally: f32, vertically: f32, auto_resize: bool) -> RgbaImage {
    if horizontally == 0.0 && vertically == 0.0 {
        return source.clone();
    }
    let kx = (horizontally as f64).to_radians().tan() as f32;
    let ky = (vertically as f64).to_radians().tan() as f32;
    let (w, h) = (source.width() as f32, source.height() as f32);
    let corners = [(0.0, 0.0), (w, 0.0), (w, h), (0.0, h)].map(|(x, y)| (x + kx * y, ky * x + y));
    let min_x = corners.iter().map(|c| c.0).fold(f32::MAX, f32::min);
    let min_y = corners.iter().map(|c| c.1).fold(f32::MAX, f32::min);
    let max_x = corners.iter().map(|c| c.0).fold(f32::MIN, f32::max);
    let max_y = corners.iter().map(|c| c.1).fold(f32::MIN, f32::max);
    let (nw, nh, ox, oy) = if auto_resize {
        (((max_x - min_x).ceil().max(1.0)) as u32, ((max_y - min_y).ceil().max(1.0)) as u32, -min_x, -min_y)
    } else {
        (source.width(), source.height(), 0.0, 0.0)
    };
    // Huge angles near 89 degrees make enormous canvases; keep within what a pixmap can hold.
    let (nw, nh) = (nw.min(32_767), nh.min(32_767));
    let mut target = filled_pixmap(nw, nh, TRANSPARENT);
    draw(&mut target, &to_pixmap(source), Transform::from_row(1.0, ky, kx, 1.0, ox, oy));
    from_pixmap(&target)
}

/// `SymmetryImageEffect`: one half drawn mirrored over the other.
fn symmetry(source: &RgbaImage, direction: usize) -> RgbaImage {
    let s = Src::new(source);
    let (w, h) = (s.w, s.h);
    par_rows(w, h, |y, row| {
        for (x, p) in row.iter_mut().enumerate() {
            let own = s.at(x, y);
            // The middle column or row of an odd size stays as it is.
            *p = match direction {
                // Left to right: the right half shows the left half mirrored.
                0 if x >= w.div_ceil(2) => over(own, s.at(w - 1 - x, y)),
                1 if x < w / 2 => over(own, s.at(w - 1 - x, y)),
                2 if y >= h.div_ceil(2) => over(own, s.at(x, h - 1 - y)),
                3 if y < h / 2 => over(own, s.at(x, h - 1 - y)),
                _ => own,
            };
        }
    })
}

/// `TileRepeatImageEffect`: the image shrunk into a grid of copies.
fn tile_repeat(source: &RgbaImage, columns: i32, rows: i32) -> RgbaImage {
    let (cols, rows) = (columns.max(1), rows.max(1));
    let (w, h) = (source.width() as f32, source.height() as f32);
    let (tile_w, tile_h) = (w / cols as f32, h / rows as f32);
    let tile = to_pixmap(&resize_image(source, tile_w.round().max(1.0) as u32, tile_h.round().max(1.0) as u32));
    let full = tiny_skia::Rect::from_xywh(0.0, 0.0, tile.width() as f32, tile.height() as f32).expect("non-empty");
    let mut target = filled_pixmap(source.width(), source.height(), TRANSPARENT);
    for r in 0..rows {
        for c in 0..cols {
            let Some(dst) = tiny_skia::Rect::from_ltrb(c as f32 * tile_w, r as f32 * tile_h, (c + 1) as f32 * tile_w, (r + 1) as f32 * tile_h) else {
                continue;
            };
            draw_rect(&mut target, &tile, full, dst);
        }
    }
    from_pixmap(&target)
}

/// `TileShuffleImageEffect`: the grid's tiles in an order shuffled with a fixed seed, `gap` pixels apart.
fn tile_shuffle(source: &RgbaImage, columns: i32, rows: i32, seed: i32, gap: f32, gap_color: Px) -> RgbaImage {
    let cols = columns.clamp(1, 100);
    let rows = rows.clamp(1, 100);
    let gap = gap.clamp(0.0, 50.0);
    let total = (cols * rows) as usize;
    let mut indices: Vec<usize> = (0..total).collect();
    // Fisher-Yates driven by the C# xorshift on a 32-bit signed int.
    let mut rng: i32 = if seed == 0 { 1 } else { seed };
    for i in (1..total).rev() {
        rng ^= rng.wrapping_shl(13);
        rng ^= rng >> 17;
        rng ^= rng.wrapping_shl(5);
        let j = ((rng & 0x7FFF_FFFF) as u32 % (i as u32 + 1)) as usize;
        indices.swap(i, j);
    }
    let (w, h) = (source.width() as f32, source.height() as f32);
    let (tile_w, tile_h) = (w / cols as f32, h / rows as f32);
    let src = to_pixmap(source);
    let mut target = filled_pixmap(source.width(), source.height(), gap_color);
    let half = gap * 0.5;
    for (dest, &from) in indices.iter().enumerate() {
        let (sc, sr) = ((from % cols as usize) as f32, (from / cols as usize) as f32);
        let (dc, dr) = ((dest % cols as usize) as f32, (dest / cols as usize) as f32);
        let Some(src_rect) = tiny_skia::Rect::from_ltrb(sc * tile_w, sr * tile_h, (sc + 1.0) * tile_w, (sr + 1.0) * tile_h) else {
            continue;
        };
        let Some(dst_rect) =
            tiny_skia::Rect::from_ltrb(dc * tile_w + half, dr * tile_h + half, (dc + 1.0) * tile_w - half, (dr + 1.0) * tile_h - half)
        else {
            continue;
        };
        draw_rect(&mut target, &src, src_rect, dst_rect);
    }
    from_pixmap(&target)
}

fn twirl(source: &RgbaImage, v: &Values) -> RgbaImage {
    let s = Src::new(source);
    let (right, bottom) = (s.w as i64 - 1, s.h as i64 - 1);
    let radius = (s.w.min(s.h) as f32 * v.f32("radius_percentage").clamp(1.0, 100.0) / 100.0).max(1.0);
    let cx = v.f32("center_x_percentage").clamp(0.0, 100.0) / 100.0 * right as f32;
    let cy = v.f32("center_y_percentage").clamp(0.0, 100.0) / 100.0 * bottom as f32;
    let angle = v.f32("angle") * PI / 180.0;
    if angle.abs() < 0.0001 {
        return source.clone();
    }
    par_rows(s.w, s.h, |y, row| {
        for (x, p) in row.iter_mut().enumerate() {
            let dx = x as f32 - cx;
            let dy = y as f32 - cy;
            let dist = (dx * dx + dy * dy).sqrt();
            if dist >= radius || dist <= 0.0001 {
                *p = s.at(x, y);
                continue;
            }
            let theta = dy.atan2(dx) - angle * (1.0 - dist / radius);
            let sx = (round_half_even(cx + dist * theta.cos()) as i64).clamp(0, right) as usize;
            let sy = (round_half_even(cy + dist * theta.sin()) as i64).clamp(0, bottom) as usize;
            *p = s.at(sx, sy);
        }
    })
}

/// `WaveDistortionImageEffect`: rows shifted along a sine (horizontal), columns (vertical), or both; what moves
/// in from outside is transparent.
fn wave_distortion(source: &RgbaImage, amplitude: i32, wavelength: i32, direction: usize) -> RgbaImage {
    if amplitude <= 0 {
        return source.clone();
    }
    let s = Src::new(source);
    let freq = PI * 2.0 / wavelength.max(10) as f32;
    let (horizontal, vertical) = (direction == 0 || direction == 2, direction == 1 || direction == 2);
    par_rows(s.w, s.h, |y, row| {
        for (x, p) in row.iter_mut().enumerate() {
            let mut sx = x as i64;
            let mut sy = y as i64;
            if horizontal {
                sx = x as i64 + (amplitude as f32 * (y as f32 * freq).sin()) as i64;
            }
            if vertical {
                sy = y as i64 + (amplitude as f32 * (x as f32 * freq).sin()) as i64;
            }
            *p = if sx >= 0 && (sx as usize) < s.w && sy >= 0 && (sy as usize) < s.h { s.at(sx as usize, sy as usize) } else { TRANSPARENT };
        }
    })
}

#[cfg(test)]
mod tests {
    use super::super::{find, Value};
    use super::*;
    use image::Rgba;

    fn gradient(w: u32, h: u32) -> RgbaImage {
        RgbaImage::from_fn(w, h, |x, y| Rgba([(x * 255 / w.max(2).saturating_sub(1).max(1)) as u8, (y * 255 / h.max(2).saturating_sub(1).max(1)) as u8, 128, 255]))
    }

    fn run(id: &str, src: &RgbaImage, set: &[(&str, Value)]) -> RgbaImage {
        let d = find(id).unwrap();
        let mut v = d.defaults();
        for (k, value) in set {
            assert!(v.index_of(k).is_some(), "{id} has no {k}");
            v.set_key(k, value.clone());
        }
        d.apply(src, &v)
    }

    #[test]
    fn the_catalog_has_the_32_manipulations_of_the_csharp_editor() {
        let ids: Vec<&str> = super::super::catalog().iter().filter(|d| d.category == EffectCategory::Manipulations).map(|d| d.id).collect();
        assert_eq!(ids.len(), 32, "{ids:?}");
        assert!(!ids.contains(&"rotate_3d") && !ids.contains(&"rotate_3d_box"));
    }

    #[test]
    fn orthogonal_rotations_and_flips_move_pixels_exactly() {
        let src = gradient(3, 2);
        let cw = rotate_90_clockwise(&src);
        assert_eq!(cw.dimensions(), (2, 3));
        // The top-left pixel ends up top-right.
        assert_eq!(cw.get_pixel(1, 0), src.get_pixel(0, 0));
        assert_eq!(rotate_90_counter_clockwise(&cw), src);
        assert_eq!(rotate(&src, -270.0, true), cw);
        assert_eq!(rotate(&src, 360.0, true), src);
        assert_eq!(flip(&flip(&src, true, false), true, false), src);
        assert_eq!(flip(&src, true, true), rotate_180(&src));
        assert_eq!(flip(&src, false, true).get_pixel(0, 0), src.get_pixel(0, 1));
    }

    #[test]
    fn rotate_by_an_angle_grows_or_keeps_the_canvas() {
        let src = RgbaImage::from_pixel(100, 50, Rgba([255, 0, 0, 255]));
        let grown = rotate(&src, 45.0, true);
        assert_eq!(grown.dimensions(), (107, 107));
        assert_eq!(grown.get_pixel(53, 53).0, [255, 0, 0, 255]);
        assert_eq!(grown.get_pixel(0, 0).0[3], 0);
        let clipped = rotate(&src, 45.0, false);
        assert_eq!(clipped.dimensions(), (100, 50));
        assert_eq!(clipped.get_pixel(0, 0).0[3], 0);
        assert_eq!(rotated_size(100.0, 50.0, 90.0), (50, 100));
    }

    #[test]
    fn auto_crop_trims_the_border_within_the_tolerance() {
        let mut src = RgbaImage::from_pixel(10, 8, Rgba([255, 255, 255, 255]));
        src.put_pixel(3, 2, Rgba([0, 0, 0, 255]));
        src.put_pixel(6, 5, Rgba([250, 250, 250, 255]));
        let (cropped, offset) = auto_crop(&src, 0);
        assert_eq!((cropped.dimensions(), offset), ((4, 4), (3, 2)));
        let (cropped, offset) = auto_crop(&src, 10);
        assert_eq!((cropped.dimensions(), offset), ((1, 1), (3, 2)));
        let (uniform, _) = auto_crop(&RgbaImage::from_pixel(5, 5, Rgba([1, 2, 3, 255])), 0);
        assert_eq!(uniform.dimensions(), (1, 1));
        assert_eq!(uniform.get_pixel(0, 0).0[3], 0);
    }

    #[test]
    fn crop_clamps_to_the_image() {
        let src = gradient(10, 10);
        assert_eq!(crop(&src, 8, 8, 100, 100).dimensions(), (2, 2));
        assert_eq!(crop(&src, 20, 0, 5, 5), src);
        assert_eq!(crop(&src, 2, 3, 4, 5).get_pixel(0, 0), src.get_pixel(2, 3));
    }

    #[test]
    fn resize_canvas_adds_fills_and_cuts() {
        let src = RgbaImage::from_pixel(4, 4, Rgba([0, 0, 255, 128]));
        let out = resize_canvas(&src, 1, 2, 0, -1, [255, 0, 0, 255]);
        assert_eq!(out.dimensions(), (5, 5));
        assert_eq!(out.get_pixel(0, 0).0, [255, 0, 0, 255]);
        assert_eq!(out.get_pixel(4, 1).0, [255, 0, 0, 255]);
        // Half-transparent blue over the red fill.
        let p = out.get_pixel(0, 1).0;
        assert!(p[0] > 100 && p[2] > 100 && p[3] == 255, "{p:?}");
        assert_eq!(resize_canvas(&src, 0, -4, 0, 0, [0; 4]), src);
    }

    #[test]
    fn resize_target_size_follows_the_csharp_rules() {
        assert_eq!(resize_target_size(200, 100, 0, 0, false, ResizeAnchor::LargestDimension), (200, 100));
        assert_eq!(resize_target_size(200, 100, 50, 0, false, ResizeAnchor::LargestDimension), (50, 100));
        assert_eq!(resize_target_size(200, 100, 50, 0, true, ResizeAnchor::LargestDimension), (50, 25));
        assert_eq!(resize_target_size(200, 100, 0, 50, true, ResizeAnchor::LargestDimension), (100, 50));
        assert_eq!(resize_target_size(200, 100, 100, 100, true, ResizeAnchor::LargestDimension), (200, 100));
        assert_eq!(resize_target_size(200, 100, 100, 100, true, ResizeAnchor::Width), (100, 50));
        assert_eq!(resize_target_size(200, 100, 100, 100, true, ResizeAnchor::Height), (200, 100));
    }

    #[test]
    fn resize_image_uses_the_side_changed_last() {
        let src = gradient(200, 100);
        let d = find("resize_image").unwrap();
        let mut v = d.defaults();
        v.set_key("maintain_aspect_ratio", Value::Bool(true));
        v.set_key("height", Value::Number(100.0));
        v.set_key("width", Value::Number(100.0));
        assert_eq!(d.apply(&src, &v).dimensions(), (100, 50));
        v.set_key("height", Value::Number(40.0));
        assert_eq!(d.apply(&src, &v).dimensions(), (80, 40));
    }

    #[test]
    fn resize_keeps_transparent_edges_clean() {
        let mut src = RgbaImage::from_pixel(4, 4, Rgba([255, 255, 255, 0]));
        src.put_pixel(1, 1, Rgba([255, 0, 0, 255]));
        let out = resize_image(&src, 8, 8);
        for p in out.pixels() {
            if p.0[3] > 0 {
                assert!(p.0[1] < 40 && p.0[2] < 40, "white bled into {p:?}");
            }
        }
    }

    #[test]
    fn scale_follows_the_other_side_at_zero() {
        let src = gradient(100, 50);
        assert_eq!(run("scale", &src, &[]).dimensions(), (100, 50));
        assert_eq!(run("scale", &src, &[("width_percentage", Value::Number(50.0))]).dimensions(), (50, 25));
        assert_eq!(run("scale", &src, &[("width_percentage", Value::Number(0.0)), ("height_percentage", Value::Number(200.0))]).dimensions(), (200, 100));
        assert_eq!(run("scale", &src, &[("width_percentage", Value::Number(0.0))]), src);
    }

    #[test]
    fn rounded_corners_clear_the_corners_only() {
        let src = RgbaImage::from_pixel(50, 40, Rgba([10, 20, 30, 255]));
        let out = run("rounded_corners", &src, &[("corner_radius", Value::Number(10.0))]);
        assert_eq!(out.get_pixel(0, 0).0[3], 0);
        assert_eq!(out.get_pixel(49, 39).0[3], 0);
        assert_eq!(out.get_pixel(25, 0).0[3], 255);
        assert_eq!(out.get_pixel(25, 20).0, [10, 20, 30, 255]);
        assert_eq!(run("rounded_corners", &src, &[("corner_radius", Value::Number(0.0))]), src);
    }

    #[test]
    fn symmetry_mirrors_one_half_over_the_other() {
        let src = gradient(5, 4);
        let lr = run("symmetry", &src, &[]);
        assert_eq!(lr.get_pixel(4, 0), src.get_pixel(0, 0));
        assert_eq!(lr.get_pixel(3, 0), src.get_pixel(1, 0));
        assert_eq!(lr.get_pixel(2, 0), src.get_pixel(2, 0));
        assert_eq!(lr.get_pixel(0, 0), src.get_pixel(0, 0));
        let rl = run("symmetry", &src, &[("direction", Value::Choice(1))]);
        assert_eq!(rl.get_pixel(0, 0), src.get_pixel(4, 0));
        assert_eq!(rl.get_pixel(1, 0), src.get_pixel(3, 0));
        assert_eq!(rl.get_pixel(2, 0), src.get_pixel(2, 0));
        assert_eq!(rl.get_pixel(4, 0), src.get_pixel(4, 0));
        let tb = run("symmetry", &src, &[("direction", Value::Choice(2))]);
        assert_eq!(tb.get_pixel(0, 3), src.get_pixel(0, 0));
        assert_eq!(tb.get_pixel(0, 2), src.get_pixel(0, 1));
        assert_eq!(tb.get_pixel(0, 1), src.get_pixel(0, 1));
        let bt = run("symmetry", &src, &[("direction", Value::Choice(3))]);
        assert_eq!(bt.get_pixel(0, 0), src.get_pixel(0, 3));
        assert_eq!(bt.get_pixel(0, 2), src.get_pixel(0, 2));
    }

    #[test]
    fn tile_shuffle_moves_tiles_without_changing_the_pixels() {
        let src = gradient(40, 40);
        let out = run("tile_shuffle", &src, &[]);
        assert_eq!(out.dimensions(), (40, 40));
        assert_ne!(out, src);
        let mut a: Vec<[u8; 4]> = src.pixels().map(|p| p.0).collect();
        let mut b: Vec<[u8; 4]> = out.pixels().map(|p| p.0).collect();
        a.sort();
        b.sort();
        assert_eq!(a, b, "a gapless shuffle only moves tiles");
        // Same seed, same order.
        assert_eq!(run("tile_shuffle", &src, &[]), out);
    }

    #[test]
    fn tile_repeat_shrinks_copies_into_the_grid() {
        let src = gradient(30, 30);
        let out = run("tile_repeat", &src, &[]);
        assert_eq!(out.dimensions(), (30, 30));
        // Each tile starts with the dark top-left corner of the image.
        for (x, y) in [(0, 0), (10, 0), (20, 20)] {
            let p = out.get_pixel(x, y).0;
            assert!(p[0] < 40 && p[1] < 40, "{x},{y}: {p:?}");
        }
    }

    #[test]
    fn distortions_leave_the_image_alone_at_zero_strength() {
        let src = gradient(20, 16);
        let zero: &[(&str, &str)] = &[
            ("cylinder_wrap", "curvature"),
            ("fisheye_lens", "strength"),
            ("fold_crease_warp", "fold_depth"),
            ("liquify_push_smudge", "distance"),
            ("pinch_bulge", "strength"),
            ("ripple_refraction", "amplitude"),
            ("twirl", "angle"),
            ("displacement_map", "amount_x"),
        ];
        for (id, key) in zero {
            let mut set = vec![(*key, Value::Number(0.0))];
            if *id == "displacement_map" {
                set.push(("amount_y", Value::Number(0.0)));
            }
            assert_eq!(run(id, &src, &set), src, "{id}");
        }
        assert_eq!(run("perspective_warp", &src, &[]), src);
        assert_eq!(run("skew", &src, &[]), src);
        assert_eq!(run("flip", &src, &[]), src);
    }

    #[test]
    fn distortions_change_the_image_at_their_defaults() {
        let src = gradient(64, 48);
        for id in [
            "cylinder_wrap", "displacement_map", "fisheye_lens", "fold_crease_warp", "glass_sphere", "kaleidoscope",
            "liquify_push_smudge", "mirror_tiles", "page_curl", "pinch_bulge", "polar_warp", "ripple_refraction", "twirl",
            "wave_distortion",
        ] {
            let out = run(id, &src, &[]);
            assert_eq!(out.dimensions(), src.dimensions(), "{id}");
            assert_ne!(out, src, "{id}");
        }
    }

    #[test]
    fn twirl_keeps_the_center_and_the_outside() {
        let src = gradient(41, 41);
        let out = run("twirl", &src, &[]);
        assert_eq!(out.get_pixel(20, 20), src.get_pixel(20, 20));
        assert_eq!(out.get_pixel(0, 0), src.get_pixel(0, 0));
        assert_ne!(out.get_pixel(20, 10), src.get_pixel(20, 10));
    }

    #[test]
    fn perspective_warp_moves_a_corner_and_clears_outside() {
        let src = RgbaImage::from_pixel(20, 20, Rgba([0, 255, 0, 255]));
        let out = run("perspective_warp", &src, &[("top_left_x", Value::Number(5.0)), ("top_left_y", Value::Number(5.0))]);
        assert_eq!(out.get_pixel(0, 0).0[3], 0);
        assert_eq!(out.get_pixel(19, 19).0, [0, 255, 0, 255]);
        assert_eq!(out.get_pixel(12, 12).0, [0, 255, 0, 255]);
    }

    #[test]
    fn skew_grows_the_canvas_by_the_tangent() {
        let src = RgbaImage::from_pixel(100, 50, Rgba([0, 0, 0, 255]));
        assert_eq!(skew(&src, 45.0, 0.0, true).dimensions(), (150, 50));
        assert_eq!(skew(&src, 0.0, 45.0, true).dimensions(), (100, 150));
        assert_eq!(skew(&src, 45.0, 0.0, false).dimensions(), (100, 50));
    }

    #[test]
    fn wave_distortion_clears_what_moves_in_from_outside() {
        let src = RgbaImage::from_pixel(50, 50, Rgba([9, 9, 9, 255]));
        let out = run("wave_distortion", &src, &[("wavelength", Value::Number(40.0))]);
        assert!(out.pixels().any(|p| p.0[3] == 0));
        assert_eq!(out.get_pixel(25, 0).0, [9, 9, 9, 255], "row 0 has no shift");
    }

    #[test]
    fn page_curl_shows_the_back_color_in_the_corner() {
        let src = RgbaImage::from_pixel(100, 100, Rgba([0, 0, 0, 255]));
        let out = run("page_curl", &src, &[]);
        let p = out.get_pixel(99, 99).0;
        assert!(p[0] > 100, "the curl blends toward the back color: {p:?}");
        assert_eq!(out.get_pixel(0, 0).0, [0, 0, 0, 255]);
    }

    #[test]
    fn displacement_map_reads_a_map_file() {
        let dir = std::env::temp_dir().join(format!("sharex-dmap-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("map.png");
        // Full red and mid green: every pixel takes the one 20px to its right.
        RgbaImage::from_pixel(4, 4, Rgba([255, 128, 0, 255])).save(&path).unwrap();
        let src = gradient(64, 8);
        let out = run("displacement_map", &src, &[("map_file_path", Value::Text(path.display().to_string()))]);
        assert_eq!(out.get_pixel(0, 0), src.get_pixel(20, 0));
        assert_eq!(out.get_pixel(63, 0), src.get_pixel(63, 0));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn expand_env_vars_replaces_set_variables_only() {
        // SAFETY: tests in this module do not read this variable from other threads.
        unsafe { std::env::set_var("SHAREX_EFFECT_TEST", "x") };
        assert_eq!(expand_env_vars("a%SHAREX_EFFECT_TEST%b"), "axb");
        assert_eq!(expand_env_vars("%NOT_SET_9F%"), "%NOT_SET_9F%");
        assert_eq!(expand_env_vars("100%"), "100%");
    }
}
