//! The Drawings effects that draw image files: Image (`DrawImageEffect`), Background image
//! (`DrawBackgroundImageEffect`) and Particles (`DrawParticlesEffect`), with Skia's image sampling.

use super::super::helpers::*;
use super::super::skia::*;
use super::super::{effect, params, EffectCategory::*, EffectDefinition, Param, Values};
use super::{expand_variables, get_position, RectI, PLACEMENTS};
use image::RgbaImage;
use tiny_skia::{IntSize, Pixmap, Transform};

pub(super) fn definitions() -> Vec<EffectDefinition> {
    vec![
        effect(
            "draw_image",
            "Image",
            "Draws an image overlay on the source image.",
            "app/image-add",
            Drawings,
            params![
                Param::file_path("image_location", "Image location"),
                Param::choice("placement", "Placement", PLACEMENTS, 0),
                Param::int_number("offset_x", "Offset X", -10000, 10000, 0),
                Param::int_number("offset_y", "Offset Y", -10000, 10000, 0),
                Param::choice("size_mode", "Size mode", &["Don't resize", "Absolute size", "Percentage of watermark", "Percentage of canvas"], 0),
                Param::int_number("size_width", "Size width", -1, 10000, 0),
                Param::int_number("size_height", "Size height", -1, 10000, 0),
                Param::choice(
                    "rotate_flip",
                    "Rotate / flip",
                    &["None", "Rotate 90", "Rotate 180", "Rotate 270", "Flip X", "Rotate 90 Flip X", "Flip Y", "Rotate 90 Flip Y"],
                    0
                ),
                Param::toggle("tile", "Tile", false),
                Param::toggle("auto_hide", "Auto hide", false),
                Param::choice(
                    "interpolation_mode",
                    "Interpolation mode",
                    &["High quality bicubic", "Bicubic", "High quality bilinear", "Bilinear", "Nearest neighbor"],
                    0
                ),
                Param::choice("compositing_mode", "Compositing mode", &["Source over", "Source copy"], 0),
                Param::int_slider("opacity", "Opacity", 0, 100, 100),
            ],
            draw_image,
        ),
        effect(
            "draw_background_image",
            "Background image",
            "Draws a background image behind the source image.",
            "app/image",
            Drawings,
            params![
                Param::file_path("image_file_path", "Image file path"),
                Param::toggle("center", "Center", true),
                Param::toggle("tile", "Tile", false),
            ],
            draw_background_image,
        ),
        effect(
            "draw_particles",
            "Particles",
            "Draws particle images on the source image.",
            "app/sparkles",
            Drawings,
            params![
                Param::file_path("image_folder", "Image folder"),
                Param::int_number("image_count", "Image count", 1, 1000, 1),
                Param::toggle("background", "Background", false),
                Param::toggle("random_size", "Random size", false),
                Param::int_number("random_size_min", "Random size min", 1, 10000, 64),
                Param::int_number("random_size_max", "Random size max", 1, 10000, 128),
                Param::toggle("random_angle", "Random angle", false),
                Param::int_number("random_angle_min", "Random angle min", 0, 360, 0),
                Param::int_number("random_angle_max", "Random angle max", 0, 360, 360),
                Param::toggle("random_opacity", "Random opacity", false),
                Param::int_number("random_opacity_min", "Random opacity min", 0, 100, 0),
                Param::int_number("random_opacity_max", "Random opacity max", 0, 100, 100),
                Param::toggle("no_overlap", "No overlap", false),
                Param::int_number("no_overlap_offset", "No overlap offset", 0, 1000, 0),
                Param::toggle("edge_overlap", "Edge overlap", false),
            ],
            draw_particles,
        ),
    ]
}

// ---------------------------------------------------------------------------------------------------------------------
// Image sampling (`SKSamplingOptions`, `SKShader.CreateImage`, `SKCanvas.DrawImage(image, rect, sampling, paint)`)

/// How an image is sampled (`SKSamplingOptions`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Sampling {
    Nearest,
    /// `SKFilterMode.Linear` without mipmaps.
    Linear,
    /// `SKCubicResampler` with its B and C.
    Cubic { b: f32, c: f32 },
}

/// `SKCubicResampler.CatmullRom`.
pub(super) const CATMULL_ROM: Sampling = Sampling::Cubic { b: 0.0, c: 0.5 };
/// `SKCubicResampler.Mitchell`.
pub(super) const MITCHELL: Sampling = Sampling::Cubic { b: 1.0 / 3.0, c: 1.0 / 3.0 };

/// `DrawingEffectHelpers.GetSamplingOptions` of a `DrawingInterpolationMode` index.
fn sampling_of(mode: usize) -> Sampling {
    match mode {
        1 | 2 => MITCHELL,
        3 => Sampling::Linear,
        4 => Sampling::Nearest,
        _ => CATMULL_ROM,
    }
}

/// The Mitchell-Netravali cubic of `b` and `c` at distance `x`.
fn cubic_weight(x: f32, b: f32, c: f32) -> f32 {
    let x = x.abs();
    if x < 1.0 {
        ((12.0 - 9.0 * b - 6.0 * c) * x * x * x + (-18.0 + 12.0 * b + 6.0 * c) * x * x + (6.0 - 2.0 * b)) / 6.0
    } else if x < 2.0 {
        ((-b - 6.0 * c) * x * x * x + (6.0 * b + 30.0 * c) * x * x + (-12.0 * b - 48.0 * c) * x + (8.0 * b + 24.0 * c)) / 6.0
    } else {
        0.0
    }
}

/// A premultiplied image to sample, edges clamped or repeated (`SKShaderTileMode.Clamp` / `Repeat`).
pub(super) struct Sampler<'a> {
    px: &'a [tiny_skia::PremultipliedColorU8],
    w: i32,
    h: i32,
    repeat: bool,
    sampling: Sampling,
}

impl<'a> Sampler<'a> {
    pub fn new(image: &'a Pixmap, sampling: Sampling, repeat: bool) -> Self {
        Self { px: image.pixels(), w: image.width() as i32, h: image.height() as i32, repeat, sampling }
    }

    #[inline]
    fn texel(&self, x: i32, y: i32) -> [f32; 4] {
        let (x, y) = if self.repeat { (x.rem_euclid(self.w), y.rem_euclid(self.h)) } else { (x.clamp(0, self.w - 1), y.clamp(0, self.h - 1)) };
        let p = self.px[(y * self.w + x) as usize];
        [p.red() as f32, p.green() as f32, p.blue() as f32, p.alpha() as f32]
    }

    /// The premultiplied color (0..255) at image point (`u`, `v`), pixel centers at half coordinates.
    pub fn sample(&self, u: f32, v: f32) -> [f32; 4] {
        match self.sampling {
            // Skia biases nearest sampling down by one 16.16 fixed-point step, so a point exactly on a pixel edge
            // takes the pixel before it.
            Sampling::Nearest => self.texel((u - 1.0 / 65536.0).floor() as i32, (v - 1.0 / 65536.0).floor() as i32),
            Sampling::Linear => {
                let (cx, cy) = (u - 0.5, v - 0.5);
                let (x0, y0) = (cx.floor(), cy.floor());
                let (tx, ty) = (cx - x0, cy - y0);
                let (x0, y0) = (x0 as i32, y0 as i32);
                let (a, b, c, d) = (self.texel(x0, y0), self.texel(x0 + 1, y0), self.texel(x0, y0 + 1), self.texel(x0 + 1, y0 + 1));
                std::array::from_fn(|i| {
                    let top = a[i] + (b[i] - a[i]) * tx;
                    let bottom = c[i] + (d[i] - c[i]) * tx;
                    top + (bottom - top) * ty
                })
            }
            Sampling::Cubic { b, c } => {
                let (cx, cy) = (u - 0.5, v - 0.5);
                let (x0, y0) = (cx.floor(), cy.floor());
                let (tx, ty) = (cx - x0, cy - y0);
                let (x0, y0) = (x0 as i32, y0 as i32);
                let wx = [cubic_weight(1.0 + tx, b, c), cubic_weight(tx, b, c), cubic_weight(1.0 - tx, b, c), cubic_weight(2.0 - tx, b, c)];
                let wy = [cubic_weight(1.0 + ty, b, c), cubic_weight(ty, b, c), cubic_weight(1.0 - ty, b, c), cubic_weight(2.0 - ty, b, c)];
                let mut out = [0.0f32; 4];
                for (j, wyj) in wy.iter().enumerate() {
                    let mut row = [0.0f32; 4];
                    for (i, wxi) in wx.iter().enumerate() {
                        let t = self.texel(x0 - 1 + i as i32, y0 - 1 + j as i32);
                        for k in 0..4 {
                            row[k] += t[k] * wxi;
                        }
                    }
                    for k in 0..4 {
                        out[k] += row[k] * wyj;
                    }
                }
                // Skia clamps a cubic's overshoot: alpha into 0..1, colors into 0..alpha.
                let a = out[3].clamp(0.0, 255.0);
                [out[0].clamp(0.0, a), out[1].clamp(0.0, a), out[2].clamp(0.0, a), a]
            }
        }
    }
}

/// Draws an image over `region` of `canvas` (clipped to it): each pixel samples the image at `to_image` of its center,
/// is scaled by `alpha` / 255 (`SKColorFilter.CreateBlendMode(white with alpha, Modulate)`) and blended with `mode`
/// (`Src` or `SrcOver`). Rows are sampled in parallel.
pub(super) fn draw_sampled(canvas: &mut Pixmap, sampler: &Sampler, region: RectI, to_image: impl Fn(f32, f32) -> (f32, f32) + Sync, alpha: u8, mode: Blend) {
    let clip = RectI::new(region.left.max(0), region.top.max(0), region.right.min(canvas.width() as i32), region.bottom.min(canvas.height() as i32));
    if clip.width() <= 0 || clip.height() <= 0 {
        return;
    }
    let (w, h) = (clip.width() as usize, clip.height() as usize);
    let scale = alpha as f32 / 255.0;
    let layer = par_rows(w, h, |y, row| {
        let py = (clip.top + y as i32) as f32 + 0.5;
        for (x, out) in row.iter_mut().enumerate() {
            let px = (clip.left + x as i32) as f32 + 0.5;
            let (u, v) = to_image(px, py);
            let s = sampler.sample(u, v);
            let a = (s[3] * scale).round().clamp(0.0, 255.0);
            *out = std::array::from_fn(|i| if i == 3 { a as u8 } else { (s[i] * scale).round().clamp(0.0, a) as u8 });
        }
    });
    // The layer holds premultiplied values already.
    let Some(size) = IntSize::from_wh(w as u32, h as u32) else { return };
    let Some(layer) = Pixmap::from_vec(layer.into_raw(), size) else { return };
    draw_layer(canvas, &layer, clip.left, clip.top, mode, 1.0);
}

/// `SKCanvas.DrawImage(image, dst, sampling, paint)`: the whole image stretched over the integer rectangle `dst`.
pub(super) fn draw_image_rect(canvas: &mut Pixmap, image: &Pixmap, dst: RectI, sampling: Sampling, alpha: u8, mode: Blend) {
    if dst.width() <= 0 || dst.height() <= 0 {
        return;
    }
    let sx = image.width() as f32 / dst.width() as f32;
    let sy = image.height() as f32 / dst.height() as f32;
    let sampler = Sampler::new(image, sampling, false);
    let (left, top) = (dst.left as f32, dst.top as f32);
    draw_sampled(canvas, &sampler, dst, |x, y| ((x - left) * sx, (y - top) * sy), alpha, mode);
}

/// Loads an image file (`SKBitmap.Decode`), premultiplied; `None` when it is missing or cannot be read.
fn load(path: &str) -> Option<Pixmap> {
    if path.trim().is_empty() || !std::path::Path::new(path).is_file() {
        return None;
    }
    let image = image::open(path).ok()?.to_rgba8();
    if image.width() == 0 || image.height() == 0 {
        return None;
    }
    Some(to_pixmap(&image))
}

/// `DrawingEffectHelpers.RotateFlip` of a `DrawingImageRotateFlipType` index (in its option order).
fn rotate_flip(image: &RgbaImage, kind: usize) -> RgbaImage {
    use image::imageops;
    match kind {
        1 => imageops::rotate90(image),
        2 => imageops::rotate180(image),
        3 => imageops::rotate270(image),
        4 => imageops::flip_horizontal(image),
        5 => imageops::flip_horizontal(&imageops::rotate90(image)),
        6 => imageops::flip_vertical(image),
        7 => imageops::flip_vertical(&imageops::rotate90(image)),
        _ => image.clone(),
    }
}

/// `DrawingEffectHelpers.ApplyAspectRatio`: a zero width or height follows the image's aspect ratio.
fn apply_aspect_ratio(width: i32, height: i32, image: (i32, i32)) -> (i32, i32) {
    if width == 0 {
        (round_half_even(height as f32 / image.1 as f32 * image.0 as f32) as i32, height)
    } else if height == 0 {
        (width, round_half_even(width as f32 / image.0 as f32 * image.1 as f32) as i32)
    } else {
        (width, height)
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// The effects

/// `DrawImageEffect`: a watermark image at a placement, resized, rotated or tiled.
fn draw_image(source: &RgbaImage, v: &Values) -> RgbaImage {
    let opacity = v.int("opacity").clamp(0, 100);
    let size_mode = v.choice("size_mode");
    let (size_w, size_h) = (v.int("size_width"), v.int("size_height"));
    if opacity < 1 || (size_mode != 0 && size_w <= 0 && size_h <= 0) {
        return source.clone();
    }
    let path = expand_variables(v.text("image_location"));
    if path.trim().is_empty() || !std::path::Path::new(&path).is_file() {
        return source.clone();
    }
    let Some(decoded) = image::open(&path).ok().map(|i| i.to_rgba8()).filter(|i| i.width() > 0 && i.height() > 0) else {
        return source.clone();
    };
    let watermark = rotate_flip(&decoded, v.choice("rotate_flip"));
    let (ww, wh) = (watermark.width() as i32, watermark.height() as i32);
    let (sw, sh) = (source.width() as i32, source.height() as i32);
    let image_size = match size_mode {
        1 => apply_aspect_ratio(if size_w == -1 { sw } else { size_w }, if size_h == -1 { sh } else { size_h }, (ww, wh)),
        2 => apply_aspect_ratio(
            round_half_even(size_w as f32 / 100.0 * ww as f32) as i32,
            round_half_even(size_h as f32 / 100.0 * wh as f32) as i32,
            (ww, wh),
        ),
        3 => apply_aspect_ratio(
            round_half_even(size_w as f32 / 100.0 * sw as f32) as i32,
            round_half_even(size_h as f32 / 100.0 * sh as f32) as i32,
            (ww, wh),
        ),
        _ => (ww, wh),
    };
    if image_size.0 <= 0 || image_size.1 <= 0 {
        return source.clone();
    }
    let (x, y) = get_position(v.choice("placement"), (v.int("offset_x"), v.int("offset_y")), (sw, sh), image_size);
    let rect = RectI::new(x, y, x + image_size.0, y + image_size.1);
    if v.bool("auto_hide") && !RectI::new(0, 0, sw, sh).contains(&rect) {
        return source.clone();
    }
    let sampling = sampling_of(v.choice("interpolation_mode"));
    let mode = if v.choice("compositing_mode") == 1 { Blend::Src } else { Blend::SrcOver };
    let alpha = if opacity < 100 { round_half_even(255.0 * (opacity as f32 / 100.0)) as u8 } else { 255 };
    let watermark = to_pixmap(&watermark);
    let mut canvas = to_pixmap(source);
    if v.bool("tile") {
        // An image shader repeating the watermark at its own size from the rectangle's corner, filling the rectangle.
        let sampler = Sampler::new(&watermark, sampling, true);
        let (left, top) = (rect.left as f32, rect.top as f32);
        draw_sampled(&mut canvas, &sampler, rect, |px, py| (px - left, py - top), alpha, mode);
    } else {
        draw_image_rect(&mut canvas, &watermark, rect, sampling, alpha, mode);
    }
    from_pixmap(&canvas)
}

/// `DrawBackgroundImageEffect`: an image behind the source, filling it (keeping its aspect ratio) or tiled.
fn draw_background_image(source: &RgbaImage, v: &Values) -> RgbaImage {
    let Some(background) = load(&expand_variables(v.text("image_file_path"))) else {
        return source.clone();
    };
    let (w, h) = (source.width() as i32, source.height() as i32);
    let (bw, bh) = (background.width() as i32, background.height() as i32);
    let center = v.bool("center");
    let mut canvas = Pixmap::new(w as u32, h as u32).expect("non-empty size");
    if v.bool("tile") {
        let (tile_x, tile_y) = if center { ((w - bw) / 2 % bw, (h - bh) / 2 % bh) } else { (0, 0) };
        let sampler = Sampler::new(&background, CATMULL_ROM, true);
        let (ox, oy) = (tile_x as f32, tile_y as f32);
        draw_sampled(&mut canvas, &sampler, RectI::new(0, 0, w, h), |px, py| (px - ox, py - oy), 255, Blend::SrcOver);
    } else {
        let aspect = bw as f32 / bh as f32;
        let mut width = w;
        let mut height = (width as f32 / aspect) as i32;
        if height < h {
            height = h;
            width = (height as f32 * aspect) as i32;
        }
        let x = if center { (w - width) / 2 } else { 0 };
        let y = if center { (h - height) / 2 } else { 0 };
        draw_image_rect(&mut canvas, &background, RectI::new(x, y, x + width, y + height), CATMULL_ROM, 255, Blend::SrcOver);
    }
    draw_layer(&mut canvas, &to_pixmap(source), 0, 0, Blend::SrcOver, 1.0);
    from_pixmap(&canvas)
}

/// `DrawParticlesEffect.NextInt`: `Random.Shared.Next(min, max)` with the bounds in either order.
fn next_int(random: &mut DotNetRandom, min: i32, max: i32) -> i32 {
    if min == max {
        return min;
    }
    let (min, max) = if min > max { (max, min) } else { (min, max) };
    random.next_range(min, max)
}

/// `DrawParticlesEffect`: random images from a folder scattered over (or behind) the image.
fn draw_particles(source: &RgbaImage, v: &Values) -> RgbaImage {
    let folder = expand_variables(v.text("image_folder"));
    if folder.trim().is_empty() || !std::path::Path::new(&folder).is_dir() {
        return source.clone();
    }
    let Ok(entries) = std::fs::read_dir(&folder) else { return source.clone() };
    let files: Vec<std::path::PathBuf> = entries
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.is_file())
        .filter(|p| p.extension().and_then(|e| e.to_str()).is_some_and(|e| ["png", "jpg", "jpeg"].iter().any(|x| x.eq_ignore_ascii_case(e))))
        .collect();
    if files.is_empty() {
        return source.clone();
    }
    let background = v.bool("background");
    let mut canvas = if background { Pixmap::new(source.width(), source.height()).expect("non-empty size") } else { to_pixmap(source) };
    let options = ParticleOptions {
        random_size: v.bool("random_size").then(|| (v.int("random_size_min"), v.int("random_size_max"))),
        random_angle: v.bool("random_angle").then(|| (v.int("random_angle_min"), v.int("random_angle_max"))),
        random_opacity: v.bool("random_opacity").then(|| (v.int("random_opacity_min"), v.int("random_opacity_max"))),
        no_overlap: v.bool("no_overlap").then(|| v.int("no_overlap_offset")),
        edge_overlap: v.bool("edge_overlap"),
    };
    let mut cache: Vec<Option<Option<Pixmap>>> = vec![None; files.len()];
    let mut rects: Vec<RectI> = Vec::new();
    let mut random = DotNetRandom::shared();
    for _ in 0..v.int("image_count").clamp(1, 1000) {
        let index = random.next_range(0, files.len() as i32) as usize;
        let particle = cache[index].get_or_insert_with(|| files[index].to_str().and_then(load));
        if let Some(particle) = particle {
            draw_particle(&mut canvas, particle, &options, &mut rects, &mut random);
        }
    }
    if background {
        draw_layer(&mut canvas, &to_pixmap(source), 0, 0, Blend::SrcOver, 1.0);
    }
    from_pixmap(&canvas)
}

struct ParticleOptions {
    random_size: Option<(i32, i32)>,
    random_angle: Option<(i32, i32)>,
    random_opacity: Option<(i32, i32)>,
    no_overlap: Option<i32>,
    edge_overlap: bool,
}

/// `DrawParticlesEffect.DrawParticle`.
fn draw_particle(canvas: &mut Pixmap, particle: &Pixmap, o: &ParticleOptions, rects: &mut Vec<RectI>, random: &mut DotNetRandom) {
    let (pw, ph) = (particle.width() as i32, particle.height() as i32);
    let (width, height) = match o.random_size {
        Some((min, max)) => {
            let size = next_int(random, min.min(max), min.max(max));
            if pw > ph {
                (size, round_half_even_f64(size as f64 * (ph as f64 / pw as f64)) as i32)
            } else if pw < ph {
                (round_half_even_f64(size as f64 * (pw as f64 / ph as f64)) as i32, size)
            } else {
                (size, size)
            }
        }
        None => (pw, ph),
    };
    if width < 1 || height < 1 {
        return;
    }
    let (cw, ch) = (canvas.width() as i32, canvas.height() as i32);
    let min_x = if o.edge_overlap { -width + 1 } else { 0 };
    let min_y = if o.edge_overlap { -height + 1 } else { 0 };
    let max_x = cw - if o.edge_overlap { 0 } else { width } - 1;
    let max_y = ch - if o.edge_overlap { 0 } else { height } - 1;
    let mut attempts = 0;
    let rect = loop {
        attempts += 1;
        if attempts > 1000 {
            return;
        }
        let x = next_int(random, min_x.min(max_x), min_x.max(max_x));
        let y = next_int(random, min_y.min(max_y), min_y.max(max_y));
        let rect = RectI::new(x, y, x + width, y + height);
        match o.no_overlap {
            Some(offset) if rects.iter().any(|r| r.intersects(&rect.inflate(offset))) => continue,
            _ => break rect,
        }
    };
    rects.push(rect);
    let alpha = match o.random_opacity {
        Some((min, max)) => {
            let opacity = next_int(random, min.min(max), min.max(max)).clamp(0, 100);
            round_half_even(opacity as f32 / 100.0 * 255.0) as i32
        }
        None => 255,
    };
    let alpha = alpha.clamp(0, 255) as u8;
    let angle = o.random_angle.map(|(min, max)| next_int(random, min.min(max), min.max(max)));
    match angle {
        Some(angle) if angle % 360 != 0 => {
            // Rotated: the particle is resampled to its size, then drawn rotated about its center with bilinear
            // filtering (Skia samples the source once through the rotation; the result differs only in softness).
            let Some(mut sized) = Pixmap::new(width as u32, height as u32) else { return };
            draw_image_rect(&mut sized, particle, RectI::new(0, 0, width, height), CATMULL_ROM, alpha, Blend::Src);
            let (mx, my) = (rect.left as f32 + rect.width() as f32 / 2.0, rect.top as f32 + rect.height() as f32 / 2.0);
            let ts = Transform::from_rotate_at(angle as f32, mx, my).pre_translate(rect.left as f32, rect.top as f32);
            let paint = tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() };
            canvas.draw_pixmap(0, 0, sized.as_ref(), &paint, ts, None);
        }
        _ => draw_image_rect(canvas, particle, rect, CATMULL_ROM, alpha, Blend::SrcOver),
    }
}
