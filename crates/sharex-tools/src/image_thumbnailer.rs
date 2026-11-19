//! Image thumbnailer (`legacy/ShareX.Tools/Tools/ImageThumbnailer`): centre-cropped, cover-fitting
//! thumbnails of images, written as JPEG under legacy's file name pattern.
//!
//! Port of `ImageThumbnailerViewModel.GenerateThumbnails` and the `SkiaImageHelpers` it calls —
//! `CreateThumbnail`, `FillBackground`, `LoadImage` and `SaveJPEG` — without the window, its drag-and-drop
//! or its message strings. The thumbnail is legacy's own: the source is cropped to the requested size's
//! aspect ratio, centred, with edges that can land between pixels, and that crop is scaled over the whole
//! size, so nothing shows through and some of the source may not make it in. A source smaller than the
//! size is enlarged, exactly as legacy's `Math.Max` scale does: legacy has no never-upscale rule here.
//!
//! The resampling is legacy's own: the same Mitchell–Netravali cubic kernel as
//! `SkiaImageHelpers.HighQualitySampling`, on premultiplied colour, sampling the fractional crop
//! rectangle directly, with the equal-size copy shortcut of `SkiaImageHelpers.DrawImage`. It is the same
//! `SkiaImageHelpers` machinery `image_resizer` already ports; each tool module stays standalone, so the
//! engine lives here too. Pixels are therefore like-for-like in shape rather than byte-for-byte with
//! Skia's shader: taps outside the source clamp to its edge pixels, and the last bit of each rounded byte
//! follows this port's own arithmetic. The JPEG output is flattened onto white first, exactly as the view
//! model does, then encoded with the `image` crate's encoder, which subsamples 4:2:2 where Skia writes
//! 4:2:0: like-for-like in content, not in bytes.
//!
//! Sizes are whole pixels. Legacy's decimal boxes truncate to `int` for the batch (`(int)Width`), so this
//! port's `u32` sizes are the truncated values the legacy loop worked with.

use anyhow::{Context, Result, bail};
use image::codecs::jpeg::JpegEncoder;
use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageReader, Pixel, RgbImage, Rgba, RgbaImage};
use std::fs;
use std::io::{BufWriter, Write};
use std::ops::DerefMut;
use std::path::{Path, PathBuf};

/// The largest width or height the window accepts (legacy's number boxes stop at 10000).
/// `SkiaImageHelpers.CreateThumbnail` itself takes anything, but a bigger size is refused here instead of
/// trying to allocate a thumbnail of many gigabytes.
pub const MAX_DIMENSION: u32 = 10_000;

/// The width `ImageThumbnailerViewModel` starts with.
pub const DEFAULT_WIDTH: u32 = 150;

/// The height `ImageThumbnailerViewModel` starts with.
pub const DEFAULT_HEIGHT: u32 = 150;

/// The JPEG quality `ImageThumbnailerViewModel` starts with.
pub const DEFAULT_JPEG_QUALITY: u8 = 90;

/// The output file name `ImageThumbnailerViewModel` starts with.
pub const DEFAULT_OUTPUT_FILE_NAME: &str = "$filename_th";

/// The token in the output file name that [`output_file_name`] replaces with the source image's name.
pub const FILE_NAME_TOKEN: &str = "$filename";

/// `Color.White`, the fixed background the view model flattens every thumbnail onto before saving: JPEG
/// has no alpha, and legacy's thumbnailer has no background setting.
const WHITE: Rgba<u8> = Rgba([255, 255, 255, 255]);

/// `SkiaImageHelpers.CreateThumbnail`'s centred cover crop, as (x, y, width, height) in source pixels: the
/// source rectangle the thumbnail is scaled from. Its scale is the larger of `width / source_width` and
/// `height / source_height` — cover, never contain — so the crop keeps the requested size's aspect ratio,
/// and a source smaller than the size is cropped whole and enlarged. The crop is centred, and its edges
/// can land between pixels, exactly like the C# helper's floats. A source with no width or height divides
/// out to infinity, as C#'s floats do; [`create_thumbnail`] guards against that first.
pub fn thumbnail_crop_rect(
    source_width: u32,
    source_height: u32,
    width: u32,
    height: u32,
) -> (f32, f32, f32, f32) {
    // float scale = Math.Max(width / (float)source.Width, height / (float)source.Height);
    let scale = (width as f32 / source_width as f32).max(height as f32 / source_height as f32);
    // float sourceWidth = width / scale, sourceHeight = height / scale;
    let crop_width = width as f32 / scale;
    let crop_height = height as f32 / scale;
    (
        (source_width as f32 - crop_width) / 2.0,
        (source_height as f32 - crop_height) / 2.0,
        crop_width,
        crop_height,
    )
}

/// `SkiaImageHelpers.CreateThumbnail`: the source cropped to `width` x `height`'s aspect ratio, centred,
/// scaled over the whole size.
///
/// The result is exactly `width` x `height`, filled edge to edge; a source smaller than the size is
/// enlarged, as legacy's `Math.Max` scale does. `width` and `height` must be at least 1, like the argument
/// checks of the legacy helper, and at most [`MAX_DIMENSION`], where the legacy window's number boxes
/// stop. Everything else is resampled with legacy's Mitchell–Netravali kernel, except a crop of the same
/// whole-pixel size and position as the size itself, which is copied, like the equal-size fast path of
/// `SkiaImageHelpers.DrawImage`.
pub fn create_thumbnail(source: &RgbaImage, width: u32, height: u32) -> Result<RgbaImage> {
    if width == 0 {
        bail!("width must be at least 1");
    }
    if height == 0 {
        bail!("height must be at least 1");
    }
    if width > MAX_DIMENSION || height > MAX_DIMENSION {
        bail!("width and height must be at most {MAX_DIMENSION}");
    }

    let (source_width, source_height) = source.dimensions();
    if source_width == 0 || source_height == 0 {
        // Legacy's float arithmetic degenerates the same way: a source with no pixels divides out to an
        // empty crop, nothing is drawn, and the thumbnail stays blank. A real decoder never returns such
        // an image.
        return Ok(RgbaImage::new(width, height));
    }

    let (left, top, crop_width, crop_height) =
        thumbnail_crop_rect(source_width, source_height, width, height);
    let source_rect = (left, top, left + crop_width, top + crop_height);

    let mut canvas = RgbaImage::new(width, height); // Transparent, like SkiaImageHelpers.CreateBitmap.
    if is_pixel_copy(source_rect, width, height) {
        copy_rect(source, source_rect, &mut canvas);
    } else {
        resample(source, source_rect, &mut canvas);
    }
    Ok(canvas)
}

/// `SkiaImageHelpers.FillBackground`: the image composited over a solid colour, what legacy flattens
/// thumbnails onto before the JPEG save. Straight source-over in exact integer arithmetic: an opaque
/// colour gives an opaque result, and an opaque source is kept as it is; a partially transparent source
/// can be a step off Skia's own 8-bit fixed-point blend.
pub fn fill_background(source: &RgbaImage, color: Rgba<u8>) -> RgbaImage {
    let mut output = RgbaImage::new(source.width(), source.height());
    for (destination, source) in output.pixels_mut().zip(source.pixels()) {
        let source_alpha = u32::from(source.0[3]);
        let inverse_alpha = 255 - source_alpha;
        let color_alpha = u32::from(color.0[3]);

        // The result alpha, scaled by 255 so the channels can share its denominator.
        let alpha = source_alpha * 255 + color_alpha * inverse_alpha;
        destination.0[3] = ((alpha + 127) / 255).min(255) as u8;
        if alpha == 0 {
            continue; // Transparent over transparent: the blank pixel is the result.
        }

        for channel in 0..3 {
            let blended = u32::from(source.0[channel]) * source_alpha * 255
                + u32::from(color.0[channel]) * color_alpha * inverse_alpha;
            destination.0[channel] = ((blended + alpha / 2) / alpha).min(255) as u8;
        }
    }
    output
}

/// `SkiaImageHelpers.SaveJPEG`, the last step of `GenerateThumbnails`: write `image` to `file_path` as
/// JPEG at `quality`, over whatever is already there (`FileMode.Create`). Legacy encodes with 4:2:0
/// subsampling and ignores alpha; this port encodes with the `image` crate's JPEG encoder, which
/// subsamples 4:2:2 and drops alpha the same way — the image is already opaque where legacy sends it,
/// flattened onto white by the view model first. The folder is not created, and a missing one is an error,
/// as the `DirectoryNotFoundException` that stopped the legacy batch. `quality` is clamped to at most 100
/// like the `Math.Clamp` of `GetJPEGEncoderOptions` (and the encoder lifts 0 to its own minimum of 1).
pub fn save_jpeg(image: &RgbaImage, file_path: &Path, quality: u8) -> Result<()> {
    // Math.Clamp(quality, 0, 100); a u8 is never negative, so a minimum of 100 is the whole clamp.
    let quality = quality.min(100);
    let file = fs::File::create(file_path)
        .with_context(|| format!("failed to create {}", file_path.display()))?;
    let mut writer = BufWriter::new(file);
    // SKJpegEncoderAlphaOption.Ignore: alpha is dropped, not flattened, exactly as the per-pixel to_rgb
    // copy does.
    let rgb = RgbImage::from_fn(image.width(), image.height(), |x, y| {
        image.get_pixel(x, y).to_rgb()
    });
    rgb.write_with_encoder(JpegEncoder::new_with_quality(&mut writer, quality))
        .with_context(|| "failed to encode the image as JPEG")?;
    writer
        .flush()
        .with_context(|| format!("failed to write {}", file_path.display()))
}

/// `GenerateThumbnails`' name building: replace every [`FILE_NAME_TOKEN`] in the template with the source
/// image's name without its extension, case-sensitively, like `string.Replace(..., StringComparison.Ordinal)`.
pub fn output_file_name(file_name_template: &str, source_name: &str) -> String {
    file_name_template.replace(FILE_NAME_TOKEN, source_name)
}

/// `Path.GetFileNameWithoutExtension` for the token: the final component of `file_path`, cut at its last
/// dot. A name that is only an extension (".gitignore") has an empty stem, and a trailing dot is dropped
/// ("photo." is "photo"), exactly like the C# helper; a name with no dot is itself.
pub fn source_stem(file_path: &Path) -> String {
    let name = file_path
        .file_name() // `Path.GetFileName`: the part after the last separator.
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    match name.rfind('.') {
        Some(dot) => name[..dot].to_string(),
        None => name,
    }
}

/// The output path for one image (`GenerateThumbnails`): the folder joined with the filled-in template,
/// with the extension forced to `jpg`, as `Path.Combine` followed by `Path.ChangeExtension` always does
/// here. Only the part after the last dot of the built name goes, so a template of `$filename_th` and a
/// source called `my.photo.png` writes `my.jpg`; a name whose only dot is its first character is replaced
/// whole, exactly as the legacy tool does. A path that is not UTF-8 keeps its closest readable form.
pub fn build_output_path(
    output_folder: &Path,
    file_name_template: &str,
    source_name: &str,
) -> PathBuf {
    let name = output_file_name(file_name_template, source_name);
    // Path.Combine: an empty second part leaves the folder itself.
    let combined = if name.is_empty() {
        output_folder.to_path_buf()
    } else {
        output_folder.join(name)
    };
    change_extension(&combined, "jpg")
}

/// `Path.ChangeExtension`: cut the path at the last dot of its final component, even when that dot is the
/// component's first or last character, then append the extension with its dot. A final component without
/// a dot gains the extension; the backwards scan stops at the first separator, so a folder's own dots are
/// never touched; an empty path stays empty, as the C# helper's early return.
fn change_extension(path: &Path, extension: &str) -> PathBuf {
    let text = path.to_string_lossy();
    if text.is_empty() {
        return PathBuf::new();
    }

    let mut cut = text.len();
    for (index, character) in text.char_indices().rev() {
        if std::path::is_separator(character) {
            break;
        }
        if character == '.' {
            cut = index;
            break;
        }
    }

    let mut changed = text[..cut].to_string();
    if !extension.starts_with('.') {
        changed.push('.');
    }
    changed.push_str(extension);
    PathBuf::from(changed)
}

/// The output folder rule of `AddFiles`: when the folder is still empty it becomes the folder of the first
/// added image, so output lands beside its sources.
pub fn default_output_folder(first_image: &Path) -> &Path {
    first_image.parent().unwrap_or(Path::new(""))
}

/// The pure part of `ImageThumbnailerViewModel.CanGenerate`: at least one image, a size of at least 1 each
/// way, an existing output folder and a file name that is not blank. The busy flag stays with the window.
/// Legacy compares its decimal boxes with `> 0` and truncates them to `int` for the batch, so a fractional
/// 0.5 passed the gate and then failed inside `CreateThumbnail`; the whole-pixel sizes here fold that into
/// the gate.
pub fn can_generate(
    has_images: bool,
    width: u32,
    height: u32,
    output_folder: &Path,
    output_file_name: &str,
) -> bool {
    has_images
        && width > 0
        && height > 0
        && output_folder.is_dir()
        && !output_file_name.trim().is_empty()
}

/// `ImageThumbnailerViewModel.GenerateThumbnails`: thumbnail every loadable image in `image_files` and
/// save it as JPEG to `output_folder` under the filled-in `output_file_name`, returning the files written,
/// in order. A file that is missing or cannot be decoded is skipped, like the `File.Exists` and `LoadImage`
/// checks of the legacy loop, so a corrupt image never stops the others; the first thumbnail or save
/// failure does stop the batch, as the exception that left the legacy loop did, and what was written before
/// it stays written. Two sources with the same name write the same file twice, and both writes are
/// returned, exactly as the legacy loop does. What legacy then does with the list — opening the folder on
/// the first file, counting the images for its message — belongs to the window.
pub fn generate_thumbnails<I, P>(
    image_files: I,
    width: u32,
    height: u32,
    jpeg_quality: u8,
    output_folder: &Path,
    output_file_name: &str,
) -> Result<Vec<PathBuf>>
where
    I: IntoIterator<Item = P>,
    P: AsRef<Path>,
{
    let mut output_files = Vec::new();
    for file_path in image_files {
        let file_path = file_path.as_ref();
        if !file_path.is_file() {
            continue;
        }

        let Some(source) = load_image(file_path) else {
            continue;
        };

        let thumbnail = create_thumbnail(&source, width, height)?;
        // FillBackground(thumbnail, Color.White): the crop can carry transparency at its edges.
        let output = fill_background(&thumbnail, WHITE);
        let output_path =
            build_output_path(output_folder, output_file_name, &source_stem(file_path));
        save_jpeg(&output, &output_path, jpeg_quality)?;
        output_files.push(output_path);
    }

    Ok(output_files)
}

/// The BC-spline cubic kernel of Mitchell and Netravali at B = 1/3, C = 1/3: the exact sampling of
/// `SKCubicResampler.Mitchell`, which `SkiaImageHelpers.HighQualitySampling` holds for every legacy image
/// resize, and which `CreateThumbnail`'s draw passes through. It sums to 1 over whole-pixel shifts, yet
/// still takes 1/18 from each neighbour at an exact pixel centre, which is why the legacy helper copies
/// instead whenever nothing moves (`SkiaImageHelpers.DrawImage`).
fn mitchell_kernel(x: f32) -> f32 {
    let b = 1.0 / 3.0;
    let c = 1.0 / 3.0;
    let a = x.abs();
    let k = if a < 1.0 {
        (12.0 - 9.0 * b - 6.0 * c) * a.powi(3)
            + (-18.0 + 12.0 * b + 6.0 * c) * a.powi(2)
            + (6.0 - 2.0 * b)
    } else if a < 2.0 {
        (-b - 6.0 * c) * a.powi(3)
            + (6.0 * b + 30.0 * c) * a.powi(2)
            + (-12.0 * b - 48.0 * c) * a
            + (8.0 * b + 24.0 * c)
    } else {
        0.0
    };
    k / 6.0
}

/// The four source pixels a Mitchell sample of `position` blends, and their weights: the pixels at
/// `floor(position) - 1` to `floor(position) + 2`, clamped into `size`, weights normalised to 1. `position`
/// is in source pixels, pixel centres at whole numbers, as Skia's rectangle sampling works.
fn sample_taps(position: f32, size: u32) -> ([u32; 4], [f32; 4]) {
    let base = position.floor();
    let fraction = position - base;
    let mut taps = [0_u32; 4];
    let mut weights = [0.0_f32; 4];
    let mut total = 0.0;
    for (k, (tap, weight)) in taps.iter_mut().zip(weights.iter_mut()).enumerate() {
        *weight = mitchell_kernel(k as f32 - 1.0 - fraction);
        *tap = (base as i64 - 1 + k as i64).clamp(0, i64::from(size) - 1) as u32;
        total += *weight;
    }
    for weight in &mut weights {
        *weight /= total;
    }
    (taps, weights)
}

/// Draw `source_rect` (in source pixels; the crop's edges can fall between pixels) onto the whole canvas
/// with Mitchell sampling: the `canvas.DrawImage(source, crop, SKRect.Create(width, height))` of
/// `SkiaImageHelpers.CreateThumbnail`, whose helper passes `HighQualitySampling`. Filtering runs on
/// premultiplied colour, like Skia's premultiplied bitmaps, so transparent edges blend without halos.
fn resample(source: &RgbaImage, source_rect: (f32, f32, f32, f32), canvas: &mut RgbaImage) {
    let (source_width, source_height) = source.dimensions();
    let (left, top, right, bottom) = source_rect;
    let (width, height) = canvas.dimensions();
    let raw = source.as_raw();
    let row_stride = source_width as usize * 4;

    // A destination pixel centre j + 0.5 maps to source position left + (j + 0.5) * scale, in pixel
    // units, like Skia's rectangle mapping. The column taps are the same for every row.
    let column_taps: Vec<_> = (0..width)
        .map(|j| {
            let position = left + (j as f32 + 0.5) * ((right - left) / width as f32) - 0.5;
            sample_taps(position, source_width)
        })
        .collect();

    for i in 0..height {
        let position = top + (i as f32 + 0.5) * ((bottom - top) / height as f32) - 0.5;
        let (row_taps, row_weights) = sample_taps(position, source_height);
        for j in 0..width {
            let (column_taps, column_weights) = column_taps[j as usize];
            // Premultiplied colour, times 255, so unpremultiplying is one division per channel at the end.
            let mut accumulator = [0.0_f32; 4];
            for (row, row_weight) in row_taps.iter().zip(&row_weights) {
                let row_start = *row as usize * row_stride;
                for (column, column_weight) in column_taps.iter().zip(&column_weights) {
                    let weight = row_weight * column_weight;
                    let pixel = &raw[row_start + *column as usize * 4..][..4];
                    let alpha = f32::from(pixel[3]);
                    accumulator[3] += alpha * weight;
                    for channel in 0..3 {
                        accumulator[channel] += f32::from(pixel[channel]) * alpha * weight;
                    }
                }
            }
            canvas.put_pixel(j, i, unpremultiply(&accumulator));
        }
    }
}

/// The straight-alpha pixel for a premultiplied `[colour * alpha, ..., alpha]` accumulator. A zero alpha
/// byte carries no colour: legacy stores premultiplied bytes, and unpremultiplying one that is fully
/// transparent gives black.
fn unpremultiply(accumulator: &[f32; 4]) -> Rgba<u8> {
    let alpha = accumulator[3].round().clamp(0.0, 255.0);
    if alpha <= 0.0 {
        return Rgba([0, 0, 0, 0]);
    }
    let mut pixel = [0_u8; 4];
    for channel in 0..3 {
        pixel[channel] = (accumulator[channel] / accumulator[3])
            .round()
            .clamp(0.0, 255.0) as u8;
    }
    pixel[3] = alpha as u8;
    Rgba(pixel)
}

/// `SkiaImageHelpers.DrawImage`'s shortcut: a source crop and destination of the same whole-pixel size, at
/// whole-pixel positions, is copied rather than resampled, because Mitchell blends neighbouring pixels even
/// at the original size. The legacy check also requires an identity matrix and whole-pixel destination
/// edges, both always true for a thumbnail's fresh canvas.
fn is_pixel_copy(source_rect: (f32, f32, f32, f32), width: u32, height: u32) -> bool {
    let (left, top, right, bottom) = source_rect;
    right - left == width as f32
        && bottom - top == height as f32
        && left.trunc() == left
        && top.trunc() == top
}

/// Copy the whole-pixel `source_rect` of `source` onto the canvas, a row at a time: the draw the legacy
/// shortcut makes when nothing moves (`SkiaImageHelpers.DrawImage`).
fn copy_rect(source: &RgbaImage, source_rect: (f32, f32, f32, f32), canvas: &mut RgbaImage) {
    let (source_width, _) = source.dimensions();
    let (left, top, _, _) = source_rect; // Integral, as `is_pixel_copy` checked.
    let source_left = left as u32;
    let source_top = top as u32;
    let width = canvas.width() as usize;
    let height = canvas.height() as usize;
    let row_bytes = width * 4;
    for row in 0..height {
        let source_start =
            ((source_top as usize + row) * source_width as usize + source_left as usize) * 4;
        let canvas_start = row * width * 4;
        canvas.deref_mut()[canvas_start..canvas_start + row_bytes]
            .copy_from_slice(&source.as_raw()[source_start..source_start + row_bytes]);
    }
}

/// `SkiaImageHelpers.LoadImage`: decode a file, applying its EXIF orientation, as
/// `HelpersOptions.RotateImageByExifOrientationData` (on by default) makes legacy do. Returns nothing
/// when the file cannot be decoded, like the null of the legacy helper, so a bad image never stops the
/// batch.
fn load_image(file_path: &Path) -> Option<RgbaImage> {
    let reader = ImageReader::open(file_path)
        .ok()?
        .with_guessed_format()
        .ok()?;
    let mut decoder = reader.into_decoder().ok()?;
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut image = DynamicImage::from_decoder(decoder).ok()?;
    image.apply_orientation(orientation);
    Some(image.to_rgba8())
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ColorType, GenericImageView};

    const RED: Rgba<u8> = Rgba([255, 0, 0, 255]);
    const BLUE: Rgba<u8> = Rgba([0, 0, 255, 255]);
    const TRANSPARENT: Rgba<u8> = Rgba([0, 0, 0, 0]);

    fn solid(width: u32, height: u32, color: Rgba<u8>) -> RgbaImage {
        RgbaImage::from_pixel(width, height, color)
    }

    fn temp_folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!(
            "sharex-tools-image-thumbnailer-test-{}-{name}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).expect("create the test folder");
        folder
    }

    #[test]
    fn thumbnail_crop_rect_matches_the_legacy_math() {
        // scale = Math.Max(width / sourceWidth, height / sourceHeight): the larger ratio wins, so the crop
        // covers and the other side is cut.
        assert_eq!(
            thumbnail_crop_rect(300, 200, 150, 150),
            (50.0, 0.0, 200.0, 200.0)
        );
        assert_eq!(
            thumbnail_crop_rect(200, 300, 150, 150),
            (0.0, 50.0, 200.0, 200.0)
        );
        // An exact fit: the whole source.
        assert_eq!(
            thumbnail_crop_rect(150, 150, 150, 150),
            (0.0, 0.0, 150.0, 150.0)
        );
        // A size that divides one source side exactly crops at whole pixels (the copy path).
        assert_eq!(
            thumbnail_crop_rect(200, 150, 150, 150),
            (25.0, 0.0, 150.0, 150.0)
        );
        assert_eq!(
            thumbnail_crop_rect(150, 200, 150, 150),
            (0.0, 25.0, 150.0, 150.0)
        );
        // An odd side centres the crop between pixels (the resample path).
        assert_eq!(
            thumbnail_crop_rect(201, 150, 150, 150),
            (25.5, 0.0, 150.0, 150.0)
        );
        // A source smaller than the size is cropped whole and enlarged: Math.Max, never Math.Min, so
        // legacy upscales.
        assert_eq!(
            thumbnail_crop_rect(100, 100, 150, 150),
            (0.0, 0.0, 100.0, 100.0)
        );
        assert_eq!(
            thumbnail_crop_rect(1000, 100, 150, 150),
            (450.0, 0.0, 100.0, 100.0)
        );
        assert_eq!(
            thumbnail_crop_rect(100, 1000, 150, 150),
            (0.0, 450.0, 100.0, 100.0)
        );
        assert_eq!(thumbnail_crop_rect(1, 1, 150, 150), (0.0, 0.0, 1.0, 1.0));
        // Non-square sizes crop to the size's aspect ratio.
        assert_eq!(
            thumbnail_crop_rect(100, 100, 200, 100),
            (0.0, 25.0, 100.0, 50.0)
        );
        assert_eq!(
            thumbnail_crop_rect(100, 100, 100, 200),
            (25.0, 0.0, 50.0, 100.0)
        );
        // An extreme aspect: 3 pixels tall, so the crop is 3x3 out of 10000x3.
        assert_eq!(
            thumbnail_crop_rect(10_000, 3, 150, 150),
            (4998.5, 0.0, 3.0, 3.0)
        );
        assert_eq!(
            thumbnail_crop_rect(3, 10_000, 150, 150),
            (0.0, 4998.5, 3.0, 3.0)
        );
        // 150/480 is 5/16, exact in floats, so a VGA image crops to a 480x480 square at x = 80.
        assert_eq!(
            thumbnail_crop_rect(640, 480, 150, 150),
            (80.0, 0.0, 480.0, 480.0)
        );
    }

    #[test]
    fn thumbnail_crop_rect_stays_inside_up_to_a_float_step() {
        // A scale that is not exact in floats can centre the crop a rounding step outside the source, as
        // the C# helper's own floats do; the sampling clamps those taps back inside.
        for (source_width, source_height) in [(9999_u32, 9999_u32), (9973, 4211)] {
            let (x, y, crop_width, crop_height) =
                thumbnail_crop_rect(source_width, source_height, 150, 150);
            assert!(x >= -1.0 && x + crop_width <= source_width as f32 + 1.0);
            assert!(y >= -1.0 && y + crop_height <= source_height as f32 + 1.0);
            // A square size always crops a square: both sides divide by the same scale.
            assert_eq!(crop_width, crop_height);
        }
    }

    #[test]
    fn create_thumbnail_rejects_sizes_below_one_and_above_the_window_limit() {
        let source = solid(2, 2, RED);
        // ArgumentOutOfRangeException.ThrowIfLessThan, as the legacy helper checks.
        assert!(create_thumbnail(&source, 0, 10).is_err());
        assert!(create_thumbnail(&source, 10, 0).is_err());
        // The window's number boxes stop at 10000, and this port refuses to allocate beyond it.
        assert!(create_thumbnail(&source, MAX_DIMENSION + 1, 10).is_err());
        assert!(create_thumbnail(&source, 10, MAX_DIMENSION + 1).is_err());
        assert!(create_thumbnail(&source, 10, 10).is_ok());
    }

    #[test]
    fn create_thumbnail_covers_the_whole_size_up_and_down() {
        // 4x2 into 2x6: the crop is 0.67x2 at x = 1.67 (fractional), scaled over the whole size.
        let output = create_thumbnail(&solid(4, 2, RED), 2, 6).unwrap();
        assert_eq!(output.dimensions(), (2, 6));
        assert!(output.pixels().all(|pixel| pixel == &RED));

        // A single pixel is enlarged, like Math.Max does: legacy has no never-upscale rule.
        let output = create_thumbnail(&solid(1, 1, RED), 5, 5).unwrap();
        assert_eq!(output.dimensions(), (5, 5));
        assert!(output.pixels().all(|pixel| pixel == &RED));

        // 100x100 into 150x150: the whole source, upscaled 1.5x.
        let output = create_thumbnail(&solid(100, 100, BLUE), 150, 150).unwrap();
        assert_eq!(output.dimensions(), (150, 150));
        assert!(output.pixels().all(|pixel| pixel == &BLUE));
    }

    #[test]
    fn create_thumbnail_copies_a_whole_pixel_crop_without_resampling() {
        // 200x150 into 150x150: the crop is 150x150 at (25, 0), whole pixels, so the equal-size shortcut of
        // SkiaImageHelpers.DrawImage copies it rather than filtering it.
        let mut source = solid(200, 150, RED);
        source.put_pixel(125, 100, BLUE); // Lands on (100, 100) of the thumbnail.
        let output = create_thumbnail(&source, 150, 150).unwrap();
        assert_eq!(output.get_pixel(100, 100), &BLUE);
        assert_eq!(output.get_pixel(0, 0), &RED); // From source (25, 0).

        // The same shortcut on the other axis: 150x200 crops to 150x150 at (0, 25).
        let mut source = solid(150, 200, RED);
        source.put_pixel(100, 125, BLUE); // Lands on (100, 100) of the thumbnail.
        let output = create_thumbnail(&source, 150, 150).unwrap();
        assert_eq!(output.get_pixel(100, 100), &BLUE);
        assert_eq!(output.get_pixel(0, 0), &RED); // From source (0, 25).
    }

    #[test]
    fn create_thumbnail_resamples_a_fractional_crop() {
        // 201x150 into 150x150: the crop starts at x = 25.5, between pixels, so the columns are filtered
        // with Mitchell rather than copied. The crop covers [25.5, 175.5), red up to source x = 99 and
        // blue from 100, so the left edge stays pure red and the right pure blue.
        let mut source = RgbaImage::new(201, 150);
        for y in 0..150 {
            for x in 0..201 {
                source.put_pixel(x, y, if x < 100 { RED } else { BLUE });
            }
        }
        let output = create_thumbnail(&source, 150, 150).unwrap();
        assert_eq!(output.dimensions(), (150, 150));
        for y in 0..150 {
            assert_eq!(output.get_pixel(0, y), &RED, "at (0, {y})");
            assert_eq!(output.get_pixel(149, y), &BLUE, "at (149, {y})");
        }
    }

    #[test]
    fn create_thumbnail_filters_premultiplied_colour() {
        // The centred 1x1 crop of a 2x1 source starts at x = 0.5, so the single sample sits exactly
        // between the pixels: half of each, on premultiplied colour. Opaque red under 127/255 blue keeps
        // its red at full strength, which straight-alpha filtering would fade to half.
        let mut source = RgbaImage::new(2, 1);
        source.put_pixel(0, 0, RED);
        source.put_pixel(1, 0, Rgba([0, 0, 255, 127]));
        let output = create_thumbnail(&source, 1, 1).unwrap();
        assert_eq!(output.get_pixel(0, 0).0, [170, 0, 85, 191]);
    }

    #[test]
    fn create_thumbnail_of_an_empty_source_is_blank() {
        // Legacy's float arithmetic degenerates the crop to nothing, so nothing is drawn.
        let output = create_thumbnail(&RgbaImage::new(0, 0), 3, 2).unwrap();
        assert_eq!(output.dimensions(), (3, 2));
        assert!(output.pixels().all(|pixel| pixel == &TRANSPARENT));
    }

    #[test]
    fn fill_background_composites_over_the_colour() {
        let mut source = RgbaImage::new(2, 1);
        source.put_pixel(0, 0, RED); // Opaque: unchanged.
        source.put_pixel(1, 0, Rgba([255, 0, 0, 128])); // Half-transparent red over white.
        let output = fill_background(&source, WHITE);
        assert_eq!(output.get_pixel(0, 0), &RED);
        // 255*128/255 + 255*127/255 = 255 red, and the absent channels get half: 128*255/255 = 127.
        assert_eq!(output.get_pixel(1, 0).0, [255, 127, 127, 255]);

        // A fully transparent source leaves the colour itself.
        let output = fill_background(&RgbaImage::new(1, 1), BLUE);
        assert_eq!(output.get_pixel(0, 0), &BLUE);
    }

    #[test]
    fn output_file_name_replaces_every_token() {
        assert_eq!(output_file_name("$filename_th", "photo"), "photo_th");
        assert_eq!(output_file_name("$filename-$filename", "x"), "x-x");
        // Ordinal and case-sensitive: $FILENAME is not the token.
        assert_eq!(output_file_name("$FILENAME_th", "photo"), "$FILENAME_th");
    }

    #[test]
    fn source_stem_cuts_the_last_component_at_its_last_dot() {
        assert_eq!(source_stem(Path::new("/photos/Photo.png")), "Photo");
        assert_eq!(
            source_stem(Path::new("/photos/archive.tar.gz")),
            "archive.tar"
        );
        assert_eq!(source_stem(Path::new("/photos/README")), "README");
        // Path.GetFileNameWithoutExtension treats a name that is only an extension as an empty stem,
        // and a trailing dot as the extension boundary.
        assert_eq!(source_stem(Path::new("/photos/.gitignore")), "");
        assert_eq!(source_stem(Path::new("/photos/photo.")), "photo");
    }

    #[test]
    fn build_output_path_forces_the_jpg_extension() {
        // The default template: the extension is added.
        let path = build_output_path(Path::new("out"), "$filename_th", "photo");
        assert_eq!(path.parent(), Some(Path::new("out")));
        assert_eq!(
            path.file_name().and_then(|name| name.to_str()),
            Some("photo_th.jpg")
        );

        // The template's own extension is replaced.
        let path = build_output_path(Path::new("out"), "$filename_th.png", "photo");
        assert_eq!(
            path.file_name().and_then(|name| name.to_str()),
            Some("photo_th.jpg")
        );

        // Path.ChangeExtension semantics: only the part after the last dot goes, so a dotted source name
        // writes my.jpg from the default template, as legacy does.
        let path = build_output_path(Path::new("out"), "$filename_th", "my.photo");
        assert_eq!(
            path.file_name().and_then(|name| name.to_str()),
            Some("my.jpg")
        );

        // A source that is only an extension fills the token with an empty stem, so the default template
        // becomes "_th"; a template that is only a token leaves the folder itself, which the extension
        // lands on, as Path.Combine and Path.ChangeExtension do in legacy.
        let path = build_output_path(Path::new("out"), "$filename_th", "");
        assert_eq!(
            path.file_name().and_then(|name| name.to_str()),
            Some("_th.jpg")
        );
        let path = build_output_path(Path::new("out"), "$filename", "");
        assert_eq!(
            path.file_name().and_then(|name| name.to_str()),
            Some("out.jpg")
        );
        // ChangeExtension cuts at the last dot even when it is the name's first character: a template
        // that is only an extension is replaced whole, not appended to.
        let path = build_output_path(Path::new("out"), "$filename.png", "");
        assert_eq!(
            path.file_name().and_then(|name| name.to_str()),
            Some(".jpg")
        );
    }

    #[test]
    fn default_output_folder_is_the_folder_of_the_first_image() {
        assert_eq!(
            default_output_folder(Path::new("/photos/2026/a.png")),
            Path::new("/photos/2026")
        );
        // A bare file name gives the empty folder, like Path.GetDirectoryName.
        assert_eq!(default_output_folder(Path::new("a.png")), Path::new(""));
    }

    #[test]
    fn can_generate_needs_images_size_folder_and_name() {
        let folder = temp_folder("can-generate");
        assert!(can_generate(
            true,
            DEFAULT_WIDTH,
            DEFAULT_HEIGHT,
            &folder,
            DEFAULT_OUTPUT_FILE_NAME
        ));
        assert!(!can_generate(
            false,
            DEFAULT_WIDTH,
            DEFAULT_HEIGHT,
            &folder,
            DEFAULT_OUTPUT_FILE_NAME
        ));
        assert!(!can_generate(
            true,
            0,
            DEFAULT_HEIGHT,
            &folder,
            DEFAULT_OUTPUT_FILE_NAME
        ));
        assert!(!can_generate(
            true,
            DEFAULT_WIDTH,
            0,
            &folder,
            DEFAULT_OUTPUT_FILE_NAME
        ));
        assert!(!can_generate(
            true,
            DEFAULT_WIDTH,
            DEFAULT_HEIGHT,
            &folder,
            "  "
        ));
        assert!(!can_generate(
            true,
            DEFAULT_WIDTH,
            DEFAULT_HEIGHT,
            Path::new("/does-not-exist"),
            DEFAULT_OUTPUT_FILE_NAME
        ));
    }

    #[test]
    fn generate_thumbnails_writes_the_pattern_into_the_same_folder() {
        let folder = temp_folder("generate");
        let first = folder.join("alpha.png");
        let second = folder.join("beta.png");
        solid(60, 30, RED)
            .save(&first)
            .expect("save the source image");
        solid(30, 60, BLUE)
            .save(&second)
            .expect("save the source image");
        let missing = folder.join("missing.png");
        let broken = folder.join("broken.png");
        fs::write(&broken, b"not an image").unwrap();

        let outputs = generate_thumbnails(
            [&first, &missing, &broken, &second],
            DEFAULT_WIDTH,
            DEFAULT_HEIGHT,
            DEFAULT_JPEG_QUALITY,
            &folder, // AddFiles' rule: output lands in the sources' folder.
            DEFAULT_OUTPUT_FILE_NAME,
        )
        .unwrap();

        // The missing and undecodable files are skipped; the rest keep their order.
        assert_eq!(outputs.len(), 2);
        assert_eq!(outputs[0].parent(), Some(folder.as_path()));
        assert_eq!(outputs[1].parent(), Some(folder.as_path()));
        assert_eq!(
            outputs[0].file_name().and_then(|name| name.to_str()),
            Some("alpha_th.jpg")
        );
        assert_eq!(
            outputs[1].file_name().and_then(|name| name.to_str()),
            Some("beta_th.jpg")
        );

        // The thumbnail is the default 150x150, cover: solid sources stay solid.
        let saved = image::open(&outputs[0]).unwrap();
        assert_eq!(saved.dimensions(), (150, 150));
        assert_eq!(saved.color(), ColorType::Rgb8); // JPEG has no alpha.
        let saved = saved.to_rgba8();
        let red = saved.get_pixel(75, 75).0;
        assert!(
            red[0] > 200 && red[1] < 50 && red[2] < 50,
            "at (75, 75): {red:?}"
        );
    }

    #[test]
    fn generate_thumbnails_overwrites_the_same_name_and_lists_both() {
        let folder = temp_folder("overwrite");
        let png = folder.join("a.png");
        let jpg = folder.join("a.jpg");
        solid(40, 20, RED)
            .save(&png)
            .expect("save the source image");
        // A JPEG source has no alpha, so it is written from an RGB buffer.
        RgbImage::from_pixel(20, 40, image::Rgb([0, 0, 255]))
            .save(&jpg)
            .expect("save the source image");

        let outputs = generate_thumbnails(
            [&png, &jpg],
            20,
            20,
            DEFAULT_JPEG_QUALITY,
            &folder,
            "$filename_th",
        )
        .unwrap();

        // Both sources write a_th.jpg: the second overwrites the first, and legacy's list carries both.
        assert_eq!(outputs.len(), 2);
        assert_eq!(outputs[0], outputs[1]);
        assert_eq!(
            outputs[0].file_name().and_then(|name| name.to_str()),
            Some("a_th.jpg")
        );
        assert!(outputs[0].is_file());
    }

    #[test]
    fn generate_thumbnails_flattens_transparency_onto_white() {
        let folder = temp_folder("flatten");
        let source = folder.join("blank.png");
        RgbaImage::new(10, 10)
            .save(&source)
            .expect("save the source image");

        let outputs = generate_thumbnails(
            [&source],
            DEFAULT_WIDTH,
            DEFAULT_HEIGHT,
            DEFAULT_JPEG_QUALITY,
            &folder,
            DEFAULT_OUTPUT_FILE_NAME,
        )
        .unwrap();

        // FillBackground(thumbnail, Color.White): a fully transparent source becomes white, not black.
        let saved = image::open(&outputs[0]).unwrap().to_rgba8();
        for pixel in saved.pixels() {
            assert!(
                pixel.0[..3].iter().all(|channel| *channel >= 248),
                "{pixel:?}"
            );
        }
    }

    #[test]
    fn generate_thumbnails_stops_when_the_output_folder_is_missing() {
        let folder = temp_folder("missing-folder");
        let source = folder.join("a.png");
        solid(4, 4, RED)
            .save(&source)
            .expect("save the source image");

        // Legacy's SaveJPEG does not create the folder: the FileStream throws and the batch stops. The
        // gate (can_generate) is what keeps the window out of this state.
        assert!(
            generate_thumbnails(
                [&source],
                DEFAULT_WIDTH,
                DEFAULT_HEIGHT,
                DEFAULT_JPEG_QUALITY,
                &folder.join("absent"),
                DEFAULT_OUTPUT_FILE_NAME
            )
            .is_err()
        );
    }

    #[test]
    fn generate_thumbnails_encodes_the_quality_edges() {
        let folder = temp_folder("quality");
        let source = folder.join("a.png");
        solid(8, 8, RED)
            .save(&source)
            .expect("save the source image");

        // The slider runs 0 to 100; the encoder lifts 0 to its own minimum of 1.
        for quality in [0_u8, 90, 100] {
            let outputs =
                generate_thumbnails([&source], 10, 10, quality, &folder, "$filename_th").unwrap();
            let saved = image::open(&outputs[0]).unwrap();
            assert_eq!(saved.dimensions(), (10, 10));
        }
    }

    #[test]
    fn generate_thumbnails_rejects_sizes_below_one() {
        let folder = temp_folder("zero-size");
        let source = folder.join("a.png");
        solid(2, 2, RED).save(&source).unwrap();

        assert!(
            generate_thumbnails(
                [&source],
                0,
                8,
                DEFAULT_JPEG_QUALITY,
                &folder,
                "$filename_th"
            )
            .is_err()
        );
        assert!(
            generate_thumbnails(
                [&source],
                8,
                0,
                DEFAULT_JPEG_QUALITY,
                &folder,
                "$filename_th"
            )
            .is_err()
        );
    }
}
