//! PNG pixels the way the C# core reads and writes them through SkiaSharp.
//!
//! `SKBitmap.Encode` unpremultiplies with skcms (floats: the colour times 1/alpha, clamped, then `(int)(v * 255 + 0.5)`)
//! and writes straight RGBA. `SKBitmap.Decode` premultiplies straight pixels with `SkMulDiv255Round`. So a translucent
//! pixel saved and opened again comes back rounded through both, here as in C#.

use tiny_skia::Pixmap;

/// The most memory one decoded image may take: 4 GiB, far above anything the C# app writes. Skia has no limit; the
/// `image` crate's default (512 MiB) would refuse a large layer, and no limit would let a damaged header ask for more
/// memory than there is, which Rust cannot recover from.
const MAX_DECODE_BYTES: u64 = 4 << 30;

/// `SkMulDiv255Round(c, a)`.
#[inline]
fn premultiply_channel(c: u32, a: u32) -> u8 {
    let prod = c * a + 128;
    ((prod + (prod >> 8)) >> 8) as u8
}

/// skcms unpremultiplying a premultiplied 8-bit channel for the PNG encoder.
#[inline]
fn unpremultiply_channel(p: u8, a: u8) -> u8 {
    let k = 1.0f32 / 255.0;
    let fa = a as f32 * k;
    let inv = 1.0f32 / fa;
    let scale = if inv < f32::INFINITY { inv } else { 0.0 };
    let v = (p as f32 * k * scale).clamp(0.0, 1.0);
    (v * 255.0 + 0.5) as u8
}

/// Decodes an image file (any format the `image` crate reads) to premultiplied RGBA, as `SKBitmap.Decode` does.
pub(crate) fn decode_premultiplied(bytes: &[u8]) -> Result<Pixmap, String> {
    decode(bytes, false)
}

/// `SkiaImageHelpers.Decode(stream, true)`: decoded and premultiplied, with the EXIF orientation applied to the
/// pixels (mirrored orientations included).
pub(crate) fn decode_oriented(bytes: &[u8]) -> Result<Pixmap, String> {
    decode(bytes, true)
}

fn decode(bytes: &[u8], orient: bool) -> Result<Pixmap, String> {
    use image::ImageDecoder;
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().map_err(|e| e.to_string())?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(MAX_DECODE_BYTES);
    reader.limits(limits);
    let webp = reader.format() == Some(image::ImageFormat::WebP);
    // C# opens TIFF through GDI+, which ignores its orientation tag, whatever the file's extension.
    let orient = orient && reader.format() != Some(image::ImageFormat::Tiff);
    let mut decoder = reader.into_decoder().map_err(|e| e.to_string())?;
    let orientation = if orient { decoder.orientation().unwrap_or(image::metadata::Orientation::NoTransforms) } else { image::metadata::Orientation::NoTransforms };
    let mut image = image::DynamicImage::from_decoder(decoder).map_err(|e| e.to_string())?;
    image.apply_orientation(orientation);
    let decoded = image.into_rgba8();
    let (w, h) = decoded.dimensions();
    let mut pixmap = Pixmap::new(w, h).ok_or("the image has no pixels")?;
    for (dst, src) in pixmap.data_mut().chunks_exact_mut(4).zip(decoded.as_raw().chunks_exact(4)) {
        let a = src[3] as u32;
        // Skia has libwebp premultiply WebP (`MODE_bgrA`): `(c * a * 0x8081) >> 23`, a shade below rounding.
        let premultiply = if webp { |c: u32, a: u32| ((c * a * 0x8081) >> 23) as u8 } else { premultiply_channel };
        dst.copy_from_slice(&[premultiply(src[0] as u32, a), premultiply(src[1] as u32, a), premultiply(src[2] as u32, a), src[3]]);
    }
    Ok(pixmap)
}

/// Straight RGBA as Skia's image encoders unpremultiply (skcms).
pub(crate) fn unpremultiply_for_encoder(pixmap: &Pixmap) -> Vec<u8> {
    pixmap
        .data()
        .chunks_exact(4)
        .flat_map(|p| [unpremultiply_channel(p[0], p[3]), unpremultiply_channel(p[1], p[3]), unpremultiply_channel(p[2], p[3]), p[3]])
        .collect()
}

/// The raster pipeline unpremultiplying an 8-bit channel, as reading pixels into an unpremultiplied bitmap does
/// (`SkiaPixelBuffer`): loads scale by 1/255, the colour is multiplied by 1/alpha, stores round to nearest even.
#[inline]
fn unpremultiply_channel_pipeline(p: u8, a: u8) -> u8 {
    if a == 0 {
        return 0;
    }
    let k = 1.0f32 / 255.0;
    let scale = 1.0 / (a as f32 * k);
    ((p as f32 * k * scale).clamp(0.0, 1.0) * 255.0).round_ties_even() as u8
}

/// Straight RGBA as `SkiaPixelBuffer` reads it, for ShareX's own GIF and BMP writers.
pub(crate) fn unpremultiply_pipeline(pixmap: &Pixmap) -> Vec<u8> {
    pixmap
        .data()
        .chunks_exact(4)
        .flat_map(|p| [unpremultiply_channel_pipeline(p[0], p[3]), unpremultiply_channel_pipeline(p[1], p[3]), unpremultiply_channel_pipeline(p[2], p[3]), p[3]])
        .collect()
}

/// A PNG of premultiplied pixels, unpremultiplied as Skia's encoder does. The bytes differ from Skia's; the pixels
/// they hold are the same.
pub(crate) fn encode_png(pixmap: &Pixmap) -> Result<Vec<u8>, String> {
    let straight = unpremultiply_for_encoder(pixmap);
    let mut out = std::io::Cursor::new(Vec::new());
    image::write_buffer_with_format(&mut out, &straight, pixmap.width(), pixmap.height(), image::ExtendedColorType::Rgba8, image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    Ok(out.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 1 x 1 PNG whose header says it is `width` x `height` (the header's CRC fixed up).
    fn png_claiming(width: u32, height: u32) -> Vec<u8> {
        let mut png = encode_png(&Pixmap::new(1, 1).unwrap()).unwrap();
        png[16..20].copy_from_slice(&width.to_be_bytes());
        png[20..24].copy_from_slice(&height.to_be_bytes());
        let mut crc = !0u32;
        for &byte in &png[12..29] {
            crc ^= byte as u32;
            for _ in 0..8 {
                crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
            }
        }
        png[29..33].copy_from_slice(&(!crc).to_be_bytes());
        png
    }

    #[test]
    fn an_image_over_the_decode_limit_does_not_open() {
        // 40000 x 40000 RGBA is 6.4 GB: the header reads, the limit refuses it before anything is allocated.
        assert!(decode_premultiplied(&png_claiming(40_000, 40_000)).is_err());
        // Under the limit the header is fine; the missing pixel data is what fails.
        assert!(decode_premultiplied(&png_claiming(300, 300)).is_err());
        assert!(decode_premultiplied(&png_claiming(1, 1)).is_ok());
    }

    #[test]
    fn opaque_and_transparent_pixels_round_trip() {
        let mut pixmap = Pixmap::new(3, 1).unwrap();
        pixmap.data_mut().copy_from_slice(&[10, 20, 30, 255, 0, 0, 0, 0, 40, 50, 60, 128]);
        let back = decode_premultiplied(&encode_png(&pixmap).unwrap()).unwrap();
        assert_eq!(&back.data()[..8], &pixmap.data()[..8]);
        assert_eq!(back.data()[11], 128);
    }
}
