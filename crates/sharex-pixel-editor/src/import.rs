//! Opening a sprite from a file (`SpriteFile.Load`): a project, a still image turned upright by its EXIF orientation,
//! or an animated GIF or WebP with one frame per animation frame; and cutting a sprite sheet into frames
//! (`SpriteFile.FromSheet`).

use std::path::Path;

use anyhow::{Context, Result, bail};
use image::AnimationDecoder;

use crate::buffer::PixelBuffer;
use crate::codec;
use crate::geometry::RectI;
use crate::layers::{Cel, CelImage, FrameInfo, GroupLayer};
use crate::net_errors;
use crate::project;
use crate::sprite::Sprite;

/// `SpriteFile.ImageExtensions`: the images the Pixel editor opens.
pub const IMAGE_EXTENSIONS: [&str; 7] = [".png", ".gif", ".webp", ".jpg", ".jpeg", ".bmp", ".ico"];

/// The most memory an animation's frames may take together, as [`codec::MAX_DECODE_BYTES`] is for one image: C# keeps
/// every frame too, and runs out of memory with an exception where this is an error.
pub const MAX_ANIMATION_BYTES: u64 = codec::MAX_DECODE_BYTES;

const NOT_ENOUGH_MEMORY: &str = "not enough memory to open the image";

/// What each frame of an animation takes beyond its pixels (its buffer, cel, image entry and frame entry), counted
/// against [`MAX_ANIMATION_BYTES`] so many tiny frames are bounded too.
const FRAME_OVERHEAD: u64 = 256;

/// `SpriteFile.IsSupported`: a project or one of [`IMAGE_EXTENSIONS`], by the extension (any case).
pub fn is_supported(path: &Path) -> bool {
    let extension = extension_of(path);
    project::is_project(path) || IMAGE_EXTENSIONS.contains(&extension.as_str())
}

/// The extension in lower case, with its dot, as `Path.GetExtension(path).ToLowerInvariant()`.
fn extension_of(path: &Path) -> String {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    match name.rfind('.') {
        Some(i) if i + 1 < name.len() => name[i..].to_lowercase(),
        _ => String::new(),
    }
}

/// `Path.GetFileNameWithoutExtension`.
fn title_of(path: &Path) -> String {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    match name.rfind('.') {
        Some(i) => name[..i].to_owned(),
        None => name,
    }
}

/// `SpriteFile.Load`: a project, or an image as a sprite titled with the file's name and one layer named `layer_name`.
/// Animated GIF and WebP files become one frame per animation frame.
pub fn load(path: &Path, layer_name: &str) -> Result<Sprite> {
    if project::is_project(path) {
        return project::load_project(path);
    }
    // `SkiaImageHelpers.LoadImage` gets no codec for a file it can't read either: `InvalidDataException`.
    let bytes = std::fs::read(path).map_err(|_| net_errors::invalid_data())?;
    let mut sprite = load_image_bytes(&bytes, &extension_of(path), &title_of(path), layer_name)?;
    sprite.file_path = Some(path.to_path_buf());
    Ok(sprite)
}

/// [`load`] for an image already read: `extension` (lower case, with its dot) says whether to look for an animation,
/// as in C#; the data says which kind it is, as Skia reads it.
pub fn load_image_bytes(bytes: &[u8], extension: &str, title: &str, layer_name: &str) -> Result<Sprite> {
    if matches!(extension, ".gif" | ".webp")
        && let Some(sprite) = load_animation(bytes, title, layer_name, MAX_ANIMATION_BYTES)?
    {
        return Ok(sprite);
    }
    // `SkiaImageHelpers.LoadImage(path) ?? throw new InvalidDataException()`, and the same for an image larger than
    // `Sprite.MaxSize`.
    let buffer = decode_still(bytes)?;
    if buffer.width() > Sprite::MAX_SIZE || buffer.height() > Sprite::MAX_SIZE {
        return Err(net_errors::invalid_data());
    }
    Ok(Sprite::from_buffer(buffer, title, layer_name))
}

/// `SkiaImageHelpers.LoadImage`: the file's image (an animation's first frame), turned upright as Skia reads it.
pub fn load_image(path: &Path) -> Result<PixelBuffer> {
    // A file that can't be read gives no codec in C# either: `InvalidDataException`.
    let bytes = std::fs::read(path).map_err(|_| net_errors::invalid_data())?;
    decode_still(&bytes)
}

/// The still image of `bytes` (an animation's first frame), or C#'s `InvalidDataException` when Skia's codec gives
/// nothing: not an image, cut short, or more than the memory allows.
fn decode_still(bytes: &[u8]) -> Result<PixelBuffer> {
    match single_frame_webp(bytes) {
        Ok(Some(buffer)) => Ok(buffer),
        Ok(None) => codec::decode_image(bytes, true).ok().flatten().ok_or_else(net_errors::invalid_data),
        Err(_) => Err(net_errors::invalid_data()),
    }
}

/// `file.importFrames`: one frame per image, in the order given, each centred on a canvas the size of the first (at
/// most [`Sprite::MAX_SIZE`] each way, as `new Sprite` clamps it, so a larger image keeps its middle); empty frames
/// have no cel. The layer is `layer_name`. An error when there is no image.
pub fn from_frames(images: &[PixelBuffer], title: &str, layer_name: &str) -> Result<Sprite> {
    let first = images.first().context("no image")?;
    let mut sprite = Sprite::new(first.width(), first.height());
    sprite.title = title.to_owned();
    let mut layer = sprite.create_pixel_layer(layer_name);
    let mut cels = Vec::with_capacity(images.len());
    for image in images {
        let mut cel = PixelBuffer::new(sprite.width(), sprite.height());
        cel.blit(image, (sprite.width() - image.width()) / 2, (sprite.height() - image.height()) / 2, false, 255);
        cels.push(if cel.is_empty() { None } else { Some(Cel::new(sprite.add_image(CelImage::new(cel)))) });
    }
    layer.as_pixel_mut().expect("a pixel layer").cels = cels;
    let mut root = GroupLayer::default();
    root.children.push(layer);
    sprite.adopt(root, vec![FrameInfo::default(); images.len()], Vec::new(), Vec::new());
    Ok(sprite)
}

/// `LoadAnimation`: the frames of an animated GIF or WebP, composed onto the canvas as Skia's codec composes them, or
/// `None` when the file has fewer than two frames, is larger than [`Sprite::MAX_SIZE`], or its first frame does not
/// decode (the still image is opened instead). A frame that fails ends the animation there. The frames together may
/// take at most `max_bytes`.
fn load_animation(bytes: &[u8], title: &str, layer_name: &str, max_bytes: u64) -> Result<Option<Sprite>> {
    match image::guess_format(bytes) {
        Ok(image::ImageFormat::Gif) => gif_animation(bytes, title, layer_name, max_bytes),
        Ok(image::ImageFormat::WebP) => webp_animation(bytes, title, layer_name, max_bytes),
        _ => Ok(None),
    }
}

/// The number of images in a GIF, as Skia's `FrameCount` reads it: the image descriptors before the trailer, walked
/// over without decoding.
fn gif_frame_count(file: &[u8]) -> usize {
    let skip_sub_blocks = |mut at: usize| -> Option<usize> {
        loop {
            let len = usize::from(*file.get(at)?);
            at += 1 + len;
            if len == 0 {
                return Some(at);
            }
        }
    };
    let palette = |packed: u8| if packed & 0x80 != 0 { 3 << ((packed & 7) + 1) } else { 0 };
    let Some(&screen) = file.get(10) else { return 0 };
    let mut at = 13 + palette(screen);
    let mut count = 0;
    loop {
        match file.get(at) {
            Some(0x21) => match skip_sub_blocks(at + 2) {
                Some(next) => at = next,
                None => return count,
            },
            Some(0x2C) => {
                let Some(&packed) = file.get(at + 9) else { return count };
                // The LZW minimum code size, then the data.
                match skip_sub_blocks(at + 10 + palette(packed) + 1) {
                    Some(next) => {
                        count += 1;
                        at = next;
                    }
                    None => return count + 1,
                }
            }
            _ => return count,
        }
    }
}

/// `LoadAnimation` for GIF: the `image` crate composes the frames as Skia does (every disposal, offsets, transparency).
fn gif_animation(bytes: &[u8], title: &str, layer_name: &str, max_bytes: u64) -> Result<Option<Sprite>> {
    if gif_frame_count(bytes) <= 1 {
        return Ok(None);
    }
    let Ok(mut decoder) = image::codecs::gif::GifDecoder::new(std::io::Cursor::new(bytes)) else { return Ok(None) };
    let (width, height) = image::ImageDecoder::dimensions(&decoder);
    if !fits(width, height) || image::ImageDecoder::set_limits(&mut decoder, frame_limits(width, height)).is_err() {
        return Ok(None);
    }
    let canvas_bytes = u64::from(width) * u64::from(height) * 4;
    let mut cels = Vec::new();
    let mut infos = Vec::new();
    let mut total = 0u64;
    for frame in decoder.into_frames() {
        // The canvas the decoder keeps, the frame it decodes and the canvas it hands out, and this frame's copy.
        probe(canvas_bytes * 4)?;
        total += canvas_bytes + FRAME_OVERHEAD;
        if total > max_bytes {
            bail!("the animation is too large to open");
        }
        let Ok(frame) = frame else { break };
        let (numerator, denominator) = frame.delay().numer_denom_ms();
        let duration = numerator.checked_div(denominator).unwrap_or(0) as i32;
        let image = frame.into_buffer();
        if image.width() != width || image.height() != height {
            break;
        }
        let buffer = straight_rgba(&image)?;
        cels.try_reserve(1).ok().context(NOT_ENOUGH_MEMORY)?;
        cels.push(if buffer.is_empty() { None } else { Some(buffer) });
        infos.try_reserve(1).ok().context(NOT_ENOUGH_MEMORY)?;
        infos.push(FrameInfo { duration: if duration <= 0 { 100 } else { duration } });
    }
    animation_sprite(width as i32, height as i32, cels, infos, title, layer_name)
}

/// The sprite of an animation's frames, or `None` when none decoded.
fn animation_sprite(
    width: i32,
    height: i32,
    cels: Vec<Option<PixelBuffer>>,
    infos: Vec<FrameInfo>,
    title: &str,
    layer_name: &str,
) -> Result<Option<Sprite>> {
    if infos.is_empty() {
        return Ok(None);
    }
    let mut sprite = Sprite::new(width, height);
    sprite.title = title.to_owned();
    let mut layer = sprite.create_pixel_layer(layer_name);
    let pixels = layer.as_pixel_mut().expect("a pixel layer");
    pixels.cels = cels.into_iter().map(|b| b.map(|b| Cel::new(sprite.add_image(CelImage::new(b))))).collect();
    let mut root = GroupLayer::default();
    root.children.push(layer);
    sprite.adopt(root, infos, Vec::new(), Vec::new());
    Ok(Some(sprite))
}

/// A frame of an animated WebP: its place, how long it shows, whether it blends over the canvas (or replaces it),
/// whether it is cleared after showing, and its image chunks.
struct WebpFrame<'a> {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    duration: i32,
    blend: bool,
    dispose: bool,
    chunks: &'a [u8],
}

/// The chunks in `data` as (type, body), the body cut at the end of `data`; chunks are padded to an even length.
fn riff_chunks(data: &[u8]) -> impl Iterator<Item = (&[u8], &[u8])> + '_ {
    let mut at = 0usize;
    std::iter::from_fn(move || {
        let body = at.checked_add(8).filter(|&b| b <= data.len())?;
        let kind = &data[at..at + 4];
        let len = u32::from_le_bytes([data[at + 4], data[at + 5], data[at + 6], data[at + 7]]) as usize;
        let end = body.saturating_add(len).min(data.len());
        at = body.saturating_add(len).saturating_add(len & 1);
        Some((kind, &data[body..end]))
    })
}

fn u24(bytes: &[u8]) -> i32 {
    i32::from(bytes[0]) | i32::from(bytes[1]) << 8 | i32::from(bytes[2]) << 16
}

/// Whether libwebp's demuxer accepts an animated WebP, which Skia needs before it opens any frame: an `ANIM` chunk,
/// and every frame inside the canvas with a `VP8L` or `VP8 ` image whose header is valid.
fn webp_demuxes(width: i32, height: i32, has_anim: bool, frames: &[WebpFrame]) -> bool {
    has_anim
        && frames.iter().all(|f| {
            let image = riff_chunks(f.chunks).find(|(kind, _)| *kind == b"VP8L" || *kind == b"VP8 ");
            let valid = match image {
                Some((b"VP8L", body)) => body.first() == Some(&0x2F),
                Some((_, body)) => body.get(3..6) == Some(&[0x9D, 0x01, 0x2A][..]),
                None => false,
            };
            valid && f.x + f.width <= width && f.y + f.height <= height
        })
}

/// The canvas and frames of an animated WebP, or `None` when the file is not one. An error when libwebp's demuxer
/// would refuse it ([`webp_demuxes`]): C# cannot open such a file at all.
fn webp_frames(file: &[u8]) -> Result<Option<(i32, i32, Vec<WebpFrame<'_>>)>> {
    if file.len() < 12 || &file[..4] != b"RIFF" || &file[8..12] != b"WEBP" {
        return Ok(None);
    }
    // The chunks the RIFF size covers; bytes after it are not part of the file.
    let riff_end = (u32::from_le_bytes([file[4], file[5], file[6], file[7]]) as usize).saturating_add(8).min(file.len());
    let mut chunks = riff_chunks(&file[12..riff_end]);
    let Some((kind, vp8x)) = chunks.next() else { return Ok(None) };
    if kind != b"VP8X" || vp8x.len() < 10 || vp8x[0] & 0x02 == 0 {
        return Ok(None);
    }
    let (width, height) = (u24(&vp8x[4..7]) + 1, u24(&vp8x[7..10]) + 1);
    let mut frames = Vec::new();
    let mut has_anim = false;
    for (kind, body) in chunks {
        has_anim |= kind == b"ANIM";
        if kind != b"ANMF" || body.len() < 16 {
            continue;
        }
        frames.try_reserve(1).ok().context(NOT_ENOUGH_MEMORY)?;
        frames.push(WebpFrame {
            x: u24(&body[0..3]) * 2,
            y: u24(&body[3..6]) * 2,
            width: u24(&body[6..9]) + 1,
            height: u24(&body[9..12]) + 1,
            duration: u24(&body[12..15]),
            blend: body[15] & 0x02 == 0,
            dispose: body[15] & 0x01 != 0,
            chunks: &body[16..],
        });
    }
    if !webp_demuxes(width, height, has_anim, &frames) {
        // Skia gets no codec: `InvalidDataException`.
        return Err(net_errors::invalid_data());
    }
    Ok(Some((width, height, frames)))
}

/// A frame's image as a WebP still of its own, so the still decoder reads it.
fn webp_frame_still(frame: &WebpFrame) -> Result<Vec<u8>> {
    let find = |name: &[u8]| riff_chunks(frame.chunks).find(|(kind, _)| *kind == name).map(|(_, b)| b);
    let padded = |body: &[u8]| 8 + body.len() + (body.len() & 1);
    let (lossless, lossy, alpha) = (find(b"VP8L"), find(b"VP8 "), find(b"ALPH"));
    let mut vp8x = [0u8; 10];
    vp8x[0] = 0x10;
    vp8x[4..7].copy_from_slice(&((frame.width - 1) as u32).to_le_bytes()[..3]);
    vp8x[7..10].copy_from_slice(&((frame.height - 1) as u32).to_le_bytes()[..3]);
    let chunks: Vec<(&[u8], &[u8])> = match (lossless, lossy, alpha) {
        (Some(image), _, _) => vec![(b"VP8L", image)],
        (None, Some(image), Some(alpha)) => vec![(b"VP8X", &vp8x[..]), (b"ALPH", alpha), (b"VP8 ", image)],
        (None, Some(image), None) => vec![(b"VP8 ", image)],
        _ => Vec::new(),
    };
    let body_len = 4 + chunks.iter().map(|(_, body)| padded(body)).sum::<usize>();
    let mut file = Vec::new();
    file.try_reserve_exact(8 + body_len).ok().context(NOT_ENOUGH_MEMORY)?;
    file.extend_from_slice(b"RIFF");
    file.extend_from_slice(&(body_len as u32).to_le_bytes());
    file.extend_from_slice(b"WEBP");
    for (kind, body) in chunks {
        file.extend_from_slice(kind);
        file.extend_from_slice(&(body.len() as u32).to_le_bytes());
        file.extend_from_slice(body);
        if body.len() % 2 == 1 {
            file.push(0);
        }
    }
    Ok(file)
}

/// A straight pixel drawn over another as Skia's float pipeline does when it blends an animation frame onto an
/// unpremultiplied canvas: both premultiplied, source over, unpremultiplied, rounded to the nearest (even).
fn skia_source_over(dst: u32, src: u32) -> u32 {
    let unit = |c: u32, shift: u32| ((c >> shift) & 0xFF) as f32 * (1.0 / 255.0);
    let (sa, da) = (unit(src, 24), unit(dst, 24));
    let inverse = 1.0 - sa;
    let alpha = da.mul_add(inverse, sa);
    let scale = if (1.0 / alpha) < f32::INFINITY { 1.0 / alpha } else { 0.0 };
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round_ties_even() as u32;
    let channel = |shift: u32| byte((unit(dst, shift) * da).mul_add(inverse, unit(src, shift) * sa) * scale);
    (byte(alpha) << 24) | (channel(16) << 16) | (channel(8) << 8) | channel(0)
}

/// The first `count` frames of an animated WebP composed onto a transparent canvas as Skia does: each frame decoded as
/// a still (straight), the frame before cleared when it disposes, and the frame blended over the canvas or replacing
/// it. Stops at a frame that does not decode; the frames together may take at most `max_bytes`.
fn compose_webp(width: i32, height: i32, frames: &[WebpFrame], count: usize, max_bytes: u64) -> Result<Vec<PixelBuffer>> {
    let pixels = (width * height) as usize;
    let mut canvas = Vec::new();
    canvas.try_reserve_exact(pixels).ok().context(NOT_ENOUGH_MEMORY)?;
    canvas.resize(pixels, 0u32);
    let mut composed = Vec::new();
    let mut disposed: Option<RectI> = None;
    for frame in frames.iter().take(count) {
        if (composed.len() as u64 + 1) * (pixels as u64 * 4 + FRAME_OVERHEAD) > max_bytes {
            bail!("the animation is too large to open");
        }
        let Ok(Some(image)) = codec::decode_with(&webp_frame_still(frame)?, false, codec::Premultiply::Straight) else { break };
        if image.width() != frame.width || image.height() != frame.height {
            break;
        }
        if let Some(area) = disposed.take() {
            for y in area.top.max(0)..area.bottom.min(height) {
                for x in area.left.max(0)..area.right.min(width) {
                    canvas[(y * width + x) as usize] = 0;
                }
            }
        }
        for y in frame.y.max(0)..(frame.y + frame.height).min(height) {
            for x in frame.x.max(0)..(frame.x + frame.width).min(width) {
                let src = image.pixels()[((y - frame.y) * frame.width + (x - frame.x)) as usize];
                let dst = &mut canvas[(y * width + x) as usize];
                *dst = if frame.blend { skia_source_over(*dst, src) } else { src };
            }
        }
        if frame.dispose {
            disposed = Some(RectI::from_xywh(frame.x, frame.y, frame.width, frame.height));
        }
        let mut copy = Vec::new();
        copy.try_reserve_exact(pixels).ok().context(NOT_ENOUGH_MEMORY)?;
        copy.extend_from_slice(&canvas);
        composed.try_reserve(1).ok().context(NOT_ENOUGH_MEMORY)?;
        composed.push(PixelBuffer::from_pixels(width, height, copy));
    }
    Ok(composed)
}

/// `LoadAnimation` for WebP, with the frames composed by [`compose_webp`].
fn webp_animation(bytes: &[u8], title: &str, layer_name: &str, max_bytes: u64) -> Result<Option<Sprite>> {
    let Some((width, height, frames)) = webp_frames(bytes)? else { return Ok(None) };
    if !fits(width as u32, height as u32) || frames.len() <= 1 {
        return Ok(None);
    }
    let composed = compose_webp(width, height, &frames, frames.len(), max_bytes)?;
    let mut cels = Vec::new();
    cels.try_reserve_exact(composed.len()).ok().context(NOT_ENOUGH_MEMORY)?;
    let infos = frames.iter().take(composed.len()).map(|f| FrameInfo { duration: if f.duration <= 0 { 100 } else { f.duration } }).collect();
    cels.extend(composed.into_iter().map(|b| if b.is_empty() { None } else { Some(b) }));
    animation_sprite(width, height, cels, infos, title, layer_name)
}

/// An animated WebP with a single frame, opened as a still as C# opens it (`FrameCount` is 1): Skia composes the frame
/// and hands it out premultiplied by libwebp, turned by its EXIF orientation. `None` for any other file.
fn single_frame_webp(bytes: &[u8]) -> Result<Option<PixelBuffer>> {
    let Some((width, height, frames)) = webp_frames(bytes)? else { return Ok(None) };
    if frames.len() != 1 || !fits(width as u32, height as u32) {
        return Ok(None);
    }
    let Some(mut frame) = compose_webp(width, height, &frames, 1, codec::MAX_DECODE_BYTES)?.pop() else { return Ok(None) };
    for p in frame.pixels_mut() {
        *p = codec::libwebp_premultiply_round_trip(*p);
    }
    Ok(Some(codec::oriented(frame, codec::webp_orientation(bytes))?))
}

/// Within [`Sprite::MAX_SIZE`] each way, and not empty.
fn fits(width: u32, height: u32) -> bool {
    (1..=Sprite::MAX_SIZE as u32).contains(&width) && (1..=Sprite::MAX_SIZE as u32).contains(&height)
}

/// What the GIF decoder may allocate for one frame: the canvas it keeps, the frame (at most a canvas here), the canvas
/// it hands out, and its indexes.
fn frame_limits(width: u32, height: u32) -> image::Limits {
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(u64::from(width) * u64::from(height) * 4 * 3 + (16 << 20));
    limits
}

/// Checks that `bytes` can be had now (reserved and released), so a file too large for the memory is an error.
fn probe(bytes: u64) -> Result<()> {
    let mut probe: Vec<u8> = Vec::new();
    probe.try_reserve_exact(usize::try_from(bytes).ok().context("the image is too large")?).ok().context(NOT_ENOUGH_MEMORY)?;
    Ok(())
}

/// A decoded frame as straight ARGB: Skia decodes animation frames unpremultiplied, so there is no round trip.
fn straight_rgba(image: &image::RgbaImage) -> Result<PixelBuffer> {
    let mut pixels = Vec::new();
    pixels.try_reserve_exact(image.as_raw().len() / 4).ok().context(NOT_ENOUGH_MEMORY)?;
    pixels.extend(image.as_raw().chunks_exact(4).map(|p| u32::from_be_bytes([p[3], p[0], p[1], p[2]])));
    Ok(PixelBuffer::from_pixels(image.width() as i32, image.height() as i32, pixels))
}

/// `SpriteFile.FromSheet`: a sprite sheet cut into frames of `cell_width` x `cell_height` (clamped to the sheet),
/// starting `padding` in and `spacing` apart, each frame `duration` long. Empty cells are frames without a cel, or
/// left out with `skip_empty`; with no frame at all, one empty frame. C# loops forever when a cell and its spacing add
/// up to nothing or less; here the step is at least 1 (`DIFFERENCES.md` D069).
#[allow(clippy::too_many_arguments)]
pub fn from_sheet(
    sheet: &PixelBuffer,
    cell_width: i32,
    cell_height: i32,
    padding: i32,
    spacing: i32,
    skip_empty: bool,
    title: &str,
    layer_name: &str,
    duration: i32,
) -> Sprite {
    let cell_width = cell_width.clamp(1, sheet.width());
    let cell_height = cell_height.clamp(1, sheet.height());
    let mut sprite = Sprite::new(cell_width, cell_height);
    sprite.title = title.to_owned();
    let mut layer = sprite.create_pixel_layer(layer_name);
    let mut cels = Vec::new();
    let mut frames = Vec::new();
    // In 64 bits, so a padding near `i32::MAX` does not overflow.
    let (cw, ch) = (i64::from(cell_width), i64::from(cell_height));
    let (step_x, step_y) = ((cw + i64::from(spacing)).max(1), (ch + i64::from(spacing)).max(1));
    let mut y = i64::from(padding);
    while y + ch <= i64::from(sheet.height()) {
        let mut x = i64::from(padding);
        while x + cw <= i64::from(sheet.width()) {
            let cell = sheet.crop(RectI::from_xywh(x as i32, y as i32, cell_width, cell_height));
            let empty = cell.is_empty();
            if !(empty && skip_empty) {
                cels.push(if empty { None } else { Some(Cel::new(sprite.add_image(CelImage::new(cell)))) });
                frames.push(FrameInfo { duration });
            }
            x += step_x;
        }
        y += step_y;
    }
    if frames.is_empty() {
        frames.push(FrameInfo::default());
        cels.push(None);
    }
    layer.as_pixel_mut().expect("a pixel layer").cels = cels;
    let mut root = GroupLayer::default();
    root.children.push(layer);
    sprite.adopt(root, frames, Vec::new(), Vec::new());
    sprite
}

#[cfg(test)]
mod tests {
    #[test]
    fn imported_frames_are_centred_on_the_first_images_size() {
        let mut big = PixelBuffer::new(4, 4);
        big.fill(0xFF00_FF00);
        let mut small = PixelBuffer::new(2, 2);
        small.fill(0xFFFF_0000);
        let empty = PixelBuffer::new(4, 4);
        let sprite = from_frames(&[big, small, empty], "walk", "Layer 1").unwrap();
        assert_eq!((sprite.width(), sprite.height(), sprite.frame_count(), sprite.title.as_str()), (4, 4, 3, "walk"));
        let layer = sprite.pixel_layer_ids()[0];
        assert_eq!(sprite.find_layer(layer).unwrap().name, "Layer 1");
        let second = sprite.get_buffer(layer, 1).unwrap();
        assert_eq!((second.get(0, 0), second.get(1, 1), second.get(2, 2), second.get(3, 3)), (0, 0xFFFF_0000, 0xFFFF_0000, 0));
        // An empty image is a frame without a cel.
        assert!(sprite.get_buffer(layer, 2).is_none());
        assert!(sprite.frames.iter().all(|f| f.duration == 100));
        assert!(from_frames(&[], "x", "L").is_err());
        // Wider than a sprite can be: the middle of it, as C# clamps the size and blits centred.
        let mut wide = PixelBuffer::new(Sprite::MAX_SIZE + 2, 1);
        wide.set(0, 0, 0xFF00_0000);
        wide.set(1, 0, 0xFF11_1111);
        wide.set(Sprite::MAX_SIZE + 1, 0, 0xFF22_2222);
        let sprite = from_frames(&[wide], "wide", "L").unwrap();
        assert_eq!((sprite.width(), sprite.height()), (Sprite::MAX_SIZE, 1));
        let cel = sprite.get_buffer(sprite.pixel_layer_ids()[0], 0).unwrap();
        assert_eq!((cel.get(0, 0), cel.get(Sprite::MAX_SIZE - 1, 0)), (0xFF11_1111, 0));
    }

    use super::*;

    fn riff(kind: &[u8], body: &[u8]) -> Vec<u8> {
        let mut chunk = kind.to_vec();
        chunk.extend_from_slice(&(body.len() as u32).to_le_bytes());
        chunk.extend_from_slice(body);
        if body.len() % 2 == 1 {
            chunk.push(0);
        }
        chunk
    }

    /// A lossless WebP still's `VP8L` chunk body, from the `image` crate's encoder.
    fn vp8l(width: u32, height: u32) -> Vec<u8> {
        let mut file = Vec::new();
        let rgba = vec![200u8; (width * height * 4) as usize];
        image::ImageEncoder::write_image(image::codecs::webp::WebPEncoder::new_lossless(&mut file), &rgba, width, height, image::ExtendedColorType::Rgba8).unwrap();
        riff_chunks(&file[12..]).find(|(k, _)| *k == b"VP8L").unwrap().1.to_vec()
    }

    /// An animated WebP of `frames` 1x1 frames on a canvas of `side` x `side`.
    fn animated_webp(side: i32, frames: usize) -> Vec<u8> {
        let mut vp8x = vec![0x12, 0, 0, 0];
        vp8x.extend_from_slice(&((side - 1) as u32).to_le_bytes()[..3]);
        vp8x.extend_from_slice(&((side - 1) as u32).to_le_bytes()[..3]);
        let mut body = b"WEBP".to_vec();
        body.extend(riff(b"VP8X", &vp8x));
        body.extend(riff(b"ANIM", &[0; 6]));
        let image = riff(b"VP8L", &vp8l(1, 1));
        for _ in 0..frames {
            let mut anmf = vec![0u8; 16];
            anmf[12] = 10;
            anmf.extend_from_slice(&image);
            body.extend(riff(b"ANMF", &anmf));
        }
        riff(b"RIFF", &body)
    }

    #[test]
    fn an_animation_too_large_for_the_limit_is_an_error() {
        // 256 x 256 frames are 256 KiB each: five do not fit in 1 MiB, so opening stops with an error before the fifth.
        let file = animated_webp(256, 5);
        assert_eq!(load_animation(&file, "a", "Layer 1", 5 * ((1 << 18) + FRAME_OVERHEAD)).unwrap().unwrap().frame_count(), 5);
        let error = load_animation(&file, "a", "Layer 1", 1 << 20).unwrap_err();
        assert!(format!("{error:#}").contains("too large"), "{error:#}");
    }

    #[test]
    fn a_webp_exif_chunk_claiming_more_than_the_file_is_not_read() {
        // A still with an EXIF chunk whose header claims 4 GiB: the orientation is read from the bytes there are.
        let mut body = b"WEBP".to_vec();
        body.extend(riff(b"VP8X", &[0x08, 0, 0, 0, 1, 0, 0, 1, 0, 0]));
        body.extend(riff(b"VP8L", &vp8l(2, 2)));
        body.extend_from_slice(b"EXIF");
        body.extend_from_slice(&0xFFFF_FFF0u32.to_le_bytes());
        body.extend_from_slice(&[b'M', b'M', 0, 42]);
        let file = riff(b"RIFF", &body);
        let sprite = load_image_bytes(&file, ".webp", "a", "Layer 1").unwrap();
        assert_eq!((sprite.width(), sprite.height()), (2, 2));
    }

    #[test]
    fn a_gif_without_a_screen_does_not_panic() {
        // A 0 x 0 logical screen with two 4 x 4 frames: C# grows the canvas to the frame (D072); here it does not open.
        let mut gif = b"GIF89a".to_vec();
        gif.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0]);
        for _ in 0..2 {
            gif.extend_from_slice(&[0x2C, 0, 0, 0, 0, 4, 0, 4, 0, 0x80, 0, 0, 0, 255, 255, 255, 2, 2, 0x4C, 0x01, 0]);
        }
        gif.push(0x3B);
        assert_eq!(gif_frame_count(&gif), 2);
        assert!(load_image_bytes(&gif, ".gif", "a", "Layer 1").is_err());
        assert!(load_image_bytes(&gif, ".png", "a", "Layer 1").is_err());
    }

    #[test]
    fn gif_frames_are_counted_without_decoding() {
        let mut gif = b"GIF89a".to_vec();
        gif.extend_from_slice(&[2, 0, 2, 0, 0x80, 0, 0, 0, 0, 0, 255, 255, 255]);
        gif.extend_from_slice(&[0x21, 0xF9, 4, 0, 10, 0, 0, 0]);
        for _ in 0..3 {
            gif.extend_from_slice(&[0x2C, 0, 0, 0, 0, 2, 0, 2, 0, 0, 2, 2, 0x4C, 0x01, 0]);
        }
        assert_eq!(gif_frame_count(&gif), 3);
        // Cut inside the last frame's data: it still counts, as Skia counts a frame it has started.
        assert_eq!(gif_frame_count(&gif[..gif.len() - 3]), 3);
        assert_eq!(gif_frame_count(b"GIF89a"), 0);
    }

    #[test]
    fn a_padding_near_the_limit_does_not_overflow() {
        let sheet = PixelBuffer::new(4, 4);
        assert_eq!(from_sheet(&sheet, 2, 2, i32::MAX - 1, 0, false, "s", "c", 100).frame_count(), 1);
    }

    #[test]
    fn images_that_cant_be_opened_read_as_csharps_invalid_data() {
        let invalid = |r: Result<Sprite>| r.err().map(|e| format!("{e:#}"));
        let msg = Some(crate::net_errors::INVALID_DATA.to_owned());
        // Not an image, empty, cut short (the first 40 bytes of a PNG).
        assert_eq!(invalid(load_image_bytes(b"this is not an image\n", ".png", "t", "L")), msg);
        assert_eq!(invalid(load_image_bytes(b"", ".png", "t", "L")), msg);
        let png = codec::encode_png(&PixelBuffer::new(12, 10)).unwrap();
        assert_eq!(invalid(load_image_bytes(&png[..40], ".png", "t", "L")), msg);
        // Wider than `Sprite.MaxSize`.
        let wide = codec::encode_png(&PixelBuffer::new(Sprite::MAX_SIZE + 1, 4)).unwrap();
        assert_eq!(invalid(load_image_bytes(&wide, ".png", "t", "L")), msg);
        // A file that isn't there: Skia gets no codec either.
        let missing = std::env::temp_dir().join(format!("px-missing-{}.png", std::process::id()));
        assert_eq!(invalid(load(&missing, "L")), msg);
        assert_eq!(load_image(&missing).err().map(|e| format!("{e:#}")), msg);
        // The image itself opens.
        assert!(load_image_bytes(&png, ".png", "t", "L").is_ok());
        // An animated WebP libwebp's demuxer refuses (its frame outside the canvas).
        let mut webp = animated_webp(1, 1);
        let anmf = webp.windows(4).position(|w| w == b"ANMF").unwrap() + 8;
        webp[anmf] = 10;
        assert_eq!(invalid(load_image_bytes(&webp, ".webp", "t", "L")), msg);
    }
}
