//! The Manipulations effects (`ShareX.ImageEffectsLib/Manipulations`).

use crate::Applied;
use image::RgbaImage;
use sharex_core::image_effects::PresetEffect;

pub(crate) fn apply(effect: &PresetEffect, image: RgbaImage) -> Applied {
    match effect.type_name() {
        _ => Applied::NotPorted(image),
    }
}
