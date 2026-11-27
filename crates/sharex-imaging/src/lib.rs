//! Image loading, saving and pixel operations.

pub mod color;
pub mod color_convert;
pub mod effects;

use anyhow::{Context, Result};
use image::{ImageFormat, RgbaImage};
use std::path::Path;

/// Loads any supported image as straight RGBA.
pub fn load_image(path: &Path) -> Result<RgbaImage> {
    let image = image::ImageReader::open(path)
        .with_context(|| format!("opening {}", path.display()))?
        .with_guessed_format()?
        .decode()
        .with_context(|| format!("decoding {}", path.display()))?;
    Ok(image.into_rgba8())
}

/// The format for a file extension, PNG when unknown.
pub fn format_for(path: &Path) -> ImageFormat {
    path.extension()
        .and_then(|e| ImageFormat::from_extension(e))
        .unwrap_or(ImageFormat::Png)
}

/// Saves an image in the format of its extension. Formats without alpha (JPEG, BMP) get the image flattened
/// onto white, as ShareX does.
pub fn save_image(image: &RgbaImage, path: &Path) -> Result<()> {
    let format = format_for(path);
    match format {
        ImageFormat::Jpeg | ImageFormat::Bmp => {
            let rgb = flatten_onto(image, [255, 255, 255]);
            rgb.save_with_format(path, format)?;
        }
        _ => image.save_with_format(path, format)?,
    }
    Ok(())
}

/// An encoded image and its format.
pub struct Encoded {
    pub bytes: Vec<u8>,
    pub format: ImageFormat,
}

impl Encoded {
    pub fn extension(&self) -> &'static str {
        match self.format {
            ImageFormat::Jpeg => "jpg",
            ImageFormat::Gif => "gif",
            ImageFormat::Bmp => "bmp",
            ImageFormat::WebP => "webp",
            ImageFormat::Tiff => "tif",
            ImageFormat::Ico => "ico",
            _ => "png",
        }
    }
}

/// Encodes `image` as `format`; JPEG and BMP are flattened onto white.
pub fn encode(image: &RgbaImage, format: ImageFormat, jpeg_quality: u8) -> Result<Vec<u8>> {
    let mut out = std::io::Cursor::new(Vec::new());
    match format {
        ImageFormat::Jpeg => {
            let rgb = flatten_onto(image, [255, 255, 255]);
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, jpeg_quality.clamp(1, 100)).encode_image(&rgb)?;
        }
        ImageFormat::Bmp => flatten_onto(image, [255, 255, 255]).write_to(&mut out, format)?,
        ImageFormat::Png => {
            use image::ImageEncoder;
            // ShareX's default PNG compression level 1 is a fast compression.
            image::codecs::png::PngEncoder::new_with_quality(&mut out, image::codecs::png::CompressionType::Fast, image::codecs::png::FilterType::Adaptive)
                .write_image(image.as_raw(), image.width(), image.height(), image::ExtendedColorType::Rgba8)?;
        }
        _ => image.write_to(&mut out, format)?,
    }
    Ok(out.into_inner())
}

/// `TaskHelpers.PrepareImage`: encodes in `format`, switching to JPEG when the result is larger than
/// `auto_jpeg_size_kb` (`ImageAutoUseJPEG`, sizes in kB of 1000 bytes).
pub fn prepare_image(image: &RgbaImage, format: ImageFormat, jpeg_quality: u8, auto_jpeg_size_kb: Option<u64>) -> Result<Encoded> {
    let bytes = encode(image, format, jpeg_quality)?;
    if let Some(limit) = auto_jpeg_size_kb {
        if format != ImageFormat::Jpeg && bytes.len() as u64 > limit * 1000 {
            return Ok(Encoded { bytes: encode(image, ImageFormat::Jpeg, jpeg_quality)?, format: ImageFormat::Jpeg });
        }
    }
    Ok(Encoded { bytes, format })
}

/// Composites onto an opaque background color.
pub fn flatten_onto(image: &RgbaImage, background: [u8; 3]) -> image::RgbImage {
    let mut out = image::RgbImage::new(image.width(), image.height());
    for (dst, src) in out.pixels_mut().zip(image.pixels()) {
        let a = src[3] as u32;
        let mix = |c: u8, b: u8| ((c as u32 * a + b as u32 * (255 - a) + 127) / 255) as u8;
        *dst = image::Rgb([mix(src[0], background[0]), mix(src[1], background[1]), mix(src[2], background[2])]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_png() {
        let dir = std::env::temp_dir().join("sharex-imaging-test");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("t.png");
        let mut img = RgbaImage::new(3, 2);
        img.put_pixel(1, 1, image::Rgba([10, 20, 30, 40]));
        save_image(&img, &path).unwrap();
        assert_eq!(load_image(&path).unwrap(), img);
    }

    #[test]
    fn flattens_transparency_onto_white() {
        let img = RgbaImage::from_pixel(1, 1, image::Rgba([0, 0, 0, 0]));
        assert_eq!(flatten_onto(&img, [255, 255, 255]).get_pixel(0, 0).0, [255, 255, 255]);
    }
}
