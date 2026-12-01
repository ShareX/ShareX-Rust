//! Text drawn as Skia's CPU text drawing draws a `DrawText` run (`SkGlyphRunListPainterCPU::drawForBitmapDevice`,
//! Skia m119 as SkiaSharp 3.119 builds it).
//!
//! - Text whose matrix maps an axis longer than 256 px, or drawn through a perspective transform, is drawn from its
//!   outlines (`SkStrikeSpec::ShouldDrawAsPath`); fake bold then grows each glyph by a 32nd of the size, as the 64 px
//!   path strike does.
//! - Otherwise each glyph is a mask from a strike (`SkStrikeSpec::MakeMask`). Where the system scaler context draws
//!   masks (`crate::sys::strike`: DirectWrite on Windows), it gives the mask; fake bold glyphs, and glyphs it gives no
//!   mask for, are made from the outline instead (`SkScalerContext::GenerateImageFromPath`), stroked and filled into a
//!   mask. Positions are rounded to quarter pixels along the baseline and to whole pixels across it (`baselineSnap`),
//!   or to whole pixels for aliased text. Grey masks go through the mask pre-blend (`SkMaskGamma`: contrast 0.5, sRGB,
//!   by the text colour's luminance), and are blitted as the legacy ARGB32 blitters blit them.
//! - Where there is no system scaler context (Linux and macOS for now, and faces the system font manager didn't give),
//!   the glyph outlines are filled directly.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use cosmic_text::ttf_parser::{Face, GlyphId, OutlineBuilder};
use tiny_skia::{FillRule, PathBuilder, Pixmap, Transform};

use crate::color::Color;
use crate::font::{Font, embolden};
use crate::geometry::{Matrix, Point};
use crate::sys::{self, GlyphFace, GlyphImage, OutlineVerb, StrikeSpec, SystemMetrics, SystemStrike};

/// Draws a run of `text` with its baseline origin at `origin` (in the matrix's source space), as `canvas.DrawText`
/// draws it; with `tracking`, a character at a time as C#'s `DrawRun` draws it, each `tracking` after the last.
pub(crate) fn draw_run(target: &mut Pixmap, font: &Font, text: &str, origin: Point, tracking: Option<f32>, color: Color, ctm: &Matrix) {
    if ctm.has_perspective() || should_draw_as_path(font, ctm) {
        if let Some(paths) = path_strike(font)
            && draw_run_from_paths(target, font, &paths, text, origin, tracking, color, ctm)
        {
            return;
        }
        let fill = fill_paint(font, color);
        font.for_each_glyph_path(text, origin, font.path_embolden_width(), tracking, |path| crate::text::fill_through(target, &path, &fill, ctm));
        return;
    }
    let Some(strike) = font.glyphs.and_then(|face| Strike::find(face, font, ctm)) else {
        let fill = fill_paint(font, color);
        font.for_each_glyph_path(text, origin, font.embolden_width(), tracking, |path| crate::text::fill_through(target, &path, &fill, ctm));
        return;
    };
    let table = preblend(color);
    font.with_face(|face| {
        for (glyph, draw_origin, pos) in font.glyph_run(face, text, origin, tracking) {
            let (glyph_origin, sub) = strike.place(ctm, draw_origin, pos);
            let Some(image) = strike.image(face, glyph, sub) else { continue };
            let (x, y) = (glyph_origin.0 + image.left, glyph_origin.1 + image.top);
            if image.bw {
                blit_bw(target, x, y, &image, color);
            } else {
                blit_a8(target, x, y, &image, color, table);
            }
        }
    });
}

/// The path drawing of `drawForBitmapDevice` (#1025): each glyph's 64 px path, the canvas concatenating
/// `scaleTranslate(size / 64, drawOrigin + pos)`, then `drawPath` with the text colour, anti-aliased unless the font
/// is aliased (`hasSomeAntiAliasing`). `false`, with nothing drawn, where Skia would clip a glyph at the perspective's
/// horizon or the target is too large for the canvas: the caller fills the outlines as before.
#[allow(clippy::too_many_arguments)]
fn draw_run_from_paths(target: &mut Pixmap, font: &Font, paths: &PathStrike, text: &str, origin: Point, tracking: Option<f32>, color: Color, ctm: &Matrix) -> bool {
    use crate::glyph_paths::{DevicePath, PathCanvas, m44_concat, transform};
    let frame = font.embolden.then_some(font.path_embolden_width() / paths.scale);
    let mut glyphs = Vec::new();
    let mut whole = true;
    font.with_face(|face| {
        for (glyph, draw_origin, pos) in font.glyph_run(face, text, origin, tracking) {
            let (x, y) = (draw_origin.x + pos.x, draw_origin.y + pos.y);
            if !x.is_finite() || !y.is_finite() {
                continue;
            }
            let Some((path, rule)) = paths.glyph_path_and_rule(glyph.0, frame) else { continue };
            let m = m44_concat(ctm, &Matrix::new([paths.scale, 0.0, x, 0.0, paths.scale, y, 0.0, 0.0, 1.0]));
            match transform(&path, &m) {
                DevicePath::Path(p) => glyphs.push((p, rule)),
                DevicePath::Hidden => {}
                DevicePath::Clipped => whole = false,
            }
        }
    });
    if !whole {
        return false;
    }
    let Some(mut canvas) = PathCanvas::new(target) else { return false };
    for (path, rule) in &glyphs {
        canvas.fill(path, *rule, color, !font.aliased);
    }
    true
}

fn fill_paint(font: &Font, color: Color) -> tiny_skia::Paint<'static> {
    let mut fill = crate::shape::paint(color);
    fill.anti_alias = !font.aliased;
    fill
}

/// `SkStrikeSpec::ShouldDrawAsPath`: whether the text matrix (size, fake italic skew, then the device matrix) maps
/// either axis longer than 256 px.
fn should_draw_as_path(font: &Font, ctm: &Matrix) -> bool {
    let m = Matrix::concat(ctm, &text_matrix(font)).values;
    let limit = 256f32 * 256.0;
    m[0] * m[0] + m[3] * m[3] > limit || m[1] * m[1] + m[4] * m[4] > limit
}

/// `SkFontPriv::MakeTextMatrix`: the size, then the fake italic skew (`postSkew`).
fn text_matrix(font: &Font) -> Matrix {
    text_matrix_of(font.size, font.skew_x)
}

fn text_matrix_of(size: f32, skew_x: f32) -> Matrix {
    let m = Matrix::scale(size, size);
    if skew_x != 0.0 { Matrix::concat(&Matrix::new([1.0, skew_x, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]), &m) } else { m }
}

/// `sk_relax`: a matrix value with ten fractional bits, as the strike key keeps the device matrix.
fn relax(x: f32) -> f32 {
    (x * 1024.0 + 0.5).floor() / 1024.0
}

/// A glyph's mask before the pre-blend: coverage a byte a pixel, with its bounds relative to the glyph's whole-pixel
/// origin. BW masks hold 0 and 255.
struct GlyphMask {
    left: i32,
    top: i32,
    width: u32,
    height: u32,
    bw: bool,
    coverage: Vec<u8>,
}

/// How a strike rounds glyph positions (`SkGlyphPositionRoundingSpec`).
#[derive(Clone, Copy)]
struct Rounding {
    half: (f32, f32),
    sub_x: bool,
    sub_y: bool,
}

/// A strike as `SkScalerContext` sees it, and the cached system strike that draws its masks.
struct Strike {
    cached: Arc<CachedStrike>,
    /// The device matrix's linear part, relaxed (`fPost2x2`: scale x, skew x, skew y, scale y).
    post: [f32; 4],
    /// `fSkXform`: the total matrix with the size taken out (scale x, skew y, skew x, scale y).
    xform: [f32; 4],
    rounding: Rounding,
    /// The fake bold stroke width (`fFrameWidth`), when the font is emboldened.
    frame: Option<f32>,
    aliased: bool,
}

/// A system strike and what it gave so far: glyph masks (before the pre-blend, which the blit applies for the text
/// colour), advances and the font metrics, as Skia's strike cache keeps them.
struct CachedStrike {
    system: SystemStrike,
    glyphs: Mutex<HashMap<GlyphKey, Option<Arc<GlyphMask>>>>,
    advances: Mutex<HashMap<u16, f32>>,
    metrics: OnceLock<Option<SystemMetrics>>,
    outlines: Mutex<HashMap<u16, Option<Arc<Outline>>>>,
}

/// A glyph outline from the system scaler context, and whether it fills even-odd.
type Outline = (Vec<OutlineVerb>, bool);

impl CachedStrike {
    /// A glyph's outline at the render size (`generatePath` before `fSkXform`), cached.
    fn outline(&self, glyph: u16) -> Option<Arc<Outline>> {
        if let Some(found) = self.outlines.lock().unwrap().get(&glyph) {
            return found.clone();
        }
        let made = self.system.outline(glyph).map(Arc::new);
        let mut outlines = self.outlines.lock().unwrap();
        if outlines.len() >= MAX_GLYPHS_PER_STRIKE {
            outlines.clear();
        }
        outlines.insert(glyph, made.clone());
        made
    }
}

/// A system outline through `fSkXform`, moved by an offset (`path->transform(fSkXform)`, then `path.offset`).
fn outline_path(outline: &Outline, m: [f32; 4], offset: (f32, f32)) -> Option<tiny_skia::Path> {
    let identity = m == [1.0, 0.0, 0.0, 1.0];
    let p = |x: f32, y: f32| {
        let (x, y) = if identity { (x, y) } else { (x * m[0] + y * m[2], x * m[1] + y * m[3]) };
        (x + offset.0, y + offset.1)
    };
    let mut pb = PathBuilder::new();
    for verb in &outline.0 {
        match *verb {
            OutlineVerb::Move(x, y) => {
                let (x, y) = p(x, y);
                pb.move_to(x, y);
            }
            OutlineVerb::Line(x, y) => {
                let (x, y) = p(x, y);
                pb.line_to(x, y);
            }
            OutlineVerb::Quad(x1, y1, x, y) => {
                let ((x1, y1), (x, y)) = (p(x1, y1), p(x, y));
                pb.quad_to(x1, y1, x, y);
            }
            OutlineVerb::Cubic(x1, y1, x2, y2, x, y) => {
                let ((x1, y1), (x2, y2), (x, y)) = (p(x1, y1), p(x2, y2), p(x, y));
                pb.cubic_to(x1, y1, x2, y2, x, y);
            }
            OutlineVerb::Close => pb.close(),
        }
    }
    pb.finish()
}

/// A character's glyph as the system font manager maps it (`SkTypeface::unicharsToGlyphs`), cached; `None` where the
/// core reads the font's `cmap` itself.
pub(crate) fn glyph_index(face: GlyphFace, c: char) -> Option<u16> {
    type Glyphs = Mutex<HashMap<(GlyphFace, char), Option<u16>>>;
    static GLYPHS: OnceLock<Glyphs> = OnceLock::new();
    let cache = GLYPHS.get_or_init(Default::default);
    if let Some(&found) = cache.lock().unwrap().get(&(face, c)) {
        return found;
    }
    let found = sys::glyph_index(face, c);
    let mut cache = cache.lock().unwrap();
    if cache.len() >= MAX_GLYPHS_PER_STRIKE * 4 {
        cache.clear();
    }
    cache.insert((face, c), found);
    found
}

/// The strike Skia builds glyph paths with (`SkFont::getPaths`, and the path drawing in `drawForBitmapDevice`): the
/// font at 64 px (`setupForAsPaths`) with its fake italic skew, whose glyph paths are scaled back to the font's size.
pub(crate) struct PathStrike {
    cached: Arc<CachedStrike>,
    xform: [f32; 4],
    /// `textSize / kCanonicalTextSizeForPaths`.
    pub(crate) scale: f32,
}

/// The path strike of a font that has a system face; `None` without one.
pub(crate) fn path_strike(font: &Font) -> Option<PathStrike> {
    let face = font.glyphs?;
    let (real_size, xform) = compute_matrices(&text_matrix_of(64.0, font.skew_x).values)?;
    Some(PathStrike { cached: cached_strike(face, real_size, xform, font.aliased)?, xform, scale: font.size / 64.0 })
}

impl PathStrike {
    /// [`Self::glyph_path`] with the rule Skia fills it with: the outline's own (DirectWrite's fill mode), winding once
    /// fake bold has stroked it.
    pub(crate) fn glyph_path_and_rule(&self, glyph: u16, frame: Option<f32>) -> Option<(tiny_skia::Path, FillRule)> {
        let outline = self.cached.outline(glyph)?;
        let path = outline_path(&outline, self.xform, (0.0, 0.0))?;
        Some(match frame {
            Some(width) => (embolden(&path, width), FillRule::Winding),
            None => (path, if outline.1 { FillRule::EvenOdd } else { FillRule::Winding }),
        })
    }

    /// A glyph's path at 64 px, its origin at (0, 0): the system's outline through `fSkXform`, and with `frame` (the
    /// fake bold width at 64 px) stroked and filled as `internalGetPath` does. `None` for an empty glyph or one the
    /// system gives no outline for.
    pub(crate) fn glyph_path(&self, glyph: u16, frame: Option<f32>) -> Option<tiny_skia::Path> {
        let outline = self.cached.outline(glyph)?;
        let path = outline_path(&outline, self.xform, (0.0, 0.0))?;
        Some(match frame {
            Some(width) => embolden(&path, width),
            None => path,
        })
    }
}

/// The cached strike for a face and rec, made when it isn't cached.
fn cached_strike(face: GlyphFace, real_size: f32, xform: [f32; 4], aliased: bool) -> Option<Arc<CachedStrike>> {
    let key = (face, real_size.to_bits(), xform.map(f32::to_bits), aliased);
    let mut cache = strikes().lock().unwrap();
    if let Some(found) = cache.get(&key) {
        return Some(found.clone());
    }
    let spec = StrikeSpec { real_size, xform, aliased };
    let made = Arc::new(CachedStrike {
        system: sys::strike(face, &spec)?,
        glyphs: Mutex::new(HashMap::new()),
        advances: Mutex::new(HashMap::new()),
        metrics: OnceLock::new(),
        outlines: Mutex::new(HashMap::new()),
    });
    if cache.len() >= MAX_STRIKES {
        cache.clear();
    }
    cache.insert(key, made.clone());
    Some(made)
}

/// The strike Skia measures a font with (`SkStrikeSpec::MakeCanonicalized`, which `MeasureText`, the metrics and
/// `getPos` use, so text blobs too): the font with no device matrix, at 64 px when its text matrix is longer than
/// 256 px (`setupForAsPaths`), with the scale back to the font's size.
pub(crate) struct MeasureStrike {
    cached: Arc<CachedStrike>,
    /// `strikeToSourceScale`.
    pub(crate) scale: f32,
}

/// The measuring strike of a font that has a system face; `None` without one.
pub(crate) fn measure_strike(font: &Font) -> Option<MeasureStrike> {
    let face = font.glyphs?;
    let (size, scale) = if should_draw_as_path(font, &Matrix::IDENTITY) { (64.0, font.size / 64.0) } else { (font.size, 1.0) };
    let (real_size, xform) = compute_matrices(&text_matrix_of(size, font.skew_x).values)?;
    Some(MeasureStrike { cached: cached_strike(face, real_size, xform, font.aliased)?, scale })
}

impl MeasureStrike {
    /// The font metrics, scaled to the font's size (`ScaleFontMetrics`).
    pub(crate) fn metrics(&self) -> Option<SystemMetrics> {
        let m = (*self.cached.metrics.get_or_init(|| self.cached.system.metrics()))?;
        Some(if self.scale != 1.0 { SystemMetrics { ascent: m.ascent * self.scale, descent: m.descent * self.scale, leading: m.leading * self.scale } } else { m })
    }

    /// A glyph's advance in the strike, unscaled; 0 for a glyph the font doesn't have.
    pub(crate) fn advance(&self, glyph: u16) -> f32 {
        if let Some(&found) = self.cached.advances.lock().unwrap().get(&glyph) {
            return found;
        }
        let advance = self.cached.system.advance(glyph).unwrap_or(0.0);
        let mut advances = self.cached.advances.lock().unwrap();
        if advances.len() >= MAX_GLYPHS_PER_STRIKE {
            advances.clear();
        }
        advances.insert(glyph, advance);
        advance
    }
}

/// A glyph, its subpixel steps, and with fake bold the frame width and the device matrix it is stroked under.
type GlyphKey = (u16, u8, u8, Option<(u32, [u32; 4])>);

/// Strikes by face, size, matrix and whether they are aliased.
type StrikeKey = (GlyphFace, u32, [u32; 4], bool);

fn strikes() -> &'static Mutex<HashMap<StrikeKey, Arc<CachedStrike>>> {
    static STRIKES: OnceLock<Mutex<HashMap<StrikeKey, Arc<CachedStrike>>>> = OnceLock::new();
    STRIKES.get_or_init(Default::default)
}

/// Bounds on the caches, which are cleared when they fill up.
const MAX_STRIKES: usize = 64;
const MAX_GLYPHS_PER_STRIKE: usize = 4096;

impl Strike {
    /// The strike `SkStrikeSpec::MakeMask` makes for the font and device matrix, with `computeMatrices(kVertical)`;
    /// `None` without a system scaler context, or when the matrix is degenerate (nothing is drawn then either way).
    fn find(face: GlyphFace, font: &Font, ctm: &Matrix) -> Option<Strike> {
        let v = &ctm.values;
        let post = [relax(v[0]), relax(v[1]), relax(v[3]), relax(v[4])];
        let device = Matrix::new([post[0], post[1], 0.0, post[2], post[3], 0.0, 0.0, 0.0, 1.0]);
        let a = Matrix::concat(&device, &text_matrix(font)).values;
        let (real_size, xform) = compute_matrices(&a)?;
        let cached = cached_strike(face, real_size, xform, font.aliased)?;
        // `computeAxisAlignmentForHText`, with `baselineSnap` on (SkFont's default): a baseline the device keeps
        // horizontal positions in subpixels along x, one it turns vertical along y, any other along both.
        const ROUND: f32 = 1.0 / 8.0;
        let rounding = if font.aliased {
            Rounding { half: (0.5, 0.5), sub_x: false, sub_y: false }
        } else if post[2] == 0.0 {
            Rounding { half: (ROUND, 0.5), sub_x: true, sub_y: false }
        } else if post[0] == 0.0 {
            Rounding { half: (0.5, ROUND), sub_x: false, sub_y: true }
        } else {
            Rounding { half: (ROUND, ROUND), sub_x: true, sub_y: true }
        };
        Some(Strike { cached, post, xform, rounding, frame: font.embolden.then(|| font.embolden_width()), aliased: font.aliased })
    }

    /// Where a glyph at `pos` in a run drawn at `draw_origin` lands (`prepare_for_direct_mask_drawing`): the device
    /// position with half the sample step added, floored to a whole pixel, and the quarter-pixel step below it on each
    /// axis the strike positions in subpixels.
    fn place(&self, ctm: &Matrix, draw_origin: Point, pos: Point) -> ((i32, i32), (u8, u8)) {
        let v = &ctm.values;
        let mut m = [v[0], v[1], v[2], v[3], v[4], v[5]];
        let translate_only = m[0] == 1.0 && m[1] == 0.0 && m[3] == 0.0 && m[4] == 1.0;
        // `preTranslate(drawOrigin)`, then `postTranslate(halfAxisSampleFreq)`.
        if translate_only {
            m[2] += draw_origin.x;
            m[5] += draw_origin.y;
        } else {
            m[2] += m[0] * draw_origin.x + m[1] * draw_origin.y;
            m[5] += m[3] * draw_origin.x + m[4] * draw_origin.y;
        }
        m[2] += self.rounding.half.0;
        m[5] += self.rounding.half.1;
        let (x, y) = if translate_only {
            (pos.x + m[2], pos.y + m[5])
        } else if m[1] == 0.0 && m[3] == 0.0 {
            (pos.x * m[0] + m[2], pos.y * m[4] + m[5])
        } else {
            (pos.x * m[0] + pos.y * m[1] + m[2], pos.x * m[3] + pos.y * m[4] + m[5])
        };
        // `SkPackedGlyphID::PackIDSkPoint`.
        let field = |v: f32| ((((v - v.floor()) + 1.0) * 4.0) as i32 & 3) as u8;
        let sub = (if self.rounding.sub_x { field(x) } else { 0 }, if self.rounding.sub_y { field(y) } else { 0 });
        ((x.floor() as i32, y.floor() as i32), sub)
    }

    /// A glyph's mask at a subpixel step, from the strike's cache or made now: from the outline with fake bold
    /// (Skia's frame width makes the scaler context draw from paths), otherwise the system scaler context's.
    fn image(&self, face: &Face, glyph: GlyphId, sub: (u8, u8)) -> Option<Arc<GlyphMask>> {
        let key = (glyph.0, sub.0, sub.1, self.frame.map(|w| (w.to_bits(), self.post.map(f32::to_bits))));
        if let Some(found) = self.cached.glyphs.lock().unwrap().get(&key) {
            return found.clone();
        }
        let (sx, sy) = (sub.0 as f32 / 4.0, sub.1 as f32 / 4.0);
        let made = if self.frame.is_some() {
            self.outline_mask(face, glyph, (sx, sy))
        } else {
            match self.cached.system.image(glyph.0, sx, sy) {
                GlyphImage::Mask { left, top, width, height, bw, coverage } => Some(GlyphMask { left, top, width, height, bw, coverage }),
                GlyphImage::Outline | GlyphImage::Color => self.outline_mask(face, glyph, (sx, sy)),
                GlyphImage::Empty => None,
            }
        };
        let made = made.map(Arc::new);
        let mut glyphs = self.cached.glyphs.lock().unwrap();
        if glyphs.len() >= MAX_GLYPHS_PER_STRIKE {
            glyphs.clear();
        }
        glyphs.insert(key, made.clone());
        made
    }

    /// `internalGetPath` and `GenerateImageFromPath`: the outline at the render size (the system scaler context's,
    /// or the font's own where it gives none) through `fSkXform`, moved by the subpixel step; with fake bold, stroked
    /// and filled by the frame width in the space before the device matrix; then filled into a mask over its
    /// rounded-out bounds, anti-aliased unless the text is aliased.
    fn outline_mask(&self, face: &Face, glyph: GlyphId, sub: (f32, f32)) -> Option<GlyphMask> {
        let mut rule = FillRule::Winding;
        let mut path = match self.cached.outline(glyph.0) {
            Some(outline) => {
                if outline.1 {
                    rule = FillRule::EvenOdd;
                }
                outline_path(&outline, self.xform, sub)?
            }
            None => {
                let mut pb = PathBuilder::new();
                let size = self.cached.system.render_size();
                let mut sink = XformSink { pb: &mut pb, scale: size / face.units_per_em() as f32, m: self.xform, dx: sub.0, dy: sub.1 };
                face.outline_glyph(glyph, &mut sink);
                pb.finish()?
            }
        };
        if let Some(width) = self.frame {
            // The stroke-and-fill outline winds as one shape (`SkStroke` makes a winding path).
            rule = FillRule::Winding;
            let p = self.post;
            let device = Matrix::new([p[0], p[1], 0.0, p[2], p[3], 0.0, 0.0, 0.0, 1.0]);
            path = if device.is_identity() {
                embolden(&path, width)
            } else {
                let local = path.transform(device.try_invert()?.to_transform()?)?;
                embolden(&local, width).transform(device.to_transform()?)?
            };
        }
        let b = path.bounds();
        let (left, top, right, bottom) = (b.left().floor() as i32, b.top().floor() as i32, b.right().ceil() as i32, b.bottom().ceil() as i32);
        if right <= left || bottom <= top {
            return None;
        }
        let (width, height) = ((right - left) as u32, (bottom - top) as u32);
        // Drawn into the mask with Skia's own scan converters (`sharex_render::scan`), as `SkDraw::drawPath` does.
        let moved = path.transform(Transform::from_translate(-left as f32, -top as f32))?;
        let mut coverage = sharex_render::scan::fill_path_mask(Some(&moved), rule, false, !self.aliased, width, height);
        if self.aliased {
            // `packA8ToA1` keeps each value's top bit.
            coverage.iter_mut().for_each(|a| *a = if *a >> 7 != 0 { 255 } else { 0 });
        }
        Some(GlyphMask { left, top, width, height, bw: self.aliased, coverage })
    }
}

/// `SkScalerContextRec::computeMatrices` with `kVertical`: the vertical scale (the size on the device) and the matrix
/// with it taken out (`sA`, as `DWRITE_MATRIX` holds it: scale x, skew y, skew x, scale y). `None` when the matrix is
/// degenerate.
fn compute_matrices(a: &[f32; 9]) -> Option<(f32, [f32; 4])> {
    let (sx, kx, ky, sy) = (a[0], a[1], a[3], a[4]);
    let skewed_or_flipped = kx != 0.0 || ky != 0.0 || sx < 0.0 || sy < 0.0;
    // GA: A with the rotation that takes the baseline back to the x axis removed (`SkComputeGivensRotation`).
    let (ga_sx, ga_sy) = if skewed_or_flipped {
        let (ha, hb) = (sx, ky);
        let (s, c);
        if hb == 0.0 {
            c = 1f32.copysign(ha);
            s = 0.0;
        } else if ha == 0.0 {
            c = 0.0;
            s = -(1f32.copysign(hb));
        } else if hb.abs() > ha.abs() {
            let t = ha / hb;
            let u = (1.0 + t * t).sqrt().copysign(hb);
            s = -1.0 / u;
            c = -s * t;
        } else {
            let t = hb / ha;
            let u = (1.0 + t * t).sqrt().copysign(ha);
            c = 1.0 / u;
            s = -c * t;
        }
        let g = Matrix::new([c, -s, 0.0, s, c, 0.0, 0.0, 0.0, 1.0]);
        let ga = Matrix::concat(&g, &Matrix::new(*a)).values;
        (ga[0], ga[4])
    } else {
        (sx, sy)
    };
    const NEARLY_ZERO: f32 = 1.0 / 4096.0;
    if ga_sx.abs() <= NEARLY_ZERO || ga_sy.abs() <= NEARLY_ZERO || !a.iter().all(|v| v.is_finite()) {
        return None;
    }
    let scale = ga_sy.abs();
    let xform = if !skewed_or_flipped && sx == sy {
        [1.0, 0.0, 0.0, 1.0]
    } else if !skewed_or_flipped {
        [sx / scale, 0.0, 0.0, 1.0]
    } else {
        let inv = 1.0 / scale;
        [sx * inv, ky * inv, kx * inv, sy * inv]
    };
    Some((scale, xform))
}

/// Glyph outline points (font units, y up) to device pixels: scaled to the render size with y down, through
/// `fSkXform`, then moved by the subpixel step, as DirectWrite's `GetGlyphRunOutline`, `path->transform(fSkXform)`
/// and `path.offset` build it.
struct XformSink<'a> {
    pb: &'a mut PathBuilder,
    scale: f32,
    m: [f32; 4],
    dx: f32,
    dy: f32,
}

impl XformSink<'_> {
    fn p(&self, x: f32, y: f32) -> (f32, f32) {
        let (px, py) = (x * self.scale, -y * self.scale);
        let m = &self.m;
        (m[0] * px + m[2] * py + self.dx, m[1] * px + m[3] * py + self.dy)
    }
}

impl OutlineBuilder for XformSink<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        let (x, y) = self.p(x, y);
        self.pb.move_to(x, y);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        let (x, y) = self.p(x, y);
        self.pb.line_to(x, y);
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (ax, ay) = self.p(x1, y1);
        let (x, y) = self.p(x, y);
        self.pb.quad_to(ax, ay, x, y);
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let (ax, ay) = self.p(x1, y1);
        let (bx, by) = self.p(x2, y2);
        let (x, y) = self.p(x, y);
        self.pb.cubic_to(ax, ay, bx, by, x, y);
    }

    fn close(&mut self) {
        self.pb.close();
    }
}

/// The mask pre-blend table for a text colour (`SkScalerContext::GetMaskPreBlend` with Skia's defaults: contrast
/// 0.5, paint and device gamma sRGB (0), 3 luminance bits). A grey mask takes the green table of the colour's luminance,
/// which is computed from the colour cut to 3 bits a channel (`CanonicalColor`) and cut to 3 bits again.
pub(crate) fn preblend(color: Color) -> &'static [u8; 256] {
    static TABLES: OnceLock<[[u8; 256]; 8]> = OnceLock::new();
    // The rec keeps the contrast in 8 bits (`setContrast`): 0.5 is held as 128 and read back as 128/255.
    let contrast = (0.5f32 * 255.0 + 0.5).floor() / 255.0;
    let tables = TABLES.get_or_init(|| std::array::from_fn(|i| correcting_lut(scale255_3(i as u32), contrast)));
    let canonical = |c: u8| scale255_3(c as u32 >> 5);
    let lum = (canonical(color.r) * 54 + canonical(color.g) * 183 + canonical(color.b) * 19) >> 8;
    &tables[(lum >> 5) as usize]
}

/// `sk_t_scale255<3>`: a 3-bit value spread over 8 bits.
fn scale255_3(base: u32) -> u32 {
    let base = base << 5;
    base | (base >> 3) | (base >> 6)
}

fn srgb_to_linear(v: f32) -> f32 {
    if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}

fn linear_to_srgb(v: f32) -> f32 {
    if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }
}

/// `SkTMaskGamma_build_correcting_lut` with sRGB paint and device gamma.
fn correcting_lut(src_i: u32, contrast: f32) -> [u8; 256] {
    let mut table = [0u8; 256];
    let src = src_i as f32 / 255.0;
    let lin_src = srgb_to_linear(src);
    let dst = 1.0 - src;
    let lin_dst = srgb_to_linear(dst);
    let adjusted = contrast * lin_dst;
    let apply_contrast = |a: f32| a + ((1.0 - a) * adjusted * a);
    let round = |v: f32| (v + 0.5).floor() as i32 as u8;
    let mut ii = 0f32;
    for entry in table.iter_mut() {
        let srca = apply_contrast(ii / 255.0);
        *entry = if (src - dst).abs() < 1.0 / 256.0 {
            round(255.0 * srca)
        } else {
            let lin_out = lin_src * srca + (1.0 - srca) * lin_dst;
            round(255.0 * ((linear_to_srgb(lin_out) - dst) / (src - dst)))
        };
        ii += 1.0;
    }
    table
}

/// `approx_scale`: x * y / 255 as `(x*y + x) >> 8`.
fn approx(x: u32, y: u32) -> u32 {
    (x * y + x) >> 8
}

/// `SkMulDiv255Round`.
fn mul_div255_round(a: u32, b: u32) -> u32 {
    let prod = a * b + 128;
    (prod + (prod >> 8)) >> 8
}

/// The part of a mask inside the target: (first column, first row, end column, end row) in mask coordinates.
fn clip(target: &Pixmap, x: i32, y: i32, mask: &GlyphMask) -> Option<(u32, u32, u32, u32)> {
    let left = (-(x as i64)).max(0);
    let top = (-(y as i64)).max(0);
    let right = (target.width() as i64 - x as i64).min(mask.width as i64);
    let bottom = (target.height() as i64 - y as i64).min(mask.height as i64);
    (right > left && bottom > top).then_some((left as u32, top as u32, right as u32, bottom as u32))
}

/// An A8 mask through the pre-blend, blitted in the paint colour (`blit_mask_d32_a8`): `l = s*m` and
/// `l + d*(255 - l.alpha)`, each product `(x*y + x) >> 8`, with the colour premultiplied by `SkPreMultiplyColor`.
fn blit_a8(target: &mut Pixmap, x: i32, y: i32, mask: &GlyphMask, color: Color, table: &[u8; 256]) {
    let Some((c0, r0, c1, r1)) = clip(target, x, y, mask) else { return };
    let a = color.a as u32;
    let pm = [mul_div255_round(color.r as u32, a), mul_div255_round(color.g as u32, a), mul_div255_round(color.b as u32, a), a];
    let width = target.width() as usize;
    let data = target.data_mut();
    for row in r0..r1 {
        let line = (y as i64 + row as i64) as usize * width;
        for col in c0..c1 {
            let m = table[mask.coverage[(row * mask.width + col) as usize] as usize] as u32;
            if m == 0 {
                continue;
            }
            let i = (line + (x as i64 + col as i64) as usize) * 4;
            let left = pm.map(|s| approx(s, m));
            let inv = 255 - left[3];
            for c in 0..4 {
                data[i + c] = (left[c] + approx(data[i + c] as u32, inv)) as u8;
            }
        }
    }
}

/// A BW mask blitted in the paint colour: the colour stored where the mask is set (`SkARGB32_BlitBW`), or blended
/// over as `sc + d*(256 - a) >> 8` when it is translucent (`SkARGB32_BlendBW`), the colour premultiplied by
/// `SkAlphaMul`.
fn blit_bw(target: &mut Pixmap, x: i32, y: i32, mask: &GlyphMask, color: Color) {
    let Some((c0, r0, c1, r1)) = clip(target, x, y, mask) else { return };
    let a = color.a as u32;
    if a == 0 {
        return;
    }
    let scale = a + 1;
    let sc = [(color.r as u32 * scale) >> 8, (color.g as u32 * scale) >> 8, (color.b as u32 * scale) >> 8, a];
    let dst_scale = 256 - a;
    let width = target.width() as usize;
    let data = target.data_mut();
    for row in r0..r1 {
        let line = (y as i64 + row as i64) as usize * width;
        for col in c0..c1 {
            if mask.coverage[(row * mask.width + col) as usize] < 128 {
                continue;
            }
            let i = (line + (x as i64 + col as i64) as usize) * 4;
            for c in 0..4 {
                data[i + c] = if a == 255 { sc[c] as u8 } else { (sc[c] + ((data[i + c] as u32 * dst_scale) >> 8)) as u8 };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preblend_tables_follow_skia() {
        // Every table keeps 0 and 255. Black text guesses a white background, so the sRGB correction thins its
        // partial coverage; white text guesses black and thickens it. Measured against C#: DirectWrite's 17 grey
        // levels give these values for black text.
        let black = preblend(Color::BLACK);
        let white = preblend(Color::WHITE);
        assert_eq!((black[0], black[255], white[0], white[255]), (0, 255, 0, 255));
        let levels = [16, 32, 48, 64, 80, 96, 112, 128, 143, 159, 175, 191, 207, 223, 239];
        assert_eq!(levels.map(|l| black[l]), [11, 21, 32, 44, 55, 67, 78, 91, 103, 116, 130, 145, 161, 180, 204]);
        assert!(white[128] > 128, "white raises mid coverage: {}", white[128]);
        // The table is picked from the colour cut to 3 bits a channel.
        assert_eq!(preblend(Color::rgb(0, 0, 0)), preblend(Color::rgb(31, 31, 31)));
    }

    #[test]
    fn computes_matrices_as_skia() {
        assert_eq!(compute_matrices(&Matrix::scale(20.0, 20.0).values), Some((20.0, [1.0, 0.0, 0.0, 1.0])));
        let skewed = Matrix::new([20.0, -5.0, 0.0, 0.0, 20.0, 0.0, 0.0, 0.0, 1.0]);
        assert_eq!(compute_matrices(&skewed.values), Some((20.0, [1.0, 0.0, -0.25, 1.0])));
        assert_eq!(compute_matrices(&Matrix::scale(0.0, 0.0).values), None);
    }
}
