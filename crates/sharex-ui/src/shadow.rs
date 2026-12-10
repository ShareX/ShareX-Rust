//! Box shadows copied from the C# app (#1751).
//!
//! Avalonia's Skia backend blurs a `BoxShadow` with a Gaussian whose sigma is `0.288675 x blur + 0.5`
//! (`DrawingContextImpl.SkBlurRadiusToSigma` in Avalonia.Skia 12.2, which is Skia's `ConvertRadiusToSigma` of half
//! the blur), and 0 for no blur. GPUI takes [`BoxShadow::blur_radius`] as the sigma itself (its shaders' blurred
//! rounded rectangle), so a C# blur number passed as it is blurs about three times as wide: blur 8 is a sigma of 8
//! instead of 2.81. Both sigmas are in logical pixels and scale with the display, so the conversion holds at any scale.
//!
//! Avalonia moves the shadow by its offset after the window's scale (`Transform * Matrix.CreateTranslation(OffsetX,
//! OffsetY)` in the same `DrawingContextImpl`), so the offset is in device pixels while the blur and spread scale: at
//! 125%, C#'s effect browser shadow (`0 22 40 -22`) sits 22 device pixels down, not 27.5 (measured on Windows), where
//! GPUI scales every length. [`from_avalonia`] divides the offset by the window's scale to land where C#'s does.
//!
//! Use [`from_avalonia`] for a shadow written as C#'s `BoxShadow="x y blur spread color"`, and [`blur_to_sigma`] where
//! only the blur is needed.

use crate::hsla;
use gpui::{point, px, BoxShadow};
use sharex_theme::Rgba8;

/// The Gaussian sigma Avalonia draws a `BoxShadow` blur of `blur` logical pixels with: GPUI's `blur_radius` for it.
pub fn blur_to_sigma(blur: f32) -> f32 {
    if blur > 0.0 { 0.288_675 * blur + 0.5 } else { 0.0 }
}

/// C#'s `BoxShadow="offset_x offset_y blur spread color"` (an outer shadow) as GPUI draws it in a window of scale
/// `scale` (`Window::scale_factor`): the offset in device pixels as Avalonia's, the blur and spread in logical ones.
pub fn from_avalonia(scale: f32, offset_x: f32, offset_y: f32, blur: f32, spread: f32, color: Rgba8) -> BoxShadow {
    let scale = if scale > 0.0 { scale } else { 1.0 };
    BoxShadow {
        color: hsla(color),
        offset: point(px(offset_x / scale), px(offset_y / scale)),
        blur_radius: px(blur_to_sigma(blur)),
        spread_radius: px(spread),
        inset: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Skia's `SkBlurMask::ConvertRadiusToSigma`.
    fn skia_radius_to_sigma(radius: f32) -> f32 {
        if radius > 0.0 { 0.577_35 * radius + 0.5 } else { 0.0 }
    }

    #[test]
    fn sigma_is_skias_for_half_the_blur() {
        for tenths in 1..=600 {
            let blur = tenths as f32 / 10.0;
            let ours = blur_to_sigma(blur);
            let skia = skia_radius_to_sigma(blur / 2.0);
            assert!((ours - skia).abs() < 1e-4, "blur {blur}: {ours} vs {skia}");
        }
    }

    #[test]
    fn sigmas_of_the_blurs_sharex_uses() {
        // (blur, sigma) from Avalonia.Skia's `0.288675f * (float)radius + 0.5f`.
        for (blur, sigma) in [(8.0, 2.8094), (10.0, 3.386_75), (14.0, 4.541_45), (15.0, 4.830_125), (24.0, 7.4282), (28.0, 8.5829), (40.0, 12.047), (48.0, 14.3564)] {
            assert!((blur_to_sigma(blur) - sigma).abs() < 1e-3, "blur {blur}");
        }
    }

    #[test]
    fn no_blur_is_a_sharp_edge() {
        assert_eq!(blur_to_sigma(0.0), 0.0);
        assert_eq!(blur_to_sigma(-4.0), 0.0);
    }

    #[test]
    fn from_avalonia_keeps_offsets_spread_and_color_at_100_percent() {
        let s = from_avalonia(1.0, 1.0, 22.0, 40.0, -22.0, Rgba8::argb(0x66000000));
        assert_eq!(s.offset, point(px(1.0), px(22.0)));
        assert_eq!(s.spread_radius, px(-22.0));
        assert_eq!(s.blur_radius, px(blur_to_sigma(40.0)));
        assert_eq!(s.color, hsla(Rgba8::argb(0x66000000)));
        assert!(!s.inset);
    }

    #[test]
    fn the_offset_stays_in_device_pixels_as_avalonias() {
        // At 125% GPUI scales the offset back to 22 device pixels; blur and spread scale with the window.
        let s = from_avalonia(1.25, 0.0, 22.0, 40.0, -22.0, Rgba8::argb(0x66000000));
        assert!((f32::from(s.offset.y) * 1.25 - 22.0).abs() < 1e-4);
        assert_eq!(s.spread_radius, px(-22.0));
        assert_eq!(s.blur_radius, px(blur_to_sigma(40.0)));
        // A scale that isn't known yet counts as 100%.
        assert_eq!(from_avalonia(0.0, 0.0, 6.0, 24.0, 0.0, Rgba8::argb(0x5A000000)).offset.y, px(6.0));
    }

    /// How far below a straight bottom edge a black shadow over a flat `bg` still darkens it by a level, in pixels.
    fn reach(sigma: f32, offset: f32, spread: f32, alpha: u8, bg: f32) -> u32 {
        let edge = (offset + spread) as f64;
        (0..400)
            .find(|&d| {
                let x = (d as f64 + 0.5 - edge) / (sigma as f64 * std::f64::consts::SQRT_2);
                let coverage = 0.5 * erfc(x);
                (bg as f64) * (alpha as f64 / 255.0) * coverage < 0.5
            })
            .unwrap_or(400)
    }

    /// Abramowitz and Stegun 7.1.26, good to 1.5e-7.
    fn erfc(x: f64) -> f64 {
        let t = 1.0 / (1.0 + 0.327_591_1 * x.abs());
        let y = t * (0.254_829_592 + t * (-0.284_496_736 + t * (1.421_413_741 + t * (-1.453_152_027 + t * 1.061_405_429)))) * (-x * x).exp();
        if x >= 0.0 { y } else { 2.0 - y }
    }

    /// `reach` in device pixels for `from_avalonia(scale, 0, offset, blur, spread)` drawn by GPUI at `scale`.
    fn device_reach(scale: f32, offset: f32, blur: f32, spread: f32, alpha: u8, bg: f32) -> u32 {
        let s = from_avalonia(scale, 0.0, offset, blur, spread, Rgba8::argb((alpha as u32) << 24));
        let device = |p: gpui::Pixels| f32::from(p) * scale;
        reach(device(s.blur_radius), device(s.offset.y), device(s.spread_radius), alpha, bg)
    }

    #[test]
    fn reach_matches_the_c_sharp_effect_browser_on_screen() {
        // `floating-panel.open`: `0 22 40 -22 #66000000`. Measured under C#'s Image Effects browser on Windows (light
        // theme, background 199): the shadow darkens the background by a level for 30 px below the panel at 100%, 32 at
        // 125%.
        assert_eq!(device_reach(1.0, 22.0, 40.0, -22.0, 0x66, 199.0), 30);
        assert_eq!(device_reach(1.25, 22.0, 40.0, -22.0, 0x66, 199.0), 32);
        // The blur passed to GPUI as it is reached 100 px at 100%.
        assert_eq!(reach(40.0, 22.0, -22.0, 0x66, 199.0), 100);
    }

    #[test]
    fn reach_matches_the_c_sharp_ocr_image_on_screen() {
        // `OCRPreview.ImageShadow`: blur 24, offset 6, alpha 90, over 233. Measured in C# on Windows: 25 px below and 13
        // above the image at 100%, 29 and 17 at 125%.
        assert_eq!(device_reach(1.0, 6.0, 24.0, 0.0, 90, 233.0), 25);
        assert_eq!(device_reach(1.0, -6.0, 24.0, 0.0, 90, 233.0), 13);
        assert_eq!(device_reach(1.25, 6.0, 24.0, 0.0, 90, 233.0), 29);
        assert_eq!(device_reach(1.25, -6.0, 24.0, 0.0, 90, 233.0), 17);
    }
}
