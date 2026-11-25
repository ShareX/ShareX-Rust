//! Filters effects (`Core/ImageEffects/Filters`), files ASCIIArt to ColorSplash (and Border and Candy cane border,
//! Drawings effects whose files are in Filters).

use super::skia::*;
use super::{effect, params, EffectCategory::*, EffectDefinition, Param};

mod ascii_art;
mod borders;
mod common;
mod drawing;
mod glitch;
mod procedural;
mod simple;

pub(super) fn definitions() -> Vec<EffectDefinition> {
    let mut all = vec![
        effect(
            "blur",
            "Blur",
            "Applies a blur effect.",
            "image-editor/blur",
            Filters,
            params![Param::int_slider("radius", "Radius", 1, 200, 10)],
            |s, v| {
                let radius = v.int("radius");
                if radius <= 0 {
                    return s.clone();
                }
                blur_clamped_padded(s, radius as f32, radius as u32 * 2)
            },
        ),
        ascii_art::definition(),
    ];
    all.extend(simple::definitions());
    all.extend(borders::definitions());
    all.extend(glitch::definitions());
    all.extend(drawing::definitions());
    all.extend(procedural::definitions());
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::RgbaImage;

    fn test_image(w: u32, h: u32) -> RgbaImage {
        RgbaImage::from_fn(w, h, |x, y| {
            let a = if x > w / 2 && y > h / 2 { 128 } else { 255 };
            image::Rgba([((x * 37) % 256) as u8, ((y * 53) % 256) as u8, (((x + y) * 11) % 256) as u8, a])
        })
    }

    #[test]
    fn every_effect_runs_at_its_defaults_and_keeps_the_size() {
        for d in definitions() {
            for (w, h) in [(1, 1), (2, 3), (40, 30)] {
                let src = test_image(w, h);
                let out = d.apply(&src, &d.defaults());
                if !d.id.ends_with("border") {
                    assert_eq!((out.width(), out.height()), (w, h), "{} on {w}x{h}", d.id);
                }
                assert!(out.width() >= w && out.height() >= h, "{} on {w}x{h}", d.id);
            }
        }
    }

    #[test]
    fn every_effect_changes_the_image_at_its_defaults() {
        let src = test_image(64, 48);
        for d in definitions() {
            assert_ne!(d.apply(&src, &d.defaults()), src, "{}", d.id);
        }
    }
}
