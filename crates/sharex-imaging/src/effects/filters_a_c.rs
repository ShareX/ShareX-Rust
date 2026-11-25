//! Filters effects (`Core/ImageEffects/Filters`), files ASCIIArt to ColorSplash.

use super::skia::*;
use super::{effect, params, EffectCategory::*, EffectDefinition, Param};

pub(super) fn definitions() -> Vec<EffectDefinition> {
    vec![effect(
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
    )]
}
