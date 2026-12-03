//! ShareX's own cursors (`CursorAssetLoader`): the crosshair, open hand and closed hand `.cur` files that Region
//! capture, the Image editor, the ruler and Pin to screen use in place of the system cursors.
//!
//! Views keep asking GPUI for `CursorStyle::Crosshair`, `OpenHand` and `ClosedHand`; the platform layer swaps in these
//! images where it can (Windows, `sys::windows::cursor`). Elsewhere GPUI's themed system cursors of the same names
//! stay.

use gpui::CursorStyle;
use image::RgbaImage;

pub use crate::sys::{hidden, size_all, system_crosshair};

/// `CustomCursorKind`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CustomCursor {
    Crosshair,
    OpenHand,
    ClosedHand,
}

impl CustomCursor {
    pub const ALL: [CustomCursor; 3] = [CustomCursor::Crosshair, CustomCursor::OpenHand, CustomCursor::ClosedHand];

    /// The ShareX cursor that stands for a GPUI cursor style, if any.
    pub fn for_style(style: CursorStyle) -> Option<Self> {
        match style {
            CursorStyle::Crosshair => Some(CustomCursor::Crosshair),
            CursorStyle::OpenHand => Some(CustomCursor::OpenHand),
            CursorStyle::ClosedHand => Some(CustomCursor::ClosedHand),
            _ => None,
        }
    }

    /// The bundled `.cur` file (`ShareX.Avalonia/Assets`).
    pub fn data(self) -> &'static [u8] {
        match self {
            CustomCursor::Crosshair => include_bytes!("../assets/cursors/crosshair.cur"),
            CustomCursor::OpenHand => include_bytes!("../assets/cursors/openhand.cur"),
            CustomCursor::ClosedHand => include_bytes!("../assets/cursors/closedhand.cur"),
        }
    }

    /// The cursor image for a display scale (`GetCursor(kind, renderScaling)`), or `None` when the asset does not
    /// decode, in which case the system cursor stays.
    pub fn image(self, scale: f32) -> Option<CursorImage> {
        decode_cur(self.data()).map(|c| c.scaled(scale))
    }
}

/// A decoded cursor: straight (not premultiplied) RGBA and the hotspot in its pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct CursorImage {
    pub image: RgbaImage,
    pub hotspot: (u32, u32),
}

impl CursorImage {
    /// Scaled up for a display scale above 1 with Catmull-Rom on premultiplied pixels, the hotspot moved with it
    /// (`TryGetScaledCursorSize`, `ScaleHotSpot`, `ScaleBitmap`). Scales of 1 or less, or not finite, keep the size.
    pub fn scaled(self, scale: f32) -> CursorImage {
        let scale = if scale.is_finite() && scale > 1.0 { scale } else { 1.0 };
        // `NormalizeScaleKey` rounds the scale to a percent.
        let scale = ((scale * 100.0).round_ties_even() / 100.0).max(1.0);
        let (w, h) = self.image.dimensions();
        // C# `Math.Round` rounds halves to even.
        let tw = ((w as f32 * scale).round_ties_even() as u32).max(1);
        let th = ((h as f32 * scale).round_ties_even() as u32).max(1);
        if (tw, th) == (w, h) {
            return self;
        }
        let hx = ((self.hotspot.0 as f64 * tw as f64 / w as f64).round_ties_even() as u32).min(tw - 1);
        let hy = ((self.hotspot.1 as f64 * th as f64 / h as f64).round_ties_even() as u32).min(th - 1);
        let mut premul = self.image;
        premul.pixels_mut().for_each(|p| {
            let a = p[3] as u32;
            for c in &mut p.0[..3] {
                *c = ((*c as u32 * a + 127) / 255) as u8;
            }
        });
        let mut out = image::imageops::resize(&premul, tw, th, image::imageops::FilterType::CatmullRom);
        out.pixels_mut().for_each(|p| {
            let a = p[3] as u32;
            for c in &mut p.0[..3] {
                *c = if a == 0 { 0 } else { ((*c as u32 * 255 + a / 2) / a).min(255) as u8 };
            }
        });
        CursorImage { image: out, hotspot: (hx, hy) }
    }
}

/// Decodes the first image of a `.cur` file (`LoadCursor`): a PNG payload, or a 1 bit or 32 bit DIB with its AND mask.
/// A monochrome pixel that would invert the screen is drawn white, as `LoadMonochromeCursorBitmap` does.
pub fn decode_cur(data: &[u8]) -> Option<CursorImage> {
    if data.len() < 22 || u16_at(data, 2)? != 2 || u16_at(data, 4)? == 0 {
        return None;
    }
    let hotspot = (u16_at(data, 10)? as u32, u16_at(data, 12)? as u32);
    let len = u32_at(data, 14)? as usize;
    let offset = u32_at(data, 18)? as usize;
    if len == 0 || offset.checked_add(len)? > data.len() {
        return None;
    }
    let payload = &data[offset..offset + len];
    let image = if payload.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        image::load_from_memory_with_format(payload, image::ImageFormat::Png).ok()?.to_rgba8()
    } else {
        decode_dib(payload)?
    };
    Some(CursorImage { image, hotspot })
}

fn decode_dib(d: &[u8]) -> Option<RgbaImage> {
    let header = u32_at(d, 0)? as usize;
    let raw_w = i32_at(d, 4)?;
    let raw_h = i32_at(d, 8)?;
    let bpp = u16_at(d, 14)?;
    let compression = u32_at(d, 16)?;
    let colors_used = u32_at(d, 32)? as usize;
    if header < 40 || compression != 0 {
        return None;
    }
    let w = raw_w.unsigned_abs() as usize;
    let h = (raw_h.unsigned_abs() / 2) as usize;
    if w == 0 || h == 0 || w > 256 || h > 256 {
        return None;
    }
    let bottom_up = raw_h > 0;
    let mask_stride = align4(w.div_ceil(8));
    let bit = |row: usize, x: usize| d[row + x / 8] & (0x80 >> (x % 8)) != 0;
    let mut out = RgbaImage::new(w as u32, h as u32);
    match bpp {
        1 => {
            let palette = header;
            let palette_count = if colors_used > 0 { colors_used } else { 2 };
            let xor = palette + palette_count * 4;
            let and = xor + mask_stride * h;
            if d.len() < and + mask_stride * h || d.len() < palette + 8 {
                return None;
            }
            let color = |i: usize| [d[palette + i * 4 + 2], d[palette + i * 4 + 1], d[palette + i * 4], 255];
            let (background, foreground) = (color(0), color(1));
            for y in 0..h {
                let row = if bottom_up { h - 1 - y } else { y };
                for x in 0..w {
                    let (x_bit, a_bit) = (bit(xor + row * mask_stride, x), bit(and + row * mask_stride, x));
                    let px = match (a_bit, x_bit) {
                        (true, false) => [0, 0, 0, 0],
                        (true, true) => [255, 255, 255, 255],
                        (false, true) => foreground,
                        (false, false) => background,
                    };
                    out.put_pixel(x as u32, y as u32, image::Rgba(px));
                }
            }
        }
        32 => {
            let xor = header;
            let stride = w * 4;
            let and = xor + stride * h;
            if d.len() < and {
                return None;
            }
            let has_mask = d.len() >= and + mask_stride * h;
            let explicit_alpha = (0..h).any(|y| (0..w).any(|x| d[xor + y * stride + x * 4 + 3] != 0));
            for y in 0..h {
                let row = if bottom_up { h - 1 - y } else { y };
                for x in 0..w {
                    let i = xor + row * stride + x * 4;
                    let alpha = if explicit_alpha {
                        d[i + 3]
                    } else if has_mask && bit(and + row * mask_stride, x) {
                        0
                    } else {
                        255
                    };
                    out.put_pixel(x as u32, y as u32, image::Rgba([d[i + 2], d[i + 1], d[i], alpha]));
                }
            }
        }
        _ => return None,
    }
    Some(out)
}

fn align4(v: usize) -> usize {
    (v + 3) & !3
}

fn u16_at(d: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(d.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(d: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(d.get(at..at + 4)?.try_into().ok()?))
}

fn i32_at(d: &[u8], at: usize) -> Option<i32> {
    Some(i32::from_le_bytes(d.get(at..at + 4)?.try_into().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn px(c: &CursorImage, x: u32, y: u32) -> [u8; 4] {
        c.image.get_pixel(x, y).0
    }

    #[test]
    fn the_bundled_cursors_decode_with_their_hotspots() {
        let cross = decode_cur(CustomCursor::Crosshair.data()).unwrap();
        assert_eq!(cross.image.dimensions(), (32, 32));
        assert_eq!(cross.hotspot, (15, 15));
        // The white centre line with its black outline, transparent around it.
        assert_eq!(px(&cross, 15, 3), [255, 255, 255, 255]);
        assert_eq!(px(&cross, 14, 3), [0, 0, 0, 255]);
        assert_eq!(px(&cross, 0, 0), [0, 0, 0, 0]);
        assert_eq!(px(&cross, 15, 15), [0, 0, 0, 0]);
        for hand in [CustomCursor::OpenHand, CustomCursor::ClosedHand] {
            let c = decode_cur(hand.data()).unwrap();
            assert_eq!((c.image.dimensions(), c.hotspot), ((32, 32), (7, 5)));
        }
    }

    #[test]
    fn scaling_keeps_the_size_at_100_percent_and_moves_the_hotspot() {
        let one = CustomCursor::Crosshair.image(1.0).unwrap();
        assert_eq!(one, decode_cur(CustomCursor::Crosshair.data()).unwrap());
        assert_eq!(CustomCursor::Crosshair.image(0.5).unwrap(), one);
        assert_eq!(CustomCursor::Crosshair.image(f32::NAN).unwrap(), one);

        let big = CustomCursor::Crosshair.image(1.5).unwrap();
        assert_eq!(big.image.dimensions(), (48, 48));
        // 22.5 rounds to even, as in C#.
        assert_eq!(big.hotspot, (22, 22));
        let hand = CustomCursor::OpenHand.image(2.0).unwrap();
        assert_eq!((hand.image.dimensions(), hand.hotspot), ((64, 64), (14, 10)));
        // Transparent pixels stay black, so the edges do not pick up colour.
        assert!(big.image.pixels().all(|p| p[3] != 0 || p.0[..3] == [0, 0, 0]));
    }

    #[test]
    fn styles_map_to_sharex_cursors() {
        assert_eq!(CustomCursor::for_style(CursorStyle::Crosshair), Some(CustomCursor::Crosshair));
        assert_eq!(CustomCursor::for_style(CursorStyle::OpenHand), Some(CustomCursor::OpenHand));
        assert_eq!(CustomCursor::for_style(CursorStyle::ClosedHand), Some(CustomCursor::ClosedHand));
        assert_eq!(CustomCursor::for_style(CursorStyle::Arrow), None);
        assert_eq!(CustomCursor::for_style(CursorStyle::PointingHand), None);
    }

    #[test]
    fn broken_files_do_not_decode() {
        assert!(decode_cur(&[]).is_none());
        let mut d = CustomCursor::Crosshair.data().to_vec();
        d[2] = 1; // an icon, not a cursor
        assert!(decode_cur(&d).is_none());
        let d = &CustomCursor::Crosshair.data()[..100];
        assert!(decode_cur(d).is_none());
    }
}
