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

/// [`decode`] with `SKBitmap.Decode`'s two ways of failing kept apart: an error when no codec can open the data (its
/// format or header is unreadable; C# throws), `None` when the header reads but the pixels do not (C# gets null).
///
/// Skia sets no size limit, so neither does this: the `image` crate's default 512 MiB cap would turn a large tileset
/// strip into "no pixels" and lose it on the next save. The `image` crate allocates the size the header declares
/// without a way to fail, so the memory is reserved (and given back) first: when it cannot be had, or a limit is
/// still hit, opening fails with an error instead of aborting the app, as C# gets an `OutOfMemoryException`.
pub fn decode_bitmap(bytes: &[u8]) -> Result<Option<PixelBuffer>> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().context("reading the image")?;
    if reader.format().is_none() {
        anyhow::bail!("not an image");
    }
    reader.no_limits();
    let mut header = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().context("reading the image")?;
    header.no_limits();
    let Ok(decoder) = header.into_decoder() else {
        anyhow::bail!("the image's header cannot be read");
    };
    reserve_for(&decoder)?;
    let image = match reader.decode() {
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

/// Checks the memory decoding needs can be had: the decoder's own buffer, the RGBA copy and the pixel buffer.
fn reserve_for(decoder: &impl image::ImageDecoder) -> Result<()> {
    let (w, h) = decoder.dimensions();
    let pixels = u64::from(w) * u64::from(h);
    let needed = decoder.total_bytes().saturating_add(pixels.saturating_mul(8));
    let needed = usize::try_from(needed).ok().context("the image is too large to decode")?;
    let mut probe: Vec<u8> = Vec::new();
    probe.try_reserve_exact(needed).ok().context("not enough memory to decode the image")?;
    Ok(())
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

    #[test]
    fn an_image_too_large_for_memory_is_an_error() {
        // A PNG header declaring 2^31 x 2^31 pixels: reserving the memory fails, so opening fails instead of aborting.
        let mut png = encode_png(&PixelBuffer::new(1, 1)).unwrap();
        png[16..24].copy_from_slice(&[0x7F, 0xFF, 0xFF, 0xFF, 0x7F, 0xFF, 0xFF, 0xFF]);
        let crc = crc32(&png[12..29]);
        png[29..33].copy_from_slice(&crc.to_be_bytes());
        assert!(decode_bitmap(&png).is_err());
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
