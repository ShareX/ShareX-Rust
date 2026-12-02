//! Avalonia's layout rounding, for lengths a view authors in GPUI at the window's scale.
//!
//! Avalonia rounds each element on its own (`LayoutHelper`): a margin, padding or spacing to the nearest device pixel
//! with halves to even, and a desired size up to whole device pixels. GPUI rounds every authored length to whole
//! device pixels too, but halves toward zero. At 100% the two agree; at 125% and 150% they don't: a 1px `Separator` is
//! 2 device pixels in the reference and 1 in GPUI, a `Margin="0,1"` is 2 + 2 at 150% and 1 + 1, so a list of them
//! drifts by a pixel a row (#1080). A length given as one of these is a whole number of device pixels, which GPUI
//! keeps as it is.

/// `LayoutHelper.RoundLayoutValue`: a margin, padding or spacing of `value` logical pixels at `scale`, to the nearest
/// device pixel, halves to even (.NET `Math.Round`).
pub fn round(value: f32, scale: f32) -> f32 {
    (value * scale).round_ties_even() / scale
}

/// `LayoutHelper.RoundLayoutValueUp`: a desired size of `value` logical pixels at `scale`, up to whole device pixels.
/// At 100% that is a plain ceiling. At other scales a size that is a whole number of device pixels stays: Avalonia
/// cuts its doubles to 8 decimal places for that (`RoundTo8Digits`), which is finer than an `f32` holds, so this lets
/// the `f32` noise of the multiplication (1e-4 of a device pixel) through.
pub fn round_up(value: f32, scale: f32) -> f32 {
    if scale == 1.0 {
        return value.ceil();
    }
    let device = value * scale;
    let whole = device.round();
    let device = if (device - whole).abs() < 1e-4 { whole } else { device.ceil() };
    device / scale
}

#[cfg(test)]
mod tests {
    use super::{round, round_up};

    #[test]
    fn margins_round_halves_to_even() {
        // 1px at 125% is 1.25 device pixels: 1. At 150% 1.5: 2. At 250% 2.5: 2.
        assert_eq!(round(1.0, 1.25) * 1.25, 1.0);
        assert_eq!(round(1.0, 1.5) * 1.5, 2.0);
        assert_eq!(round(1.0, 2.5) * 2.5, 2.0);
        // 2px at 125% is 2.5: 2. 9px at 150% is 13.5: 14.
        assert_eq!(round(2.0, 1.25) * 1.25, 2.0);
        assert_eq!(round(9.0, 1.5) * 1.5, 14.0);
        assert_eq!(round(5.0, 1.0), 5.0);
    }

    #[test]
    fn sizes_round_up_to_device_pixels() {
        // A 1px separator: 2 device pixels at 125% and 150%.
        assert_eq!(round_up(1.0, 1.25) * 1.25, 2.0);
        assert_eq!(round_up(1.0, 1.5) * 1.5, 2.0);
        // A 30px nav button at 125%: 37.5 up to 38. 32px at 150%: 48, which stays.
        assert_eq!(round_up(30.0, 1.25) * 1.25, 38.0);
        assert_eq!(round_up(32.0, 1.5) * 1.5, 48.0);
        // Segoe UI 13px's 17.29px line: 18 at 100%, 26 device pixels at 150%.
        assert_eq!(round_up(13.0 * 2724.0 / 2048.0, 1.0), 18.0);
        assert_eq!(round_up(13.0 * 2724.0 / 2048.0, 1.5) * 1.5, 26.0);
    }
}
