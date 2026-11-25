//! Filters effects (`Core/ImageEffects/Filters`), files OldCameraFlashBurn to SnowfallDepthFog (and Remove background,
//! a Manipulations effect whose file is in Filters).

use super::helpers::*;
use super::skia::*;
use super::{effect, params, EffectCategory::*, EffectDefinition, Param, Values};
use image::RgbaImage;

pub(super) fn definitions() -> Vec<EffectDefinition> {
    vec![
        effect(
            "outline",
            "Outline",
            "Draws an outline around non-transparent pixels.",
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
