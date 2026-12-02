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

/// Where a child `child` long goes when centred in `space` (`VerticalAlignment.Center` and the like), both whole device
/// pixels at `scale`, as `Layoutable.ArrangeCore` places it: half the difference in logical pixels, rounded to the
/// nearest device pixel, halves to even. Avalonia does that in `double`s on lengths it has already rounded (`device /
/// scale`), and their noise decides an exact half: at 150% a 26 device pixel line in 39 is (26 - 17.333333333333332) / 2
/// = 4.333333333333334, which is 6.500000000000001 device pixels and goes to 7, while 24 in 26 is 0.999999999999999 and
/// goes to 1. This repeats that arithmetic. GPUI's flex centring rounds its own way, a pixel off in such cases.
pub fn center(space: f32, child: f32, scale: f32) -> f32 {
    let s = f64::from(scale);
    let logical = |v: f32| (f64::from(v) * s).round() / s;
    let offset = (logical(space) - logical(child)) / 2.0;
    ((offset * s).round_ties_even() / s) as f32
}

#[cfg(test)]
mod tests {
    use super::{center, round, round_up};

    #[test]
    fn centring_follows_avalonias_double_arithmetic() {
        let dp = |v: f32, s: f32| (v * s).round();
        // A navigation button's content at 150%, as measured on the reference: the 26 device pixel line in 39 goes to 7
        // (6.500000000000001), the 16px icon (24) in that line's 26 to 1 (0.999999999999999), and a 14px chevron (21)
        // to 2 (2.499999999999999).
        assert_eq!(dp(center(26.0, 26.0 / 1.5, 1.5), 1.5), 7.0);
        assert_eq!(dp(center(26.0 / 1.5, 16.0, 1.5), 1.5), 1.0);
        assert_eq!(dp(center(26.0 / 1.5, 14.0, 1.5), 1.5), 2.0);
        // At 125%: 22 in 34 to 6 (5.999999999999999), 20 in 22 to 1; at 100% whole offsets stay.
        assert_eq!(dp(center(34.0 / 1.25, 22.0 / 1.25, 1.25), 1.25), 6.0);
        assert_eq!(dp(center(22.0 / 1.25, 16.0, 1.25), 1.25), 1.0);
        assert_eq!(center(26.0, 18.0, 1.0), 4.0);
        // An exact half still goes to even: 3 in 6 at 100% is 1.5, to 2; 3 in 8 is 2.5, to 2.
        assert_eq!(center(6.0, 3.0, 1.0), 2.0);
        assert_eq!(center(8.0, 3.0, 1.0), 2.0);
    }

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
