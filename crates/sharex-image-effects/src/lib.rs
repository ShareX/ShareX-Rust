//! Applies image effect presets (`ShareX.ImageEffectsLib`): the effects of the Image effects window and of the "Add
//! image effects" after capture task. The presets themselves are `sharex_core::image_effects`.
//!
//! Each effect reads its properties through the preset model, which gives the C# defaults and setter clamps, and is
//! ported call for call from its C# `Apply` and the HelpersLib Skia helpers it calls (`SkiaImageHelpers`,
//! `SkiaColorMatrixManager`, `SkiaConvolutionMatrixManager`, `SkiaDrawing`), on the SkiaSharp-compatible operations of
//! `sharex_imaging::effects::skia`. Images are straight-alpha RGBA.
//!
//! `scripts/preset-effects/check.sh` runs an effect in the C# app and here on the same image and prints the
//! difference.

mod adjustments;
mod drawings;
mod filters;
mod manipulations;
pub mod package;

use image::RgbaImage;
use sharex_core::image_effects::{EffectGroup, ImageEffectPreset, PresetEffect};

/// Runs a preset's enabled effects in order on a copy of `image` (`ImageEffectPreset.ApplyEffects`). `None` when an
/// effect gives no image, which stops the preset there.
pub fn apply_preset(preset: &ImageEffectPreset, image: &RgbaImage) -> Option<RgbaImage> {
    let mut result = image.clone();
    for effect in preset.effects.iter().filter(|e| e.enabled()) {
        result = apply_effect(effect, result)?;
    }
    Some(result)
}

/// Runs one effect (`ImageEffect.Apply`). An effect of an unknown type leaves the image as it is. `None` also when
/// the effect fails, as when a C# effect throws: values the user typed can ask for an image too large to make (a
/// canvas margin of a million pixels), which must fail the effect, not the app.
pub fn apply_effect(effect: &PresetEffect, image: RgbaImage) -> Option<RgbaImage> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run_effect(effect, image))).unwrap_or(None)
}

fn run_effect(effect: &PresetEffect, image: RgbaImage) -> Option<RgbaImage> {
    let Some(def) = effect.def() else {
        return Some(image);
    };
    let applied = match def.group {
        EffectGroup::Adjustments => adjustments::apply(effect, image),
        EffectGroup::Drawings => drawings::apply(effect, image),
        EffectGroup::Filters => filters::apply(effect, image),
        EffectGroup::Manipulations => manipulations::apply(effect, image),
    };
    match applied {
        Applied::Done(result) => result,
        Applied::NotPorted(image) => Some(image),
    }
}

/// Whether an effect type is ported yet; until then [`apply_effect`] leaves the image as it is.
pub fn is_ported(type_name: &str) -> bool {
    let Some(def) = sharex_core::image_effects::effect_def(type_name) else {
        return false;
    };
    let probe = RgbaImage::new(1, 1);
    let effect = PresetEffect::new(def);
    !matches!(
        match def.group {
            EffectGroup::Adjustments => adjustments::apply(&effect, probe),
            EffectGroup::Drawings => drawings::apply(&effect, probe),
            EffectGroup::Filters => filters::apply(&effect, probe),
            EffectGroup::Manipulations => manipulations::apply(&effect, probe),
        },
        Applied::NotPorted(_)
    )
}

/// The largest image an effect makes or reads: 1 GiB of pixels (16384 x 16384), well past any screenshot. Checked
/// before allocating, since a failed allocation aborts the process where a failed check is a panic [`apply_effect`]
/// turns into a failed effect. An effect keeps a few copies alive at once, so it peaks at a few times this.
const MAX_IMAGE_BYTES: i64 = 1 << 30;

/// Whether a `w` x `h` RGBA image is within [`MAX_IMAGE_BYTES`].
pub(crate) fn fits(w: i64, h: i64) -> bool {
    w >= 0 && h >= 0 && w.saturating_mul(h).saturating_mul(4) <= MAX_IMAGE_BYTES
}

/// Fails the effect (a panic, caught by [`apply_effect`]) when a `w` x `h` image would be negative or too large.
pub(crate) fn check_size(w: i64, h: i64) {
    assert!(fits(w, h), "an image of {w} x {h} is too large");
}

/// What a group module did with an effect.
pub(crate) enum Applied {
    /// The effect ran: the new image, or `None` when the C# effect returns null.
    Done(Option<RgbaImage>),
    /// The module has no port of this type yet; the image comes back untouched.
    NotPorted(RgbaImage),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_effect_is_ported() {
        let missing: Vec<&str> =
            sharex_core::image_effects::EFFECTS.iter().map(|d| d.type_name).filter(|t| !is_ported(t)).collect();
        assert!(missing.is_empty(), "not ported: {missing:?}");
    }

    #[test]
    fn an_effect_that_cannot_make_its_image_fails_without_a_panic() {
        let mut canvas = PresetEffect::new(sharex_core::image_effects::effect_def("Canvas").unwrap());
        canvas.set_margins("Margin", sharex_core::image_effects::Margins::all(1_000_000));
        assert_eq!(apply_effect(&canvas, RgbaImage::new(4, 4)), None);
    }

    #[test]
    fn a_preset_runs_only_its_enabled_effects() {
        let mut preset = ImageEffectPreset::default();
        let mut invert = PresetEffect::new(sharex_core::image_effects::effect_def("Inverse").unwrap());
        invert.set_enabled(false);
        preset.effects.push(invert);
        let image = RgbaImage::from_pixel(2, 2, image::Rgba([10, 20, 30, 255]));
        assert_eq!(apply_preset(&preset, &image), Some(image));
    }
}
