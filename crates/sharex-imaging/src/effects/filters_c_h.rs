//! Filters effects (`Core/ImageEffects/Filters`), files ConvolutionMatrix to HeatMap.

use super::skia::*;
use super::{effect, params, EffectCategory::*, EffectDefinition, Param};

pub(super) fn definitions() -> Vec<EffectDefinition> {
    vec![effect(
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
    )]
}
