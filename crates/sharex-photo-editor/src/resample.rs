//! Images drawn through a matrix as SkiaSharp 3.119 draws them with `SKCanvas.DrawImage` and sampling options
//! (`ImageOps.Transform`, `ImageOps.Resize`, `MaskOps.Transform` and the document transforms).
//!
//! Skia takes one of four paths, and each rounds differently, so this takes the same one:
//! - A colour image moved without antialiasing, or moved by whole pixels, with a sampler that leaves an unscaled
//!   image unchanged, is copied with the sprite blitter (`SkTreatAsSprite`).
//! - Nearest neighbour through scale and translate on a colour image uses the legacy bitmap sampler
//!   (`SkBitmapProcState`, in 32.32 fixed point).
//! - Other nearest-neighbour draws, and bilinear draws by whole pixels, run in the 8-bit raster pipeline.
//! - Bilinear (with mipmaps, built as `SkMipmap` builds them) and the cubics run in the float pipeline.
//!
//! The pixels drawn are Skia's too: for a rectangle, edges rounded half up without antialiasing and `antifillrect`'s
//! 8-bit edges with it; for other shapes, the fixed-point edge walker without antialiasing and the exact covered area
//! with it (Skia's analytic and supersampling rasterizers approximate that area, so antialiased edges of rotated
//! images can be a few levels apart).

use sharex_l10n::{Key, photo_editor as s};
use tiny_skia::Pixmap;

use crate::geometry::{Matrix, Rect};
use crate::skia;
use crate::surface::MaskData;

/// How pixels are resampled when an image is scaled, rotated or warped (`ResampleMethod`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ResampleMethod {
    NearestNeighbor,
    Bilinear,
    Bicubic,
    BicubicSmoother,
    BicubicSharper,
    Lanczos,
}

impl ResampleMethod {
    pub const ALL: [ResampleMethod; 6] =
        [Self::NearestNeighbor, Self::Bilinear, Self::Bicubic, Self::BicubicSmoother, Self::BicubicSharper, Self::Lanczos];

    /// The C# enum member name.
    pub fn id(self) -> &'static str {
        match self {
            Self::NearestNeighbor => "NearestNeighbor",
            Self::Bilinear => "Bilinear",
            Self::Bicubic => "Bicubic",
            Self::BicubicSmoother => "BicubicSmoother",
            Self::BicubicSharper => "BicubicSharper",
            Self::Lanczos => "Lanczos",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.id() == id)
    }

    pub fn name_key(self) -> Key {
        match self {
            Self::NearestNeighbor => s::Enum_ResampleMethod_NearestNeighbor,
            Self::Bilinear => s::Enum_ResampleMethod_Bilinear,
            Self::Bicubic => s::Enum_ResampleMethod_Bicubic,
            Self::BicubicSmoother => s::Enum_ResampleMethod_BicubicSmoother,
            Self::BicubicSharper => s::Enum_ResampleMethod_BicubicSharper,
            Self::Lanczos => s::Enum_ResampleMethod_Lanczos,
        }
    }

    pub fn name(self) -> &'static str {
        sharex_l10n::tr(self.name_key())
    }

    /// `ImageOps.GetSampling`. Lanczos is drawn with Catmull-Rom, as in C#.
    pub fn sampling(self) -> Sampling {
        match self {
            Self::NearestNeighbor => Sampling::Nearest,
            Self::Bilinear => Sampling::LinearMipmap,
            Self::BicubicSmoother => Sampling::MITCHELL,
            Self::BicubicSharper => Sampling::Cubic { b: 0.0, c: 0.75 },
            Self::Bicubic | Self::Lanczos => Sampling::CATMULL_ROM,
        }
    }
}

/// Skia's sampling options (`SKSamplingOptions`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sampling {
    /// `SKFilterMode.Nearest`, no mipmaps.
    Nearest,
    /// `SKFilterMode.Linear`, no mipmaps. Only alpha masks are drawn this way here; on a colour image it runs the
    /// float bilinear path, where Skia has an 8-bit one.
    Linear,
    /// `SKFilterMode.Linear` with `SKMipmapMode.Linear`.
    LinearMipmap,
    /// `SKCubicResampler(B, C)`.
    Cubic { b: f32, c: f32 },
}

impl Sampling {
    pub const MITCHELL: Sampling = Sampling::Cubic { b: 1.0 / 3.0, c: 1.0 / 3.0 };
    pub const CATMULL_ROM: Sampling = Sampling::Cubic { b: 0.0, c: 0.5 };

    /// `SkSamplingPriv::NoChangeWithIdentityMatrix`.
    fn no_change_with_identity(self) -> bool {
        !matches!(self, Sampling::Cubic { b, .. } if b != 0.0)
    }
}

/// Draws `source` through `matrix` onto `target` with Source Over, as `SKCanvas.SetMatrix(matrix)` then
/// `DrawImage(image, 0, 0, sampling, paint)` with the paint's antialiasing.
pub fn draw_image(target: &mut Pixmap, source: &Pixmap, matrix: &Matrix, sampling: Sampling, anti_alias: bool) {
    let src = Src { w: source.width() as i32, h: source.height() as i32, ch: 4, data: source.data() };
    if let Some((x, y)) = sprite_offset(matrix, src.w, src.h, sampling, anti_alias) {
        skia::draw(target, source, x, y, skia::SkBlend::SrcOver, 255);
        return;
    }
    let (w, h) = (target.width() as i32, target.height() as i32);
    draw(&mut Dst { w, h, ch: 4, data: target.data_mut() }, src, matrix, sampling, anti_alias);
}

/// `draw_image` for alpha masks. Skia never copies an alpha-only image as a sprite, so these always go through the
/// pipeline.
pub fn draw_mask(target: &mut MaskData, source: &MaskData, matrix: &Matrix, sampling: Sampling, anti_alias: bool) {
    let src = Src { w: source.width(), h: source.height(), ch: 1, data: source.data() };
    let (w, h) = (target.width(), target.height());
    draw(&mut Dst { w, h, ch: 1, data: target.data_mut() }, src, matrix, sampling, anti_alias);
}

/// Clears the pixels of a mask an aliased path fill of the `width` x `height` rectangle mapped by `matrix` covers
/// (`SKPath.AddRect`, `Transform`, then `DrawPath` with `SKBlendMode.Clear`).
pub fn clear_footprint(target: &mut MaskData, matrix: &Matrix, width: i32, height: i32) {
    let (tw, th) = (target.width(), target.height());
    if !matrix.values.iter().all(|v| v.is_finite()) {
        return;
    }
    let (poly, bounds) = device_polygon(matrix, width, height);
    let poly = aliased_polygon(poly, bounds, tw, th);
    let Some(cov) = (if poly.len() < 3 { None } else { edge_fill(&poly, tw, th) }) else { return };
    let data = target.data_mut();
    for y in cov.y0..cov.y0 + cov.h {
        for x in cov.x0..cov.x0 + cov.w {
            if cov.get(x, y) != 0 {
                data[(y * tw + x) as usize] = 0;
            }
        }
    }
}

/// The premultiplied pixel `canvas.Clear(color)` stores: the colour premultiplied in floats, then rounded.
pub fn clear_pixel(c: crate::color::Color) -> [u8; 4] {
    let a = c.a as f32 * (1.0 / 255.0);
    let ch = |v: u8| ((v as f32 * (1.0 / 255.0) * a) * 255.0 + 0.5) as u8;
    [ch(c.r), ch(c.g), ch(c.b), c.a]
}

#[derive(Clone, Copy)]
struct Src<'a> {
    w: i32,
    h: i32,
    ch: usize,
    data: &'a [u8],
}

impl Src<'_> {
    #[inline]
    fn texel(&self, x: i32, y: i32) -> [u8; 4] {
        let i = (y as usize * self.w as usize + x as usize) * self.ch;
        if self.ch == 4 { [self.data[i], self.data[i + 1], self.data[i + 2], self.data[i + 3]] } else { [0, 0, 0, self.data[i]] }
    }
}

struct Dst<'a> {
    w: i32,
    h: i32,
    ch: usize,
    data: &'a mut [u8],
}

/// A mipmap level (`SkMipmap::Level`), in the base image's channel layout.
struct Level {
    w: i32,
    h: i32,
    data: Vec<u8>,
}

impl Level {
    fn src(&self, ch: usize) -> Src<'_> {
        Src { w: self.w, h: self.h, ch, data: &self.data }
    }
}

/// `SkTreatAsSprite`: where a colour image is copied rather than sampled.
fn sprite_offset(m: &Matrix, w: i32, h: i32, sampling: Sampling, aa: bool) -> Option<(i32, i32)> {
    let v = &m.values;
    if !sampling.no_change_with_identity() || v[1] != 0.0 || v[3] != 0.0 || v[6] != 0.0 || v[7] != 0.0 || v[8] != 1.0 {
        return None;
    }
    let round = |x: f32| (x + 0.5).floor() as i32;
    let (ix, iy) = (round(v[2]), round(v[5]));
    if !aa && v[0] == 1.0 && v[4] == 1.0 {
        return Some((ix, iy));
    }
    if v[0] < 0.0 || v[4] < 0.0 {
        return None;
    }
    // With antialiasing the image must land on whole pixels to within 1/16.
    let shift = if aa { 4 } else { 0 };
    let scale = (1 << shift) as f32;
    let dst = m.map_rect(Rect::from_xywh(0.0, 0.0, w as f32, h as f32));
    let isrc = [ix << shift, iy << shift, (ix + w) << shift, (iy + h) << shift];
    let idst = [round(dst.left * scale), round(dst.top * scale), round(dst.right * scale), round(dst.bottom * scale)];
    (isrc == idst).then_some((ix, iy))
}

fn draw(dst: &mut Dst, src: Src, m: &Matrix, sampling: Sampling, aa: bool) {
    if src.w <= 0 || src.h <= 0 || !m.values.iter().all(|v| v.is_finite()) {
        return;
    }
    let Some(inv) = m.try_invert() else { return };
    let Some(cov) = coverage(m, src.w, src.h, dst.w, dst.h, aa) else { return };
    let iv = &inv.values;
    let scale_translate = iv[1] == 0.0 && iv[3] == 0.0 && iv[6] == 0.0 && iv[7] == 0.0 && iv[8] == 1.0;
    let integer_translate = scale_translate && iv[0] == 1.0 && iv[4] == 1.0 && iv[2] == iv[2] as i32 as f32 && iv[5] == iv[5] as i32 as f32;
    if dst.ch == 4 && sampling == Sampling::Nearest && scale_translate && legacy_handles(&inv, src.w, src.h) {
        return legacy_nearest(dst, src, &inv, &cov);
    }
    // `tweak_sampling`: bilinear by whole pixels is nearest neighbour.
    let nearest = sampling == Sampling::Nearest || (matches!(sampling, Sampling::Linear | Sampling::LinearMipmap) && integer_translate);
    if nearest {
        return for_each(dst, &cov, |x, y| lowp_nearest(src, &inv, x, y), store_lowp);
    }
    match sampling {
        Sampling::Cubic { b, c } => {
            let rows = cubic_rows(b, c);
            let fast = src.ch == 4;
            for_each(dst, &cov, |x, y| {
                let (sx, sy) = map(&inv, x as f32 + 0.5, y as f32 + 0.5);
                cubic(src, sx, sy, &rows, fast)
            }, store_highp)
        }
        Sampling::LinearMipmap => {
            let mips = MipChoice::new(src, &inv);
            for_each(dst, &cov, |x, y| mips.sample(src, x, y), store_highp)
        }
        _ => for_each(dst, &cov, |x, y| {
            let (sx, sy) = map(&inv, x as f32 + 0.5, y as f32 + 0.5);
            bilinear(src, sx, sy)
        }, store_highp),
    }
}

/// Runs a shader and a store over every covered pixel.
fn for_each<T>(dst: &mut Dst, cov: &Coverage, mut shade: impl FnMut(i32, i32) -> T, store: fn(&mut Dst, usize, T, u8)) {
    for y in cov.y0..cov.y0 + cov.h {
        for x in cov.x0..cov.x0 + cov.w {
            let c = cov.get(x, y);
            if c == 0 {
                continue;
            }
            let color = shade(x, y);
            store(dst, (y as usize * dst.w as usize + x as usize) * dst.ch, color, c);
        }
    }
}

// --- Coordinates and texel fetches -------------------------------------------------------------------------------

/// A device point through the pipeline's matrix stage (`matrix_translate`, `matrix_scale_translate`, `matrix_2x3`
/// or `matrix_perspective`). SkiaSharp's x64 build runs the pipeline without fused multiply-adds, so neither do these.
#[inline]
fn map(m: &Matrix, x: f32, y: f32) -> (f32, f32) {
    let v = &m.values;
    if v[6] != 0.0 || v[7] != 0.0 || v[8] != 1.0 {
        let xx = x * v[0] + (y * v[1] + v[2]);
        let yy = x * v[3] + (y * v[4] + v[5]);
        let z = x * v[6] + (y * v[7] + v[8]);
        let r = 1.0 / z;
        return (xx * r, yy * r);
    }
    if v[1] != 0.0 || v[3] != 0.0 {
        return (x * v[0] + (y * v[1] + v[2]), x * v[3] + (y * v[4] + v[5]));
    }
    if v[0] != 1.0 || v[4] != 1.0 {
        return (x * v[0] + v[2], y * v[4] + v[5]);
    }
    (x + v[2], y + v[5])
}

/// `ix_and_ptr`: a coordinate clamped into the image and truncated; nearest neighbour also rounds whole values down,
/// so a pixel center on a texel edge picks the texel above or to the left.
#[inline]
fn clamp_index(v: f32, n: i32, round_down: bool) -> i32 {
    let hi = f32::from_bits((n as f32).to_bits() - 1);
    let mut x = if v.is_nan() { hi } else { v.max(f32::MIN_POSITIVE).min(hi) };
    if round_down {
        x = f32::from_bits(x.to_bits() - 1);
    }
    x as i32
}

#[inline]
fn from_byte(b: u8) -> f32 {
    b as f32 * (1.0 / 255.0)
}

#[inline]
fn fract(v: f32) -> f32 {
    v - v.floor()
}

#[inline]
fn gather(src: Src, x: f32, y: f32) -> [f32; 4] {
    src.texel(clamp_index(x, src.w, false), clamp_index(y, src.h, false)).map(from_byte)
}

fn lowp_nearest(src: Src, inv: &Matrix, x: i32, y: i32) -> [u8; 4] {
    let (sx, sy) = map(inv, x as f32 + 0.5, y as f32 + 0.5);
    src.texel(clamp_index(sx, src.w, true), clamp_index(sy, src.h, true))
}

/// The float pipeline's bilinear stages: four texels at half a pixel each way, weighted by area.
fn bilinear(src: Src, cx: f32, cy: f32) -> [f32; 4] {
    let (fx, fy) = (fract(cx + 0.5), fract(cy + 0.5));
    let mut out = [0f32; 4];
    for (py, wy) in [(-0.5, 1.0 - fy), (0.5, fy)] {
        for (px, wx) in [(-0.5, 1.0 - fx), (0.5, fx)] {
            let c = gather(src, cx + px, cy + py);
            let scale = wx * wy;
            for k in 0..4 {
                out[k] += scale * c[k];
            }
        }
    }
    out
}

/// The rows of `SkImageShader::CubicResamplerMatrix(B, C)`: row `i` holds the polynomial of the weight of the texel
/// at `i - 1.5` pixels.
fn cubic_rows(b: f32, c: f32) -> [[f32; 4]; 4] {
    let s = 1.0f32 / 6.0;
    [
        [s * b, -(3.0 / 6.0) * b - c, (3.0 / 6.0) * b + 2.0 * c, -(s * b) - c],
        [1.0 - (2.0 / 6.0) * b, 0.0, -3.0 + (12.0 / 6.0) * b + c, 2.0 - (9.0 / 6.0) * b - c],
        [s * b, (3.0 / 6.0) * b + c, 3.0 - (15.0 / 6.0) * b - 2.0 * c, -2.0 + (9.0 / 6.0) * b + c],
        [0.0, 0.0, -c, s * b + c],
    ]
}

/// `bicubic_clamp_8888` (or the general bicubic stages for masks), then `clamp_gamut` / `clamp_01`.
fn cubic(src: Src, cx: f32, cy: f32, rows: &[[f32; 4]; 4], fast: bool) -> [f32; 4] {
    let (fx, fy) = (fract(cx + 0.5), fract(cy + 0.5));
    let weights = |t: f32| rows.map(|r| t * (t * (t * r[3] + r[2]) + r[1]) + r[0]);
    let (wx, wy) = (weights(fx), weights(fy));
    let mut out = [0f32; 4];
    let mut sample_y = cy - 1.5;
    for (yy, wyy) in wy.iter().enumerate() {
        let mut sample_x = cx - 1.5;
        for (xx, wxx) in wx.iter().enumerate() {
            let (px, py) = if fast { (sample_x, sample_y) } else { (cx + (xx as f32 - 1.5), cy + (yy as f32 - 1.5)) };
            let c = gather(src, px, py);
            let scale = wxx * wyy;
            for k in 0..4 {
                out[k] += scale * c[k];
            }
            sample_x += 1.0;
        }
        sample_y += 1.0;
    }
    let a = out[3].clamp(0.0, 1.0);
    let limit = if src.ch == 4 { a } else { 1.0 };
    [out[0].max(0.0).min(limit), out[1].max(0.0).min(limit), out[2].max(0.0).min(limit), a]
}

// --- Mipmaps -------------------------------------------------------------------------------------------------------

/// The levels `SkMipmap::Build` makes: each half the size (at least 1), from 2 or 3 taps per axis (3, weighted
/// 1-2-1, where the axis is odd), summed in integers and shifted down.
fn build_mips(src: Src) -> Vec<Level> {
    let (mut w, mut h) = (src.w, src.h);
    if w <= 1 && h <= 1 {
        return Vec::new();
    }
    let count = 31 - (w.max(h) as u32).leading_zeros();
    let mut levels: Vec<Level> = Vec::with_capacity(count as usize);
    let ch = src.ch;
    for _ in 0..count {
        let prev = levels.last().map_or(src.data, |l| l.data.as_slice());
        let taps = |n: i32| if n == 1 { 1 } else if n & 1 == 1 { 3 } else { 2 };
        let (tx, ty) = (taps(w), taps(h));
        let weight = |i: usize, taps: usize| if taps == 3 && i == 1 { 2u16 } else { 1 };
        let total = |taps: usize| if taps == 3 { 4u32 } else { taps as u32 };
        let shift = (total(tx) * total(ty)).trailing_zeros();
        let (nw, nh) = ((w >> 1).max(1), (h >> 1).max(1));
        let mut data = vec![0u8; (nw * nh) as usize * ch];
        for y in 0..nh {
            for x in 0..nw {
                for k in 0..ch {
                    let mut sum = 0u16;
                    for j in 0..ty {
                        for i in 0..tx {
                            let (sx, sy) = ((2 * x) as usize + i, (2 * y) as usize + j);
                            sum += weight(i, tx) * weight(j, ty) * prev[(sy * w as usize + sx) * ch + k] as u16;
                        }
                    }
                    data[(y * nw + x) as usize * ch + k] = (sum >> shift) as u8;
                }
            }
        }
        levels.push(Level { w: nw, h: nh, data });
        (w, h) = (nw, nh);
    }
    levels
}

/// `SkMipmapAccessor` for linear mipmaps: the level above the wanted size, and the one below with its weight.
struct MipChoice {
    mips: Vec<Level>,
    upper: Option<usize>,
    lower: Option<(usize, f32)>,
    upper_inv: Matrix,
    lower_scale: (f32, f32),
}

impl MipChoice {
    fn new(src: Src, inv: &Matrix) -> Self {
        let none = MipChoice { mips: Vec::new(), upper: None, lower: None, upper_inv: *inv, lower_scale: (1.0, 1.0) };
        let level = Self::level(inv);
        if level <= 0.0 {
            return none;
        }
        let num = level.floor() as usize;
        let weight = level - num as f32;
        let mips = build_mips(src);
        let upper = if num > 0 {
            if num > mips.len() {
                return none;
            }
            Some(num - 1)
        } else {
            None
        };
        let lower = (weight > 0.0 && num < mips.len()).then_some((num, weight));
        let (uw, uh) = upper.map_or((src.w, src.h), |i| (mips[i].w, mips[i].h));
        let upper_inv = Matrix::concat(&Matrix::scale(uw as f32 / src.w as f32, uh as f32 / src.h as f32), inv);
        let lower_scale = lower.map_or((1.0, 1.0), |(i, _)| (mips[i].w as f32 / uw as f32, mips[i].h as f32 / uh as f32));
        MipChoice { mips, upper, lower, upper_inv, lower_scale }
    }

    /// `SkMipmap::ComputeLevel` from the inverse's scale: the -0.5 bias sharpens as the GPU does.
    fn level(inv: &Matrix) -> f32 {
        let v = &inv.values;
        if v[6] != 0.0 || v[7] != 0.0 || v[8] != 1.0 {
            return 0.0;
        }
        let (sx, sy) = ((v[0] * v[0] + v[3] * v[3]).sqrt(), (v[1] * v[1] + v[4] * v[4]).sqrt());
        if !sx.is_finite() || !sy.is_finite() || sx.abs() <= 1.0 / 4096.0 || sy.abs() <= 1.0 / 4096.0 {
            return 0.0;
        }
        let scale = (1.0 / sx).min(1.0 / sy);
        if scale >= 1.0 || scale <= 0.0 || !scale.is_finite() {
            return 0.0;
        }
        (-scale.log2() - 0.5).max(0.0)
    }

    fn sample(&self, base: Src, x: i32, y: i32) -> [f32; 4] {
        let (ux, uy) = map(&self.upper_inv, x as f32 + 0.5, y as f32 + 0.5);
        let upper = self.upper.map_or(base, |i| self.mips[i].src(base.ch));
        let top = bilinear(upper, ux, uy);
        let Some((i, weight)) = self.lower else { return top };
        let low = bilinear(self.mips[i].src(base.ch), ux * self.lower_scale.0, uy * self.lower_scale.1);
        [0, 1, 2, 3].map(|k| (low[k] - top[k]) * weight + top[k])
    }
}

// --- The legacy sampler and the stores ------------------------------------------------------------------------------

/// `legacy_shader_can_handle`: the inverse keeps device coordinates inside the fixed-point range.
fn legacy_handles(inv: &Matrix, w: i32, h: i32) -> bool {
    if w > 32767 || h > 32767 {
        return false;
    }
    let r = inv.map_rect(Rect::new(0.0, 0.0, 32767.0, 32767.0));
    let max = i32::MAX as f32 * 0.25;
    r.left >= -max && r.top >= -max && r.right <= max && r.bottom <= max
}

/// `SkBitmapProcState` with `Clamp_S32_opaque_D32_nofilter_DX_shaderproc`: each span's first pixel center mapped in
/// floats and moved up by 1/65536, then stepped in 32.32 fixed point; blended with `SkBlitRow`'s Source Over.
fn legacy_nearest(dst: &mut Dst, src: Src, inv: &Matrix, cov: &Coverage) {
    let mut m = *inv;
    if m.values[0] != 1.0 || m.values[4] != 1.0 {
        // A scale this close to 1 is treated as a move.
        if let Some(f) = m.try_invert() {
            let tol = 1.0 / 32768.0;
            if (f.values[0] - 1.0).abs() <= tol && (f.values[4] - 1.0).abs() <= tol {
                m = Matrix::translation(-f.values[2], -f.values[5]);
            }
        }
    }
    let v = m.values;
    let fractional = |x: f32| (x as f64 * 4294967296.0) as i64;
    const BIAS: i64 = 1 << 16;
    let dx = fractional(v[0]);
    let (maxx, maxy) = (src.w as i64 - 1, src.h as i64 - 1);
    for y in cov.y0..cov.y0 + cov.h {
        let mut fx = 0i64;
        let mut row = 0i32;
        let mut in_span = false;
        for x in cov.x0..cov.x0 + cov.w {
            let c = cov.get(x, y);
            if c == 0 {
                in_span = false;
                continue;
            }
            if !in_span {
                in_span = true;
                let (px, py) = ((x as f32 + 0.5) * v[0] + v[2], (y as f32 + 0.5) * v[4] + v[5]);
                fx = fractional(px).wrapping_sub(BIAS);
                row = ((fractional(py).wrapping_sub(BIAS)) >> 32).clamp(0, maxy) as i32;
            }
            let s = src.texel((fx >> 32).clamp(0, maxx) as i32, row);
            fx = fx.wrapping_add(dx);
            let i = (y as usize * dst.w as usize + x as usize) * 4;
            let d = [dst.data[i], dst.data[i + 1], dst.data[i + 2], dst.data[i + 3]];
            dst.data[i..i + 4].copy_from_slice(&skia::sprite_src_over(s, d, skia::SkBlend::SrcOver, c));
        }
    }
}

/// The 8-bit pipeline: coverage as `scale_1_float`, then Source Over with the exact division by 255.
fn store_lowp(dst: &mut Dst, i: usize, s: [u8; 4], cov: u8) {
    let mut s = s.map(|v| v as u32);
    if cov < 255 {
        let c = (cov as f32 * (1.0 / 255.0) * 255.0 + 0.5) as u32;
        s = s.map(|v| skia::div255(v * c));
    }
    let inv = 255 - s[3];
    let over = |s: u32, d: u8| (s + skia::div255_accurate(d as u32 * inv)).min(255) as u8;
    if dst.ch == 4 {
        for (d, &sv) in dst.data[i..i + 4].iter_mut().zip(&s) {
            *d = over(sv, *d);
        }
    } else {
        dst.data[i] = over(s[3], dst.data[i]);
    }
}

/// The float pipeline: coverage as `scale_1_float`, Source Over as `d * (1 - sa) + s`, stored rounded.
fn store_highp(dst: &mut Dst, i: usize, s: [f32; 4], cov: u8) {
    let mut s = s;
    if cov < 255 {
        let c = cov as f32 * (1.0 / 255.0);
        s = s.map(|v| v * c);
    }
    let inv = 1.0 - s[3];
    let unorm = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round_ties_even() as u8;
    if dst.ch == 4 {
        for (d, &sv) in dst.data[i..i + 4].iter_mut().zip(&s) {
            *d = unorm(from_byte(*d) * inv + sv);
        }
    } else {
        dst.data[i] = unorm(from_byte(dst.data[i]) * inv + s[3]);
    }
}

// --- Coverage -------------------------------------------------------------------------------------------------------

/// How much of each target pixel the drawn image rectangle covers, 255 being all of it.
struct Coverage {
    x0: i32,
    y0: i32,
    w: i32,
    h: i32,
    data: Vec<u8>,
}

impl Coverage {
    fn new(x0: i32, y0: i32, x1: i32, y1: i32) -> Option<Self> {
        (x1 > x0 && y1 > y0).then(|| Coverage { x0, y0, w: x1 - x0, h: y1 - y0, data: vec![0; ((x1 - x0) * (y1 - y0)) as usize] })
    }

    #[inline]
    fn get(&self, x: i32, y: i32) -> u8 {
        self.data[((y - self.y0) * self.w + (x - self.x0)) as usize]
    }

    fn set(&mut self, x: i32, y: i32, v: u8) {
        if x >= self.x0 && x < self.x0 + self.w && y >= self.y0 && y < self.y0 + self.h {
            self.data[((y - self.y0) * self.w + (x - self.x0)) as usize] = v;
        }
    }
}

/// Skia clips perspective geometry this far in front of the horizon (`kW0PlaneDistance`).
const W0_PLANE: f64 = 1.0 / 16384.0;

fn coverage(m: &Matrix, sw: i32, sh: i32, tw: i32, th: i32, aa: bool) -> Option<Coverage> {
    let v = &m.values;
    let persp = v[6] != 0.0 || v[7] != 0.0 || v[8] != 1.0;
    let stays_rect = !persp
        && ((v[1] == 0.0 && v[3] == 0.0 && v[0] != 0.0 && v[4] != 0.0) || (v[0] == 0.0 && v[4] == 0.0 && v[1] != 0.0 && v[3] != 0.0));
    if stays_rect {
        let pt = |x: f32, y: f32| (v[0] * x + v[1] * y + v[2], v[3] * x + v[4] * y + v[5]);
        let (a, b) = (pt(0.0, 0.0), pt(sw as f32, sh as f32));
        let r = Rect::new(a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1));
        return if aa { anti_fill_rect(r, tw, th) } else { fill_rect(r, tw, th) };
    }
    let (poly, bounds) = device_polygon(m, sw, sh);
    if poly.len() < 3 {
        return None;
    }
    if !aa {
        return edge_fill(&aliased_polygon(poly, bounds, tw, th), tw, th);
    }
    let poly = clip_to_target(&poly, tw, th);
    if poly.len() < 3 {
        return None;
    }
    // `ShouldUseAAA`: the analytic rasterizer for a path of four points once its bounds pass 28 pixels, the 4 x 4
    // supersampling one below that.
    let (bw, bh) = ((bounds[2] - bounds[0]) as f32, (bounds[3] - bounds[1]) as f32);
    if 4.0 < bw.max(bh) / 2.0 - 10.0 { area_fill(&poly, tw, th) } else { supersample_fill(&poly, bounds, tw, th) }
}

/// `SkScan::FillRect`: the rectangle's edges rounded half up.
fn fill_rect(r: Rect, tw: i32, th: i32) -> Option<Coverage> {
    let round = |x: f32| (x + 0.5).floor() as i32;
    let mut cov = Coverage::new(round(r.left).max(0), round(r.top).max(0), round(r.right).min(tw), round(r.bottom).min(th))?;
    cov.data.fill(255);
    Some(cov)
}

/// `SkScan::AntiFillRect` (`antifilldot8`): the rectangle clipped to the target, its edges in 24.8 fixed point, and
/// the partial edge pixels scaled with `SkAlphaMul`.
fn anti_fill_rect(r: Rect, tw: i32, th: i32) -> Option<Coverage> {
    let r = Rect::new(r.left.max(0.0), r.top.max(0.0), r.right.min(tw as f32), r.bottom.min(th as f32));
    if !(r.left < r.right && r.top < r.bottom) {
        return None;
    }
    let dot8 = |x: f32| (((x * 65536.0) as i32) + 0x80) >> 8;
    let (l, t, rr, b) = (dot8(r.left), dot8(r.top), dot8(r.right), dot8(r.bottom));
    if l >= rr || t >= b {
        return None;
    }
    let mut cov = Coverage::new(l >> 8, t >> 8, ((rr + 255) >> 8).min(tw), ((b + 255) >> 8).min(th))?;
    let alpha_mul = |a: i32, scale: i32| ((a * scale) >> 8) as u8;
    let row = |cov: &mut Coverage, y: i32, alpha: i32| {
        if (l >> 8) == ((rr - 1) >> 8) {
            cov.set(l >> 8, y, alpha_mul(alpha, rr - l));
            return;
        }
        let mut left = l >> 8;
        if l & 0xFF != 0 {
            cov.set(left, y, alpha_mul(alpha, 256 - (l & 0xFF)));
            left += 1;
        }
        let rite = rr >> 8;
        for x in left..rite {
            cov.set(x, y, alpha.min(255) as u8);
        }
        if rr & 0xFF != 0 {
            cov.set(rite, y, alpha_mul(alpha, rr & 0xFF));
        }
    };
    let mut top = t >> 8;
    if top == ((b - 1) >> 8) {
        row(&mut cov, top, b - t - 1);
        return Some(cov);
    }
    if t & 0xFF != 0 {
        row(&mut cov, top, 256 - (t & 0xFF));
        top += 1;
    }
    let bot = b >> 8;
    for y in top..bot {
        let mut left = l >> 8;
        if left == ((rr - 1) >> 8) {
            cov.set(left, y, (rr - l - 1) as u8);
            continue;
        }
        if l & 0xFF != 0 {
            cov.set(left, y, (256 - (l & 0xFF)) as u8);
            left += 1;
        }
        let rite = rr >> 8;
        for x in left..rite {
            cov.set(x, y, 255);
        }
        if rr & 0xFF != 0 {
            cov.set(rite, y, (rr & 0xFF) as u8);
        }
    }
    if b & 0xFF != 0 {
        row(&mut cov, bot, b & 0xFF);
    }
    Some(cov)
}

/// The image rectangle mapped to the target, clipped in front of the perspective horizon, and its bounds.
fn device_polygon(m: &Matrix, sw: i32, sh: i32) -> (Vec<(f64, f64)>, [f64; 4]) {
    let v = m.values.map(|x| x as f64);
    let (w, h) = (sw as f64, sh as f64);
    let corners = [(0.0, 0.0), (w, 0.0), (w, h), (0.0, h)];
    let persp = m.values[6] != 0.0 || m.values[7] != 0.0 || m.values[8] != 1.0;
    let poly: Vec<(f64, f64)> = if persp {
        let wv = |p: (f64, f64)| v[6] * p.0 + v[7] * p.1 + v[8];
        let mut front = Vec::new();
        for i in 0..4 {
            let (a, b) = (corners[i], corners[(i + 1) % 4]);
            let (wa, wb) = (wv(a), wv(b));
            if wa > W0_PLANE {
                front.push(a);
            }
            if (wa > W0_PLANE) != (wb > W0_PLANE) {
                let t = (W0_PLANE - wa) / (wb - wa);
                front.push((a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t));
            }
        }
        front
            .into_iter()
            .map(|p| {
                let mp = m.map_point(crate::geometry::Point::new(p.0 as f32, p.1 as f32));
                (mp.x as f64, mp.y as f64)
            })
            .collect()
    } else {
        let mv = &m.values;
        corners.iter().map(|&(x, y)| {
            let (x, y) = (x as f32, y as f32);
            ((mv[0] * x + mv[1] * y + mv[2]) as f64, (mv[3] * x + mv[4] * y + mv[5]) as f64)
        }).collect()
    };
    let bounds = poly.iter().fold([f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY], |b, p| {
        [b[0].min(p.0), b[1].min(p.1), b[2].max(p.0), b[3].max(p.1)]
    });
    (poly, bounds)
}

/// A polygon clipped to the target, as `SkEdgeClipper` clips a path that crosses it.
fn clip_to_target(poly: &[(f64, f64)], tw: i32, th: i32) -> Vec<(f64, f64)> {
    let mut out = poly.to_vec();
    for (axis, value, keep_above) in [(0, 0.0, true), (0, tw as f64, false), (1, 0.0, true), (1, th as f64, false)] {
        out = clip_axis(&out, axis, value, keep_above);
    }
    out
}

/// An aliased fill (`SkScan::FillPath`) clips the path's edges only when its bounds, rounded out by
/// `conservative_round_to_int`, leave the target; otherwise the walker just skips the rows outside it.
fn aliased_polygon(poly: Vec<(f64, f64)>, bounds: [f64; 4], tw: i32, th: i32) -> Vec<(f64, f64)> {
    const BIAS: f64 = 0.5 + 1.5 / 64.0;
    let (l, t) = (((bounds[0] as f32) as f64 - BIAS).ceil(), ((bounds[1] as f32) as f64 - BIAS).ceil());
    let (r, b) = (((bounds[2] as f32) as f64 + BIAS).floor(), ((bounds[3] as f32) as f64 + BIAS).floor());
    let contained = l >= 0.0 && t >= 0.0 && r <= tw as f64 && b <= th as f64;
    if contained { poly } else { clip_to_target(&poly, tw, th) }
}

/// One step of Sutherland-Hodgman: the part of a polygon on one side of an axis-aligned line.
fn clip_axis(poly: &[(f64, f64)], axis: usize, value: f64, keep_above: bool) -> Vec<(f64, f64)> {
    let coord = |p: (f64, f64)| if axis == 0 { p.0 } else { p.1 };
    let inside = |p: (f64, f64)| if keep_above { coord(p) >= value } else { coord(p) <= value };
    let mut out = Vec::with_capacity(poly.len() + 2);
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
        if inside(a) {
            out.push(a);
        }
        if inside(a) != inside(b) {
            let t = (value - coord(a)) / (coord(b) - coord(a));
            let p = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
            out.push(if axis == 0 { (value, p.1) } else { (p.0, value) });
        }
    }
    out
}

fn polygon_area(poly: &[(f64, f64)]) -> f64 {
    let mut sum = 0.0;
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
        sum += a.0 * b.1 - b.0 * a.1;
    }
    (sum * 0.5).abs()
}

/// Antialiased coverage of a convex polygon: the exact area inside each edge pixel, every pixel between the edges
/// fully covered.
fn area_fill(poly: &[(f64, f64)], tw: i32, th: i32) -> Option<Coverage> {
    let ymin = poly.iter().map(|p| p.1).fold(f64::INFINITY, f64::min).floor().max(0.0) as i32;
    let ymax = (poly.iter().map(|p| p.1).fold(f64::NEG_INFINITY, f64::max).ceil() as i32).min(th);
    let xmin = poly.iter().map(|p| p.0).fold(f64::INFINITY, f64::min).floor().max(0.0) as i32;
    let xmax = (poly.iter().map(|p| p.0).fold(f64::NEG_INFINITY, f64::max).ceil() as i32).min(tw);
    let mut cov = Coverage::new(xmin, ymin, xmax, ymax)?;
    let mut edge = vec![false; cov.w as usize];
    for y in ymin..ymax {
        let strip = clip_axis(&clip_axis(poly, 1, y as f64, true), 1, (y + 1) as f64, false);
        if strip.len() < 3 {
            continue;
        }
        edge.fill(false);
        let mut lo = f64::INFINITY;
        let mut hi = f64::NEG_INFINITY;
        for i in 0..strip.len() {
            let (a, b) = (strip[i], strip[(i + 1) % strip.len()]);
            lo = lo.min(a.0);
            hi = hi.max(a.0);
            if a.1 == b.1 {
                continue;
            }
            let (x0, x1) = ((a.0.min(b.0).floor() as i32).max(xmin), (a.0.max(b.0).floor() as i32).min(xmax - 1));
            for x in x0..=x1 {
                edge[(x - xmin) as usize] = true;
            }
        }
        let (x0, x1) = ((lo.floor() as i32).max(xmin), (hi.ceil() as i32).min(xmax));
        for x in x0..x1 {
            let alpha = if edge[(x - xmin) as usize] {
                let px = clip_axis(&clip_axis(&strip, 0, x as f64, true), 0, (x + 1) as f64, false);
                if px.len() < 3 { 0 } else { (polygon_area(&px) * 255.0 + 0.5).min(255.0) as u8 }
            } else {
                255
            };
            cov.set(x, y, alpha);
        }
    }
    Some(cov)
}

/// Skia's edge walker (`SkEdge::setLine`, `walk_convex_edges`) over scanlines `shift` bits finer than pixels:
/// vertices truncated to 26.6 fixed point, scanlines whose center is inside an edge's rounded span, x stepped in
/// 16.16 and rounded half up. Calls `span(y, left, right)` for each run, in the finer units.
fn walk_spans(poly: &[(f64, f64)], shift: i32, width: i32, height: i32, mut span: impl FnMut(i32, i32, i32)) {
    struct Edge {
        x: i32,
        dx: i32,
        first: i32,
        last: i32,
    }
    let scale = (1 << (shift + 6)) as f32;
    let mut edges = Vec::new();
    for i in 0..poly.len() {
        let (p0, p1) = (poly[i], poly[(i + 1) % poly.len()]);
        let fdot6 = |v: f64| (v as f32 * scale) as i32;
        let (mut x0, mut y0, mut x1, mut y1) = (fdot6(p0.0), fdot6(p0.1), fdot6(p1.0), fdot6(p1.1));
        if y0 > y1 {
            std::mem::swap(&mut x0, &mut x1);
            std::mem::swap(&mut y0, &mut y1);
        }
        let (top, bot) = ((y0 + 32) >> 6, (y1 + 32) >> 6);
        if top == bot {
            continue;
        }
        let slope = (((x1 - x0) as i64) << 16) / (y1 - y0) as i64;
        let dy = (top << 6) + 32 - y0;
        let x = (x0 + ((slope * dy as i64) >> 16) as i32) << 10;
        edges.push(Edge { x, dx: slope as i32, first: top, last: bot - 1 });
    }
    let (Some(first), Some(last)) = (edges.iter().map(|e| e.first).min(), edges.iter().map(|e| e.last).max()) else { return };
    let mut xs = Vec::new();
    for y in first.max(0)..(last + 1).min(height) {
        xs.clear();
        xs.extend(edges.iter().filter(|e| e.first <= y && y <= e.last).map(|e| e.x.wrapping_add(e.dx.wrapping_mul(y - e.first))));
        xs.sort_unstable();
        for pair in xs.chunks_exact(2) {
            let (l, r) = (((pair[0] + 0x8000) >> 16).max(0), ((pair[1] + 0x8000) >> 16).min(width));
            if l < r {
                span(y, l, r);
            }
        }
    }
}

/// Aliased coverage: the edge walker at pixel resolution.
fn edge_fill(poly: &[(f64, f64)], tw: i32, th: i32) -> Option<Coverage> {
    let mut cov = Coverage::new(0, 0, tw, th)?;
    walk_spans(poly, 0, tw, th, |y, l, r| {
        for x in l..r {
            cov.set(x, y, 255);
        }
    });
    Some(cov)
}

/// Antialiased coverage from Skia's supersampling rasterizer (`SkScan_SAAPath`): the edge walker on a grid four
/// times finer, each sub-scanline adding 16 a sub-pixel to its pixel (64, or 63 on the last sub-scanline, for whole
/// pixels). Paths whose bounds fit 32 pixels wide and 1024 bytes go through `MaskSuperBlitter`, the rest through the
/// run-length `SuperBlitter`, which round a span starting on a pixel edge differently.
fn supersample_fill(poly: &[(f64, f64)], bounds: [f64; 4], tw: i32, th: i32) -> Option<Coverage> {
    const SHIFT: i32 = 2;
    const SCALE: i32 = 1 << SHIFT;
    const MASK: i32 = SCALE - 1;
    let ir = [bounds[0].floor() as i32, bounds[1].floor() as i32, bounds[2].ceil() as i32, bounds[3].ceil() as i32];
    let (iw, ih) = (ir[2] - ir[0], ir[3] - ir[1]);
    let use_mask = iw <= 32 && ((iw + 3) & !3) as i64 * ih as i64 <= 1024;
    let mut cov = Coverage::new(0, 0, tw, th)?;
    let saturated = |v: u8, add: i32| {
        let t = v as i32 + add;
        (t - (t >> 8)) as u8
    };
    walk_spans(poly, SHIFT, tw << SHIFT, th << SHIFT, |y, start, stop| {
        let iy = y >> SHIFT;
        let max_value = (1 << (8 - SHIFT)) - (((y & MASK) + 1) >> SHIFT);
        let mut fb = start & MASK;
        let fe = stop & MASK;
        let mut n = (stop >> SHIFT) - (start >> SHIFT) - 1;
        let x0 = start >> SHIFT;
        let partial = |aa: i32| aa << (8 - 2 * SHIFT);
        if n < 0 {
            let v = cov.get(x0, iy);
            cov.set(x0, iy, saturated(v, partial(fe - fb)));
            return;
        }
        let mut x = x0;
        if use_mask || fb != 0 {
            fb = SCALE - fb;
            let v = cov.get(x, iy);
            cov.set(x, iy, saturated(v, partial(fb)));
            x += 1;
        } else {
            n += 1;
        }
        for _ in 0..n {
            let v = cov.get(x, iy);
            cov.set(x, iy, if use_mask { (v as i32 + max_value) as u8 } else { saturated(v, max_value) });
            x += 1;
        }
        if fe != 0 && x < tw {
            let v = cov.get(x, iy);
            cov.set(x, iy, if use_mask { saturated(v, partial(fe)) } else { (v as i32 + partial(fe)).min(255) as u8 });
        }
    });
    Some(cov)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mipmap_levels_halve_down_to_one_pixel() {
        let data = vec![255u8; 5 * 3];
        let levels = build_mips(Src { w: 5, h: 3, ch: 1, data: &data });
        assert_eq!(levels.iter().map(|l| (l.w, l.h)).collect::<Vec<_>>(), vec![(2, 1), (1, 1)]);
        assert!(levels.iter().all(|l| l.data.iter().all(|&v| v == 255)));
    }

    #[test]
    fn whole_pixel_moves_are_sprites() {
        assert_eq!(sprite_offset(&Matrix::translation(3.0, -2.0), 4, 4, Sampling::CATMULL_ROM, true), Some((3, -2)));
        assert_eq!(sprite_offset(&Matrix::translation(3.4, 0.0), 4, 4, Sampling::Nearest, false), Some((3, 0)));
        assert_eq!(sprite_offset(&Matrix::translation(3.4, 0.0), 4, 4, Sampling::Nearest, true), None);
        assert_eq!(sprite_offset(&Matrix::translation(3.0, 0.0), 4, 4, Sampling::MITCHELL, false), None);
    }
}
