//! Text drawn from glyph paths as Skia's CPU painter draws it above 256 px and through perspective
//! (`SkGlyphRunListPainterCPU::drawForBitmapDevice`, Skia m119 as SkiaSharp 3.119 builds it), #1025.
//!
//! Each glyph's path comes from the 64 px path strike (`SkStrikeSpec::MakePath`). The canvas concatenates
//! `scaleTranslate(size / 64, drawOrigin + pos)` (`SkCanvas::concat`, which keeps an `SkM44` and multiplies in floats),
//! and `SkCanvas::drawPath` transforms the path to the device (`SkPath::transform`, with its perspective branch) and
//! fills it with a solid colour: `sharex_render::sk_canvas::Canvas::fill_path`, Skia's scan converters and legacy
//! ARGB32 blitters.

use sharex_render::sk_canvas::Canvas;
use sharex_render::sk_path::SkPath;
use tiny_skia::{FillRule, Path, PathSegment, Pixmap};

use crate::color::Color;
use crate::geometry::{Matrix, Point};

/// `SkDrawTiler::kMaxDim`: Skia draws onto larger bitmaps in tiles, which the canvas doesn't.
const MAX_DIM: u32 = 8191;

/// `SkPathPriv::kW0PlaneDistance`: perspective clips paths in front of this plane.
const W0_PLANE_DISTANCE: f32 = 1.0 / (1 << 14) as f32;

/// A pixmap as a Skia canvas for a run of glyph paths: the pixels go in once and come back when it is dropped.
pub(crate) struct PathCanvas<'a> {
    target: &'a mut Pixmap,
    canvas: Canvas,
}

impl<'a> PathCanvas<'a> {
    /// The canvas over `target`, or `None` where it is larger than the canvas draws exactly.
    pub(crate) fn new(target: &'a mut Pixmap) -> Option<Self> {
        let (w, h) = (target.width(), target.height());
        if w > MAX_DIM || h > MAX_DIM {
            return None;
        }
        let pixels = target.data().as_chunks::<4>().0.to_vec();
        Some(PathCanvas { canvas: Canvas::from_pixels(w, h, pixels), target })
    }

    /// The canvas's pixels as a pixmap, for a draw the canvas doesn't make itself (a colour glyph's sprite).
    pub(crate) fn with_pixmap(&mut self, draw: impl FnOnce(&mut Pixmap)) {
        let (w, h) = (self.canvas.width(), self.canvas.height());
        let mut data = Vec::with_capacity(w as usize * h as usize * 4);
        data.extend(self.canvas.pixels().iter().flatten());
        let Some(mut pixmap) = tiny_skia::IntSize::from_wh(w, h).and_then(|size| Pixmap::from_vec(data, size)) else { return };
        draw(&mut pixmap);
        for (dst, src) in self.canvas.pixels_mut().iter_mut().zip(pixmap.data().as_chunks::<4>().0) {
            *dst = *src;
        }
    }

    /// `SkCanvas::drawPath` of a device-space path with a solid fill.
    pub(crate) fn fill(&mut self, path: &SkPath, rule: FillRule, color: Color, anti_alias: bool) {
        self.canvas.fill_path(path, rule, [color.r, color.g, color.b, color.a], anti_alias);
    }
}

impl Drop for PathCanvas<'_> {
    fn drop(&mut self) {
        for (dst, src) in self.target.data_mut().as_chunks_mut::<4>().0.iter_mut().zip(self.canvas.pixels()) {
            *dst = *src;
        }
    }
}

/// `SkCanvas::concat(m)` on a canvas whose matrix is `a`: `SkM44::setConcat` in floats, each entry
/// `a0*b0 + (a1*b1 + (a2*b2 + a3*b3))` over the 4x4 matrices, whose z row and column hold zeros.
pub(crate) fn m44_concat(a: &Matrix, b: &Matrix) -> Matrix {
    let (a, b) = (&a.values, &b.values);
    let mut out = [0f32; 9];
    for i in 0..3 {
        for j in 0..3 {
            // The z column of `a` and the z row of `b` multiply to zero.
            let z = 0.0f32 * 0.0;
            out[i * 3 + j] = a[i * 3] * b[j] + (a[i * 3 + 1] * b[3 + j] + (z + a[i * 3 + 2] * b[6 + j]));
        }
    }
    Matrix::new(out)
}

/// The glyph's device path, or why there is none.
pub(crate) enum DevicePath {
    Path(SkPath),
    /// Behind the perspective's horizon: Skia draws nothing.
    Hidden,
    /// Partly behind it, where Skia clips the path (`SkPathPriv::PerspectiveClip`), which isn't ported.
    Clipped,
}

/// `SkPath::transform(matrix)` as `SkDraw::drawPath` calls it: every point through `SkMatrix::mapPoints`; through
/// perspective, the path rebuilt with `SkPath::Iter` first (an explicit line closes each contour that doesn't end where
/// it started), quads promoted to conics (`SkConic::TransformW`), each cubic cut into four (`subdivide_cubic_to`).
pub(crate) fn transform(path: &Path, m: &Matrix) -> DevicePath {
    if !m.has_perspective() {
        let mut out = SkPath::new();
        for segment in path.segments() {
            match segment {
                PathSegment::MoveTo(p) => {
                    let p = map(m, p);
                    out.move_to(p.x, p.y);
                }
                PathSegment::LineTo(p) => {
                    let p = map(m, p);
                    out.line_to(p.x, p.y);
                }
                PathSegment::QuadTo(c, p) => {
                    let (c, p) = (map(m, c), map(m, p));
                    out.quad_to(c.x, c.y, p.x, p.y);
                }
                PathSegment::CubicTo(c0, c1, p) => {
                    let (c0, c1, p) = (map(m, c0), map(m, c1), map(m, p));
                    out.cubic_to(c0.x, c0.y, c1.x, c1.y, p.x, p.y);
                }
                PathSegment::Close => out.close(),
            }
        }
        return DevicePath::Path(out);
    }
    match perspective_side(path, m) {
        Side::Positive => {}
        Side::Negative => return DevicePath::Hidden,
        Side::Mixed => return DevicePath::Clipped,
    }
    // The path in source space with conics and split cubics, then every point mapped.
    let mut out = SkPath::new();
    let (mut move_pt, mut last) = (tiny_skia::Point::zero(), tiny_skia::Point::zero());
    for segment in path.segments() {
        match segment {
            PathSegment::MoveTo(p) => {
                out.move_to(p.x, p.y);
                (move_pt, last) = (p, p);
            }
            PathSegment::LineTo(p) => {
                out.line_to(p.x, p.y);
                last = p;
            }
            PathSegment::QuadTo(c, p) => {
                let w = transform_w([last, c, p], 1.0, m);
                out.conic_to(c.x, c.y, p.x, p.y, w);
                last = p;
            }
            PathSegment::CubicTo(c0, c1, p) => {
                subdivide_cubic_to(&mut out, [last, c0, c1, p], 2);
                last = p;
            }
            PathSegment::Close => {
                // `SkPath::Iter::autoClose`.
                if last != move_pt {
                    out.line_to(move_pt.x, move_pt.y);
                }
                out.close();
                last = move_pt;
            }
        }
    }
    for verb in &mut out.verbs {
        use sharex_render::sk_path::Verb;
        match verb {
            Verb::Move(p) | Verb::Line(p) => *p = map(m, *p),
            Verb::Quad(c, p) | Verb::Conic(c, p, _) => {
                *c = map(m, *c);
                *p = map(m, *p);
            }
            Verb::Cubic(a, b, p) => {
                *a = map(m, *a);
                *b = map(m, *b);
                *p = map(m, *p);
            }
            Verb::Close => {}
        }
    }
    DevicePath::Path(out)
}

/// `SkMatrix::mapPoints`: the type's map proc, whose arithmetic `Matrix::map_point` follows.
fn map(m: &Matrix, p: tiny_skia::Point) -> tiny_skia::Point {
    let q = m.map_point(Point::new(p.x, p.y));
    tiny_skia::Point::from_xy(q.x, q.y)
}

enum Side {
    Positive,
    Negative,
    Mixed,
}

/// `SkPathPriv::PerspectiveClip`'s test: which side of the plane just in front of w = 0 the path's bounds lie on
/// (`SkHalfPlane::normalize` and `test`).
fn perspective_side(path: &Path, m: &Matrix) -> Side {
    let v = &m.values;
    let (a, b, c) = (v[6] as f64, v[7] as f64, (v[8] - W0_PLANE_DISTANCE) as f64);
    let mag = (a * a + b * b).sqrt();
    let (fa, fb, fc) = if mag == 0.0 {
        (0f32, 0f32, 1f32)
    } else {
        let s = 1.0 / mag;
        let (a, b, c) = (a * s, b * s, c * s);
        if !(a as f32).is_finite() || !(b as f32).is_finite() || !(c as f32).is_finite() || (a == 0.0 && b == 0.0) {
            // `normalize` failed: clipped out.
            return Side::Negative;
        }
        (a as f32, b as f32, c as f32)
    };
    let r = path.bounds();
    let (min_x, max_x) = if fa >= 0.0 { (r.left(), r.right()) } else { (r.right(), r.left()) };
    let (min_y, max_y) = if fb >= 0.0 { (r.top(), r.bottom()) } else { (r.bottom(), r.top()) };
    let eval = |x: f32, y: f32| fa * x + fb * y + fc;
    let test = eval(min_x, min_y);
    let sign = test * eval(max_x, max_y);
    if sign > 0.0 {
        if test < 0.0 { Side::Negative } else { Side::Positive }
    } else {
        Side::Mixed
    }
}

/// `SkConic::TransformW`: a conic's weight through a perspective matrix, from its points in homogeneous form.
fn transform_w(pts: [tiny_skia::Point; 3], w: f32, m: &Matrix) -> f32 {
    let v = &m.values;
    // `ratquad_mapTo3D`, then the z of `mapHomogeneousPoints` (`sdot` from left to right).
    let src = [(pts[0].x * 1.0, pts[0].y * 1.0, 1.0f32), (pts[1].x * w, pts[1].y * w, w), (pts[2].x * 1.0, pts[2].y * 1.0, 1.0)];
    let z = src.map(|(x, y, z)| x * v[6] + y * v[7] + z * v[8]);
    let (w0, w1, w2) = (z[0] as f64, z[1] as f64, z[2] as f64);
    ((w1 * w1) / (w0 * w2)).sqrt() as f32
}

/// `subdivide_cubic_to`: the cubic cut in half `level` times (`SkChopCubicAtHalf`), its pieces added.
fn subdivide_cubic_to(out: &mut SkPath, pts: [tiny_skia::Point; 4], level: u32) {
    if level == 0 {
        out.cubic_to(pts[1].x, pts[1].y, pts[2].x, pts[2].y, pts[3].x, pts[3].y);
        return;
    }
    let [a, b] = chop_cubic_at_half(pts);
    subdivide_cubic_to(out, a, level - 1);
    subdivide_cubic_to(out, b, level - 1);
}

/// `SkChopCubicAt(src, dst, 0.5)`, with `unchecked_mix(a, b, t) = (b - a) * t + a`.
fn chop_cubic_at_half(p: [tiny_skia::Point; 4]) -> [[tiny_skia::Point; 4]; 2] {
    let mix = |a: tiny_skia::Point, b: tiny_skia::Point| tiny_skia::Point::from_xy((b.x - a.x) * 0.5 + a.x, (b.y - a.y) * 0.5 + a.y);
    let (ab, bc, cd) = (mix(p[0], p[1]), mix(p[1], p[2]), mix(p[2], p[3]));
    let (abc, bcd) = (mix(ab, bc), mix(bc, cd));
    let abcd = mix(abc, bcd);
    [[p[0], ab, abc, abcd], [abcd, bcd, cd, p[3]]]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn m44_concat_adds_from_the_right() {
        let a = Matrix::new([0.9, -0.3, 10.0, 0.4, 1.1, -5.0, 0.0, 0.0, 1.0]);
        let b = Matrix::new([2.5, 0.0, 7.25, 0.0, 2.5, -3.5, 0.0, 0.0, 1.0]);
        let r = m44_concat(&a, &b).values;
        assert_eq!(r[2], 0.9f32 * 7.25 + (-0.3f32 * -3.5 + (0.0 + 10.0 * 1.0)));
        assert_eq!(r[0], 0.9f32 * 2.5 + (-0.3f32 * 0.0 + (0.0 + 10.0 * 0.0)));
    }

    #[test]
    fn cubics_split_into_four_through_perspective() {
        let mut pb = tiny_skia::PathBuilder::new();
        pb.move_to(0.0, 0.0);
        pb.cubic_to(10.0, 0.0, 20.0, 10.0, 20.0, 20.0);
        pb.close();
        let path = pb.finish().unwrap();
        let m = Matrix::new([1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.001, 0.0, 1.0]);
        let DevicePath::Path(p) = transform(&path, &m) else { panic!("in front") };
        use sharex_render::sk_path::Verb;
        let cubics = p.verbs.iter().filter(|v| matches!(v, Verb::Cubic(..))).count();
        let lines = p.verbs.iter().filter(|v| matches!(v, Verb::Line(..))).count();
        assert_eq!((cubics, lines), (4, 1));
    }
}
