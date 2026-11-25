//! Filters effects (`Core/ImageEffects/Filters`), files ConvolutionMatrix to HeatMap (and Fake hair, a Drawings effect
//! whose file is in Filters).

mod c;
mod d;
mod common;
mod e;
mod f;
mod g;
mod h;

use super::skia::*;
use super::{effect, params, EffectCategory::*, EffectDefinition, Param};

pub(super) fn definitions() -> Vec<EffectDefinition> {
    let mut all = vec![effect(
        "gaussian_blur",
        "Gaussian blur",
        "Applies a Gaussian blur effect.",
        "image-effect/gauge",
        Filters,
        params![Param::int_slider("radius", "Radius", 1, 200, 15)],
        |s, v| {
            let radius = v.int("radius").max(1) as u32;
            blur_clamped_padded(s, radius as f32 / 3.0, radius * 2)
        },
    )];
    all.extend(c::definitions());
    all.extend(d::definitions());
    all.extend(e::definitions());
    all.extend(f::definitions());
    all.extend(g::definitions());
    all.extend(h::definitions());
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::RgbaImage;

    fn test_image(w: u32, h: u32) -> RgbaImage {
        RgbaImage::from_fn(w, h, |x, y| {
            let a = if (x + y) % 7 == 0 { 128 } else { 255 };
            image::Rgba([(x * 255 / w.max(1)) as u8, (y * 255 / h.max(1)) as u8, ((x * 7 + y * 13) % 256) as u8, a])
        })
    }

    /// Effects whose result is larger than the source (a border added around it).
    const GROWS: &[&str] = &["crimson_border", "film_strip_frame", "golden_border", "glow", "gradient_fade_border", "frost_ice_border"];

    #[test]
    fn every_effect_runs_at_its_defaults_and_keeps_its_size() {
        for d in definitions() {
            for (w, h) in [(1, 1), (2, 3), (40, 30)] {
                let src = test_image(w, h);
                let out = d.apply(&src, &d.defaults());
                if GROWS.contains(&d.id) {
                    assert!(out.width() >= w && out.height() >= h, "{} on {w}x{h}", d.id);
                } else {
                    assert_eq!(out.dimensions(), (w, h), "{} on {w}x{h}", d.id);
                }
            }
        }
    }

    #[test]
    fn every_effect_changes_the_image() {
        let src = test_image(40, 30);
        for d in definitions() {
            if d.id == "convolution_matrix" {
                continue; // an identity kernel at its defaults
            }
            let out = d.apply(&src, &d.defaults());
            assert!(out != src, "{} left the image as it was", d.id);
        }
    }
}
