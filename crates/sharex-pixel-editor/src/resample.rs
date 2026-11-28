//! The smooth resize of `Effects.Resize` (`ResizeMethod.Smooth`): SkiaSharp's `SKBitmap.Resize` with
//! `SKCubicResampler.Mitchell`, edges clamped.
//!
//! The C# code means to resize premultiplied (it copies the bitmap into a premultiplied one first), but measured
//! against it the colours come out interpolated straight, with a transparent pixel's hidden colour (black, as
//! `PixelBuffer` stores transparency) taking part, so edges next to transparency darken. This does the same, so the
//! result matches C#: alpha exactly, colour within 2 levels premultiplied (Skia runs the filter in its raster
//! pipeline, this in `f32`). Whether to premultiply after the like-for-like release is #702.
//!
//! `sharex-imaging` has a cubic sampler for the image effects, but it filters premultiplied, as Skia means to, so it
//! would not give C#'s result here.

use crate::buffer::PixelBuffer;

/// The Mitchell-Netravali cubic (B = C = 1/3) at distance `x`.
fn mitchell_weight(x: f32) -> f32 {
    const B: f32 = 1.0 / 3.0;
    const C: f32 = 1.0 / 3.0;
    let x = x.abs();
    if x < 1.0 {
        ((12.0 - 9.0 * B - 6.0 * C) * x * x * x + (-18.0 + 12.0 * B + 6.0 * C) * x * x + (6.0 - 2.0 * B)) / 6.0
    } else if x < 2.0 {
        ((-B - 6.0 * C) * x * x * x + (6.0 * B + 30.0 * C) * x * x + (-12.0 * B - 48.0 * C) * x + (8.0 * B + 24.0 * C)) / 6.0
    } else {
        0.0
    }
}

/// The channels of a pixel as they are filtered: straight, alpha last.
fn channels(c: u32) -> [f32; 4] {
    [((c >> 16) & 0xFF) as f32, ((c >> 8) & 0xFF) as f32, (c & 0xFF) as f32, (c >> 24) as f32]
}

/// Resizes to `width` x `height` (at least 1 x 1).
pub fn mitchell(source: &PixelBuffer, width: i32, height: i32) -> PixelBuffer {
    let mut result = PixelBuffer::new(width, height);
    let (sw, sh) = (source.width(), source.height());
    let (dw, dh) = (result.width(), result.height());
    let channels: Vec<[f32; 4]> = source.pixels().iter().map(|&c| channels(c)).collect();
    let texel = |x: i32, y: i32| channels[(y.clamp(0, sh - 1) * sw + x.clamp(0, sw - 1)) as usize];
    let (scale_x, scale_y) = (sw as f32 / dw as f32, sh as f32 / dh as f32);
    for y in 0..dh {
        let cy = (y as f32 + 0.5) * scale_y - 0.5;
        let y0 = cy.floor();
        let ty = cy - y0;
        let wy = [mitchell_weight(1.0 + ty), mitchell_weight(ty), mitchell_weight(1.0 - ty), mitchell_weight(2.0 - ty)];
        for x in 0..dw {
            let cx = (x as f32 + 0.5) * scale_x - 0.5;
            let x0 = cx.floor();
            let tx = cx - x0;
            let wx = [mitchell_weight(1.0 + tx), mitchell_weight(tx), mitchell_weight(1.0 - tx), mitchell_weight(2.0 - tx)];
            let mut out = [0.0f32; 4];
            for (j, wyj) in wy.iter().enumerate() {
                let mut row = [0.0f32; 4];
                for (i, wxi) in wx.iter().enumerate() {
                    let t = texel(x0 as i32 - 1 + i as i32, y0 as i32 - 1 + j as i32);
                    for k in 0..4 {
                        row[k] += t[k] * wxi;
                    }
                }
                for k in 0..4 {
                    out[k] += row[k] * wyj;
                }
            }
            // Skia clamps a cubic's overshoot: alpha into 0..255, colours into 0..alpha; then stores 8-bit premultiplied.
            // Fully transparent results carry no colour (`PixelBuffer.FromBitmap`).
            let a = out[3].clamp(0.0, 255.0).round();
            let ch = |v: f32| v.clamp(0.0, 255.0).round() as u32;
            let pixel = if a <= 0.0 { 0 } else { ((a as u32) << 24) | (ch(out[0]) << 16) | (ch(out[1]) << 8) | ch(out[2]) };
            result.pixels_mut()[(y * dw + x) as usize] = pixel;
        }
    }
    result
}
