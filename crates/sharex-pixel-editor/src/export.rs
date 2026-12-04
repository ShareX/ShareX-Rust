//! Exporting a sprite (`SpriteFile`'s export half): a frame as PNG, JPEG, WebP or GIF, the animation as GIF, APNG or
//! numbered images, and sprite sheets with their JSON.

use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::Serialize;

use crate::argb;
use crate::buffer::PixelBuffer;
use crate::codec;
use crate::compositor;
use crate::effects::{self, ResizeMethod};
use crate::geometry::{PointI, RectI};
use crate::gif::{AnimatedGif, IndexedImage};
use crate::layers::Layer;
use crate::palettes;
use crate::sprite::Sprite;

/// How the frames are laid out on a sprite sheet.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum SheetLayout {
    #[default]
    Horizontal,
    Vertical,
    Grid,
    /// Packs frames of different sizes tightly; used with trimming.
    Packed,
}

/// `ExportOptions`.
#[derive(Clone, Copy)]
pub struct ExportOptions<'a> {
    pub scale: i32,
    /// The frames to export, in playback order.
    pub frames: &'a [i32],
    pub looping: bool,
    pub layout: SheetLayout,
    pub columns: i32,
    pub padding: i32,
    pub spacing: i32,
    pub write_metadata: bool,
    /// Enlarges with the edge-smoothing pixel art scaler instead of plain pixel repetition.
    pub smooth_scale: bool,
    /// Crops every frame on a sheet to its visible pixels.
    pub trim: bool,
    /// Frames that look the same share one image on a sheet.
    pub merge_duplicates: bool,
    /// Layers to include; `None` exports every visible layer.
    pub layer_filter: Option<&'a dyn Fn(&Layer) -> bool>,
}

impl Default for ExportOptions<'_> {
    fn default() -> Self {
        Self {
            scale: 1,
            frames: &[],
            looping: true,
            layout: SheetLayout::Horizontal,
            columns: 8,
            padding: 0,
            spacing: 0,
            write_metadata: true,
            smooth_scale: false,
            trim: false,
            merge_duplicates: false,
            layer_filter: None,
        }
    }
}

/// The file name of `path` split as .NET splits it: `GetFileNameWithoutExtension` and `GetExtension`. The extension
/// runs from the last dot, with the dot, so `.png` is all extension; a name ending in a dot has none and loses the dot.
pub fn split_name(path: &Path) -> (String, String) {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    match name.rfind('.') {
        Some(i) if i + 1 == name.len() => (name[..i].to_owned(), String::new()),
        Some(i) => (name[..i].to_owned(), name[i..].to_owned()),
        None => (name, String::new()),
    }
}

/// `Path.GetExtension`.
fn extension_of(path: &Path) -> String {
    split_name(path).1
}

/// `Path.ChangeExtension(path, extension)`, with `extension` starting with its dot.
fn change_extension(path: &Path, extension: &str) -> PathBuf {
    path.with_file_name(format!("{}{extension}", split_name(path).0))
}

/// The size of a frame exported at `scale` (below 1 counts as 1), or an error when it cannot be one buffer. C# fails
/// such an export with an exception the window shows.
fn scaled_size(sprite: &Sprite, scale: i32) -> Result<(i32, i32)> {
    let scale = scale.max(1);
    match (sprite.width().checked_mul(scale), sprite.height().checked_mul(scale)) {
        (Some(w), Some(h)) if i64::from(w) * i64::from(h) <= i64::from(i32::MAX) => Ok((w, h)),
        _ => bail!("the export is too large ({} x {} at {scale}x)", sprite.width(), sprite.height()),
    }
}

/// Checks that `count` buffers of `pixels` pixels can be had now (reserved and released), so that an export too large
/// for the memory is an error rather than an abort.
fn probe_pixels(pixels: i64, count: i64) -> Result<()> {
    let len = usize::try_from(pixels.saturating_mul(count)).ok().context("the export is too large")?;
    let mut probe: Vec<u32> = Vec::new();
    probe.try_reserve_exact(len).ok().context("not enough memory to export the image")?;
    Ok(())
}

/// C# reads `sprite.Frames[frame]` for the GIF and APNG durations and the sheet's JSON, which throws for a frame that
/// does not exist.
fn check_frames(sprite: &Sprite, frames: &[i32]) -> Result<()> {
    if let Some(frame) = frames.iter().find(|&&f| f < 0 || f >= sprite.frame_count()) {
        bail!("frame {frame} does not exist");
    }
    Ok(())
}

/// `EncodeImage`: the image as PNG, or as JPEG (flattened on white) or WebP at `quality` when the extension says so.
/// JPEG and WebP go through the Image converter's encoders, which write them as Skia does in C#: JPEG at 4:2:0 with
/// libjpeg's averaged chroma, WebP lossy through libwebp with Skia's settings (the same bytes).
pub fn encode_image(buffer: &PixelBuffer, extension: &str, quality: i32) -> Result<Vec<u8>> {
    use sharex_tools::image_converter::{ConvertOptions, ImageConverterOutputFormat, JpegSubsampling, encode_to_vec};

    let (width, height) = (buffer.width() as u32, buffer.height() as u32);
    // SkiaSharp's `Encode(format, quality)` takes 0 to 100; libjpeg counts 0 as 1, which the JPEG encoder does too.
    let quality = quality.clamp(0, 100) as u8;
    match extension.to_lowercase().as_str() {
        ".jpg" | ".jpeg" => {
            // JPEG has no alpha: Skia draws the straight colours over white, and the encoder gets the opaque result.
            let mut rgba = Vec::new();
            rgba.try_reserve_exact(buffer.pixels().len() * 4).ok().context("not enough memory to encode the image")?;
            for &p in buffer.pixels() {
                let a = argb::a(p);
                let over_white = |c: i32| (mul_div255_round(c, a) + 255 - a) as u8;
                rgba.extend_from_slice(&[over_white(argb::r(p)), over_white(argb::g(p)), over_white(argb::b(p)), 255]);
            }
            let image = image::RgbaImage::from_raw(width, height, rgba).context("the image is not one buffer")?;
            let options = ConvertOptions {
                format: ImageConverterOutputFormat::Jpeg,
                quality,
                jpeg_subsampling: JpegSubsampling::Downsample420,
                ..ConvertOptions::default()
            };
            encode_to_vec(&image, &options)
        }
        ".webp" => {
            // Skia hands libwebp the straight (unpremultiplied) colours as they are, and writes lossless at quality 100.
            let image = image::RgbaImage::from_raw(width, height, codec::to_rgba(buffer)).context("the image is not one buffer")?;
            let options = ConvertOptions {
                format: ImageConverterOutputFormat::Webp,
                quality,
                webp_lossless: quality >= 100,
                ..ConvertOptions::default()
            };
            encode_to_vec(&image, &options)
        }
        _ => codec::encode_png(buffer),
    }
}

/// `(a * b + 127) / 255` rounded as Skia's 8-bit pipeline does it.
fn mul_div255_round(a: i32, b: i32) -> i32 {
    let product = a * b + 128;
    (product + (product >> 8)) >> 8
}

/// `RenderFrame`: a frame flattened as it is exported, enlarged by the scale. An error when the enlarged frame cannot
/// be one buffer or the memory cannot hold it.
pub fn render_frame(sprite: &Sprite, frame: i32, options: &ExportOptions) -> Result<PixelBuffer> {
    let (width, height) = scaled_size(sprite, options.scale)?;
    // The frame at 1x, and the enlarged frame; the pixel art scaler also holds the image doubled so far, never larger
    // than the result.
    let (frame_pixels, output) = (i64::from(sprite.width()) * i64::from(sprite.height()), i64::from(width) * i64::from(height));
    let needed = match (options.scale > 1, options.smooth_scale) {
        (false, _) => frame_pixels,
        (true, false) => frame_pixels + output,
        (true, true) => frame_pixels + 2 * output,
    };
    probe_pixels(needed, 1)?;
    let flat = compositor::flatten(sprite, frame, false, options.layer_filter);
    if options.scale <= 1 {
        return Ok(flat);
    }
    Ok(if options.smooth_scale {
        effects::resize(&flat, width, height, ResizeMethod::PixelArtScale)
    } else {
        flat.scale_nearest(width, height)
    })
}

/// `ExportImage`: one frame as the image format the path's extension names (GIF through the palette writer).
pub fn export_image(sprite: &Sprite, path: &Path, frame: i32, options: &ExportOptions, quality: i32) -> Result<()> {
    let extension = extension_of(path).to_lowercase();
    let image = render_frame(sprite, frame, options)?;
    let bytes = if extension == ".gif" {
        let mut gif = Vec::new();
        to_indexed(&image)?.save_gif(&mut gif)?;
        gif
    } else {
        encode_image(&image, &extension, quality)?
    };
    std::fs::write(path, bytes).with_context(|| format!("writing {}", path.display()))
}

/// `ToIndexed`: a frame as a palette image for GIF, with index 0 transparent (alpha under 128). Up to 255 colours are
/// kept exactly; more are reduced to the nearest of the image's palette.
pub fn to_indexed(buffer: &PixelBuffer) -> Result<IndexedImage> {
    let colors = palettes::from_image(buffer, 255);
    let mut lookup: HashMap<u32, u8> = colors.iter().enumerate().map(|(i, &c)| (c, i as u8 + 1)).collect();
    let mut pixels = vec![0u8; buffer.pixels().len()];
    for (index, &p) in pixels.iter_mut().zip(buffer.pixels()) {
        if argb::a(p) < 128 {
            continue;
        }
        let key = argb::opaque(p);
        *index = *lookup.entry(key).or_insert_with(|| palettes::nearest(&colors, key) as u8 + 1);
    }
    let mut palette = Vec::with_capacity(colors.len() + 1);
    palette.push(0);
    palette.extend(colors.iter().map(|&c| argb::opaque(c)));
    IndexedImage::new(buffer.width(), buffer.height(), pixels, palette)
}

/// `ExportGif` into a writer: each frame its own palette, its own duration, the background restored between frames.
/// Nothing is written without frames.
pub fn write_gif<W: Write>(
    sprite: &Sprite,
    out: W,
    options: &ExportOptions,
    mut progress: Option<&mut dyn FnMut(f32)>,
) -> Result<W> {
    check_frames(sprite, options.frames)?;
    let mut gif = AnimatedGif::new(out, 0, options.looping);
    for (i, &frame) in options.frames.iter().enumerate() {
        let image = to_indexed(&render_frame(sprite, frame, options)?)?;
        gif.add_frame(&image, frame_duration(sprite, frame), 0, 0, true, Some(0))?;
        if let Some(report) = progress.as_deref_mut() {
            report((i + 1) as f32 / options.frames.len() as f32);
        }
    }
    gif.finish()
}

/// `ExportGif`: the file is created with the first frame, as C#'s writer does.
pub fn export_gif(sprite: &Sprite, path: &Path, options: &ExportOptions, progress: Option<&mut dyn FnMut(f32)>) -> Result<()> {
    if options.frames.is_empty() {
        return Ok(());
    }
    // Before the file is created, so a missing frame leaves an existing file as it was.
    check_frames(sprite, options.frames)?;
    let file = std::fs::File::create(path).with_context(|| format!("writing {}", path.display()))?;
    write_gif(sprite, std::io::BufWriter::new(file), options, progress)?;
    Ok(())
}

/// The duration of a frame [`check_frames`] has checked.
fn frame_duration(sprite: &Sprite, frame: i32) -> i32 {
    sprite.frames[frame as usize].duration
}

/// `ExportApng` into a writer: an animated PNG, which keeps full colour and alpha. Every frame covers the whole image
/// and is disposed to the background, so each is independent.
pub fn write_apng<W: Write>(
    sprite: &Sprite,
    mut out: W,
    options: &ExportOptions,
    mut progress: Option<&mut dyn FnMut(f32)>,
) -> Result<W> {
    check_frames(sprite, options.frames)?;
    let (width, height) = scaled_size(sprite, options.scale)?;
    out.write_all(&[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A])?;
    let mut header = [0u8; 13];
    header[0..4].copy_from_slice(&width.to_be_bytes());
    header[4..8].copy_from_slice(&height.to_be_bytes());
    header[8] = 8;
    header[9] = 6;
    write_chunk(&mut out, b"IHDR", &header)?;
    let mut control = [0u8; 8];
    control[0..4].copy_from_slice(&(options.frames.len() as i32).to_be_bytes());
    control[4..8].copy_from_slice(&i32::from(!options.looping).to_be_bytes());
    write_chunk(&mut out, b"acTL", &control)?;
    let mut sequence = 0i32;
    for (i, &frame) in options.frames.iter().enumerate() {
        let image = render_frame(sprite, frame, options)?;
        let mut frame_control = [0u8; 26];
        frame_control[0..4].copy_from_slice(&sequence.to_be_bytes());
        sequence += 1;
        frame_control[4..8].copy_from_slice(&width.to_be_bytes());
        frame_control[8..12].copy_from_slice(&height.to_be_bytes());
        let duration = frame_duration(sprite, frame).clamp(1, 65535);
        frame_control[20..22].copy_from_slice(&(duration as u16).to_be_bytes());
        frame_control[22..24].copy_from_slice(&1000u16.to_be_bytes());
        // Dispose to background and replace, so every frame is independent.
        frame_control[24] = 1;
        frame_control[25] = 0;
        write_chunk(&mut out, b"fcTL", &frame_control)?;
        let data = compress_scanlines(&image)?;
        if i == 0 {
            write_chunk(&mut out, b"IDAT", &data)?;
        } else {
            let mut frame_data = Vec::with_capacity(data.len() + 4);
            frame_data.extend_from_slice(&sequence.to_be_bytes());
            sequence += 1;
            frame_data.extend_from_slice(&data);
            write_chunk(&mut out, b"fdAT", &frame_data)?;
        }
        if let Some(report) = progress.as_deref_mut() {
            report((i + 1) as f32 / options.frames.len() as f32);
        }
    }
    write_chunk(&mut out, b"IEND", &[])?;
    out.flush()?;
    Ok(out)
}

/// `ExportApng`.
pub fn export_apng(sprite: &Sprite, path: &Path, options: &ExportOptions, progress: Option<&mut dyn FnMut(f32)>) -> Result<()> {
    check_frames(sprite, options.frames)?;
    scaled_size(sprite, options.scale)?;
    let file = std::fs::File::create(path).with_context(|| format!("writing {}", path.display()))?;
    write_apng(sprite, std::io::BufWriter::new(file), options, progress)?;
    Ok(())
}

/// The image's rows, each with filter 0 and straight RGBA, compressed with zlib at its default level (C#'s
/// `CompressionLevel.Optimal`). The bytes differ from .NET's zlib; the pixels they hold are the same.
fn compress_scanlines(image: &PixelBuffer) -> Result<Vec<u8>> {
    let mut zlib = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    let mut row = vec![0u8; 1 + image.width() as usize * 4];
    for line in image.pixels().chunks_exact(image.width() as usize) {
        for (x, &p) in line.iter().enumerate() {
            row[1 + x * 4..5 + x * 4].copy_from_slice(&[argb::r(p) as u8, argb::g(p) as u8, argb::b(p) as u8, argb::a(p) as u8]);
        }
        zlib.write_all(&row)?;
    }
    Ok(zlib.finish()?)
}

/// A PNG chunk: the length, the type, the data and the CRC of type and data.
fn write_chunk(out: &mut impl Write, kind: &[u8; 4], data: &[u8]) -> Result<()> {
    out.write_all(&(data.len() as u32).to_be_bytes())?;
    out.write_all(kind)?;
    out.write_all(data)?;
    let mut checked = Vec::with_capacity(4 + data.len());
    checked.extend_from_slice(kind);
    checked.extend_from_slice(data);
    out.write_all(&codec::crc32(&checked).to_be_bytes())?;
    Ok(())
}

/// The numbered files `ExportSequence` writes next to `path`: `name_01.png` and on, with at least two digits.
pub fn sequence_paths(path: &Path, count: usize) -> Vec<PathBuf> {
    let directory = path.parent().unwrap_or(Path::new(""));
    let (name, extension) = split_name(path);
    let digits = count.to_string().len().max(2);
    (0..count).map(|i| directory.join(format!("{name}_{:0digits$}{extension}", i + 1))).collect()
}

/// `ExportSequence`: one image per frame, encoded as the extension says (quality 95), and the files written.
pub fn export_sequence(sprite: &Sprite, path: &Path, options: &ExportOptions) -> Result<Vec<PathBuf>> {
    let extension = extension_of(path);
    let files = sequence_paths(path, options.frames.len());
    for (file, &frame) in files.iter().zip(options.frames) {
        let bytes = encode_image(&render_frame(sprite, frame, options)?, &extension, 95)?;
        std::fs::write(file, bytes).with_context(|| format!("writing {}", file.display()))?;
    }
    Ok(files)
}

/// Where every frame goes on a sprite sheet: frames that look the same can share one image, and trimmed frames
/// remember their place in the full frame.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SheetPlan {
    pub width: i32,
    pub height: i32,
    pub images: Vec<PixelBuffer>,
    pub positions: Vec<PointI>,
    pub cells: Vec<SheetCell>,
}

/// One frame on a sheet: its rectangle on the sheet and the part of the full frame it holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SheetCell {
    pub frame: RectI,
    pub source: RectI,
    pub source_width: i32,
    pub source_height: i32,
}

/// `PlanSheet`. An error when a frame or the sheet is too large to be one buffer.
pub fn plan_sheet(sprite: &Sprite, options: &ExportOptions) -> Result<SheetPlan> {
    let (full_w, full_h) = scaled_size(sprite, options.scale)?;
    let mut plan = SheetPlan::default();
    let mut image_of = Vec::with_capacity(options.frames.len());
    let mut sources = Vec::with_capacity(options.frames.len());
    for &frame in options.frames {
        let mut image = render_frame(sprite, frame, options)?;
        let mut source = RectI::from_xywh(0, 0, full_w, full_h);
        if options.trim {
            source = image.content_bounds().unwrap_or(RectI::from_xywh(0, 0, 1, 1));
            image = image.crop(source);
        }
        let found = if options.merge_duplicates { plan.images.iter().position(|i| *i == image) } else { None };
        let index = found.unwrap_or_else(|| {
            plan.images.push(image);
            plan.images.len() - 1
        });
        image_of.push(index);
        sources.push(source);
    }
    // Worked out in 64 bits, so a sheet too large for a buffer is an error rather than an overflow.
    let fit = |v: i64| i32::try_from(v).ok().context("the sprite sheet is too large");
    let count = plan.images.len().max(1) as i64;
    let (padding, spacing) = (i64::from(options.padding), i64::from(options.spacing));
    let (width, height);
    if options.layout == SheetLayout::Packed {
        // Shelf packing: tallest images first, filling rows up to a width that keeps the sheet roughly square.
        let area: i64 = plan.images.iter().map(|i| (i64::from(i.width()) + spacing) * (i64::from(i.height()) + spacing)).sum();
        let widest = plan.images.iter().map(PixelBuffer::width).max().unwrap_or(1);
        let row_width = i64::from(widest.max((area as f64).sqrt().ceil() as i32));
        let mut positions = vec![PointI::new(0, 0); plan.images.len()];
        let (mut x, mut y, mut shelf, mut used_w) = (0i64, 0i64, 0i64, 0i64);
        let mut order: Vec<usize> = (0..plan.images.len()).collect();
        // LINQ's OrderByDescending then ThenByDescending is a stable sort.
        order.sort_by(|&a, &b| {
            let (a, b) = (&plan.images[a], &plan.images[b]);
            b.height().cmp(&a.height()).then(b.width().cmp(&a.width()))
        });
        for i in order {
            let (w, h) = (i64::from(plan.images[i].width()), i64::from(plan.images[i].height()));
            if x > 0 && x + w > row_width {
                y += shelf + spacing;
                x = 0;
                shelf = 0;
            }
            positions[i] = PointI::new(fit(padding + x)?, fit(padding + y)?);
            x += w + spacing;
            used_w = used_w.max(x - spacing);
            shelf = shelf.max(h);
        }
        plan.positions = positions;
        width = padding * 2 + used_w.max(1);
        height = padding * 2 + (y + shelf).max(1);
    } else {
        let trimmed = options.trim && !plan.images.is_empty();
        let cell_w = i64::from(if trimmed { plan.images.iter().map(PixelBuffer::width).max().unwrap_or(0) } else { full_w });
        let cell_h = i64::from(if trimmed { plan.images.iter().map(PixelBuffer::height).max().unwrap_or(0) } else { full_h });
        let columns = match options.layout {
            SheetLayout::Horizontal => count,
            SheetLayout::Vertical => 1,
            _ => i64::from(options.columns).clamp(1, count),
        };
        let rows = (count + columns - 1) / columns;
        for i in 0..plan.images.len() as i64 {
            plan.positions.push(PointI::new(fit(padding + i % columns * (cell_w + spacing))?, fit(padding + i / columns * (cell_h + spacing))?));
        }
        width = padding * 2 + columns * cell_w + (columns - 1) * spacing;
        height = padding * 2 + rows * cell_h + (rows - 1) * spacing;
    }
    (plan.width, plan.height) = (fit(width)?, fit(height)?);
    for (&index, &source) in image_of.iter().zip(&sources) {
        let (image, at) = (&plan.images[index], plan.positions[index]);
        plan.cells.push(SheetCell {
            frame: RectI::from_xywh(at.x, at.y, image.width(), image.height()),
            source,
            source_width: full_w,
            source_height: full_h,
        });
    }
    Ok(plan)
}

/// `RenderSheet`: the frames laid out on one image, and where each went. An error when the sheet is too large to be
/// one buffer or the memory cannot hold it.
pub fn render_sheet(sprite: &Sprite, options: &ExportOptions) -> Result<(PixelBuffer, Vec<SheetCell>)> {
    let plan = plan_sheet(sprite, options)?;
    let (width, height) = (plan.width.max(1), plan.height.max(1));
    if i64::from(width) * i64::from(height) > i64::from(i32::MAX) {
        bail!("the sprite sheet is too large ({width} x {height})");
    }
    probe_pixels(i64::from(width) * i64::from(height), 1)?;
    let mut sheet = PixelBuffer::new(width, height);
    for (image, at) in plan.images.iter().zip(&plan.positions) {
        sheet.blit(image, at.x, at.y, false, 255);
    }
    Ok((sheet, plan.cells))
}

#[derive(Serialize)]
struct JsonRect {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

impl From<RectI> for JsonRect {
    fn from(r: RectI) -> Self {
        Self { x: r.left, y: r.top, w: r.width(), h: r.height() }
    }
}

#[derive(Serialize)]
struct JsonSize {
    w: i32,
    h: i32,
}

#[derive(Serialize)]
struct JsonPoint {
    x: i32,
    y: i32,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct JsonFrame {
    filename: String,
    frame: JsonRect,
    rotated: bool,
    trimmed: bool,
    sprite_source_size: JsonRect,
    source_size: JsonSize,
    duration: i32,
}

#[derive(Serialize)]
struct JsonTag {
    name: String,
    from: i32,
    to: i32,
    direction: String,
    color: String,
}

#[derive(Serialize)]
struct JsonKey {
    frame: i32,
    bounds: JsonRect,
    #[serde(skip_serializing_if = "Option::is_none")]
    center: Option<JsonRect>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pivot: Option<JsonPoint>,
}

#[derive(Serialize)]
struct JsonSlice {
    name: String,
    color: String,
    keys: [JsonKey; 1],
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct JsonMeta {
    app: &'static str,
    image: String,
    format: &'static str,
    size: JsonSize,
    scale: String,
    frame_tags: Vec<JsonTag>,
    slices: Vec<JsonSlice>,
}

#[derive(Serialize)]
struct JsonSheet {
    frames: Vec<JsonFrame>,
    meta: JsonMeta,
}

/// The JSON `ExportSheet` writes beside a sheet named `image_name` (with extension): each frame's rectangle, trim and
/// duration, and the sprite's tags and slices at the sheet's scale.
pub fn sheet_json(sprite: &Sprite, options: &ExportOptions, image_name: &str, sheet: &PixelBuffer, cells: &[SheetCell]) -> Result<String> {
    check_frames(sprite, options.frames)?;
    anyhow::ensure!(cells.len() <= options.frames.len(), "a sheet cell for a frame not in the options");
    let scale = options.scale.max(1);
    let name = split_name(Path::new(image_name)).0;
    let scaled = |r: RectI| JsonRect { x: r.left * scale, y: r.top * scale, w: r.width() * scale, h: r.height() * scale };
    let metadata = JsonSheet {
        frames: cells
            .iter()
            .enumerate()
            .map(|(i, c)| JsonFrame {
                filename: format!("{name} {i}"),
                frame: c.frame.into(),
                rotated: false,
                trimmed: options.trim,
                sprite_source_size: c.source.into(),
                source_size: JsonSize { w: c.source_width, h: c.source_height },
                duration: frame_duration(sprite, options.frames[i]),
            })
            .collect(),
        meta: JsonMeta {
            app: "ShareX Pixel Editor",
            image: image_name.to_owned(),
            format: "RGBA8888",
            size: JsonSize { w: sheet.width(), h: sheet.height() },
            scale: scale.to_string(),
            frame_tags: sprite
                .tags
                .iter()
                .map(|t| JsonTag {
                    name: t.name.clone(),
                    from: t.from,
                    to: t.to,
                    direction: t.direction.name().to_lowercase(),
                    color: format!("#{}", argb::to_hex(t.color)),
                })
                .collect(),
            slices: sprite
                .slices
                .iter()
                .map(|s| JsonSlice {
                    name: s.name.clone(),
                    color: format!("#{}", argb::to_hex(s.color)),
                    keys: [JsonKey {
                        frame: 0,
                        bounds: scaled(s.bounds),
                        center: s.center.map(scaled),
                        pivot: s.pivot.map(|p| JsonPoint { x: p.x * scale, y: p.y * scale }),
                    }],
                })
                .collect(),
        },
    };
    Ok(serde_json::to_string_pretty(&metadata)?)
}

/// Where `ExportSheet` writes the JSON for a sheet at `path`: `Path.ChangeExtension(path, ".json")`.
pub fn sheet_json_path(path: &Path) -> PathBuf {
    change_extension(path, ".json")
}

/// `ExportSheet`: the sheet image, and beside it (same name, `.json`) its metadata unless that is turned off.
pub fn export_sheet(sprite: &Sprite, path: &Path, options: &ExportOptions) -> Result<()> {
    let (sheet, cells) = render_sheet(sprite, options)?;
    std::fs::write(path, encode_image(&sheet, &extension_of(path), 95)?).with_context(|| format!("writing {}", path.display()))?;
    if !options.write_metadata {
        return Ok(());
    }
    let image_name = path.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let json = sheet_json(sprite, options, &image_name, &sheet, &cells)?;
    let json_path = sheet_json_path(path);
    std::fs::write(&json_path, json).with_context(|| format!("writing {}", json_path.display()))
}
