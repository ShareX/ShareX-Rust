//! Flattens the layers of a frame into one buffer (`Core/Compositor.cs`), with the 19 blend modes.

use crate::argb;
use crate::buffer::PixelBuffer;
use crate::dotnet::round_to_i32;
use crate::geometry::RectI;
use crate::layers::{BlendMode, GroupLayer, Layer, LayerKind};
use crate::sprite::Sprite;

/// Composites the visible layers of a frame into an area of `target`, which is cleared first. `filter` leaves out the
/// layers it returns false for (and everything in a group it leaves out).
pub fn compose(
    sprite: &Sprite,
    frame: i32,
    target: &mut PixelBuffer,
    area: RectI,
    include_reference: bool,
    filter: Option<&dyn Fn(&Layer) -> bool>,
) {
    let area = target.clip(area);
    if area.is_empty() {
        return;
    }
    let tw = target.width();
    for y in area.top..area.bottom {
        let start = (y * tw + area.left) as usize;
        target.pixels_mut()[start..start + area.width() as usize].fill(0);
    }
    if frame < 0 || frame >= sprite.frame_count() {
        return;
    }
    compose_group(sprite, sprite.root(), frame, target, area, include_reference, filter);
}

/// The flattened image of a frame, as it is exported (reference layers left out unless asked for).
pub fn flatten(sprite: &Sprite, frame: i32, include_reference: bool, filter: Option<&dyn Fn(&Layer) -> bool>) -> PixelBuffer {
    let mut result = PixelBuffer::new(sprite.width(), sprite.height());
    let bounds = result.bounds();
    compose(sprite, frame, &mut result, bounds, include_reference, filter);
    result
}

fn compose_group(
    sprite: &Sprite,
    group: &GroupLayer,
    frame: i32,
    target: &mut PixelBuffer,
    area: RectI,
    include_reference: bool,
    filter: Option<&dyn Fn(&Layer) -> bool>,
) {
    for child in &group.children {
        if !child.visible || filter.is_some_and(|f| !f(child)) {
            continue;
        }
        match &child.kind {
            LayerKind::Pixel(layer) => {
                if layer.is_reference && !include_reference {
                    continue;
                }
                let cel = if (frame as u32) < layer.cels.len() as u32 { layer.cels[frame as usize] } else { None };
                let Some(cel) = cel else { continue };
                let Some(image) = sprite.image(cel.image) else { continue };
                blend_buffer(target, &image.buffer, area, (child.opacity * cel.opacity + 127) / 255, child.blend);
            }
            LayerKind::Group(nested) => {
                if child.opacity == 255 && child.blend == BlendMode::Normal {
                    compose_group(sprite, nested, frame, target, area, include_reference, filter);
                } else {
                    let mut temp = PixelBuffer::new(target.width(), target.height());
                    compose_group(sprite, nested, frame, &mut temp, area, include_reference, filter);
                    blend_buffer(target, &temp, area, child.opacity, child.blend);
                }
            }
        }
    }
}

/// Blends `source` onto `target` inside `area` with an opacity and a blend mode.
pub fn blend_buffer(target: &mut PixelBuffer, source: &PixelBuffer, area: RectI, opacity: i32, mode: BlendMode) {
    if opacity <= 0 {
        return;
    }
    let right = area.right.min(source.width().min(target.width()));
    let bottom = area.bottom.min(source.height().min(target.height()));
    // C# indexes from area.Left as it is; callers pass a clipped area. A negative left would throw there.
    let left = area.left.max(0);
    let (tw, sw) = (target.width(), source.width());
    let src = source.pixels();
    let dst = target.pixels_mut();
    for y in area.top.max(0)..bottom {
        let (mut d, mut s) = ((y * tw + left) as usize, (y * sw + left) as usize);
        for _ in left..right {
            let c = src[s];
            if c >> 24 != 0 {
                let under = dst[d];
                dst[d] = if mode == BlendMode::Normal || under >> 24 == 0 {
                    if opacity == 255 && c >> 24 == 255 { c } else { argb::over(under, c, opacity) }
                } else {
                    argb::over(under, blend_color(under, c, mode), opacity)
                };
            }
            d += 1;
            s += 1;
        }
    }
}

/// The source colour after a blend mode against the backdrop; its alpha is unchanged.
pub fn blend_color(backdrop: u32, source: u32, mode: BlendMode) -> u32 {
    let ba = argb::a(backdrop);
    if ba == 0 || mode == BlendMode::Normal {
        return source;
    }
    let (br, bg, bb) = (argb::r(backdrop), argb::g(backdrop), argb::b(backdrop));
    let (sr, sg, sb) = (argb::r(source), argb::g(source), argb::b(source));
    let (mut r, mut g, mut b) = if mode >= BlendMode::Hue {
        non_separable(br, bg, bb, sr, sg, sb, mode)
    } else {
        (channel(br, sr, mode), channel(bg, sg, mode), channel(bb, sb, mode))
    };
    // Where the backdrop is translucent the blended colour fades back to the plain source colour.
    if ba < 255 {
        r = (r * ba + sr * (255 - ba) + 127) / 255;
        g = (g * ba + sg * (255 - ba) + 127) / 255;
        b = (b * ba + sb * (255 - ba) + 127) / 255;
    }
    argb::make(argb::a(source), r, g, b)
}

fn channel(b: i32, s: i32, mode: BlendMode) -> i32 {
    match mode {
        BlendMode::Darken => b.min(s),
        BlendMode::Lighten => b.max(s),
        BlendMode::Multiply => (b * s + 127) / 255,
        BlendMode::Screen => 255 - ((255 - b) * (255 - s) + 127) / 255,
        BlendMode::ColorBurn => {
            if b == 255 {
                255
            } else if s == 0 {
                0
            } else {
                255 - 255.min((255 - b) * 255 / s)
            }
        }
        BlendMode::ColorDodge => {
            if b == 0 {
                0
            } else if s == 255 {
                255
            } else {
                255.min(b * 255 / (255 - s))
            }
        }
        BlendMode::Addition => 255.min(b + s),
        BlendMode::Subtract => 0.max(b - s),
        BlendMode::Divide => {
            if s == 0 {
                255
            } else {
                255.min(b * 255 / s)
            }
        }
        BlendMode::Difference => (b - s).abs(),
        BlendMode::Exclusion => b + s - 2 * b * s / 255,
        BlendMode::Overlay => {
            if b < 128 {
                2 * b * s / 255
            } else {
                255 - 2 * (255 - b) * (255 - s) / 255
            }
        }
        BlendMode::HardLight => {
            if s < 128 {
                2 * b * s / 255
            } else {
                255 - 2 * (255 - b) * (255 - s) / 255
            }
        }
        BlendMode::SoftLight => {
            let (fb, fs) = (b as f32 / 255.0, s as f32 / 255.0);
            let result = if fs <= 0.5 {
                fb - (1.0 - 2.0 * fs) * fb * (1.0 - fb)
            } else {
                let d = if fb <= 0.25 { ((16.0 * fb - 12.0) * fb + 4.0) * fb } else { fb.sqrt() };
                fb + (2.0 * fs - 1.0) * (d - fb)
            };
            round_to_i32(result * 255.0).clamp(0, 255)
        }
        _ => s,
    }
}

type Rgb = (f32, f32, f32);

fn non_separable(br: i32, bg: i32, bb: i32, sr: i32, sg: i32, sb: i32, mode: BlendMode) -> (i32, i32, i32) {
    let backdrop = (br as f32 / 255.0, bg as f32 / 255.0, bb as f32 / 255.0);
    let source = (sr as f32 / 255.0, sg as f32 / 255.0, sb as f32 / 255.0);
    let result = match mode {
        BlendMode::Hue => set_lum(set_sat(source, sat(backdrop)), lum(backdrop)),
        BlendMode::Saturation => set_lum(set_sat(backdrop, sat(source)), lum(backdrop)),
        BlendMode::Color => set_lum(source, lum(backdrop)),
        _ => set_lum(backdrop, lum(source)),
    };
    let to_byte = |v: f32| round_to_i32(v * 255.0).clamp(0, 255);
    (to_byte(result.0), to_byte(result.1), to_byte(result.2))
}

fn lum(c: Rgb) -> f32 {
    0.3 * c.0 + 0.59 * c.1 + 0.11 * c.2
}

fn sat(c: Rgb) -> f32 {
    c.0.max(c.1.max(c.2)) - c.0.min(c.1.min(c.2))
}

fn set_lum(c: Rgb, lum_value: f32) -> Rgb {
    let d = lum_value - lum(c);
    let mut v = (c.0 + d, c.1 + d, c.2 + d);
    let l = lum(v);
    let min = v.0.min(v.1.min(v.2));
    let max = v.0.max(v.1.max(v.2));
    if min < 0.0 {
        v = (l + (v.0 - l) * l / (l - min), l + (v.1 - l) * l / (l - min), l + (v.2 - l) * l / (l - min));
    }
    if max > 1.0 {
        v = (l + (v.0 - l) * (1.0 - l) / (max - l), l + (v.1 - l) * (1.0 - l) / (max - l), l + (v.2 - l) * (1.0 - l) / (max - l));
    }
    v
}

fn set_sat(c: Rgb, sat_value: f32) -> Rgb {
    let max = c.0.max(c.1.max(c.2));
    let min = c.0.min(c.1.min(c.2));
    if max <= min {
        return (0.0, 0.0, 0.0);
    }
    ((c.0 - min) * sat_value / (max - min), (c.1 - min) * sat_value / (max - min), (c.2 - min) * sat_value / (max - min))
}
