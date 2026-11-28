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
/// 512 MiB would turn a large tileset strip into "no pixels" and lose it on the next save. Beyond the limit opening
/// fails with an error. Within it, what decoding needs is reserved or probed before the decoder starts (see
/// [`decode_bitmap`]), so running out of memory is an error too, not an abort.
pub const MAX_DECODE_BYTES: u64 = 4 << 30;

const NOT_ENOUGH_MEMORY: &str = "not enough memory to decode the image";

/// A buffer of `len` zero bytes, or an error when the memory cannot be had.
fn try_zeroed(len: usize) -> Result<Vec<u8>> {
    let mut buffer = Vec::new();
    buffer.try_reserve_exact(len).ok().context(NOT_ENOUGH_MEMORY)?;
    buffer.resize(len, 0);
    Ok(buffer)
}

/// The memory a decoder of `format` may use for its own buffers while it reads the pixels, beyond the buffer it reads
/// them into: `(budget, probe)`. The decoder is held to `budget` where the `image` crate counts its allocations;
/// `probe` is what is checked before it starts, the budget and what the decoder allocates without counting it. Each
/// is sized from the decoder's buffers in `image` 0.25, with 16 MiB more for small tables and rows:
/// - PNG: two rows (the current one and the one before, for the filters).
/// - GIF (counted): a frame buffer when the first frame does not fill the image, here up to one RGBA frame of the
///   image; not counted, the frame's palette indexes, a quarter of that again.
/// - TIFF (counted): a decoding buffer as large as the samples before conversion (8 bytes a pixel for 16-bit CMYK),
///   and the compressed strips or tiles, which cannot be larger than the file.
/// - JPEG: the colour planes, and for a progressive image 2 bytes a sample of coefficients, up to 4 components.
/// - WebP: the lossless ARGB image and its transforms, or the lossy planes and alpha; for an animation, the frame.
/// - BMP, ICO: rows, and for an icon the image inside it.
fn decoder_scratch(format: image::ImageFormat, width: u32, height: u32, total: u64, file_len: u64) -> (u64, u64) {
    use image::ImageFormat;
    let pixels = u64::from(width) * u64::from(height);
    let row = if height == 0 { 0 } else { total / u64::from(height) };
    let extra: u64 = 16 << 20;
    let budget = match format {
        ImageFormat::Png => 2 * row,
        ImageFormat::Gif => 4 * pixels,
        ImageFormat::Tiff => total.max(8 * pixels) + file_len,
        ImageFormat::Jpeg => 12 * pixels,
        ImageFormat::WebP => 8 * pixels,
        _ => total.max(4 * pixels) + 2 * row,
    } + extra;
    let probe = match format {
        ImageFormat::Gif => budget + budget / 4,
        _ => budget,
    };
    (budget, probe)
}

/// The output buffer of `total` bytes, after checking that `scratch` more bytes can be had for the decoder: they are
/// reserved and released at once. A failure is an error.
fn reserve_for_decode(total: u64, scratch: u64) -> Result<Vec<u8>> {
    let raw = try_zeroed(usize::try_from(total).ok().context(NOT_ENOUGH_MEMORY)?)?;
    let mut probe: Vec<u8> = Vec::new();
    probe.try_reserve_exact(usize::try_from(scratch).ok().context(NOT_ENOUGH_MEMORY)?).ok().context(NOT_ENOUGH_MEMORY)?;
    drop(probe);
    Ok(raw)
}

/// The decoder's samples as straight 8-bit ARGB, converted as the `image` crate's `to_rgba8` does (16-bit samples to
/// `(v + 128) / 257`, floats clamped to 0..1 and rounded, grey to all three colours), into a buffer reserved so that
/// running out of memory is an error.
fn to_argb(raw: &[u8], color: image::ColorType, pixels: usize) -> Result<Vec<u32>> {
    let channels = usize::from(color.channel_count());
    let sample_bytes = usize::from(color.bytes_per_pixel()) / channels;
    let sample = |at: usize| -> u32 {
        match sample_bytes {
            1 => u32::from(raw[at]),
            2 => (u32::from(u16::from_ne_bytes([raw[at], raw[at + 1]])) + 128) / 257,
            _ => {
                let f = f32::from_ne_bytes([raw[at], raw[at + 1], raw[at + 2], raw[at + 3]]);
                // `normalize_float`: NaN and anything from 1 up are white.
                let clamped = if f.is_nan() || f >= 1.0 { 1.0 } else { f.max(0.0) };
                (clamped * 255.0).round() as u32
            }
        }
    };
    let mut out: Vec<u32> = Vec::new();
    out.try_reserve_exact(pixels).ok().context(NOT_ENOUGH_MEMORY)?;
    let stride = channels * sample_bytes;
    for i in 0..pixels {
        let at = i * stride;
        let s = |c: usize| sample(at + c * sample_bytes);
        let (r, g, b, a) = match (color.has_color(), color.has_alpha()) {
            (false, false) => (s(0), s(0), s(0), 255),
            (false, true) => (s(0), s(0), s(0), s(1)),
            (true, false) => (s(0), s(1), s(2), 255),
            (true, true) => (s(0), s(1), s(2), s(3)),
        };
        out.push((a << 24) | (r << 16) | (g << 8) | b);
    }
    Ok(out)
}

/// [`decode`] with `SKBitmap.Decode`'s two ways of failing kept apart: an error when no codec can open the data (its
/// format or header is unreadable; C# throws) or the image is larger than [`MAX_DECODE_BYTES`] or the memory, and
/// `None` when the header reads but the pixels do not (C# gets null).
///
/// One decoder reads the header and then the pixels. Before it reads them, the output buffer is reserved, and the
/// memory for the decoder's own buffers ([`decoder_scratch`]) is probed: reserved and released, so that a file the
/// memory cannot hold is an error rather than an abort inside the decoder. The decoder is held to that budget where
/// the `image` crate counts its allocations (GIF and TIFF); the others allocate rows or planes within it. Another
/// thread could in theory take the probed memory before the decoder does; the probe makes that unlikely, not
/// impossible.
pub fn decode_bitmap(bytes: &[u8]) -> Result<Option<PixelBuffer>> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().context("reading the image")?;
    let Some(format) = reader.format() else {
        anyhow::bail!("not an image");
    };
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(MAX_DECODE_BYTES);
    // A buffer's sides are `i32`.
    limits.max_image_width = Some(i32::MAX as u32);
    limits.max_image_height = Some(i32::MAX as u32);
    reader.limits(limits);
    let too_large = |e: image::error::LimitError| anyhow::Error::new(e).context("the image is too large to decode");
    let mut decoder = match reader.into_decoder() {
        Ok(decoder) => decoder,
        Err(image::ImageError::Limits(e)) => return Err(too_large(e)),
        Err(e) => return Err(anyhow::Error::new(e).context("the image's header cannot be read")),
    };
    // `ImageReader::into_decoder` checks only the sides; the allocation limit is checked here, before anything is
    // allocated: the decoder's buffer and the pixels, whichever is larger.
    let (w, h) = image::ImageDecoder::dimensions(&decoder);
    let total = image::ImageDecoder::total_bytes(&decoder);
    if total.max(u64::from(w) * u64::from(h) * 4) > MAX_DECODE_BYTES {
        anyhow::bail!("the image is too large to decode ({w} x {h})");
    }
    let (budget, probe) = decoder_scratch(format, w, h, total, bytes.len() as u64);
    let mut decoder_limits = image::Limits::default();
    decoder_limits.max_alloc = Some(budget);
    decoder_limits.max_image_width = Some(i32::MAX as u32);
    decoder_limits.max_image_height = Some(i32::MAX as u32);
    match image::ImageDecoder::set_limits(&mut decoder, decoder_limits) {
        Ok(()) => {}
        Err(image::ImageError::Limits(e)) => return Err(too_large(e)),
        Err(e) => return Err(anyhow::Error::new(e).context("the image's header cannot be read")),
    }
    let color = image::ImageDecoder::color_type(&decoder);
    let mut raw = reserve_for_decode(total, probe)?;
    match image::ImageDecoder::read_image(decoder, &mut raw) {
        Ok(()) => {}
        Err(image::ImageError::Limits(e)) => return Err(too_large(e)),
        Err(_) => return Ok(None),
    }
    let mut pixels = to_argb(&raw, color, w as usize * h as usize)?;
    drop(raw);
    for p in &mut pixels {
        *p = skia_premultiply_round_trip(*p);
    }
    Ok(Some(PixelBuffer::from_pixels(w as i32, h as i32, pixels)))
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
    fn other_sample_formats_convert_as_the_image_crate_does() {
        // 16-bit grey with alpha, and 8-bit RGB: the same pixels as `to_rgba8`, then the premultiplication round trip.
        let la16 = image::ImageBuffer::<image::LumaA<u16>, _>::from_fn(7, 3, |x, y| image::LumaA([(x * 9001 + y * 300) as u16, (y * 30000 + x * 77) as u16]));
        let rgb8 = image::ImageBuffer::<image::Rgb<u8>, _>::from_fn(5, 2, |x, y| image::Rgb([(x * 50) as u8, (y * 120) as u8, (x * y * 30) as u8]));
        for image in [image::DynamicImage::ImageLumaA16(la16), image::DynamicImage::ImageRgb8(rgb8)] {
            let mut png = std::io::Cursor::new(Vec::new());
            image.write_to(&mut png, image::ImageFormat::Png).unwrap();
            let expected = image.to_rgba8();
            let mut expected = from_rgba(expected.width(), expected.height(), expected.as_raw());
            for p in expected.pixels_mut() {
                *p = skia_premultiply_round_trip(*p);
            }
            assert_eq!(decode_bitmap(png.get_ref()).unwrap().unwrap(), expected);
        }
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

    #[test]
    fn memory_that_cannot_be_had_is_an_error() {
        // The output fits; the decoder's probe cannot be reserved (more than `isize::MAX`), so opening fails.
        let error = reserve_for_decode(16, u64::MAX).unwrap_err();
        assert!(format!("{error:#}").contains("not enough memory"), "{error:#}");
        let error = reserve_for_decode(u64::MAX, 0).unwrap_err();
        assert!(format!("{error:#}").contains("not enough memory"), "{error:#}");
        assert_eq!(reserve_for_decode(16, 1 << 20).unwrap(), vec![0; 16]);
    }

    #[test]
    fn a_decoder_is_held_to_the_memory_probed_for_it() {
        // A 1 x 1 GIF whose first frame is 3000 x 3000: the decoder wants a 36 MB frame buffer, more than the one
        // frame of the image and 16 MiB it may use, so opening fails instead of allocating it.
        let mut gif = b"GIF89a".to_vec();
        gif.extend_from_slice(&[1, 0, 1, 0, 0, 0, 0]);
        gif.push(0x2C);
        gif.extend_from_slice(&[0, 0, 0, 0]);
        gif.extend_from_slice(&3000u16.to_le_bytes());
        gif.extend_from_slice(&3000u16.to_le_bytes());
        gif.push(0x80);
        gif.extend_from_slice(&[0, 0, 0, 255, 255, 255]);
        gif.extend_from_slice(&[2, 2, 0x4C, 0x01, 0, 0x3B]);
        let error = decode_bitmap(&gif).unwrap_err();
        assert!(format!("{error:#}").contains("too large"), "{error:#}");
        // The same frame at the image's own size is within the budget and decodes (its pixels are missing: None).
        gif[6..8].copy_from_slice(&3000u16.to_le_bytes());
        gif[8..10].copy_from_slice(&3000u16.to_le_bytes());
        assert!(decode_bitmap(&gif).unwrap().is_none());
    }

    /// An uncompressed little-endian TIFF of `width` x `height` RGBA 16-bit samples in one strip, every sample `value`.
    fn tiff_rgba16_one_strip(width: u32, height: u32, value: u16) -> Vec<u8> {
        let data_len = width * height * 8;
        let entries: [(u16, u16, u32, u32); 10] = [
            (256, 4, 1, width),        // ImageWidth
            (257, 4, 1, height),       // ImageLength
            (258, 3, 4, 0),            // BitsPerSample, at an offset (filled in below)
            (259, 3, 1, 1),            // Compression: none
            (262, 3, 1, 2),            // Photometric: RGB
            (273, 4, 1, 0),            // StripOffsets (filled in below)
            (277, 3, 1, 4),            // SamplesPerPixel
            (278, 4, 1, height),       // RowsPerStrip: all of them
            (279, 4, 1, data_len),     // StripByteCounts
            (338, 3, 1, 2),            // ExtraSamples: straight alpha
        ];
        let ifd_len = 2 + entries.len() as u32 * 12 + 4;
        let bits_at = 8 + ifd_len;
        let data_at = bits_at + 8;
        let mut tiff = b"II*\0".to_vec();
        tiff.extend_from_slice(&8u32.to_le_bytes());
        tiff.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        for (tag, kind, count, value) in entries {
            let value = match tag {
                258 => bits_at,
                273 => data_at,
                _ => value,
            };
            tiff.extend_from_slice(&tag.to_le_bytes());
            tiff.extend_from_slice(&kind.to_le_bytes());
            tiff.extend_from_slice(&count.to_le_bytes());
            if kind == 3 && count == 1 {
                tiff.extend_from_slice(&(value as u16).to_le_bytes());
                tiff.extend_from_slice(&[0, 0]);
            } else {
                tiff.extend_from_slice(&value.to_le_bytes());
            }
        }
        tiff.extend_from_slice(&0u32.to_le_bytes());
        for _ in 0..4 {
            tiff.extend_from_slice(&16u16.to_le_bytes());
        }
        let sample = value.to_le_bytes();
        tiff.reserve(data_len as usize);
        for _ in 0..data_len / 2 {
            tiff.extend_from_slice(&sample);
        }
        tiff
    }

    #[test]
    fn a_large_tiff_strip_is_within_the_decoders_budget() {
        // 1500 x 1500 RGBA 16-bit in one 18 MB strip: TIFF's decoding buffer is as large as the image, and the strip
        // is read whole besides, so the budget has room for both.
        let buffer = decode_bitmap(&tiff_rgba16_one_strip(1500, 1500, 0xFFFF)).unwrap().unwrap();
        assert_eq!((buffer.width(), buffer.height()), (1500, 1500));
        assert!(buffer.pixels().iter().all(|&p| p == 0xFFFF_FFFF));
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
