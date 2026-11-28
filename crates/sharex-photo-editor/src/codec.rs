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
    let format = image::guess_format(bytes).ok();
    // Skia opens an icon at its largest entry; the `image` crate would choose by the directory's bit counts.
    let icon;
    let bytes = if format == Some(image::ImageFormat::Ico) {
        icon = largest_icon_entry(bytes).ok_or("the icon has no image")?;
        &icon[..]
    } else {
        bytes
    };
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().map_err(|e| e.to_string())?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(MAX_DECODE_BYTES);
    reader.limits(limits);
    let webp = format == Some(image::ImageFormat::WebP);
    // Skia's JPEG and WebP codecs apply an EXIF orientation; its PNG codec does not read one, and C# opens TIFF
    // through GDI+, which ignores it.
    let orient = orient && matches!(format, Some(image::ImageFormat::Jpeg | image::ImageFormat::WebP));
    // A TIFF with associated alpha stores premultiplied samples, which GDI+ keeps as they are.
    let premultiplied = format == Some(image::ImageFormat::Tiff) && tiff_alpha_is_associated(bytes);
    let mut decoder = reader.into_decoder().map_err(|e| e.to_string())?;
    let orientation = if orient { decoder.orientation().unwrap_or(image::metadata::Orientation::NoTransforms) } else { image::metadata::Orientation::NoTransforms };
    let mut image = image::DynamicImage::from_decoder(decoder).map_err(|e| e.to_string())?;
    image.apply_orientation(orientation);
    let decoded = image.into_rgba8();
    let (w, h) = decoded.dimensions();
    let mut pixmap = Pixmap::new(w, h).ok_or("the image has no pixels")?;
    for (dst, src) in pixmap.data_mut().chunks_exact_mut(4).zip(decoded.as_raw().chunks_exact(4)) {
        let a = src[3] as u32;
        if premultiplied {
            dst.copy_from_slice(&[src[0].min(src[3]), src[1].min(src[3]), src[2].min(src[3]), src[3]]);
            continue;
        }
        // Skia has libwebp premultiply WebP (`MODE_bgrA`): `(c * a * 0x8081) >> 23`, a shade below rounding.
        let premultiply = if webp { |c: u32, a: u32| ((c * a * 0x8081) >> 23) as u8 } else { premultiply_channel };
        dst.copy_from_slice(&[premultiply(src[0] as u32, a), premultiply(src[1] as u32, a), premultiply(src[2] as u32, a), src[3]]);
    }
    Ok(pixmap)
}

/// `SkIcoCodec`'s choice of entry: the entries in file order, the one whose decoded pixels take the most bytes (the
/// first of equals), returned as an icon holding only that entry. PNG entries take their size and depth from their
/// header (one byte a pixel for 8-bit grey, eight for 16-bit, four otherwise), bitmap entries four bytes a pixel.
fn largest_icon_entry(bytes: &[u8]) -> Option<Vec<u8>> {
    let u16_at = |i: usize| bytes.get(i..i + 2).map(|b| u16::from_le_bytes([b[0], b[1]]));
    let u32_at = |i: usize| bytes.get(i..i + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    let count = u16_at(4)? as usize;
    let mut entries: Vec<(usize, usize, usize)> = (0..count)
        .filter_map(|i| {
            let at = 6 + i * 16;
            Some((u32_at(at + 12)? as usize, u32_at(at + 8)? as usize, at))
        })
        .collect();
    entries.sort_by_key(|e| e.0);
    let mut best: Option<(u64, (usize, usize, usize))> = None;
    let mut read = 6 + count * 16;
    for (offset, size, at) in entries {
        if offset < read || offset >= bytes.len() || offset + size > bytes.len() {
            continue;
        }
        read = offset + size;
        let payload = &bytes[offset..offset + size];
        let pixels = if payload.starts_with(b"\x89PNG\r\n\x1a\n") && payload.len() >= 26 {
            let be = |i: usize| u32::from_be_bytes([payload[i], payload[i + 1], payload[i + 2], payload[i + 3]]) as u64;
            let (depth, colour) = (payload[24], payload[25]);
            let bpp = if depth == 16 { 8 } else if colour == 0 { 1 } else { 4 };
            be(16) * be(20) * bpp
        } else if payload.len() >= 12 {
            let w = i32::from_le_bytes([payload[4], payload[5], payload[6], payload[7]]).unsigned_abs() as u64;
            let h = i32::from_le_bytes([payload[8], payload[9], payload[10], payload[11]]).unsigned_abs() as u64 / 2;
            w * h * 4
        } else {
            continue;
        };
        if best.is_none_or(|(b, _)| pixels > b) {
            best = Some((pixels, (offset, size, at)));
        }
    }
    let (_, (offset, size, at)) = best?;
    let mut out = Vec::with_capacity(22 + size);
    out.extend_from_slice(&[0, 0, 1, 0, 1, 0]);
    out.extend_from_slice(&bytes[at..at + 12]);
    out.extend_from_slice(&22u32.to_le_bytes());
    out.extend_from_slice(&bytes[offset..offset + size]);
    Some(out)
}

/// Whether a TIFF's first image declares its alpha associated (premultiplied): `ExtraSamples` (tag 338) is 1.
fn tiff_alpha_is_associated(bytes: &[u8]) -> bool {
    let le = bytes.starts_with(b"II");
    let u16_at = |i: usize| bytes.get(i..i + 2).map(|b| if le { u16::from_le_bytes([b[0], b[1]]) } else { u16::from_be_bytes([b[0], b[1]]) });
    let u32_at = |i: usize| bytes.get(i..i + 4).map(|b| if le { u32::from_le_bytes([b[0], b[1], b[2], b[3]]) } else { u32::from_be_bytes([b[0], b[1], b[2], b[3]]) });
    let Some(ifd) = u32_at(4).map(|v| v as usize) else { return false };
    let Some(count) = u16_at(ifd) else { return false };
    (0..count as usize).any(|i| {
        let at = ifd + 2 + i * 12;
        // A SHORT value of one or two samples sits in the entry itself.
        u16_at(at) == Some(338) && u16_at(at + 2) == Some(3) && u32_at(at + 4).is_some_and(|n| (1..=2).contains(&n)) && u16_at(at + 8) == Some(1)
    })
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

    /// An icon of PNG entries, each with the bit count its directory entry claims.
    fn icon(entries: &[(u32, u32, u16)]) -> Vec<u8> {
        let pngs: Vec<Vec<u8>> = entries.iter().map(|&(w, h, _)| encode_png(&Pixmap::new(w, h).unwrap()).unwrap()).collect();
        let mut out = vec![0, 0, 1, 0, entries.len() as u8, 0];
        let mut offset = 6 + 16 * entries.len();
        for (&(w, h, bits), png) in entries.iter().zip(&pngs) {
            out.extend_from_slice(&[w as u8, h as u8, 0, 0, 1, 0]);
            out.extend_from_slice(&bits.to_le_bytes());
            out.extend_from_slice(&(png.len() as u32).to_le_bytes());
            out.extend_from_slice(&(offset as u32).to_le_bytes());
            offset += png.len();
        }
        for png in pngs {
            out.extend_from_slice(&png);
        }
        out
    }

    #[test]
    fn an_icon_opens_at_its_largest_entry() {
        // The `image` crate alone would take the 10 x 10 entry for its larger declared bit count.
        let pixmap = decode_oriented(&icon(&[(10, 10, 32), (48, 48, 0)])).unwrap();
        assert_eq!((pixmap.width(), pixmap.height()), (48, 48));
        let pixmap = decode_oriented(&icon(&[(48, 48, 32), (16, 16, 32), (48, 48, 32)])).unwrap();
        assert_eq!((pixmap.width(), pixmap.height()), (48, 48));
    }

    /// A 1 x 1 uncompressed RGBA TIFF whose `ExtraSamples` is `extra` (1 associated, 2 unassociated alpha).
    fn tiff(pixel: [u8; 4], extra: u16) -> Vec<u8> {
        let mut out = b"II* ".to_vec();
        out.extend_from_slice(&8u32.to_le_bytes());
        let tags: [(u16, u16, u32, u32); 10] = [
            (256, 3, 1, 1),
            (257, 3, 1, 1),
            (258, 3, 4, 134),
            (259, 3, 1, 1),
            (262, 3, 1, 2),
            (273, 4, 1, 142),
            (277, 3, 1, 4),
            (278, 3, 1, 1),
            (279, 4, 1, 4),
            (338, 3, 1, extra as u32),
        ];
        out.extend_from_slice(&(tags.len() as u16).to_le_bytes());
        for (tag, kind, count, value) in tags {
            out.extend_from_slice(&tag.to_le_bytes());
            out.extend_from_slice(&kind.to_le_bytes());
            out.extend_from_slice(&count.to_le_bytes());
            out.extend_from_slice(&value.to_le_bytes());
        }
        out.extend_from_slice(&0u32.to_le_bytes());
        assert_eq!(out.len(), 134);
        out.extend_from_slice(&[8, 0, 8, 0, 8, 0, 8, 0]);
        out.extend_from_slice(&pixel);
        out
    }

    #[test]
    fn a_tiff_with_associated_alpha_keeps_its_samples() {
        assert_eq!(decode_oriented(&tiff([100, 50, 25, 128], 2)).unwrap().data(), &[50, 25, 13, 128], "unassociated: premultiplied on open");
        assert_eq!(decode_oriented(&tiff([100, 50, 25, 128], 1)).unwrap().data(), &[100, 50, 25, 128], "associated: kept as stored");
    }

    #[test]
    fn a_png_keeps_its_pixels_whatever_its_exif_orientation() {
        // Skia's PNG codec reads no orientation, so C# opens a 30 x 10 PNG tagged "rotate 90" as 30 x 10.
        let png = encode_png(&Pixmap::new(30, 10).unwrap()).unwrap();
        let exif: [u8; 26] = [0x49, 0x49, 0x2A, 0, 8, 0, 0, 0, 1, 0, 0x12, 0x01, 3, 0, 1, 0, 0, 0, 6, 0, 0, 0, 0, 0, 0, 0];
        let mut chunk = (exif.len() as u32).to_be_bytes().to_vec();
        chunk.extend_from_slice(b"eXIf");
        chunk.extend_from_slice(&exif);
        let mut crc = !0u32;
        for &byte in &chunk[4..] {
            crc ^= byte as u32;
            for _ in 0..8 {
                crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
            }
        }
        chunk.extend_from_slice(&(!crc).to_be_bytes());
        // After the signature and the IHDR chunk (8 + 25 bytes).
        let tagged = [&png[..33], &chunk[..], &png[33..]].concat();
        let pixmap = decode_oriented(&tagged).unwrap();
        assert_eq!((pixmap.width(), pixmap.height()), (30, 10));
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
