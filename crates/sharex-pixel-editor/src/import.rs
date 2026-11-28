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
use crate::project;
use crate::sprite::Sprite;

/// `SpriteFile.ImageExtensions`: the images the Pixel editor opens.
pub const IMAGE_EXTENSIONS: [&str; 7] = [".png", ".gif", ".webp", ".jpg", ".jpeg", ".bmp", ".ico"];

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
    let bytes = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    let mut sprite = load_image_bytes(&bytes, &extension_of(path), &title_of(path), layer_name)?;
    sprite.file_path = Some(path.to_path_buf());
    Ok(sprite)
}

/// [`load`] for an image already read: `extension` (lower case, with its dot) says whether to look for an animation.
pub fn load_image_bytes(bytes: &[u8], extension: &str, title: &str, layer_name: &str) -> Result<Sprite> {
    if matches!(extension, ".gif" | ".webp")
        && let Some(sprite) = load_animation(bytes, extension, title, layer_name)?
    {
        return Ok(sprite);
    }
    // `SkiaImageHelpers.LoadImage`: any failure to decode is "cannot be opened".
    let buffer = codec::decode_image(bytes, true).ok().flatten().context("the image cannot be opened")?;
    if buffer.width() > Sprite::MAX_SIZE || buffer.height() > Sprite::MAX_SIZE {
        bail!("the image is larger than {0} x {0}", Sprite::MAX_SIZE);
    }
    Ok(Sprite::from_buffer(buffer, title, layer_name))
}

/// `LoadAnimation`: the frames of an animated GIF or WebP, composed onto the canvas as Skia's codec composes them, or
/// `None` when the file has fewer than two frames, is larger than [`Sprite::MAX_SIZE`], or its first frame does not
/// decode (the still image is opened instead). A frame that fails ends the animation there.
fn load_animation(bytes: &[u8], extension: &str, title: &str, layer_name: &str) -> Result<Option<Sprite>> {
    let cursor = std::io::Cursor::new(bytes);
    let (width, height, frames): (u32, u32, image::Frames<'_>) = match extension {
        ".gif" => {
            let Ok(mut decoder) = image::codecs::gif::GifDecoder::new(cursor) else { return Ok(None) };
            let (w, h) = image::ImageDecoder::dimensions(&decoder);
            if !fits(w, h) || image::ImageDecoder::set_limits(&mut decoder, frame_limits(w, h)).is_err() {
                return Ok(None);
            }
            (w, h, decoder.into_frames())
        }
        _ => return webp_animation(bytes, title, layer_name),
    };
    let mut cels = Vec::new();
    let mut infos = Vec::new();
    for frame in frames {
        // The canvas the decoder composes the next frame on, and the frame buffer beside it.
        probe(u64::from(width) * u64::from(height) * 4 * 3)?;
        let Ok(frame) = frame else { break };
        let (numerator, denominator) = frame.delay().numer_denom_ms();
        let duration = numerator.checked_div(denominator).unwrap_or(0) as i32;
        let image = frame.into_buffer();
        if image.width() != width || image.height() != height {
            break;
        }
        let buffer = straight_rgba(&image)?;
        cels.push(if buffer.is_empty() { None } else { Some(buffer) });
        infos.push(FrameInfo { duration: if duration <= 0 { 100 } else { duration } });
    }
    animation_sprite(width as i32, height as i32, cels, infos, title, layer_name)
}

/// The sprite of an animation's frames, or `None` with fewer than two.
fn animation_sprite(
    width: i32,
    height: i32,
    cels: Vec<Option<PixelBuffer>>,
    infos: Vec<FrameInfo>,
    title: &str,
    layer_name: &str,
) -> Result<Option<Sprite>> {
    if infos.len() <= 1 {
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

/// The canvas and frames of an animated WebP, or `None` when the file is not one.
fn webp_frames(file: &[u8]) -> Option<(i32, i32, Vec<WebpFrame<'_>>)> {
    if file.len() < 12 || &file[..4] != b"RIFF" || &file[8..12] != b"WEBP" {
        return None;
    }
    let mut chunks = riff_chunks(&file[12..]);
    let (kind, vp8x) = chunks.next()?;
    if kind != b"VP8X" || vp8x.len() < 10 || vp8x[0] & 0x02 == 0 {
        return None;
    }
    let (width, height) = (u24(&vp8x[4..7]) + 1, u24(&vp8x[7..10]) + 1);
    let frames = chunks
        .filter(|(kind, body)| *kind == b"ANMF" && body.len() >= 16)
        .map(|(_, body)| WebpFrame {
            x: u24(&body[0..3]) * 2,
            y: u24(&body[3..6]) * 2,
            width: u24(&body[6..9]) + 1,
            height: u24(&body[9..12]) + 1,
            duration: u24(&body[12..15]),
            blend: body[15] & 0x02 == 0,
            dispose: body[15] & 0x01 != 0,
            chunks: &body[16..],
        })
        .collect();
    Some((width, height, frames))
}

fn riff_chunk(kind: &[u8], body: &[u8]) -> Vec<u8> {
    let mut chunk = kind.to_vec();
    chunk.extend_from_slice(&(body.len() as u32).to_le_bytes());
    chunk.extend_from_slice(body);
    if body.len() % 2 == 1 {
        chunk.push(0);
    }
    chunk
}

/// A frame's image as a WebP still of its own, so the still decoder reads it.
fn webp_frame_still(frame: &WebpFrame) -> Vec<u8> {
    let mut body = b"WEBP".to_vec();
    let find = |name: &[u8]| riff_chunks(frame.chunks).find(|(kind, _)| *kind == name).map(|(_, b)| b);
    if let Some(lossless) = find(b"VP8L") {
        body.extend(riff_chunk(b"VP8L", lossless));
    } else if let Some(lossy) = find(b"VP8 ") {
        if let Some(alpha) = find(b"ALPH") {
            let mut vp8x = [0u8; 10];
            vp8x[0] = 0x10;
            vp8x[4..7].copy_from_slice(&((frame.width - 1) as u32).to_le_bytes()[..3]);
            vp8x[7..10].copy_from_slice(&((frame.height - 1) as u32).to_le_bytes()[..3]);
            body.extend(riff_chunk(b"VP8X", &vp8x));
            body.extend(riff_chunk(b"ALPH", alpha));
        }
        body.extend(riff_chunk(b"VP8 ", lossy));
    }
    let mut file = b"RIFF".to_vec();
    file.extend_from_slice(&(body.len() as u32).to_le_bytes());
    file.extend_from_slice(&body);
    file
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

/// `LoadAnimation` for WebP: each frame decoded as a still (straight), and composed onto a transparent canvas as Skia
/// does: the frame before cleared when it disposes, and the frame blended over the canvas or replacing it.
fn webp_animation(bytes: &[u8], title: &str, layer_name: &str) -> Result<Option<Sprite>> {
    let Some((width, height, frames)) = webp_frames(bytes) else { return Ok(None) };
    if !fits(width as u32, height as u32) || frames.len() <= 1 {
        return Ok(None);
    }
    let pixels = (width * height) as usize;
    let mut canvas = Vec::new();
    canvas.try_reserve_exact(pixels).ok().context("not enough memory to open the image")?;
    canvas.resize(pixels, 0u32);
    let mut cels = Vec::new();
    let mut infos = Vec::new();
    let mut disposed: Option<RectI> = None;
    for frame in &frames {
        let Ok(Some(image)) = codec::decode_with(&webp_frame_still(frame), false, codec::Premultiply::Straight) else { break };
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
        copy.try_reserve_exact(pixels).ok().context("not enough memory to open the image")?;
        copy.extend_from_slice(&canvas);
        let buffer = PixelBuffer::from_pixels(width, height, copy);
        cels.push(if buffer.is_empty() { None } else { Some(buffer) });
        infos.push(FrameInfo { duration: if frame.duration <= 0 { 100 } else { frame.duration } });
    }
    animation_sprite(width, height, cels, infos, title, layer_name)
}

/// Within [`Sprite::MAX_SIZE`] each way, as C# checks before decoding.
fn fits(width: u32, height: u32) -> bool {
    width <= Sprite::MAX_SIZE as u32 && height <= Sprite::MAX_SIZE as u32
}

/// What the GIF decoder may allocate for one frame: the canvas, the frame (at most a canvas here) and its indexes.
fn frame_limits(width: u32, height: u32) -> image::Limits {
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(u64::from(width) * u64::from(height) * 4 * 2 + (16 << 20));
    limits
}

/// Checks that `bytes` can be had now (reserved and released), so a file too large for the memory is an error.
fn probe(bytes: u64) -> Result<()> {
    let mut probe: Vec<u8> = Vec::new();
    probe.try_reserve_exact(usize::try_from(bytes).ok().context("the image is too large")?).ok().context("not enough memory to open the image")?;
    Ok(())
}

/// A decoded frame as straight ARGB: Skia decodes animation frames unpremultiplied, so there is no round trip.
fn straight_rgba(image: &image::RgbaImage) -> Result<PixelBuffer> {
    let mut pixels = Vec::new();
    pixels.try_reserve_exact(image.as_raw().len() / 4).ok().context("not enough memory to open the image")?;
    pixels.extend(image.as_raw().chunks_exact(4).map(|p| u32::from_be_bytes([p[3], p[0], p[1], p[2]])));
    Ok(PixelBuffer::from_pixels(image.width() as i32, image.height() as i32, pixels))
}

/// `SpriteFile.FromSheet`: a sprite sheet cut into frames of `cell_width` x `cell_height` (clamped to the sheet),
/// starting `padding` in and `spacing` apart, each frame `duration` long. Empty cells are frames without a cel, or
/// left out with `skip_empty`; with no frame at all, one empty frame. C# loops forever when a cell and its spacing add
/// up to nothing or less; here the step is at least 1.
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
    let (step_x, step_y) = ((cell_width + spacing).max(1), (cell_height + spacing).max(1));
    let mut y = padding;
    while y + cell_height <= sheet.height() {
        let mut x = padding;
        while x + cell_width <= sheet.width() {
            let cell = sheet.crop(RectI::from_xywh(x, y, cell_width, cell_height));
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
