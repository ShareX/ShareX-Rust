//! Reading and writing image files the way the C# core does through SkiaSharp.
//!
//! `SKBitmap.Decode` gives a premultiplied bitmap, and `PixelBuffer.FromBitmap` reads it back unpremultiplied, so a
//! translucent pixel's colour comes back rounded through premultiplication (alpha 1 keeps almost nothing of its
//! colour). [`decode`] does the same arithmetic as Skia, checked against it for every alpha and channel value:
//! `SkMulDiv255Round` to premultiply, then `f32` division and rounding to even to unpremultiply.

use anyhow::{Context, Result};

use crate::buffer::PixelBuffer;

/// `SkMulDiv255Round(c, a)`.
fn premultiply_channel(c: u32, a: u32) -> u32 {
    let prod = c * a + 128;
    (prod + (prod >> 8)) >> 8
}

/// Skia's raster pipeline unpremultiplying an 8-bit channel: loads scale by 1/255, the colour is multiplied by 1/alpha,
/// and stores round to nearest even.
fn unpremultiply_channel(p: u32, a: u32) -> u32 {
    let k = 1.0f32 / 255.0;
    let (fa, fp) = (a as f32 * k, p as f32 * k);
    let scale = 1.0 / fa;
    ((fp * scale).clamp(0.0, 1.0) * 255.0).round_ties_even() as u32
}

/// A straight colour after Skia premultiplied it and read it back; fully transparent pixels carry no colour.
pub fn skia_premultiply_round_trip(c: u32) -> u32 {
    let a = c >> 24;
    if a == 0 {
        return 0;
    }
    if a == 255 {
        return c;
    }
    let channel = |shift: u32| unpremultiply_channel(premultiply_channel((c >> shift) & 0xFF, a), a);
    (a << 24) | (channel(16) << 16) | (channel(8) << 8) | channel(0)
}

/// Straight 8-bit RGBA bytes to a buffer, as they are.
pub fn from_rgba(width: u32, height: u32, rgba: &[u8]) -> PixelBuffer {
    let pixels = rgba.chunks_exact(4).map(|p| (u32::from(p[3]) << 24) | (u32::from(p[0]) << 16) | (u32::from(p[1]) << 8) | u32::from(p[2])).collect();
    PixelBuffer::from_pixels(width as i32, height as i32, pixels)
}

/// The buffer as straight 8-bit RGBA bytes.
pub fn to_rgba(buffer: &PixelBuffer) -> Vec<u8> {
    buffer.pixels().iter().flat_map(|&p| [(p >> 16) as u8, (p >> 8) as u8, p as u8, (p >> 24) as u8]).collect()
}

/// `PixelBuffer.FromBitmap(SKBitmap.Decode(bytes))`: any image the `image` crate reads, with translucent colours
/// rounded through premultiplication as Skia does and fully transparent pixels cleared.
pub fn decode(bytes: &[u8]) -> Result<PixelBuffer> {
    decode_bitmap(bytes)?.context("the image's pixels cannot be read")
}

/// The most memory one decoded image may take: 4 GiB, far above any sprite (8192 x 8192 is 256 MiB) or tileset strip
/// the C# app writes (513 tiles of 512 x 512 is about 2 GiB). Skia has no limit; the `image` crate's default of
/// 512 MiB would turn a large tileset strip into "no pixels" and lose it on the next save. Within the limit the
/// `image` crate allocates as any other part of the app does; beyond it opening fails with an error, never an abort.
pub const MAX_DECODE_BYTES: u64 = 4 << 30;

/// [`decode`] with `SKBitmap.Decode`'s two ways of failing kept apart: an error when no codec can open the data (its
/// format or header is unreadable; C# throws) or the image is larger than [`MAX_DECODE_BYTES`], and `None` when the
/// header reads but the pixels do not (C# gets null). One decoder reads the header and then the pixels.
pub fn decode_bitmap(bytes: &[u8]) -> Result<Option<PixelBuffer>> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().context("reading the image")?;
    if reader.format().is_none() {
        anyhow::bail!("not an image");
    }
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(MAX_DECODE_BYTES);
    // A buffer's sides are `i32`.
    limits.max_image_width = Some(i32::MAX as u32);
    limits.max_image_height = Some(i32::MAX as u32);
    reader.limits(limits);
    let decoder = match reader.into_decoder() {
        Ok(decoder) => decoder,
        Err(image::ImageError::Limits(e)) => return Err(anyhow::Error::new(e).context("the image is too large to decode")),
        Err(e) => return Err(anyhow::Error::new(e).context("the image's header cannot be read")),
    };
    // `ImageReader::into_decoder` checks only the sides; the allocation limit is checked here, before anything is
    // allocated: the decoder's buffer and the RGBA copy, whichever is larger.
    let (w, h) = image::ImageDecoder::dimensions(&decoder);
    let needed = image::ImageDecoder::total_bytes(&decoder).max(u64::from(w) * u64::from(h) * 4);
    if needed > MAX_DECODE_BYTES {
        anyhow::bail!("the image is too large to decode ({w} x {h})");
    }
    let image = match image::DynamicImage::from_decoder(decoder) {
        Ok(image) => image,
        Err(image::ImageError::Limits(e)) => return Err(anyhow::Error::new(e).context("the image is too large to decode")),
        Err(_) => return Ok(None),
    };
    let image = image.to_rgba8();
    let mut buffer = from_rgba(image.width(), image.height(), image.as_raw());
    for p in buffer.pixels_mut() {
        *p = skia_premultiply_round_trip(*p);
    }
    Ok(Some(buffer))
}

/// A PNG of the buffer (straight alpha, 8 bits per channel). C# writes it with Skia, so the bytes differ; the pixels
/// are the same.
pub fn encode_png(buffer: &PixelBuffer) -> Result<Vec<u8>> {
    let mut out = std::io::Cursor::new(Vec::new());
    image::write_buffer_with_format(
        &mut out,
        &to_rgba(buffer),
        buffer.width() as u32,
        buffer.height() as u32,
        image::ExtendedColorType::Rgba8,
        image::ImageFormat::Png,
    )
    .context("encoding a PNG")?;
    Ok(out.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 1x1 PNG whose header says it is `width` x `height` (the CRC fixed up).
    fn png_claiming(width: u32, height: u32) -> Vec<u8> {
        let mut png = encode_png(&PixelBuffer::new(1, 1)).unwrap();
        png[16..20].copy_from_slice(&width.to_be_bytes());
        png[20..24].copy_from_slice(&height.to_be_bytes());
        let crc = crc32(&png[12..29]);
        png[29..33].copy_from_slice(&crc.to_be_bytes());
        png
    }

    #[test]
    fn an_image_over_the_decode_limit_is_an_error() {
        // 40000 x 40000 RGBA is 6.4 GB: the header reads, the limit refuses it before anything is allocated.
        let error = decode_bitmap(&png_claiming(40_000, 40_000)).unwrap_err();
        assert!(format!("{error:#}").contains("too large"), "{error:#}");
    }

    #[test]
    fn an_image_under_the_limit_with_missing_pixels_is_none() {
        // 300 x 300 fits; the one pixel of data does not fill it, so the pixels fail as SKBitmap.Decode's null.
        assert!(decode_bitmap(&png_claiming(300, 300)).unwrap().is_none());
    }

    fn crc32(data: &[u8]) -> u32 {
        let mut crc = 0xFFFF_FFFFu32;
        for &b in data {
            crc ^= u32::from(b);
            for _ in 0..8 {
                crc = if crc & 1 != 0 { 0xEDB8_8320 ^ (crc >> 1) } else { crc >> 1 };
            }
        }
        crc ^ 0xFFFF_FFFF
    }

    #[test]
    fn premultiply_round_trip_matches_skia() {
        // Measured with SkiaSharp 3.119.4: PNG encode, SKBitmap.Decode, ReadPixels unpremultiplied.
        assert_eq!(skia_premultiply_round_trip(0x01C8_6432), 0x01FF_0000);
        assert_eq!(skia_premultiply_round_trip(0x80FF_7F01), 0x80FF_8002);
        assert_eq!(skia_premultiply_round_trip(0xFE12_3456), 0xFE12_3456);
        assert_eq!(skia_premultiply_round_trip(0x7F01_0203), 0x7F00_0202);
        assert_eq!(skia_premultiply_round_trip(0x00FF_FFFF), 0);
    }
}
