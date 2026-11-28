//! Match Color (`Imaging/ColorMatch.cs`): moves an image's Lab colour statistics onto those of a source image.

use tiny_skia::Pixmap;

use crate::adjustment::AdjustmentSettings;
use crate::color;
use crate::imaging::adjustments::{PixelFunction, Weight};
use crate::imaging::color_math::{self as cm, clamp};

/// At most about this many pixels are measured; bigger images are sampled on a grid (`MaxSamples`).
const MAX_SAMPLES: f32 = 400_000.0;

/// The mean and standard deviation of an image's Lab channels (`ColorMatch.Statistics`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Statistics {
    pub mean_l: f32,
    pub mean_a: f32,
    pub mean_b: f32,
    pub deviation_l: f32,
    pub deviation_a: f32,
    pub deviation_b: f32,
}

/// `ColorMatch.Measure`: an image's statistics, weighted by alpha and the optional weight. `None` when no pixel
/// counts.
pub fn measure(pixmap: &Pixmap, weight: Option<Weight>) -> Option<Statistics> {
    let (width, height) = (pixmap.width() as i32, pixmap.height() as i32);
    let step = (((width as f32 * height as f32 / MAX_SAMPLES).sqrt() as i32).max(1)) as usize;
    let (mut total, mut sum_l, mut sum_a, mut sum_b, mut square_l, mut square_a, mut square_b) = (0f64, 0f64, 0f64, 0f64, 0f64, 0f64, 0f64);
    for y in (0..height).step_by(step) {
        for x in (0..width).step_by(step) {
            let i = (y * width + x) as usize * 4;
            let p = color::load(&pixmap.data()[i..i + 4]);
            if p >> 24 == 0 {
                continue;
            }
            let mut w = weight.map_or(1.0, |f| f(x, y));
            if w <= 0.0 {
                continue;
            }
            let (r, g, b, alpha) = cm::unpack(p);
            let (lab_l, lab_a, lab_b) = cm::rgb_to_lab(r, g, b);
            w *= alpha;
            // The products are single precision, as in C#; only the sums are double.
            total += w as f64;
            sum_l += (lab_l * w) as f64;
            sum_a += (lab_a * w) as f64;
            sum_b += (lab_b * w) as f64;
            square_l += (lab_l * lab_l * w) as f64;
            square_a += (lab_a * lab_a * w) as f64;
            square_b += (lab_b * lab_b * w) as f64;
        }
    }
    if total <= 0.0 {
        return None;
    }
    let (mean_l, mean_a, mean_b) = (sum_l / total, sum_a / total, sum_b / total);
    Some(Statistics {
        mean_l: mean_l as f32,
        mean_a: mean_a as f32,
        mean_b: mean_b as f32,
        deviation_l: deviation(square_l / total, mean_l),
        deviation_a: deviation(square_a / total, mean_a),
        deviation_b: deviation(square_b / total, mean_b),
    })
}

fn deviation(mean_square: f64, mean: f64) -> f32 {
    let v = mean_square - mean * mean;
    // `Math.Max(0, v)` on doubles: NaN wins.
    (if v.is_nan() { v } else { v.max(0.0) }).sqrt() as f32
}

/// `ColorMatch.Store`: the statistics as `{prefix}.meanL` and so on (`target` or `source`).
pub fn store(settings: &mut AdjustmentSettings, prefix: &str, statistics: Statistics) {
    settings.set(&format!("{prefix}.meanL"), statistics.mean_l);
    settings.set(&format!("{prefix}.meanA"), statistics.mean_a);
    settings.set(&format!("{prefix}.meanB"), statistics.mean_b);
    settings.set(&format!("{prefix}.deviationL"), statistics.deviation_l);
    settings.set(&format!("{prefix}.deviationA"), statistics.deviation_a);
    settings.set(&format!("{prefix}.deviationB"), statistics.deviation_b);
}

fn read(settings: &AdjustmentSettings, prefix: &str) -> Statistics {
    let get = |key: &str| settings.get(&format!("{prefix}.{key}"), 0.0);
    Statistics {
        mean_l: get("meanL"),
        mean_a: get("meanA"),
        mean_b: get("meanB"),
        deviation_l: get("deviationL"),
        deviation_a: get("deviationA"),
        deviation_b: get("deviationB"),
    }
}

fn ratio(source: f32, target: f32) -> f32 {
    if target < 0.01 { 1.0 } else { clamp(source / target, 0.05, 20.0) }
}

/// `ColorMatch.CreateFunction`: the Match Color adjustment's colour function.
pub fn create_function(s: &AdjustmentSettings) -> PixelFunction {
    let target = read(s, "target");
    let source = if s.get("hasSource", 0.0) > 0.0 { read(s, "source") } else { target };
    let neutralize = s.get("neutralize", 0.0) > 0.0;
    let luminance = s.get("luminance", 100.0) / 100.0;
    let intensity = s.get("intensity", 100.0) / 100.0;
    let fade = s.get("fade", 0.0) / 100.0;
    let scale_l = ratio(source.deviation_l, target.deviation_l);
    let scale_a = ratio(source.deviation_a, target.deviation_a);
    let scale_b = ratio(source.deviation_b, target.deviation_b);
    let center_a = if neutralize { 0.0 } else { source.mean_a };
    let center_b = if neutralize { 0.0 } else { source.mean_b };
    Box::new(move |r, g, b| {
        let (lab_l, lab_a, lab_b) = cm::rgb_to_lab(r, g, b);
        let lab_l = (source.mean_l + (lab_l - target.mean_l) * scale_l) * luminance;
        let lab_a = (center_a + (lab_a - target.mean_a) * scale_a) * intensity;
        let lab_b = (center_b + (lab_b - target.mean_b) * scale_b) * intensity;
        let (mr, mg, mb) = cm::lab_to_rgb(lab_l, lab_a, lab_b);
        (mr + (r - mr) * fade, mg + (g - mg) * fade, mb + (b - mb) * fade)
    })
}
