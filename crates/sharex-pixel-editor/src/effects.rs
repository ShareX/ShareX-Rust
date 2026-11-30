//! Image effects (`Core/Effects.cs`). Each returns a new buffer and keeps to the mask when one is given.

use std::collections::HashMap;

use crate::argb;
use crate::buffer::PixelBuffer;
use crate::dotnet::round_to_i32;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ResizeMethod {
    #[default]
    Nearest,
    Smooth,
    PixelArtScale,
}

/// Maps every pixel that is not fully transparent (inside the mask) through `map`, once per distinct colour.
pub fn map(source: &PixelBuffer, mask: Option<&[bool]>, mut map: impl FnMut(u32) -> u32) -> PixelBuffer {
    let mut result = source.clone();
    let mut cache: HashMap<u32, u32> = HashMap::new();
    for (i, &p) in source.pixels().iter().enumerate() {
        if p >> 24 == 0 || mask.is_some_and(|m| !m[i]) {
            continue;
        }
        let mapped = *cache.entry(p).or_insert_with(|| {
            let m = map(p);
            if m >> 24 == 0 { 0 } else { m }
        });
        result.pixels_mut()[i] = mapped;
    }
    result
}

pub fn invert(c: u32) -> u32 {
    argb::make(argb::a(c), 255 - argb::r(c), 255 - argb::g(c), 255 - argb::b(c))
}

pub fn grayscale(c: u32) -> u32 {
    let l = argb::luma(c);
    argb::make(argb::a(c), l, l, l)
}

/// Hue shift in degrees, saturation and lightness in -100..100.
pub fn hue_saturation(c: u32, hue: f32, saturation: f32, lightness: f32) -> u32 {
    let (h, s, l) = argb::to_hsl(c);
    let s = if saturation >= 0.0 { s + (1.0 - s) * saturation / 100.0 } else { s * (1.0 + saturation / 100.0) };
    let l = if lightness >= 0.0 { l + (1.0 - l) * lightness / 100.0 } else { l * (1.0 + lightness / 100.0) };
    argb::from_hsl(h + hue, s, l, argb::a(c))
}

/// Brightness and contrast in -100..100.
pub fn brightness_contrast(c: u32, brightness: f32, contrast: f32) -> u32 {
    let factor = if contrast >= 0.0 { 1.0 + contrast / 50.0 } else { 1.0 + contrast / 100.0 };
    let offset = brightness * 1.275;
    let adjust = |v: i32| round_to_i32((v as f32 - 127.5) * factor + 127.5 + offset);
    argb::make(argb::a(c), adjust(argb::r(c)), adjust(argb::g(c)), adjust(argb::b(c)))
}

pub fn posterize(c: u32, levels: i32) -> u32 {
    let levels = levels.clamp(2, 64);
    let step = |v: i32| round_to_i32((v as f32 / 255.0 * (levels - 1) as f32).round_ties_even() / (levels - 1) as f32 * 255.0);
    argb::make(argb::a(c), step(argb::r(c)), step(argb::g(c)), step(argb::b(c)))
}

/// `fx.gradientMap`'s colours, dark to light: the palette's visible colours made opaque, without repeats, by luma (in
/// palette order where equal), or `steps` colours from `dark` to `light` (both made opaque); reversed when asked.
pub fn gradient_ramp(palette: &[u32], use_palette: bool, dark: u32, light: u32, steps: i32, reverse: bool) -> Vec<u32> {
    let mut ramp: Vec<u32> = if use_palette {
        let mut seen = std::collections::HashSet::new();
        let mut colors: Vec<u32> = palette.iter().filter(|&&c| c >> 24 != 0).map(|&c| argb::opaque(c)).filter(|c| seen.insert(*c)).collect();
        colors.sort_by_key(|&c| argb::luma(c));
        colors
    } else {
        (0..steps).map(|i| argb::lerp(argb::opaque(dark), argb::opaque(light), i as f32 / (steps - 1) as f32)).collect()
    };
    if reverse {
        ramp.reverse();
    }
    ramp
}

/// `fx.gradientMap`: each pixel takes the ramp's colour at its luma (rounded half to even), keeping its alpha. An
/// empty ramp leaves the pixels as they are.
pub fn gradient_map(source: &PixelBuffer, mask: Option<&[bool]>, ramp: &[u32]) -> PixelBuffer {
    if ramp.is_empty() {
        return source.clone();
    }
    let last = ramp.len() as i32 - 1;
    map(source, mask, |c| {
        let i = ((argb::luma(c) as f64 / 255.0 * last as f64).round_ties_even() as i32).clamp(0, last);
        argb::with_alpha(ramp[i as usize], argb::a(c))
    })
}

/// Replaces colours within the tolerance of `from` by `to` (transparent when `to` is).
pub fn replace_color(source: &PixelBuffer, mask: Option<&[bool]>, from: u32, to: u32, tolerance: i32) -> PixelBuffer {
    let mut result = source.clone();
    let limit = tolerance as i64 * tolerance as i64 * 12;
    for (i, &p) in source.pixels().iter().enumerate() {
        if mask.is_some_and(|m| !m[i]) {
            continue;
        }
        if argb::distance(p, from) as i64 > limit {
            continue;
        }
        result.pixels_mut()[i] = if to >> 24 == 0 { 0 } else { to };
    }
    result
}

/// Makes every pixel fully opaque or fully transparent, removing soft edges.
pub fn alpha_threshold(source: &PixelBuffer, mask: Option<&[bool]>, threshold: i32) -> PixelBuffer {
    let mut result = source.clone();
    for (i, &p) in source.pixels().iter().enumerate() {
        if mask.is_some_and(|m| !m[i]) {
            continue;
        }
        result.pixels_mut()[i] = if argb::a(p) >= threshold && p >> 24 != 0 { argb::opaque(p) } else { 0 };
    }
    result
}

/// Draws a one-pixel outline around (or just inside) the opaque shapes.
pub fn outline(source: &PixelBuffer, mask: Option<&[bool]>, color: u32, inside: bool, corners: bool) -> PixelBuffer {
    let mut result = source.clone();
    let (w, h) = (source.width(), source.height());
    for y in 0..h {
        for x in 0..w {
            let i = (y * w + x) as usize;
            if mask.is_some_and(|m| !m[i]) {
                continue;
            }
            let solid = source.pixels()[i] >> 24 != 0;
            if solid != inside {
                continue;
            }
            let mut edge = false;
            'search: for oy in -1..=1 {
                for ox in -1..=1 {
                    if (ox == 0 && oy == 0) || (!corners && ox != 0 && oy != 0) {
                        continue;
                    }
                    let neighbor = source.get_or_default(x + ox, y + oy) >> 24 != 0;
                    if neighbor != solid {
                        edge = true;
                        break 'search;
                    }
                }
            }
            if edge {
                result.pixels_mut()[i] = color;
            }
        }
    }
    result
}

pub fn drop_shadow(source: &PixelBuffer, mask: Option<&[bool]>, color: u32, dx: i32, dy: i32) -> PixelBuffer {
    let mut result = source.clone();
    let (w, h) = (source.width(), source.height());
    for y in 0..h {
        for x in 0..w {
            let i = (y * w + x) as usize;
            if mask.is_some_and(|m| !m[i]) {
                continue;
            }
            if source.pixels()[i] >> 24 == 255 {
                continue;
            }
            let caster = source.get_or_default(x - dx, y - dy);
            if caster >> 24 == 0 {
                continue;
            }
            result.pixels_mut()[i] = argb::over(argb::with_alpha(color, argb::a(color) * argb::a(caster) / 255), source.pixels()[i], 255);
        }
    }
    result
}

/// Doubles the size while keeping edges crisp and rounding staircase corners (the EPX rule).
pub fn scale2x(source: &PixelBuffer) -> PixelBuffer {
    let (w, h) = (source.width(), source.height());
    let mut result = PixelBuffer::new(w * 2, h * 2);
    let rw = result.width();
    let s = source.pixels();
    for y in 0..h {
        for x in 0..w {
            let p = s[(y * w + x) as usize];
            let a = if y > 0 { s[((y - 1) * w + x) as usize] } else { p };
            let d = if y < h - 1 { s[((y + 1) * w + x) as usize] } else { p };
            let c = if x > 0 { s[(y * w + x - 1) as usize] } else { p };
            let b = if x < w - 1 { s[(y * w + x + 1) as usize] } else { p };
            let (mut p1, mut p2, mut p3, mut p4) = (p, p, p, p);
            if c == a && c != d && a != b {
                p1 = a;
            }
            if a == b && a != c && b != d {
                p2 = b;
            }
            if d == c && d != b && c != a {
                p3 = c;
            }
            if b == d && b != a && d != c {
                p4 = d;
            }
            let o = (y * 2 * rw + x * 2) as usize;
            let out = result.pixels_mut();
            out[o] = p1;
            out[o + 1] = p2;
            out[o + rw as usize] = p3;
            out[o + rw as usize + 1] = p4;
        }
    }
    result
}

pub fn resize(source: &PixelBuffer, width: i32, height: i32, method: ResizeMethod) -> PixelBuffer {
    if width == source.width() && height == source.height() {
        return source.clone();
    }
    match method {
        // SkiaSharp's `Resize` gives null for an empty size, and C# falls back to nearest neighbour.
        ResizeMethod::Smooth if width <= 0 || height <= 0 => source.scale_nearest(width, height),
        ResizeMethod::Smooth => crate::resample::mitchell(source, width, height),
        ResizeMethod::PixelArtScale => {
            let mut current = source.clone();
            while current.width() * 2 <= width && current.height() * 2 <= height && current.width() < 4096 && current.height() < 4096 {
                current = scale2x(&current);
            }
            if current.width() == width && current.height() == height { current } else { current.scale_nearest(width, height) }
        }
        ResizeMethod::Nearest => source.scale_nearest(width, height),
    }
}

/// Draws a transformed copy of a source image onto a buffer with nearest neighbour sampling: scaled to a destination
/// rectangle, rotated around its centre and optionally flipped, composited over what is there. Marks the covered
/// pixels in `covered`. With `sample` (an enlarged copy of the source, from [`upscale_for_rotation`]) the pixels are
/// read from it instead, which gives smoother edges.
#[allow(clippy::too_many_arguments)]
pub fn draw_transformed(
    target: &mut PixelBuffer,
    source: &PixelBuffer,
    source_mask: Option<&[bool]>,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    angle_degrees: f64,
    flip_x: bool,
    flip_y: bool,
    mut covered: Option<&mut [bool]>,
    sample: Option<(&PixelBuffer, Option<&[bool]>)>,
) {
    let (source, source_mask) = match sample {
        Some((image, mask)) => (image, mask),
        None => (source, source_mask),
    };
    if width < 0.5 || height < 0.5 {
        return;
    }
    let (cx, cy) = (x + width / 2.0, y + height / 2.0);
    let radians = angle_degrees * std::f64::consts::PI / 180.0;
    let (cos, sin) = (radians.cos(), radians.sin());
    let (hw, hh) = (width / 2.0, height / 2.0);
    let extent_x = (hw * cos).abs() + (hh * sin).abs();
    let extent_y = (hw * sin).abs() + (hh * cos).abs();
    let left = (cx - extent_x).floor() as i32;
    let right = (cx + extent_x).ceil() as i32;
    let top = (cy - extent_y).floor() as i32;
    let bottom = (cy + extent_y).ceil() as i32;
    let (sw, sh) = (source.width(), source.height());
    let tw = target.width();
    for py in top..bottom {
        for px in left..right {
            if (px as u32) >= tw as u32 || (py as u32) >= target.height() as u32 {
                continue;
            }
            // Inverse map the pixel centre into the unrotated destination rectangle, then into the source.
            let dx = px as f64 + 0.5 - cx;
            let dy = py as f64 + 0.5 - cy;
            let ux = dx * cos + dy * sin + hw;
            let uy = -dx * sin + dy * cos + hh;
            if ux < 0.0 || uy < 0.0 || ux >= width || uy >= height {
                continue;
            }
            let mut sx = (sw - 1).min((ux * sw as f64 / width) as i32);
            let mut sy = (sh - 1).min((uy * sh as f64 / height) as i32);
            if flip_x {
                sx = sw - 1 - sx;
            }
            if flip_y {
                sy = sh - 1 - sy;
            }
            if source_mask.is_some_and(|m| !m[(sy * sw + sx) as usize]) {
                continue;
            }
            let i = (py * tw + px) as usize;
            if let Some(covered) = covered.as_deref_mut() {
                covered[i] = true;
            }
            let c = source.pixels()[(sy * sw + sx) as usize];
            if c >> 24 != 0 {
                let out = target.pixels_mut();
                out[i] = argb::over(out[i], c, 255);
            }
        }
    }
}

/// Enlarges an image with the edge-smoothing pixel art scaler as far as memory allows (up to 8x), for rotating it with
/// smoother edges than nearest neighbour sampling gives. Pixels outside the mask are cleared first so they do not
/// bleed in.
pub fn upscale_for_rotation(source: &PixelBuffer, mask: Option<&[bool]>) -> (PixelBuffer, Option<Vec<bool>>) {
    const BUDGET: i64 = 4_000_000;
    let mut factor = 1;
    while factor < 8 && source.width() as i64 * source.height() as i64 * (factor * 2) as i64 * (factor * 2) as i64 <= BUDGET {
        factor *= 2;
    }
    let mut image = source.clone();
    if let Some(mask) = mask {
        for (p, &m) in image.pixels_mut().iter_mut().zip(mask) {
            if !m {
                *p = 0;
            }
        }
    }
    let mut f = 1;
    while f < factor {
        image = scale2x(&image);
        f *= 2;
    }
    let Some(mask) = mask.filter(|_| factor != 1) else {
        return (image, mask.map(<[bool]>::to_vec));
    };
    let (iw, ih) = (image.width(), image.height());
    let mut scaled = vec![false; (iw * ih) as usize];
    for y in 0..ih {
        for x in 0..iw {
            scaled[(y * iw + x) as usize] = mask[(y / factor * source.width() + x / factor) as usize];
        }
    }
    (image, Some(scaled))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_gradient_ramp_runs_dark_to_light_or_through_the_palette_by_luma() {
        let ramp = gradient_ramp(&[], false, 0x0000_0000, 0x00FF_FFFF, 3, false);
        assert_eq!(ramp, [0xFF00_0000, argb::lerp(0xFF00_0000, 0xFFFF_FFFF, 0.5), 0xFFFF_FFFF]);
        assert_eq!(gradient_ramp(&[], false, 0xFF00_0000, 0xFFFF_FFFF, 2, true), [0xFFFF_FFFF, 0xFF00_0000]);
        // Visible colours only, made opaque, once each, darkest first.
        let palette = [0xFFFF_FFFF, 0x0012_3456, 0x80FF_0000, 0xFFFF_0000, 0xFF00_0000];
        assert_eq!(gradient_ramp(&palette, true, 0, 0, 6, false), [0xFF00_0000, 0xFFFF_0000, 0xFFFF_FFFF]);
        assert!(gradient_ramp(&[0x0000_0000], true, 0, 0, 6, false).is_empty());
    }

    #[test]
    fn a_gradient_map_keeps_alpha_and_picks_the_colour_at_each_luma() {
        let mut source = PixelBuffer::new(3, 1);
        source.set(0, 0, 0x80FF_FFFF);
        source.set(1, 0, 0xFF00_0000);
        // Luma 128 of 255 on a three colour ramp is at 1.004, so the middle colour.
        source.set(2, 0, argb::make(255, 128, 128, 128));
        let ramp = [0xFF11_1111, 0xFF22_2222, 0xFF33_3333];
        let out = gradient_map(&source, None, &ramp);
        assert_eq!((out.get(0, 0), out.get(1, 0), out.get(2, 0)), (0x8033_3333, 0xFF11_1111, 0xFF22_2222));
        // The mask keeps unselected pixels; an empty ramp keeps all.
        let masked = gradient_map(&source, Some(&[false, true, false]), &ramp);
        assert_eq!((masked.get(0, 0), masked.get(1, 0)), (0x80FF_FFFF, 0xFF11_1111));
        assert_eq!(gradient_map(&source, None, &[]), source);
    }
}
