//! A raster canvas that fills paths with a solid colour as SkiaSharp's does on a premultiplied 32-bit bitmap
//! (Skia m119, `SKCanvas.DrawPath` with a fill paint, `ClipPath` with antialiasing), so effects drawn with it match
//! the C# editor's pixel for pixel.
//!
//! The coverage comes from the port of Skia's scan converters ([`crate::scan`]), which logs each write with the
//! blitter call that made it. A solid colour on a 32-bit device takes the legacy blitters (`SkBlitter::Choose`:
//! `SkARGB32_Black_Blitter`, `SkARGB32_Opaque_Blitter`, `SkARGB32_Blitter`), and each of their calls rounds its own
//! way: runs through `SkBlitRow::Color32`, pairs through `SkBlendARGB32` or `SkFastFourByteInterp`, `blitV` through
//! `SkAlphaMulQ`, and masks through `SkBlitMask`'s `blit_mask_d32_a8` (`SkBlitter_ARGB32.cpp`, `SkBlitRow_opts.h`,
//! `SkBlitMask_opts.h`, `SkColorData.h`). An antialiased clip wraps the blitter in an `SkAAClipBlitter`, which
//! multiplies each coverage by the clip's (`SkMulDiv255Round`), turns pairs into runs, and makes the fill force
//! run-length blitting.
//!
//! On an unpremultiplied bitmap Skia draws through its raster pipeline instead, in floats: the destination made
//! premultiplied, the colour over it, the coverage as a linear blend, and back (`SkBlitter::UseLegacyBlitter`).
//! There every call rounds alike.
//!
//! Not covered yet: exact strokes wider than a hairline (see [`Canvas::stroke_path`]), shaders, blend modes other than Source Over, non-antialiased clips that aren't
//! whole-pixel rectangles, and bitmaps wider or taller than 8191 pixels (Skia draws those in tiles).

use crate::scan::{
    self,
    target::{Op, Write},
};
use crate::sk_path::{SkPath, Verb};
use tiny_skia::{FillRule, IntRect};

/// A premultiplied pixel, red, green, blue, alpha.
pub type Pm = [u8; 4];

/// The clip a draw goes through (`SkRasterClip`).
#[derive(Clone, Debug)]
enum Clip {
    /// A whole-pixel rectangle (`isBW`), the device at first.
    Rect(IntRect),
    /// An antialiased clip (`SkAAClip`): its bounds, and a coverage for every device pixel (0 outside the bounds).
    Aa { bounds: IntRect, alpha: Vec<u8> },
}

/// A premultiplied RGBA bitmap with a clip stack (`SKCanvas` on an `SKBitmap`).
#[derive(Clone, Debug)]
pub struct Canvas {
    width: u32,
    height: u32,
    pixels: Vec<Pm>,
    clip: Clip,
    saved: Vec<(Clip, bool)>,
    /// Whether the clip covers nothing.
    empty: bool,
    /// Whether the pixels are unpremultiplied (`SKAlphaType.Unpremul`).
    unpremul: bool,
}

/// `SkMulDiv255Round`.
fn mul_div255_round(a: u32, b: u32) -> u32 {
    let prod = a * b + 128;
    (prod + (prod >> 8)) >> 8
}

/// `SkAlphaMulQ`: each channel times `scale` (0 to 256), shifted down by 8.
fn alpha_mul_q(c: Pm, scale: u32) -> Pm {
    c.map(|v| ((v as u32 * scale) >> 8) as u8)
}

fn add(a: Pm, b: Pm) -> Pm {
    [0, 1, 2, 3].map(|i| a[i].wrapping_add(b[i]))
}

/// `SkBlitRow::Color32`: `color` over each pixel, `(d * invA + (c << 8) + 128) >> 8` with `invA` scaled to 256.
fn color32(d: Pm, c: Pm) -> Pm {
    match c[3] {
        0 => d,
        255 => c,
        a => {
            let mut inv = 255 - a as u32;
            inv += inv >> 7;
            [0, 1, 2, 3].map(|i| ((d[i] as u32 * inv + ((c[i] as u32) << 8) + 128) >> 8) as u8)
        }
    }
}

/// `SkAlphaMulInv256`.
fn alpha_mul_inv256(value: u32, alpha256: u32) -> u32 {
    let prod = 0xFFFF - value * alpha256;
    (prod + (prod >> 8)) >> 8
}

/// `SkBlendARGB32`.
fn blend_argb32(src: Pm, dst: Pm, aa: u32) -> Pm {
    let src_scale = aa + 1;
    let dst_scale = alpha_mul_inv256(src[3] as u32, src_scale);
    [0, 1, 2, 3].map(|i| ((src[i] as u32 * src_scale + dst[i] as u32 * dst_scale) >> 8) as u8)
}

/// `SkFastFourByteInterp`.
fn fast_four_byte_interp(src: Pm, dst: Pm, weight: u32) -> Pm {
    let scale = weight + (weight >> 7);
    [0, 1, 2, 3].map(|i| ((src[i] as u32 * scale + (256 - scale) * dst[i] as u32) >> 8) as u8)
}

/// `Sk4px::approxMulDiv255`: `(x * y + x) >> 8`.
fn approx_mul_div255(x: u8, y: u8) -> u8 {
    ((x as u32 * y as u32 + x as u32) >> 8) as u8
}

/// Which legacy blitter a solid colour takes, and its two premultiplied forms: the blitter's own (`SkAlphaMul` by
/// `a + 1`) and the mask blitter's (`SkPreMultiplyColor`, rounded).
#[derive(Clone, Copy)]
struct Solid {
    kind: Kind,
    pm: Pm,
    pm_round: Pm,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Black,
    Opaque,
    General,
}

impl Solid {
    /// `color` as an `SKColor`: straight red, green, blue, alpha.
    fn new(color: [u8; 4]) -> Self {
        let a = color[3] as u32;
        let scale = a + 1;
        let pm = [((color[0] as u32 * scale) >> 8) as u8, ((color[1] as u32 * scale) >> 8) as u8, ((color[2] as u32 * scale) >> 8) as u8, color[3]];
        let pm_round = if a == 255 {
            color
        } else {
            [mul_div255_round(color[0] as u32, a) as u8, mul_div255_round(color[1] as u32, a) as u8, mul_div255_round(color[2] as u32, a) as u8, color[3]]
        };
        let kind = if color == [0, 0, 0, 255] {
            Kind::Black
        } else if a == 255 {
            Kind::Opaque
        } else {
            Kind::General
        };
        Solid { kind, pm, pm_round }
    }

    /// One write onto `d`.
    fn blit(&self, d: Pm, aa: u8, op: Op) -> Pm {
        let a = aa as u32;
        match op {
            Op::Run => match self.kind {
                Kind::Black if aa == 255 => [0, 0, 0, 255],
                Kind::Black => add([0, 0, 0, aa], alpha_mul_q(d, 256 - a)),
                Kind::Opaque if aa == 255 => self.pm,
                _ => color32(d, alpha_mul_q(self.pm, a + 1)),
            },
            Op::Pair => match self.kind {
                Kind::Black => add([0, 0, 0, aa], alpha_mul_q(d, 256 - a)),
                Kind::Opaque => fast_four_byte_interp(self.pm, d, a),
                Kind::General => blend_argb32(self.pm, d, a),
            },
            Op::V => {
                let c = if aa == 255 { self.pm } else { alpha_mul_q(self.pm, a + 1) };
                add(c, alpha_mul_q(d, 256 - c[3] as u32))
            }
            Op::Mask => match self.kind {
                Kind::Black => {
                    let inv = 255 - aa;
                    let mut out = d.map(|v| approx_mul_div255(v, inv));
                    out[3] = out[3].wrapping_add(aa);
                    out
                }
                Kind::Opaque => {
                    let s = self.pm_round;
                    [0, 1, 2, 3].map(|i| approx_mul_div255(s[i], aa).wrapping_add(approx_mul_div255(d[i], 255 - aa)))
                }
                Kind::General => {
                    let s = self.pm_round;
                    let left = s.map(|v| approx_mul_div255(v, aa));
                    let inv = 255 - left[3];
                    [0, 1, 2, 3].map(|i| left[i].wrapping_add(approx_mul_div255(d[i], inv)))
                }
            },
        }
    }
}

/// The raster pipeline's Source Over of a solid `color` (straight) onto an unpremultiplied pixel at coverage `aa`,
/// in floats: `load_8888_dst`, `premul_dst`, `srcover`, `lerp_1_float` or `lerp_u8` (both scale the coverage by
/// 1/255), `unpremul` and `store_8888`, with the fused multiply-adds of its AVX2 code.
fn pipeline_over(d: Pm, color: [u8; 4], aa: u8) -> Pm {
    let byte = |v: u8| v as f32 * (1.0 / 255.0);
    let sa = byte(color[3]);
    let s = [byte(color[0]) * sa, byte(color[1]) * sa, byte(color[2]) * sa, sa];
    let da = byte(d[3]);
    let dst = [byte(d[0]) * da, byte(d[1]) * da, byte(d[2]) * da, da];
    let inv = 1.0 - sa;
    let mut r = [0, 1, 2, 3].map(|i| dst[i].mul_add(inv, s[i]));
    if aa != 255 {
        let c = byte(aa);
        r = [0, 1, 2, 3].map(|i| (r[i] - dst[i]).mul_add(c, dst[i]));
    }
    let scale = if r[3] > 0.0 { 1.0 / r[3] } else { 0.0 };
    let out = [r[0] * scale, r[1] * scale, r[2] * scale, r[3]];
    out.map(|v| (v.clamp(0.0, 1.0) * 255.0).round_ties_even() as u8)
}

impl Canvas {
    /// A transparent `width` x `height` canvas (`new SKBitmap` and `canvas.Clear()`).
    pub fn new(width: u32, height: u32) -> Self {
        Self::from_pixels(width, height, vec![[0; 4]; width as usize * height as usize])
    }

    /// A canvas over premultiplied pixels, rows top to bottom.
    pub fn from_pixels(width: u32, height: u32, pixels: Vec<Pm>) -> Self {
        assert_eq!(pixels.len(), width as usize * height as usize, "one pixel each");
        let device = IntRect::from_xywh(0, 0, width.max(1), height.max(1)).expect("size");
        Canvas { width, height, pixels, clip: Clip::Rect(device), saved: Vec::new(), empty: false, unpremul: false }
    }

    /// A transparent canvas over an unpremultiplied bitmap: its pixels are straight red, green, blue, alpha.
    pub fn new_unpremul(width: u32, height: u32) -> Self {
        Canvas { unpremul: true, ..Self::new(width, height) }
    }

    /// Whether [`Canvas::pixels`] are straight rather than premultiplied.
    pub fn is_unpremul(&self) -> bool {
        self.unpremul
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    pub fn pixels(&self) -> &[Pm] {
        &self.pixels
    }

    /// The pixels to draw on by other means (an image, a blurred layer) between the canvas's own draws: premultiplied,
    /// or straight on an unpremultiplied canvas ([`Canvas::is_unpremul`]).
    pub fn pixels_mut(&mut self) -> &mut [Pm] {
        &mut self.pixels
    }

    pub fn into_pixels(self) -> Vec<Pm> {
        self.pixels
    }

    /// `SKCanvas.DrawPath(path, paint)` with a stroke paint.
    ///
    /// - A stroke of width 0, or an antialiased one no wider than a pixel, is a hairline (`SkDrawTreatAsHairline`),
    ///   the latter with the paint's alpha scaled by the width as `SkDraw::drawPath` scales it. It is drawn as Skia
    ///   draws it, by the port of its hairline rasterizers ([`crate::scan`]), with the stroke's cap.
    /// - A wider stroke is close to Skia's, not exact yet: the outline from tiny-skia's port of Skia's stroker
    ///   (`SkStroke`), filled as Skia fills it (non-zero winding); its round joins and caps are quads where Skia's
    ///   are conics.
    pub fn stroke_path(&mut self, path: &SkPath, stroke: &tiny_skia::Stroke, color: [u8; 4], anti_alias: bool) {
        if stroke.width.is_nan() || stroke.width < 0.0 || self.clipped_out() {
            return;
        }
        if stroke.width == 0.0 || (anti_alias && stroke.width <= 1.0) {
            let alpha = if stroke.width == 0.0 || stroke.width == 1.0 {
                color[3]
            } else {
                ((color[3] as i32 * (stroke.width * 256.0) as i32) >> 8) as u8
            };
            if alpha == 0 {
                return;
            }
            let (writes, through_aa_clip) = self.hairline_writes(path, stroke.line_cap, anti_alias);
            self.apply(&writes, [color[0], color[1], color[2], alpha], through_aa_clip);
            return;
        }
        let Some(flat) = path.to_path() else { return };
        let Some(outline) = flat.stroke(stroke, 1.0) else { return };
        self.fill_path(&SkPath::from_path(&outline), FillRule::Winding, color, anti_alias);
    }

    /// A hairline's writes, and whether they go through the antialiased clip's blitter.
    fn hairline_writes(&self, path: &SkPath, cap: tiny_skia::LineCap, anti_alias: bool) -> (Vec<Write>, bool) {
        // `SkCanvas::onDrawPath` draws nothing for a path with a coordinate that isn't finite (`SkPath::isFinite`,
        // each coordinate on its own: tiny-skia's `Point::is_finite` tests their product, which can overflow).
        let ok = |q: &tiny_skia::Point| q.x.is_finite() && q.y.is_finite();
        let finite = path.verbs.iter().all(|v| match v {
            Verb::Move(p) | Verb::Line(p) => ok(p),
            Verb::Quad(c, p) | Verb::Conic(c, p, _) => ok(c) && ok(p),
            Verb::Cubic(c1, c2, p) => ok(c1) && ok(c2) && ok(p),
            Verb::Close => true,
        });
        if !finite {
            return (Vec::new(), false);
        }
        let w = self.width;
        match &self.clip {
            Clip::Rect(r) => scan::hairline_writes(path, cap, anti_alias, self.width, self.height, *r, None),
            Clip::Aa { bounds, alpha } => {
                let bounds = *bounds;
                let at = |x: i32, y: i32| alpha[(y as u32 * w + x as u32) as usize];
                // `SkAAClip::quickContains`: the rectangle lies within the bounds, its top row is opaque across it,
                // and the clip stores that row for every row down to the one below the rectangle (identical rows are
                // stored once).
                let contains = |r: IntRect| {
                    if r.left() < bounds.left() || r.top() < bounds.top() || r.right() > bounds.right() || r.bottom() >= bounds.bottom() {
                        return false;
                    }
                    let same = (r.top() + 1..=r.bottom()).all(|y| (bounds.left()..bounds.right()).all(|x| at(x, y) == at(x, r.top())));
                    same && (r.left()..r.right()).all(|x| at(x, r.top()) == 255)
                };
                scan::hairline_writes(path, cap, anti_alias, self.width, self.height, bounds, Some(&contains))
            }
        }
    }

    /// `SKCanvas.Save`.
    pub fn save(&mut self) {
        self.saved.push((self.clip.clone(), self.empty));
    }

    /// `SKCanvas.Restore`: back to the clip at the matching save (nothing without one).
    pub fn restore(&mut self) {
        if let Some((c, empty)) = self.saved.pop() {
            self.clip = c;
            self.empty = empty;
        }
    }

    /// `SKCanvas.ClipPath(path, SKClipOperation.Intersect, antialias: true)` (and `ClipRoundRect`, which clips to
    /// the same path). The first antialiased clip is the path's coverage (`SkAAClip::setPath`); a later one is
    /// multiplied into it (`SkAAClip::op`, `SkMulDiv255Round`).
    pub fn clip_path(&mut self, path: &SkPath, rule: FillRule) {
        let (w, h) = (self.width, self.height);
        if w == 0 || h == 0 {
            return;
        }
        let within = match &self.clip {
            Clip::Rect(r) => *r,
            Clip::Aa { bounds, .. } => *bounds,
        };
        let mask = scan::clip_sk_path_mask_within(path, rule, false, w, h, within);
        let (alpha, bounds) = match &self.clip {
            Clip::Rect(r) => {
                let mut alpha = mask;
                let device = IntRect::from_xywh(0, 0, w.max(1), h.max(1)).expect("size");
                if *r != device {
                    for y in 0..h as i32 {
                        for x in 0..w as i32 {
                            if !(x >= r.left() && x < r.right() && y >= r.top() && y < r.bottom()) {
                                alpha[(y as u32 * w + x as u32) as usize] = 0;
                            }
                        }
                    }
                }
                (alpha, *r)
            }
            Clip::Aa { alpha: old, bounds } => (old.iter().zip(&mask).map(|(&a, &b)| mul_div255_round(a as u32, b as u32) as u8).collect(), *bounds),
        };
        // `SkAAClip` keeps the bounds of what it covers.
        let (mut l, mut t, mut r, mut b) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
        for y in bounds.top()..bounds.bottom() {
            for x in bounds.left()..bounds.right() {
                if alpha[(y as u32 * w + x as u32) as usize] != 0 {
                    (l, t, r, b) = (l.min(x), t.min(y), r.max(x + 1), b.max(y + 1));
                }
            }
        }
        self.clip = match IntRect::from_ltrb(l, t, r, b) {
            // A clip covering all of its bounds is a rectangle again (`SkRasterClip::updateCacheAndReturnNonEmpty`
            // with `SkAAClip::isRect`): no `SkAAClipBlitter` after that.
            Some(bounds)
                if (bounds.top()..bounds.bottom())
                    .all(|y| (bounds.left()..bounds.right()).all(|x| alpha[(y as u32 * w + x as u32) as usize] == 255)) =>
            {
                Clip::Rect(bounds)
            }
            Some(bounds) => Clip::Aa { bounds, alpha },
            None => Clip::Aa { bounds: IntRect::from_xywh(0, 0, 1, 1).expect("size"), alpha: vec![0; alpha.len()] },
        };
        self.empty = matches!(&self.clip, Clip::Aa { alpha, .. } if alpha.iter().all(|&a| a == 0));
    }

    /// Whether nothing can be drawn: an empty bitmap, or everything clipped away.
    fn clipped_out(&self) -> bool {
        self.width == 0 || self.height == 0 || self.empty
    }

    /// `SKCanvas.DrawPath(path, paint)` with a fill paint of `color` (straight red, green, blue, alpha), Source Over.
    pub fn fill_path(&mut self, path: &SkPath, rule: FillRule, color: [u8; 4], anti_alias: bool) {
        if color[3] == 0 || self.clipped_out() {
            return;
        }
        let (clip_rect, through_aa_clip) = match &self.clip {
            Clip::Rect(r) => (*r, false),
            Clip::Aa { bounds, .. } => (*bounds, true),
        };
        let writes = scan::fill_sk_path_writes(path, rule, false, anti_alias, self.width, self.height, clip_rect, through_aa_clip);
        self.apply(&writes, color, through_aa_clip);
    }

    /// `color` drawn through an A8 coverage mask of `mask_w` columns whose top-left pixel is at (`left`, `top`), as a
    /// draw with a mask filter ends (`SkMaskFilterBase::filterPath`: the filtered mask through the blitter's
    /// `blitMask`), Source Over through the clip.
    pub fn fill_mask(&mut self, left: i32, top: i32, mask_w: u32, mask: &[u8], color: [u8; 4]) {
        if color[3] == 0 || mask_w == 0 || self.clipped_out() {
            return;
        }
        let through_aa_clip = matches!(self.clip, Clip::Aa { .. });
        let (w, h) = (self.width as i32, self.height as i32);
        let writes: Vec<Write> = mask
            .iter()
            .enumerate()
            .filter(|&(_, &a)| a != 0)
            .map(|(i, &alpha)| Write { x: left + (i as u32 % mask_w) as i32, y: top + (i as u32 / mask_w) as i32, alpha, op: Op::Mask })
            .filter(|wr| wr.x >= 0 && wr.y >= 0 && wr.x < w && wr.y < h)
            .collect();
        self.apply(&writes, color, through_aa_clip);
    }

    /// Blends `writes` of `color` onto the pixels, through the clip: through an antialiased clip's blitter
    /// (`SkAAClipBlitter`) when `through_aa_clip`, else straight (the writes lie where the clip is opaque).
    fn apply(&mut self, writes: &[Write], color: [u8; 4], through_aa_clip: bool) {
        let solid = Solid::new(color);
        let w = self.width;
        let (clip_rect, aa_clip) = match &self.clip {
            Clip::Rect(r) => (*r, None),
            Clip::Aa { bounds, alpha } => (*bounds, through_aa_clip.then_some(alpha)),
        };
        for &wr in writes {
            if wr.x < clip_rect.left() || wr.y < clip_rect.top() || wr.x >= clip_rect.right() || wr.y >= clip_rect.bottom() {
                continue;
            }
            let i = (wr.y as u32 * w + wr.x as u32) as usize;
            let (alpha, op) = match aa_clip {
                None => (wr.alpha, wr.op),
                // `SkAAClipBlitter`: a pair goes through `blitAntiH` as runs; a coverage the clip takes to 0 is
                // skipped.
                Some(clip) => {
                    let merged = mul_div255_round(wr.alpha as u32, clip[i] as u32) as u8;
                    if merged == 0 {
                        continue;
                    }
                    (merged, if wr.op == Op::Pair { Op::Run } else { wr.op })
                }
            };
            if alpha == 0 && op != Op::Pair {
                continue;
            }
            self.pixels[i] = if self.unpremul { pipeline_over(self.pixels[i], color, alpha) } else { solid.blit(self.pixels[i], alpha, op) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hairlines_with_huge_points_draw_as_skia_does() {
        let hair = tiny_skia::Stroke { width: 0.0, ..Default::default() };
        // Finite points whose product overflows are still drawn.
        let mut c = Canvas::new(40, 40);
        let mut p = SkPath::new();
        p.move_to(1e20, 1e20);
        p.line_to(10.0, 10.0);
        c.stroke_path(&p, &hair, [0, 0, 0, 255], true);
        assert!(c.pixels().iter().any(|px| px[3] != 0));
        // A curve that subdivides into NaN points draws nothing, as on x64.
        let mut c = Canvas::new(40, 40);
        let mut p = SkPath::new();
        p.move_to(-3e38, 0.0);
        p.quad_to(3e38, 0.0, -3e38, 40.0);
        c.stroke_path(&p, &hair, [0, 0, 0, 255], true);
        assert!(c.pixels().iter().all(|px| px[3] == 0));
    }

    #[test]
    fn an_empty_canvas_draws_nothing() {
        let mut rect = SkPath::new();
        rect.add_rect(0.0, 0.0, 10.0, 10.0, 0);
        for (w, h) in [(0, 10), (10, 0)] {
            let mut c = Canvas::new(w, h);
            c.clip_path(&rect, FillRule::Winding);
            c.fill_path(&rect, FillRule::Winding, [200, 100, 50, 255], true);
            c.stroke_path(&rect, &tiny_skia::Stroke { width: 3.0, ..Default::default() }, [0, 0, 0, 255], true);
            assert!(c.pixels().is_empty());
        }
    }

    #[test]
    fn a_whole_pixel_rectangle_clip_is_a_rectangle() {
        let mut c = Canvas::new(40, 40);
        let mut rect = SkPath::new();
        rect.add_rect(10.0, 10.0, 30.0, 30.0, 0);
        c.clip_path(&rect, FillRule::Winding);
        assert!(matches!(c.clip, Clip::Rect(r) if r == IntRect::from_ltrb(10, 10, 30, 30).unwrap()));
        let mut circle = SkPath::new();
        circle.add_circle(20.0, 20.0, 8.0);
        c.clip_path(&circle, FillRule::Winding);
        assert!(matches!(c.clip, Clip::Aa { .. }));
    }

    #[test]
    fn blitter_formulas_keep_full_and_empty_coverage() {
        let d = [10, 20, 30, 200];
        for color in [[0, 0, 0, 255], [200, 100, 50, 255], [200, 100, 50, 128]] {
            let s = Solid::new(color);
            // Full coverage of an opaque colour replaces the pixel, whatever the call.
            if color[3] == 255 {
                for op in [Op::Run, Op::V] {
                    assert_eq!(s.blit(d, 255, op), s.pm);
                }
            }
            // No coverage leaves a run, a column and a mask pixel alone.
            assert_eq!(s.blit(d, 0, Op::Mask), d);
        }
        assert_eq!(Solid::new([200, 100, 50, 128]).pm, [100, 50, 25, 128]);
        assert_eq!(Solid::new([200, 100, 50, 128]).pm_round, [100, 50, 25, 128]);
        assert_eq!(color32([0, 0, 0, 0], [100, 50, 25, 128]), [100, 50, 25, 128]);
    }
}
