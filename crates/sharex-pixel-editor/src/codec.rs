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

/// The most memory one decoded image may take, not included: 4 GiB, far above any sprite the C# app writes (8192 x
/// 8192 is 256 MiB). A tileset strip grows with its tiles (2,048 tiles of 512 x 512 are 2 GiB), and palette images are
/// any picture. Skia has no limit; the `image` crate's default of 512 MiB would turn a large tileset strip into "no
/// pixels" and lose it on the next save. From the limit up opening fails with an error. Below it, what decoding needs
/// is reserved or probed before the decoder starts (see [`decode_bitmap`]), so running out of memory is an error too,
/// not an abort.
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
/// - PNG: the rows waiting to be unfiltered, which the `png` crate keeps up to about 8 before it shifts them back,
///   and as much again while its buffer grows.
/// - GIF (counted): a frame buffer when the first frame does not fill the image, here up to one RGBA frame of the
///   image; not counted, the frame's palette indexes, a quarter of that again.
/// - TIFF (counted): a decoding buffer as large as the samples before conversion (8 bytes a pixel for 16-bit CMYK),
///   and the compressed strips or tiles, which cannot be larger than the file.
/// - JPEG: the colour planes, and for a progressive image 2 bytes a sample of coefficients, up to 4 components.
/// - WebP: the lossless ARGB image and its transforms, or the lossy planes and alpha; for an animation, the frame.
///   A lossless stream also builds Huffman tables, up to 65,536 groups of five whatever the image's size. Each table
///   is read from the stream, so they are bounded by its length: the most is about 0.55 KiB of tables a byte (a green
///   tree of 2,328 symbols, 78 KiB, described in about 150 bytes), counted here as 1 KiB. Large lossless files probe
///   a lot of memory for it, up to 7.5 GiB, as the number of groups cannot be known without decoding the stream.
/// - BMP, ICO: rows, and for an icon the image inside it.
fn decoder_scratch(format: image::ImageFormat, width: u32, height: u32, total: u64, file: &[u8]) -> (u64, u64) {
    use image::ImageFormat;
    let pixels = u64::from(width) * u64::from(height);
    let row = if height == 0 { 0 } else { total / u64::from(height) };
    let file_len = file.len() as u64;
    let extra: u64 = 16 << 20;
    let budget = match format {
        ImageFormat::Png => 16 * (row + 1),
        ImageFormat::Gif => 4 * pixels,
        ImageFormat::Tiff => total.max(8 * pixels) + file_len,
        ImageFormat::Jpeg => 12 * pixels,
        ImageFormat::WebP => 8 * pixels + (webp_lossless_len(file) * 1024).min(65_536 * 5 * (24 << 10)),
        _ => total.max(4 * pixels) + 2 * row,
    } + extra;
    let probe = match format {
        ImageFormat::Gif => budget + budget / 4,
        _ => budget,
    };
    (budget, probe)
}

/// The length of the lossless streams in a WebP file: `VP8L` image chunks and `ALPH` alpha chunks, at the top level
/// and inside top-level animation frames, which is all the decoder reads.
fn webp_lossless_len(file: &[u8]) -> u64 {
    /// The chunks in `data[at..end]` as (type, body start, body end), the body cut at `end`.
    fn chunks(data: &[u8], mut at: usize, end: usize) -> impl Iterator<Item = (&[u8], usize, usize)> + '_ {
        std::iter::from_fn(move || {
            let body = at.checked_add(8).filter(|&b| b <= end)?;
            let kind = &data[at..at + 4];
            let len = u32::from_le_bytes([data[at + 4], data[at + 5], data[at + 6], data[at + 7]]) as usize;
            let body_end = body.saturating_add(len).min(end);
            // Chunks are padded to an even length.
            at = body.saturating_add(len).saturating_add(len & 1);
            Some((kind, body, body_end))
        })
    }
    let mut total = 0;
    if file.len() >= 12 && &file[..4] == b"RIFF" && &file[8..12] == b"WEBP" {
        for (kind, body, body_end) in chunks(file, 12, file.len()) {
            match kind {
                b"VP8L" | b"ALPH" => total += (body_end - body) as u64,
                b"ANMF" if body + 16 <= body_end => {
                    for (kind, body, body_end) in chunks(file, body + 16, body_end) {
                        if kind == b"VP8L" || kind == b"ALPH" {
                            total += (body_end - body) as u64;
                        }
                    }
                }
                _ => {}
            }
        }
    }
    total
}

/// The offsets of the `iCCP` chunks in the PNG that starts at `data[start..]`, kept in memory reserved so that running
/// out of it is an error.
fn png_profile_chunks(data: &[u8], start: usize, found: &mut Vec<usize>) -> Result<()> {
    const SIGNATURE: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
    if start > data.len() || !data[start..].starts_with(SIGNATURE) {
        return Ok(());
    }
    let mut at = start + 8;
    while at + 12 <= data.len() {
        let len = u32::from_be_bytes([data[at], data[at + 1], data[at + 2], data[at + 3]]) as usize;
        let kind = &data[at + 4..at + 8];
        // A chunk cut short is never parsed, so it is left alone.
        let Some(next) = at.checked_add(12).and_then(|n| n.checked_add(len)).filter(|&n| n <= data.len()) else {
            break;
        };
        if kind == b"iCCP" {
            found.try_reserve(1).ok().context(NOT_ENOUGH_MEMORY)?;
            found.push(at);
        }
        if kind == b"IEND" {
            break;
        }
        at = next;
    }
    Ok(())
}

/// Where the image the `image` crate's icon decoder reads starts: its `best_entry`, the last entry unless an earlier
/// one has strictly more bits a pixel or, at the same depth, a larger area. `None` when the decoder refuses the
/// directory before it reads any image.
fn ico_entry_offset(file: &[u8]) -> Option<usize> {
    let count = usize::from(u16::from_le_bytes([*file.get(4)?, *file.get(5)?]));
    let entries = file.get(6..6 + 16 * count)?;
    let mut best: Option<((u16, u32), usize)> = None;
    let mut scored = Vec::new();
    for entry in entries.chunks_exact(16) {
        let side = |b: u8| if b == 0 { 256 } else { u32::from(b) };
        let planes = u16::from_le_bytes([entry[4], entry[5]]);
        let bits = u16::from_le_bytes([entry[6], entry[7]]);
        if planes > 256 || bits > 256 {
            return None;
        }
        let offset = u32::from_le_bytes([entry[12], entry[13], entry[14], entry[15]]) as usize;
        scored.push(((bits, side(entry[0]) * side(entry[1])), offset));
    }
    let last = scored.pop()?;
    for candidate in std::iter::once(last).chain(scored) {
        if best.is_none_or(|(score, _)| candidate.0 > score) {
            best = Some(candidate);
        }
    }
    best.map(|(_, offset)| offset)
}

/// The file with its PNG colour profiles (`iCCP` chunks, in a PNG or in the PNG an icon's decoder reads) renamed to a
/// private chunk the decoder skips, and their CRCs fixed. The `png` crate inflates a profile while it reads the
/// header, before the image's size is known, into memory that cannot fail (an icon's PNG with no bound at all), so a
/// small file could make it allocate gigabytes. Nothing reads the profile: the `image` crate leaves colours as they
/// are, and `SKBitmap.Decode` drops the colour space, so the pixels are the same. The file is copied only when it has
/// one, and checked again afterwards: a profile still there is an error.
fn without_png_profiles(format: image::ImageFormat, file: &[u8]) -> Result<std::borrow::Cow<'_, [u8]>> {
    let start = match format {
        image::ImageFormat::Png => 0,
        image::ImageFormat::Ico => match ico_entry_offset(file) {
            Some(offset) => offset,
            None => return Ok(std::borrow::Cow::Borrowed(file)),
        },
        _ => return Ok(std::borrow::Cow::Borrowed(file)),
    };
    let mut found = Vec::new();
    png_profile_chunks(file, start, &mut found)?;
    if found.is_empty() {
        return Ok(std::borrow::Cow::Borrowed(file));
    }
    let mut copy = Vec::new();
    copy.try_reserve_exact(file.len()).ok().context(NOT_ENOUGH_MEMORY)?;
    copy.extend_from_slice(file);
    for &at in &found {
        let len = u32::from_be_bytes([copy[at], copy[at + 1], copy[at + 2], copy[at + 3]]) as usize;
        copy[at + 4..at + 8].copy_from_slice(b"iCCx");
        let crc = crc32(&copy[at + 4..at + 8 + len]);
        copy[at + 8 + len..at + 12 + len].copy_from_slice(&crc.to_be_bytes());
    }
    found.clear();
    png_profile_chunks(&copy, start, &mut found)?;
    if !found.is_empty() {
        anyhow::bail!("the image's colour profile cannot be skipped");
    }
    Ok(std::borrow::Cow::Owned(copy))
}

/// The CRC-32 a PNG chunk ends with.
pub(crate) fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
        }
    }
    !crc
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
/// One decoder reads the header and then the pixels, after the file's PNG colour profiles are taken out
/// ([`without_png_profiles`]). Before it reads the pixels, the output buffer is reserved, and the
/// memory for the decoder's own buffers ([`decoder_scratch`]) is probed: reserved and released, so that a file the
/// memory cannot hold is an error rather than an abort inside the decoder. The decoder is held to that budget where
/// the `image` crate counts its allocations (GIF and TIFF); the others allocate rows or planes within it. Another
/// thread could in theory take the probed memory before the decoder does; the probe makes that unlikely, not
/// impossible.
///
/// A PNG with alpha that ends early keeps the rows read before it, the rest transparent, as Skia's `IncompleteInput`
/// does; other images cut short give `None` (`DIFFERENCES.md` D072).
pub fn decode_bitmap(bytes: &[u8]) -> Result<Option<PixelBuffer>> {
    decode_image(bytes, false)
}

/// How a decoded image's colours go through premultiplication on the way out of Skia.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Premultiply {
    /// As `SKBitmap.Decode` gives them: premultiplied (by libwebp for WebP, by Skia for the rest) and back.
    AsSkia,
    /// Straight, as Skia decodes into an unpremultiplied bitmap (animation frames).
    Straight,
}

/// [`decode_bitmap`], turned upright by its EXIF orientation when `orient` is set, as ShareX's `SkiaImageHelpers.Decode`
/// does. Skia reads the orientation of JPEG and WebP files only (not a PNG's `eXIf`), so only those turn.
pub(crate) fn decode_image(bytes: &[u8], orient: bool) -> Result<Option<PixelBuffer>> {
    decode_with(bytes, orient, Premultiply::AsSkia)
}

/// [`decode_image`] with the premultiplication chosen.
pub(crate) fn decode_with(bytes: &[u8], orient: bool, premultiply: Premultiply) -> Result<Option<PixelBuffer>> {
    let Some(format) = image::guess_format(bytes).ok() else {
        anyhow::bail!("not an image");
    };
    let bytes = &*without_png_profiles(format, bytes)?;
    let mut reader = image::ImageReader::with_format(std::io::Cursor::new(bytes), format);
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
    if w == 0 || h == 0 {
        return Ok(None);
    }
    let total = image::ImageDecoder::total_bytes(&decoder);
    // From exactly 4 GiB up, as one decoder (animated WebP) works out `width * height * 4` in `u32`.
    if total.max(u64::from(w) * u64::from(h) * 4) >= MAX_DECODE_BYTES {
        anyhow::bail!("the image is too large to decode ({w} x {h})");
    }
    let (budget, probe) = decoder_scratch(format, w, h, total, bytes);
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
    let orientation = match format {
        _ if !orient => image::metadata::Orientation::NoTransforms,
        // The JPEG decoder reads its APP1 segment, which is at most 64 KiB.
        image::ImageFormat::Jpeg => image::ImageDecoder::orientation(&mut decoder).unwrap_or(image::metadata::Orientation::NoTransforms),
        // image-webp would allocate whatever size the EXIF chunk claims, so it is read here from the bytes.
        image::ImageFormat::WebP => webp_orientation(bytes),
        _ => image::metadata::Orientation::NoTransforms,
    };
    let mut raw = reserve_for_decode(total, probe)?;
    match image::ImageDecoder::read_image(decoder, &mut raw) {
        Ok(()) => {}
        Err(image::ImageError::Limits(e)) => return Err(too_large(e)),
        // Cut short: a PNG with alpha, not interlaced, keeps the rows read so far and the rest stays transparent, as
        // Skia's `IncompleteInput`. The decoder stopped before turning 16-bit samples to native order, so that is done
        // here. Other images cut short do not open (D072).
        Err(image::ImageError::IoError(e))
            if e.kind() == std::io::ErrorKind::UnexpectedEof && format == image::ImageFormat::Png && color.has_alpha() && !png_interlaced(bytes) =>
        {
            if usize::from(color.bytes_per_pixel()) / usize::from(color.channel_count()) == 2 {
                for sample in raw.chunks_exact_mut(2) {
                    let value = u16::from_be_bytes([sample[0], sample[1]]);
                    sample.copy_from_slice(&value.to_ne_bytes());
                }
            }
        }
        Err(_) => return Ok(None),
    }
    // The JPEG decoder hands back whatever it has when the data ends early; such a file does not open (D072).
    if format == image::ImageFormat::Jpeg && !jpeg_complete(bytes) {
        return Ok(None);
    }
    let mut pixels = to_argb(&raw, color, w as usize * h as usize)?;
    drop(raw);
    match premultiply {
        Premultiply::Straight => {}
        // Skia has libwebp premultiply WebP pixels as it decodes them, with libwebp's own arithmetic.
        Premultiply::AsSkia if format == image::ImageFormat::WebP => pixels.iter_mut().for_each(|p| *p = libwebp_premultiply_round_trip(*p)),
        Premultiply::AsSkia => pixels.iter_mut().for_each(|p| *p = skia_premultiply_round_trip(*p)),
    }
    Ok(Some(oriented(PixelBuffer::from_pixels(w as i32, h as i32, pixels), orientation)?))
}

/// Whether a JPEG reaches its end-of-image marker, walked from the start: each segment followed by its length, each
/// scan's data skipped to the next marker that is not a restart (data stuffs a zero after every 0xFF). What comes
/// after the end marker (a video, another picture) does not count.
fn jpeg_complete(bytes: &[u8]) -> bool {
    if bytes.get(..2) != Some(&[0xFF, 0xD8][..]) {
        return false;
    }
    let mut at = 2;
    loop {
        // A marker, after any stray bytes (libjpeg skips them with a warning) and fill bytes.
        let Some(offset) = bytes.get(at..).and_then(|rest| rest.iter().position(|&b| b == 0xFF)) else { return false };
        at += offset;
        while bytes.get(at) == Some(&0xFF) {
            at += 1;
        }
        let Some(&marker) = bytes.get(at) else { return false };
        at += 1;
        match marker {
            0xD9 => return true,
            // Restarts and TEM have no length; FF 00 outside a scan is more stray bytes, as libjpeg reads it.
            0xD0..=0xD7 | 0x01 | 0x00 => continue,
            _ => {}
        }
        let Some(length) = bytes.get(at..at + 2).map(|l| usize::from(u16::from_be_bytes([l[0], l[1]]))) else { return false };
        at += length;
        if marker == 0xDA {
            // The scan's data, up to the next marker that is not a restart.
            loop {
                let Some(offset) = bytes.get(at..).and_then(|rest| rest.iter().position(|&b| b == 0xFF)) else { return false };
                at += offset;
                match bytes.get(at + 1) {
                    None => return false,
                    Some(0x00) | Some(0xD0..=0xD7) => at += 2,
                    Some(0xFF) => at += 1,
                    Some(_) => break,
                }
            }
        }
    }
}

/// Whether a PNG is interlaced (Adam7): the IHDR's last byte.
fn png_interlaced(bytes: &[u8]) -> bool {
    bytes.len() > 28 && &bytes[12..16] == b"IHDR" && bytes[28] != 0
}

/// The EXIF orientation of a WebP file as Skia reads it: from the `EXIF` chunk, when the `VP8X` header says there is
/// one. Read from the bytes, bounded by them; anything unreadable is upright.
pub(crate) fn webp_orientation(file: &[u8]) -> image::metadata::Orientation {
    use image::metadata::Orientation;
    let chunk = |at: usize| -> Option<(&[u8], &[u8], usize)> {
        let header = file.get(at..at.checked_add(8)?)?;
        let len = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
        let body = file.get(at + 8..(at + 8).saturating_add(len).min(file.len()))?;
        Some((&header[..4], body, (at + 8).saturating_add(len).saturating_add(len & 1)))
    };
    let exif = (|| -> Option<&[u8]> {
        if file.get(..4)? != b"RIFF" || file.get(8..12)? != b"WEBP" {
            return None;
        }
        let (kind, vp8x, mut at) = chunk(12)?;
        if kind != b"VP8X" || vp8x.first()? & 0x08 == 0 {
            return None;
        }
        while let Some((kind, body, next)) = chunk(at) {
            if kind == b"EXIF" {
                return Some(body);
            }
            at = next;
        }
        None
    })();
    exif.and_then(exif_orientation).and_then(Orientation::from_exif).unwrap_or(Orientation::NoTransforms)
}

/// The orientation tag (0x0112) of IFD0 in a WebP's EXIF data, which starts with its TIFF header (Skia does not read
/// it after an `Exif\0\0` prefix).
fn exif_orientation(tiff: &[u8]) -> Option<u8> {
    let big = match tiff.get(..2)? {
        b"MM" => true,
        b"II" => false,
        _ => return None,
    };
    let u16_at = |at: usize| tiff.get(at..at + 2).map(|b| if big { u16::from_be_bytes([b[0], b[1]]) } else { u16::from_le_bytes([b[0], b[1]]) });
    let u32_at = |at: usize| tiff.get(at..at + 4).map(|b| if big { u32::from_be_bytes([b[0], b[1], b[2], b[3]]) } else { u32::from_le_bytes([b[0], b[1], b[2], b[3]]) });
    let ifd = u32_at(4)? as usize;
    let count = usize::from(u16_at(ifd)?);
    (0..count).find_map(|i| {
        let entry = ifd.checked_add(2 + i * 12)?;
        (u16_at(entry)? == 0x0112 && u16_at(entry + 2)? == 3).then(|| u16_at(entry + 8)).flatten().and_then(|v| u8::try_from(v).ok())
    })
}

/// A straight colour premultiplied as libwebp does it for premultiplied output (`ApplyAlphaMultiply`:
/// `(x * a * 32897) >> 23`), then unpremultiplied as Skia reads it back.
pub(crate) fn libwebp_premultiply_round_trip(c: u32) -> u32 {
    let a = c >> 24;
    if a == 0 {
        return 0;
    }
    if a == 255 {
        return c;
    }
    let channel = |shift: u32| unpremultiply_channel((((c >> shift) & 0xFF) * a * 32897) >> 23, a);
    (a << 24) | (channel(16) << 16) | (channel(8) << 8) | channel(0)
}

/// The buffer turned by an EXIF orientation: the pixels moved, never resampled, as Skia's integer matrices draw them.
pub(crate) fn oriented(buffer: PixelBuffer, orientation: image::metadata::Orientation) -> Result<PixelBuffer> {
    use image::metadata::Orientation::*;
    let (w, h) = (buffer.width(), buffer.height());
    // Where the pixel at (x, y) goes, and the turned size.
    type Place = fn(i32, i32, i32, i32) -> (i32, i32);
    let (size, place): ((i32, i32), Place) = match orientation {
        NoTransforms => return Ok(buffer),
        FlipHorizontal => ((w, h), |x, y, w, _| (w - 1 - x, y)),
        Rotate180 => ((w, h), |x, y, w, h| (w - 1 - x, h - 1 - y)),
        FlipVertical => ((w, h), |x, y, _, h| (x, h - 1 - y)),
        Rotate90FlipH => ((h, w), |x, y, _, _| (y, x)),
        Rotate90 => ((h, w), |x, y, _, h| (h - 1 - y, x)),
        Rotate270FlipH => ((h, w), |x, y, w, h| (h - 1 - y, w - 1 - x)),
        Rotate270 => ((h, w), |x, y, w, _| (y, w - 1 - x)),
    };
    let mut out = Vec::new();
    out.try_reserve_exact(buffer.pixels().len()).ok().context(NOT_ENOUGH_MEMORY)?;
    out.resize(buffer.pixels().len(), 0u32);
    for y in 0..h {
        for x in 0..w {
            let (dx, dy) = place(x, y, w, h);
            out[(dy * size.0 + dx) as usize] = buffer.pixels()[(y * w + x) as usize];
        }
    }
    Ok(PixelBuffer::from_pixels(size.0, size.1, out))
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

    /// A 1 x 1 PNG of `pixel` with an `iCCP` chunk after the header whose compressed profile is `profile`.
    fn png_with_profile(pixel: u32, profile: &[u8]) -> Vec<u8> {
        let png = encode_png(&PixelBuffer::from_pixels(1, 1, vec![pixel])).unwrap();
        let mut data = b"bad\0\0".to_vec();
        data.extend_from_slice(profile);
        let mut chunk = (data.len() as u32).to_be_bytes().to_vec();
        chunk.extend_from_slice(b"iCCP");
        chunk.extend_from_slice(&data);
        let crc = crc32(&chunk[4..]);
        chunk.extend_from_slice(&crc.to_be_bytes());
        // The signature and IHDR are 33 bytes.
        [&png[..33], &chunk, &png[33..]].concat()
    }

    /// `data` as a zlib stream of one stored block.
    fn zlib_stored(data: &[u8]) -> Vec<u8> {
        let len = data.len() as u16;
        let mut out = vec![0x78, 0x01, 0x01];
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&(!len).to_le_bytes());
        out.extend_from_slice(data);
        let (mut a, mut b) = (1u32, 0u32);
        for &byte in data {
            a = (a + u32::from(byte)) % 65_521;
            b = (b + a) % 65_521;
        }
        out.extend_from_slice(&((b << 16) | a).to_be_bytes());
        out
    }

    #[test]
    fn png_colour_profiles_are_never_inflated() {
        // The decoder inflates a profile while it reads the header; taken out, it has none to inflate, so a small
        // file cannot make it allocate the gigabytes a deflate bomb would. The pixels are the same.
        let profile_of = |file: &[u8]| {
            let mut decoder = image::codecs::png::PngDecoder::new(std::io::Cursor::new(file)).unwrap();
            image::ImageDecoder::icc_profile(&mut decoder).unwrap()
        };
        let pixel = 0xFF20_4060;
        let png = png_with_profile(pixel, &zlib_stored(b"a colour profile"));
        assert_eq!(profile_of(&png).as_deref(), Some(b"a colour profile".as_slice()));
        let cleaned = without_png_profiles(image::ImageFormat::Png, &png).unwrap();
        assert_eq!(cleaned.len(), png.len());
        assert_eq!(profile_of(&cleaned), None);
        assert_eq!(decode_bitmap(&png).unwrap().unwrap().pixels(), &[pixel]);
        // The same PNG inside an icon, where the `image` crate gives the PNG no limit at all.
        let mut ico = vec![0, 0, 1, 0, 1, 0, 1, 1, 0, 0, 1, 0, 32, 0];
        ico.extend_from_slice(&(png.len() as u32).to_le_bytes());
        ico.extend_from_slice(&22u32.to_le_bytes());
        ico.extend_from_slice(&png);
        let cleaned = without_png_profiles(image::ImageFormat::Ico, &ico).unwrap();
        assert_eq!(profile_of(&cleaned[22..]), None);
        assert_eq!(decode_bitmap(&ico).unwrap().unwrap().pixels(), &[pixel]);
        // A file without a profile is not copied.
        let plain = encode_png(&PixelBuffer::new(1, 1)).unwrap();
        assert!(matches!(without_png_profiles(image::ImageFormat::Png, &plain).unwrap(), std::borrow::Cow::Borrowed(_)));
    }

    #[test]
    fn only_the_icon_entry_the_decoder_reads_is_scanned() {
        // The `image` crate's `best_entry`: the last entry, replaced only by one with strictly more bits a pixel or,
        // at the same depth, a larger area (0 is 256).
        let ico = |entries: &[(u8, u16, u32)]| {
            let mut ico = vec![0, 0, 1, 0];
            ico.extend_from_slice(&(entries.len() as u16).to_le_bytes());
            for &(side, bits, offset) in entries {
                ico.extend_from_slice(&[side, side, 0, 0, 1, 0]);
                ico.extend_from_slice(&bits.to_le_bytes());
                ico.extend_from_slice(&0u32.to_le_bytes());
                ico.extend_from_slice(&offset.to_le_bytes());
            }
            ico
        };
        assert_eq!(ico_entry_offset(&ico(&[(16, 32, 100), (32, 32, 200), (32, 32, 300)])), Some(300));
        assert_eq!(ico_entry_offset(&ico(&[(16, 32, 100), (0, 32, 200), (32, 32, 300)])), Some(200));
        assert_eq!(ico_entry_offset(&ico(&[(0, 8, 100), (16, 32, 200), (32, 24, 300)])), Some(200));
        assert_eq!(ico_entry_offset(&ico(&[(16, 32, 100), (16, 32, 200)])), Some(200));
        // A directory the decoder refuses, or one cut short, is not scanned.
        assert_eq!(ico_entry_offset(&ico(&[(16, 300, 100)])), None);
        assert_eq!(ico_entry_offset(&ico(&[])), None);
        assert_eq!(ico_entry_offset(&ico(&[(16, 32, 100)])[..20]), None);
        // With two PNGs, each with a profile, the decoder reads the one picked here (the earlier one, at more bits a
        // pixel), and its profile is gone.
        let (first, second) = (png_with_profile(0xFF11_2233, &zlib_stored(b"one")), png_with_profile(0xFF44_5566, &zlib_stored(b"two")));
        let mut file = ico(&[(1, 32, 38), (1, 8, 38 + first.len() as u32)]);
        file[14..18].copy_from_slice(&(first.len() as u32).to_le_bytes());
        file[30..34].copy_from_slice(&(second.len() as u32).to_le_bytes());
        file.extend_from_slice(&first);
        file.extend_from_slice(&second);
        assert_eq!(ico_entry_offset(&file), Some(38));
        let cleaned = without_png_profiles(image::ImageFormat::Ico, &file).unwrap();
        let mut decoder = image::codecs::png::PngDecoder::new(std::io::Cursor::new(&cleaned[38..])).unwrap();
        assert_eq!(image::ImageDecoder::icc_profile(&mut decoder).unwrap(), None);
        assert_eq!(decode_bitmap(&file).unwrap().unwrap().pixels(), &[0xFF11_2233]);
    }

    #[test]
    fn nested_animation_frames_are_not_followed() {
        // 100,000 frames each inside the one before: only the top-level frame's chunks are what the decoder reads.
        let depth = 100_000;
        let inner = [b"VP8L".as_slice(), &4u32.to_le_bytes(), &[0; 4]].concat();
        let mut lens = vec![inner.len()];
        for _ in 0..depth {
            lens.push(8 + 16 + lens.last().unwrap());
        }
        let mut body = Vec::with_capacity(*lens.last().unwrap());
        for level in (1..=depth).rev() {
            body.extend_from_slice(b"ANMF");
            body.extend_from_slice(&((lens[level] - 8) as u32).to_le_bytes());
            body.extend_from_slice(&[0; 16]);
        }
        body.extend_from_slice(&inner);
        let file = [b"RIFF".as_slice(), &(body.len() as u32 + 4).to_le_bytes(), b"WEBP", &body].concat();
        assert_eq!(webp_lossless_len(&file), 0);
    }

    #[test]
    fn an_image_of_exactly_the_decode_limit_is_an_error() {
        // 32768 x 32768 RGBA is 4 GiB exactly, where animated WebP's `u32` arithmetic would wrap.
        let error = decode_bitmap(&png_claiming(32_768, 32_768)).unwrap_err();
        assert!(format!("{error:#}").contains("too large"), "{error:#}");
    }

    #[test]
    fn webp_lossless_streams_are_counted_where_they_are() {
        fn chunk(kind: &[u8; 4], len: usize) -> Vec<u8> {
            let mut chunk = kind.to_vec();
            chunk.extend_from_slice(&(len as u32).to_le_bytes());
            chunk.resize(8 + len + (len & 1), 0);
            chunk
        }
        let riff = |body: Vec<u8>| [b"RIFF".as_slice(), &(body.len() as u32 + 4).to_le_bytes(), b"WEBP", &body].concat();
        assert_eq!(webp_lossless_len(&riff(chunk(b"VP8L", 101))), 101);
        assert_eq!(webp_lossless_len(&riff(chunk(b"VP8 ", 500))), 0);
        // An extended file with alpha, and an animation frame holding a lossless image.
        let mut frame = vec![0; 16];
        frame.extend(chunk(b"VP8L", 40));
        let mut anmf = chunk(b"ANMF", frame.len());
        anmf[8..8 + frame.len()].copy_from_slice(&frame);
        let body = [chunk(b"VP8X", 10), chunk(b"ALPH", 7), chunk(b"VP8 ", 30), anmf].concat();
        assert_eq!(webp_lossless_len(&riff(body)), 47);
        // A chunk that claims more than the file counts only what is there.
        let mut cut = riff(chunk(b"VP8L", 10));
        cut[16..20].copy_from_slice(&1_000_000u32.to_le_bytes());
        assert_eq!(webp_lossless_len(&cut), 10);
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
