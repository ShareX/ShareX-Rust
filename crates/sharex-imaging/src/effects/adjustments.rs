//! The Adjustments effects (`Core/ImageEffects/Adjustments`).

use super::skia::*;
use super::{effect, params, EffectCategory::*, EffectDefinition, Param};

pub(super) fn definitions() -> Vec<EffectDefinition> {
    vec![effect(
        "brightness",
        "Brightness",
        "Adjusts image brightness.",
        "app/sun",
        Adjustments,
        params![Param::slider("amount", "Amount", -100.0, 100.0, 0.0)],
        |s, v| {
            let t = v.f32("amount") / 100.0;
            color_matrix(s, &[1.0, 0.0, 0.0, 0.0, t, 0.0, 1.0, 0.0, 0.0, t, 0.0, 0.0, 1.0, 0.0, t, 0.0, 0.0, 0.0, 1.0, 0.0])
        },
    )]
}
