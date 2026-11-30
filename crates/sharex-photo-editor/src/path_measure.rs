//! Skia's contour measure (`SkContourMeasure`, as `SKPathMeasure` uses it): a path's contours as runs of segments
//! with their running lengths, curves halved until they are flat within half a pixel, and the point at a distance
//! along a contour. Stroke Path walks the active path with it.

use tiny_skia::{Path, PathSegment};

use crate::geometry::Point;

/// Skia's `kMaxTValue`: a curve's parameter as a 30-bit integer.
const MAX_T: i32 = 0x3FFF_FFFF;
/// `CHEAP_DIST_LIMIT` at a resolution scale of 1.
const TOLERANCE: f32 = 0.5;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Curve {
    Line([Point; 2]),
    Quad([Point; 3]),
    Cubic([Point; 4]),
}

/// A piece of a contour: the length up to its end, the curve it is a piece of (`fPtIndex`) and its end's parameter.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Segment {
    distance: f32,
    curve: usize,
    t: i32,
}

/// One contour of a path, measured.
#[derive(Clone, Debug, PartialEq)]
pub struct ContourMeasure {
    curves: Vec<Curve>,
    segments: Vec<Segment>,
    length: f32,
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn mid(a: Point, b: Point) -> Point {
    Point::new(lerp(a.x, b.x, 0.5), lerp(a.y, b.y, 0.5))
}

fn point_distance(a: Point, b: Point) -> f32 {
    ((b.x - a.x) * (b.x - a.x) + (b.y - a.y) * (b.y - a.y)).sqrt()
}

/// `cheap_dist_exceeds_limit`.
fn exceeds(p: Point, x: f32, y: f32) -> bool {
    (x - p.x).abs().max((y - p.y).abs()) > TOLERANCE
}

fn quad_too_curvy(p: &[Point; 3]) -> bool {
    let dx = p[1].x * 0.5 - (p[0].x + p[2].x) * 0.5 * 0.5;
    let dy = p[1].y * 0.5 - (p[0].y + p[2].y) * 0.5 * 0.5;
    dx.abs().max(dy.abs()) > TOLERANCE
}

fn cubic_too_curvy(p: &[Point; 4]) -> bool {
    exceeds(p[1], lerp(p[0].x, p[3].x, 1.0 / 3.0), lerp(p[0].y, p[3].y, 1.0 / 3.0))
        || exceeds(p[2], lerp(p[0].x, p[3].x, 2.0 / 3.0), lerp(p[0].y, p[3].y, 2.0 / 3.0))
}

/// `tspan_big_enough`.
fn span_big_enough(span: i32) -> bool {
    span >> 10 != 0
}

impl ContourMeasure {
    fn push(&mut self, distance: f32, prev: f32, curve: usize, t: i32) -> f32 {
        if distance > prev {
            self.segments.push(Segment { distance, curve, t });
        }
        distance
    }

    fn quad_segs(&mut self, p: [Point; 3], distance: f32, min_t: i32, max_t: i32, curve: usize) -> f32 {
        if span_big_enough(max_t - min_t) && quad_too_curvy(&p) {
            let (ab, bc) = (mid(p[0], p[1]), mid(p[1], p[2]));
            let abc = mid(ab, bc);
            let half = (min_t + max_t) >> 1;
            let d = self.quad_segs([p[0], ab, abc], distance, min_t, half, curve);
            self.quad_segs([abc, bc, p[2]], d, half, max_t, curve)
        } else {
            self.push(distance + point_distance(p[0], p[2]), distance, curve, max_t)
        }
    }

    fn cubic_segs(&mut self, p: [Point; 4], distance: f32, min_t: i32, max_t: i32, curve: usize) -> f32 {
        if span_big_enough(max_t - min_t) && cubic_too_curvy(&p) {
            // `SkChopCubicAtHalf`.
            let (ab, bc, cd) = (mid(p[0], p[1]), mid(p[1], p[2]), mid(p[2], p[3]));
            let (abc, bcd) = (mid(ab, bc), mid(bc, cd));
            let abcd = mid(abc, bcd);
            let half = (min_t + max_t) >> 1;
            let d = self.cubic_segs([p[0], ab, abc, abcd], distance, min_t, half, curve);
            self.cubic_segs([abcd, bcd, cd, p[3]], d, half, max_t, curve)
        } else {
            self.push(distance + point_distance(p[0], p[3]), distance, curve, max_t)
        }
    }

    /// The contour's length.
    pub fn length(&self) -> f32 {
        self.length
    }

    /// `getPosition`: the point `d` along the contour, pinned to its ends.
    pub fn position(&self, d: f32) -> Option<Point> {
        if !d.is_finite() || self.segments.is_empty() {
            return None;
        }
        let d = d.clamp(0.0, self.length);
        // `SkTKSearch`: the first segment whose running length reaches `d`.
        let index = self.segments.partition_point(|s| s.distance < d).min(self.segments.len() - 1);
        let seg = self.segments[index];
        let (mut start_t, mut start_d) = (0.0f32, 0.0f32);
        if index > 0 {
            let prev = self.segments[index - 1];
            start_d = prev.distance;
            if prev.curve == seg.curve {
                start_t = scalar_t(prev.t);
            }
        }
        let t = start_t + (scalar_t(seg.t) - start_t) * (d - start_d) / (seg.distance - start_d);
        Some(match self.curves[seg.curve] {
            Curve::Line([a, b]) => Point::new(lerp(a.x, b.x, t), lerp(a.y, b.y, t)),
            Curve::Quad([a, b, c]) => {
                // `SkQuadCoeff`: (A t + B) t + C.
                let (ax, bx, cx) = (c.x - 2.0 * b.x + a.x, 2.0 * (b.x - a.x), a.x);
                let (ay, by, cy) = (c.y - 2.0 * b.y + a.y, 2.0 * (b.y - a.y), a.y);
                Point::new((ax * t + bx) * t + cx, (ay * t + by) * t + cy)
            }
            Curve::Cubic([p0, p1, p2, p3]) => {
                // `SkCubicCoeff`: ((A t + B) t + C) t + D.
                let ax = p3.x + 3.0 * (p1.x - p2.x) - p0.x;
                let bx = 3.0 * (p2.x - 2.0 * p1.x + p0.x);
                let cx = 3.0 * (p1.x - p0.x);
                let ay = p3.y + 3.0 * (p1.y - p2.y) - p0.y;
                let by = 3.0 * (p2.y - 2.0 * p1.y + p0.y);
                let cy = 3.0 * (p1.y - p0.y);
                Point::new(((ax * t + bx) * t + cx) * t + p0.x, ((ay * t + by) * t + cy) * t + p0.y)
            }
        })
    }
}

/// `getScalarT`.
fn scalar_t(t: i32) -> f32 {
    t as f32 * (1.0 / MAX_T as f32)
}

/// `SkContourMeasureIter` with `forceClosed` false: the path's contours that have a length, in order. A contour
/// with a close verb gets its closing line.
pub fn contours(path: &Path) -> Vec<ContourMeasure> {
    let mut out = Vec::new();
    let mut current: Option<(ContourMeasure, Point, Point, f32, bool)> = None;
    let finish = |c: Option<(ContourMeasure, Point, Point, f32, bool)>, out: &mut Vec<ContourMeasure>| {
        if let Some((mut m, first, last, mut distance, closed)) = c {
            if closed {
                let index = m.curves.len();
                m.curves.push(Curve::Line([last, first]));
                distance = m.push(distance + point_distance(last, first), distance, index, MAX_T);
            }
            m.length = distance;
            if distance.is_finite() && !m.segments.is_empty() {
                out.push(m);
            }
        }
    };
    let pt = |p: tiny_skia::Point| Point::new(p.x, p.y);
    for segment in path.segments() {
        match segment {
            PathSegment::MoveTo(p) => {
                finish(current.take(), &mut out);
                let p = pt(p);
                current = Some((ContourMeasure { curves: Vec::new(), segments: Vec::new(), length: 0.0 }, p, p, 0.0, false));
            }
            PathSegment::LineTo(p) => {
                if let Some((m, _, last, distance, _)) = current.as_mut() {
                    let p = pt(p);
                    let index = m.curves.len();
                    m.curves.push(Curve::Line([*last, p]));
                    *distance = m.push(*distance + point_distance(*last, p), *distance, index, MAX_T);
                    *last = p;
                }
            }
            PathSegment::QuadTo(c, p) => {
                if let Some((m, _, last, distance, _)) = current.as_mut() {
                    let pts = [*last, pt(c), pt(p)];
                    let index = m.curves.len();
                    m.curves.push(Curve::Quad(pts));
                    *distance = m.quad_segs(pts, *distance, 0, MAX_T, index);
                    *last = pts[2];
                }
            }
            PathSegment::CubicTo(c0, c1, p) => {
                if let Some((m, _, last, distance, _)) = current.as_mut() {
                    let pts = [*last, pt(c0), pt(c1), pt(p)];
                    let index = m.curves.len();
                    m.curves.push(Curve::Cubic(pts));
                    *distance = m.cubic_segs(pts, *distance, 0, MAX_T, index);
                    *last = pts[3];
                }
            }
            PathSegment::Close => {
                if let Some((_, _, _, _, closed)) = current.as_mut() {
                    *closed = true;
                }
            }
        }
    }
    finish(current.take(), &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use tiny_skia::PathBuilder;

    #[test]
    fn a_line_measures_its_length_and_walks_it() {
        let mut pb = PathBuilder::new();
        pb.move_to(0.0, 0.0);
        pb.line_to(30.0, 40.0);
        let path = pb.finish().unwrap();
        let c = contours(&path);
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].length(), 50.0);
        assert_eq!(c[0].position(25.0), Some(Point::new(15.0, 20.0)));
        // Pinned to the ends.
        assert_eq!(c[0].position(80.0), Some(Point::new(30.0, 40.0)));
    }

    #[test]
    fn a_closed_contour_gets_its_closing_line_and_an_empty_one_is_skipped() {
        // A closed single point (no length) before the real contour.
        let mut pb = PathBuilder::new();
        pb.move_to(5.0, 5.0);
        pb.close();
        pb.move_to(0.0, 0.0);
        pb.line_to(10.0, 0.0);
        pb.line_to(10.0, 10.0);
        pb.close();
        let path = pb.finish().unwrap();
        assert_eq!(path.segments().filter(|s| matches!(s, PathSegment::MoveTo(_))).count(), 2);
        let c = contours(&path);
        assert_eq!(c.len(), 1);
        assert!((c[0].length() - (20.0 + 200f32.sqrt())).abs() < 1e-4);
    }

    #[test]
    fn a_curve_is_flattened_within_half_a_pixel() {
        // A quarter circle of radius 100 as one cubic: about 157 long.
        let k = 0.552_284_8 * 100.0;
        let mut pb = PathBuilder::new();
        pb.move_to(100.0, 0.0);
        pb.cubic_to(100.0, k, k, 100.0, 0.0, 100.0);
        let c = contours(&pb.finish().unwrap());
        let len = c[0].length();
        assert!((len - std::f32::consts::FRAC_PI_2 * 100.0).abs() < 0.5, "{len}");
        // Halfway along is near 45 degrees.
        let p = c[0].position(len / 2.0).unwrap();
        assert!((p.x - 70.71).abs() < 0.3 && (p.y - 70.71).abs() < 0.3, "{p:?}");
    }
}
