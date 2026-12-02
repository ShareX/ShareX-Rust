//! Skia's path construction for the shapes the effects draw (`SKPath.AddRect`, `AddRoundRect`, `AddOval`,
//! `AddCircle`), kept as Skia's verbs with its conics, so a fill through [`crate::scan`] sees the same edges and the
//! same point count as SkiaSharp's: Skia turns each conic into quads only when it builds the edges
//! (`SkEdgeBuilder`, `SkAutoConicToQuads` with a quarter pixel tolerance), and picks its rasterizer from the points
//! the path stores (`ShouldUseAAA`). tiny-skia turns conics into quads as they are added, with at least two quads
//! each, so small round shapes come out rounder there and its point count is larger.

use tiny_skia::Point;

/// One of Skia's path verbs with its points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Verb {
    Move(Point),
    Line(Point),
    Quad(Point, Point),
    Conic(Point, Point, f32),
    Cubic(Point, Point, Point),
    Close,
}

/// `SK_ScalarRoot2Over2`, the weight of a quarter circle's conic.
const ROOT2_OVER2: f32 = std::f32::consts::FRAC_1_SQRT_2;

/// A path as Skia builds it (`SkPath`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SkPath {
    pub verbs: Vec<Verb>,
    last_move: Option<Point>,
    /// A verb after `close` starts at the last move point (`injectMoveToIfNeeded`).
    needs_move: bool,
}

fn pt(x: f32, y: f32) -> Point {
    Point::from_xy(x, y)
}

/// `sk_float_midpoint`: the midpoint in doubles.
fn midpoint(a: f32, b: f32) -> f32 {
    ((a as f64 + b as f64) * 0.5) as f32
}

impl SkPath {
    pub fn new() -> Self {
        Self::default()
    }

    fn inject_move(&mut self) {
        if self.needs_move || self.verbs.is_empty() {
            let p = self.last_move.unwrap_or(pt(0.0, 0.0));
            self.move_to(p.x, p.y);
        }
    }

    pub fn move_to(&mut self, x: f32, y: f32) {
        self.verbs.push(Verb::Move(pt(x, y)));
        self.last_move = Some(pt(x, y));
        self.needs_move = false;
    }

    pub fn line_to(&mut self, x: f32, y: f32) {
        self.inject_move();
        self.verbs.push(Verb::Line(pt(x, y)));
    }

    pub fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.inject_move();
        self.verbs.push(Verb::Quad(pt(x1, y1), pt(x, y)));
    }

    /// `conicTo`: a weight that isn't above 0 is a line to the end, an infinite one lines through the control point,
    /// and a weight of 1 a quad.
    pub fn conic_to(&mut self, x1: f32, y1: f32, x: f32, y: f32, w: f32) {
        if w.is_nan() || w <= 0.0 {
            self.line_to(x, y);
        } else if !w.is_finite() {
            self.line_to(x1, y1);
            self.line_to(x, y);
        } else if w == 1.0 {
            self.quad_to(x1, y1, x, y);
        } else {
            self.inject_move();
            self.verbs.push(Verb::Conic(pt(x1, y1), pt(x, y), w));
        }
    }

    pub fn cubic_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.inject_move();
        self.verbs.push(Verb::Cubic(pt(x1, y1), pt(x2, y2), pt(x, y)));
    }

    /// `close`: only after a contour with a segment, or a lone move.
    pub fn close(&mut self) {
        if matches!(self.verbs.last(), Some(v) if !matches!(v, Verb::Close)) {
            self.verbs.push(Verb::Close);
        }
        self.needs_move = true;
    }

    /// A path of lines, quads and cubics as Skia would store it.
    pub fn from_path(path: &tiny_skia::Path) -> SkPath {
        let mut p = SkPath::new();
        for seg in path.segments() {
            match seg {
                tiny_skia::PathSegment::MoveTo(a) => p.move_to(a.x, a.y),
                tiny_skia::PathSegment::LineTo(a) => p.line_to(a.x, a.y),
                tiny_skia::PathSegment::QuadTo(c, a) => p.quad_to(c.x, c.y, a.x, a.y),
                tiny_skia::PathSegment::CubicTo(c1, c2, a) => p.cubic_to(c1.x, c1.y, c2.x, c2.y, a.x, a.y),
                tiny_skia::PathSegment::Close => p.close(),
            }
        }
        p
    }

    /// The rectangle's corners from the top left, clockwise (`SkPath_RectPointIterator`).
    fn rect_points(l: f32, t: f32, r: f32, b: f32) -> [Point; 4] {
        [pt(l, t), pt(r, t), pt(r, b), pt(l, b)]
    }

    /// `addRect(rect, kCW, start)` (`SKPath.AddRect` starts at 0).
    pub fn add_rect(&mut self, l: f32, t: f32, r: f32, b: f32, start: usize) {
        let pts = Self::rect_points(l, t, r, b);
        let p = pts[start % 4];
        self.move_to(p.x, p.y);
        for i in 1..4 {
            let p = pts[(start + i) % 4];
            self.line_to(p.x, p.y);
        }
        self.close();
    }

    /// `addOval(oval, kCW, start)` (`SKPath.AddOval` starts at 1): four conics of weight √2/2.
    pub fn add_oval(&mut self, l: f32, t: f32, r: f32, b: f32, start: usize) {
        let (cx, cy) = (midpoint(l, r), midpoint(t, b));
        let oval = [pt(cx, t), pt(r, cy), pt(cx, b), pt(l, cy)];
        let rect = Self::rect_points(l, t, r, b);
        let p = oval[start % 4];
        self.move_to(p.x, p.y);
        for i in 1..=4 {
            let (c, p) = (rect[(start + i) % 4], oval[(start + i) % 4]);
            self.conic_to(c.x, c.y, p.x, p.y, ROOT2_OVER2);
        }
        self.close();
    }

    /// `addCircle(x, y, r, kCW)` (`SKPath.AddCircle`, `SKCanvas.DrawCircle`): the oval from 1, nothing for a radius
    /// that isn't positive.
    pub fn add_circle(&mut self, x: f32, y: f32, r: f32) {
        if r > 0.0 {
            self.add_oval(x - r, y - r, x + r, y + r, 1);
        }
    }

    /// `addRoundRect(rect, rx, ry)` (`SKPath.AddRoundRect`, `SKCanvas.DrawRoundRect`): nothing for a negative radius,
    /// else `SkRRect::setRectXY` then `addRRect(rrect, kCW, 6)`: radii too large for a side are scaled down together,
    /// a zero radius is the rectangle from 3 and radii that fill it the oval from 3.
    pub fn add_round_rect(&mut self, l: f32, t: f32, r: f32, b: f32, rx: f32, ry: f32) {
        if rx < 0.0 || ry < 0.0 {
            return;
        }
        let (l, t, r, b) = (l.min(r), t.min(b), l.max(r), t.max(b));
        let (w, h) = (r - l, b - t);
        if !(w > 0.0 && h > 0.0) {
            self.add_rect(l, t, r, b, 3);
            return;
        }
        let (mut xr, mut yr) = if rx.is_finite() && ry.is_finite() { (rx, ry) } else { (0.0, 0.0) };
        if w < xr + xr || h < yr + yr {
            let scale = (w / (xr + xr)).min(h / (yr + yr));
            xr *= scale;
            yr *= scale;
        }
        if xr <= 0.0 || yr <= 0.0 {
            self.add_rect(l, t, r, b, 3);
            return;
        }
        if xr >= w * 0.5 && yr >= h * 0.5 {
            self.add_oval(l, t, r, b, 3);
            return;
        }
        // `SkPath_RRectPointIterator` from 6 and `SkPath_RectPointIterator` from 3: clockwise from an even index it
        // starts with a line, then a line and a conic, four times.
        let pts = [
            pt(l + xr, t),
            pt(r - xr, t),
            pt(r, t + yr),
            pt(r, b - yr),
            pt(r - xr, b),
            pt(l + xr, b),
            pt(l, b - yr),
            pt(l, t + yr),
        ];
        let corners = Self::rect_points(l, t, r, b);
        let (mut ri, mut ci) = (6usize, 3usize);
        self.move_to(pts[ri].x, pts[ri].y);
        for _ in 0..4 {
            ri = (ri + 1) % 8;
            self.line_to(pts[ri].x, pts[ri].y);
            ci = (ci + 1) % 4;
            ri = (ri + 1) % 8;
            let (c, p) = (corners[ci], pts[ri]);
            self.conic_to(c.x, c.y, p.x, p.y, ROOT2_OVER2);
        }
        self.close();
    }

    /// The path moved by (`dx`, `dy`) (`SkPath::transform` by a translation).
    pub fn translated(&self, dx: f32, dy: f32) -> SkPath {
        let m = |p: Point| pt(p.x + dx, p.y + dy);
        let verbs = self
            .verbs
            .iter()
            .map(|v| match *v {
                Verb::Move(p) => Verb::Move(m(p)),
                Verb::Line(p) => Verb::Line(m(p)),
                Verb::Quad(c, p) => Verb::Quad(m(c), m(p)),
                Verb::Conic(c, p, w) => Verb::Conic(m(c), m(p), w),
                Verb::Cubic(a, b, p) => Verb::Cubic(m(a), m(b), m(p)),
                Verb::Close => Verb::Close,
            })
            .collect();
        SkPath { verbs, last_move: self.last_move.map(m), needs_move: self.needs_move }
    }

    /// The path through an affine matrix (`SkPath::transform`, as `SkCanvas` maps a path to the device): each point
    /// mapped as `SkMatrix::Affine_vpts` does, `(x * sx + y * kx) + tx`, conic weights kept.
    pub fn transformed(&self, ts: tiny_skia::Transform) -> SkPath {
        if ts.is_identity() {
            return self.clone();
        }
        let m = |p: Point| pt(p.x * ts.sx + p.y * ts.kx + ts.tx, p.y * ts.sy + p.x * ts.ky + ts.ty);
        let verbs = self
            .verbs
            .iter()
            .map(|v| match *v {
                Verb::Move(p) => Verb::Move(m(p)),
                Verb::Line(p) => Verb::Line(m(p)),
                Verb::Quad(c, p) => Verb::Quad(m(c), m(p)),
                Verb::Conic(c, p, w) => Verb::Conic(m(c), m(p), w),
                Verb::Cubic(a, b, p) => Verb::Cubic(m(a), m(b), m(p)),
                Verb::Close => Verb::Close,
            })
            .collect();
        SkPath { verbs, last_move: self.last_move.map(m), needs_move: self.needs_move }
    }

    /// `SkPath::countPoints`: a move's point, a line's end, a quad's and a conic's two and a cubic's three.
    pub fn count_points(&self) -> usize {
        self.verbs
            .iter()
            .map(|v| match v {
                Verb::Move(_) | Verb::Line(_) => 1,
                Verb::Quad(..) | Verb::Conic(..) => 2,
                Verb::Cubic(..) => 3,
                Verb::Close => 0,
            })
            .sum()
    }

    /// The path with each conic as a quad on the same points: what Skia counts and walks for convexity, not what it
    /// fills.
    pub(crate) fn to_hull_path(&self) -> Option<tiny_skia::Path> {
        let mut pb = tiny_skia::PathBuilder::new();
        for v in &self.verbs {
            match *v {
                Verb::Move(p) => pb.move_to(p.x, p.y),
                Verb::Line(p) => pb.line_to(p.x, p.y),
                Verb::Quad(c, p) | Verb::Conic(c, p, _) => pb.quad_to(c.x, c.y, p.x, p.y),
                Verb::Cubic(c1, c2, p) => pb.cubic_to(c1.x, c1.y, c2.x, c2.y, p.x, p.y),
                Verb::Close => pb.close(),
            }
        }
        pb.finish()
    }

    /// The path with its conics as the quads Skia's edge builder makes of them, for [`crate::scan`]; `None` when
    /// it has fewer than two points.
    pub fn to_path(&self) -> Option<tiny_skia::Path> {
        let mut pb = tiny_skia::PathBuilder::new();
        let mut last = pt(0.0, 0.0);
        for v in &self.verbs {
            match *v {
                Verb::Move(p) => {
                    pb.move_to(p.x, p.y);
                    last = p;
                }
                Verb::Line(p) => {
                    pb.line_to(p.x, p.y);
                    last = p;
                }
                Verb::Quad(c, p) => {
                    pb.quad_to(c.x, c.y, p.x, p.y);
                    last = p;
                }
                Verb::Conic(c, p, w) => {
                    for q in conic_to_quads([last, c, p], w) {
                        pb.quad_to(q[1].x, q[1].y, q[2].x, q[2].y);
                    }
                    last = p;
                }
                Verb::Cubic(c1, c2, p) => {
                    pb.cubic_to(c1.x, c1.y, c2.x, c2.y, p.x, p.y);
                    last = p;
                }
                Verb::Close => pb.close(),
            }
        }
        pb.finish()
    }
}

/// `SkConic::kMaxConicToQuadPOW2`.
const MAX_CONIC_TO_QUAD_POW2: u32 = 5;

/// `SkAutoConicToQuads::computeQuads(pts, w, 0.25)`, the quads `SkEdgeBuilder` fills for a conic:
/// `SkConic::computeQuadPOW2` and `chopIntoQuadsPOW2`.
pub fn conic_to_quads(pts: [Point; 3], w: f32) -> Vec<[Point; 3]> {
    const TOL: f32 = 0.25;
    let finite = pts.iter().all(|p| p.x.is_finite() && p.y.is_finite());
    let mut pow2 = 0;
    if finite {
        let a = w - 1.0;
        let k = a / (4.0 * (2.0 + a));
        let x = k * (pts[0].x - 2.0 * pts[1].x + pts[2].x);
        let y = k * (pts[0].y - 2.0 * pts[1].y + pts[2].y);
        let mut error = (x * x + y * y).sqrt();
        while pow2 < MAX_CONIC_TO_QUAD_POW2 {
            if error <= TOL {
                break;
            }
            error *= 0.25;
            pow2 += 1;
        }
    }
    // The points after the start: two a quad.
    let mut out: Vec<Point> = Vec::with_capacity(2 << pow2);
    let mut lines = false;
    if pow2 == MAX_CONIC_TO_QUAD_POW2 {
        // An extreme weight: a first chop that makes a pair of lines is drawn as them.
        let (a, b) = chop(pts, w);
        // `SkPointPriv::EqualsWithinTolerance(p, q)`: the difference can't be normalized, so it is zero or not finite.
        let near = |p: Point, q: Point| {
            let (dx, dy) = (p.x - q.x, p.y - q.y);
            !(dx.is_finite() && dy.is_finite() && (dx != 0.0 || dy != 0.0))
        };
        if near(a.0[1], a.0[2]) && near(b.0[0], b.0[1]) {
            out.extend([a.0[1], a.0[1], a.0[1], b.0[2]]);
            pow2 = 1;
            lines = true;
        }
    }
    if !lines {
        subdivide(pts, w, pow2, &mut out);
    }
    if !out.iter().all(|p| p.x.is_finite() && p.y.is_finite()) {
        let n = out.len();
        for p in out.iter_mut().take(n - 1) {
            *p = pts[1];
        }
    }
    let mut quads = Vec::with_capacity(out.len() / 2);
    let mut start = pts[0];
    for pair in out.chunks_exact(2) {
        quads.push([start, pair[0], pair[1]]);
        start = pair[1];
    }
    quads
}

/// `SkConic::chop` (m119, not `SK_SUPPORT_LEGACY_CONIC_CHOP`): the halves at t = 1/2, each with the weight
/// `sqrt(1/2 + w/2)`. The terms are scaled before they are added, so the points can round differently from
/// `(p0 + 2 w p1 + p2) / (2 (1 + w))`.
fn chop(p: [Point; 3], w: f32) -> (([Point; 3], f32), ([Point; 3], f32)) {
    let scale = 1.0 / (1.0 + w);
    let ws = w * scale;
    let t0 = (p[0].x * scale, p[0].y * scale);
    let t1 = (p[1].x * ws, p[1].y * ws);
    let t2 = (p[2].x * scale, p[2].y * scale);
    let a = pt(t0.0 + t1.0, t0.1 + t1.1);
    let b = pt(t1.0 + t2.0, t1.1 + t2.1);
    let m = pt(0.5 * t0.0 + t1.0 + 0.5 * t2.0, 0.5 * t0.1 + t1.1 + 0.5 * t2.1);
    let nw = (0.5 + w * 0.5).sqrt();
    (([p[0], a, m], nw), ([m, b, p[2]], nw))
}

/// `(a - b) * (c - b) <= 0`: whether `b` lies between `a` and `c`.
fn between(a: f32, b: f32, c: f32) -> bool {
    (a - b) * (c - b) <= 0.0
}

/// `subdivide` in `SkGeometry.cpp`: chops `level` times, keeping each half's y in order where the conic's was.
fn subdivide(src: [Point; 3], w: f32, level: u32, out: &mut Vec<Point>) {
    if level == 0 {
        out.extend([src[1], src[2]]);
        return;
    }
    let ((mut d0, nw), (mut d1, _)) = chop(src, w);
    let (start_y, end_y) = (src[0].y, src[2].y);
    if between(start_y, src[1].y, end_y) {
        let mid_y = d0[2].y;
        if !between(start_y, mid_y, end_y) {
            let closer = if (mid_y - start_y).abs() < (mid_y - end_y).abs() { start_y } else { end_y };
            d0[2].y = closer;
            d1[0].y = closer;
        }
        if !between(start_y, d0[1].y, d0[2].y) {
            d0[1].y = start_y;
        }
        if !between(d1[0].y, d1[1].y, end_y) {
            d1[1].y = end_y;
        }
    }
    subdivide(d0, nw, level - 1, out);
    subdivide(d1, nw, level - 1, out);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_rect_has_skias_verbs_and_points() {
        let mut p = SkPath::new();
        p.add_round_rect(0.0, 0.0, 40.0, 30.0, 8.0, 8.0);
        // Move, four times a line and a conic, close.
        assert_eq!(p.verbs.len(), 10);
        assert_eq!(p.count_points(), 13);
        assert_eq!(p.verbs[0], Verb::Move(pt(0.0, 22.0)));
        assert_eq!(p.verbs[2], Verb::Conic(pt(0.0, 0.0), pt(8.0, 0.0), ROOT2_OVER2));
        // Radii that fill the rectangle make an oval, and a zero radius the rectangle.
        let mut o = SkPath::new();
        o.add_round_rect(0.0, 0.0, 10.0, 10.0, 20.0, 20.0);
        assert_eq!(o.count_points(), 9);
        let mut r = SkPath::new();
        r.add_round_rect(0.0, 0.0, 10.0, 10.0, 0.0, 0.0);
        assert_eq!(r.count_points(), 4);
    }

    #[test]
    fn odd_weights_follow_skia() {
        // An infinite weight lines through the control point; a huge finite one whose first chop isn't a pair of
        // exactly equal points is still split into 32 quads.
        let mut p = SkPath::new();
        p.move_to(0.0, 0.0);
        p.conic_to(10.0, 10.0, 20.0, 0.0, f32::INFINITY);
        assert_eq!(p.verbs[1..], [Verb::Line(pt(10.0, 10.0)), Verb::Line(pt(20.0, 0.0))]);
        assert_eq!(conic_to_quads([pt(0.0, 0.0), pt(0.0, 1000.0), pt(10.0, 0.0)], 1e5).len(), 32);
        // A flat conic's bounds are its control points', which the quads fall well short of.
        let mut c = SkPath::new();
        c.move_to(0.0, 0.0);
        c.conic_to(5.0, 200.0, 10.0, 0.0, 0.05);
        c.close();
        assert_eq!(c.to_hull_path().unwrap().bounds().height(), 200.0);
        assert!(c.to_path().unwrap().bounds().height() < 20.0);
        assert_eq!(c.translated(3.0, 4.0).verbs[1], Verb::Conic(pt(8.0, 204.0), pt(13.0, 4.0), 0.05));
    }

    #[test]
    fn small_conics_stay_one_quad() {
        // A quarter circle of radius 4 is within a quarter pixel of one quad; one of radius 100 needs eight (an error of 6.07, quartered three times).
        let q = conic_to_quads([pt(4.0, 0.0), pt(4.0, 4.0), pt(0.0, 4.0)], ROOT2_OVER2);
        assert_eq!(q.len(), 1);
        let q = conic_to_quads([pt(100.0, 0.0), pt(100.0, 100.0), pt(0.0, 100.0)], ROOT2_OVER2);
        assert_eq!(q.len(), 8);
        assert_eq!(q[0][0], pt(100.0, 0.0));
        assert_eq!(q[7][2], pt(0.0, 100.0));
    }
}
