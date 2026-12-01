//! The analytic edge list of a path (`SkAnalyticEdgeBuilder`), with Skia m119's clipping of lines and curves to the
//! clip rectangle (`SkLineClipper`, `SkEdgeClipper`) and its path edge iteration (`SkPathEdgeIter`).

use super::edge::{Edge, EdgeType};
use super::geometry::*;
use super::Verb as PathVerb;
use tiny_skia::{Path, Point, Rect};

/// A segment of a contour, the closing line included (`SkPathEdgeIter`).
#[derive(Clone, Copy, Debug)]
pub enum PathEdge {
    Line([Point; 2]),
    Quad([Point; 3]),
    Cubic([Point; 4]),
}

/// `SkPathEdgeIter`: every line, quad and cubic of `path`, with a line back to the start of each contour that is
/// not closed.
pub fn path_edges(path: &Path) -> Vec<PathEdge> {
    let (verbs, points) = super::verbs_and_points(path);
    let (verbs, points) = (verbs.as_slice(), points.as_slice());
    let mut out = Vec::new();
    let (mut pi, mut move_to, mut needs_close) = (0usize, Point::zero(), false);
    let close = |out: &mut Vec<PathEdge>, last: Point, move_to: Point| out.push(PathEdge::Line([last, move_to]));
    for verb in verbs {
        match verb {
            PathVerb::Move => {
                if needs_close {
                    close(&mut out, points[pi - 1], move_to);
                    needs_close = false;
                }
                move_to = points[pi];
                pi += 1;
            }
            PathVerb::Close => {
                if needs_close {
                    close(&mut out, points[pi - 1], move_to);
                    needs_close = false;
                }
            }
            PathVerb::Line => {
                needs_close = true;
                out.push(PathEdge::Line([points[pi - 1], points[pi]]));
                pi += 1;
            }
            PathVerb::Quad => {
                needs_close = true;
                out.push(PathEdge::Quad([points[pi - 1], points[pi], points[pi + 1]]));
                pi += 2;
            }
            PathVerb::Cubic => {
                needs_close = true;
                out.push(PathEdge::Cubic([points[pi - 1], points[pi], points[pi + 1], points[pi + 2]]));
                pi += 3;
            }
        }
    }
    if needs_close {
        close(&mut out, points[pi - 1], move_to);
    }
    out
}

// --- SkLineClipper -------------------------------------------------------------------------------------------------

fn pin_unsorted(value: f64, mut l0: f64, mut l1: f64) -> f64 {
    if l1 < l0 {
        std::mem::swap(&mut l0, &mut l1);
    }
    if value < l0 {
        l0
    } else if value > l1 {
        l1
    } else {
        value
    }
}

fn pin_unsorted_f(value: f32, mut l0: f32, mut l1: f32) -> f32 {
    if l1 < l0 {
        std::mem::swap(&mut l0, &mut l1);
    }
    if value < l0 {
        l0
    } else if value > l1 {
        l1
    } else {
        value
    }
}

const NEARLY_ZERO: f32 = 1.0 / 4096.0;

pub(super) fn sect_with_horizontal(src: &[Point; 2], y: f32) -> f32 {
    let dy = src[1].y - src[0].y;
    if dy.abs() <= NEARLY_ZERO {
        (src[0].x + src[1].x) * 0.5
    } else {
        let (x0, y0, x1, y1) = (src[0].x as f64, src[0].y as f64, src[1].x as f64, src[1].y as f64);
        let result = x0 + (y as f64 - y0) * (x1 - x0) / (y1 - y0);
        pin_unsorted(result, x0, x1) as f32
    }
}

pub(super) fn sect_with_vertical(src: &[Point; 2], x: f32) -> f32 {
    let dx = src[1].x - src[0].x;
    if dx.abs() <= NEARLY_ZERO {
        (src[0].y + src[1].y) * 0.5
    } else {
        let (x0, y0, x1, y1) = (src[0].x as f64, src[0].y as f64, src[1].x as f64, src[1].y as f64);
        (y0 + (x as f64 - x0) * (y1 - y0) / (x1 - x0)) as f32
    }
}

fn sect_clamp_with_vertical(src: &[Point; 2], x: f32) -> f32 {
    pin_unsorted_f(sect_with_vertical(src, x), src[0].y, src[1].y)
}

/// `SkLineClipper::ClipLine`: the line cut to the clip's top and bottom, with the parts beyond its left and right
/// turned into vertical lines on those edges (the right ones dropped when `cull_right`).
pub fn clip_line(pts: [Point; 2], clip: &Rect, cull_right: bool, out: &mut Vec<[Point; 2]>) {
    let (i0, i1) = if pts[0].y < pts[1].y { (0, 1) } else { (1, 0) };
    if pts[i1].y <= clip.top() || pts[i0].y >= clip.bottom() {
        return;
    }
    let mut tmp = pts;
    if pts[i0].y < clip.top() {
        tmp[i0] = pt(sect_with_horizontal(&pts, clip.top()), clip.top());
    }
    if tmp[i1].y > clip.bottom() {
        tmp[i1] = pt(sect_with_horizontal(&pts, clip.bottom()), clip.bottom());
    }
    let (i0, i1, mut reverse) = if pts[0].x < pts[1].x { (0, 1, false) } else { (1, 0, true) };
    let mut result: Vec<Point>;
    if tmp[i1].x <= clip.left() {
        tmp[0].x = clip.left();
        tmp[1].x = clip.left();
        result = tmp.to_vec();
        reverse = false;
    } else if tmp[i0].x >= clip.right() {
        if cull_right {
            return;
        }
        tmp[0].x = clip.right();
        tmp[1].x = clip.right();
        result = tmp.to_vec();
        reverse = false;
    } else {
        result = Vec::with_capacity(4);
        if tmp[i0].x < clip.left() {
            result.push(pt(clip.left(), tmp[i0].y));
            result.push(pt(clip.left(), sect_clamp_with_vertical(&tmp, clip.left())));
        } else {
            result.push(tmp[i0]);
        }
        if tmp[i1].x > clip.right() {
            result.push(pt(clip.right(), sect_clamp_with_vertical(&tmp, clip.right())));
            result.push(pt(clip.right(), tmp[i1].y));
        } else {
            result.push(tmp[i1]);
        }
    }
    if reverse {
        result.reverse();
    }
    for w in result.windows(2) {
        out.push([w[0], w[1]]);
    }
}

// --- SkEdgeClipper -------------------------------------------------------------------------------------------------

struct Clipper<'a> {
    clip: Rect,
    cull_right: bool,
    out: &'a mut Vec<PathEdge>,
}

fn sort_increasing_y<const N: usize>(src: &[Point; N]) -> ([Point; N], bool) {
    if src[0].y > src[N - 1].y {
        let mut dst = *src;
        dst.reverse();
        (dst, true)
    } else {
        (*src, false)
    }
}

fn chop_mono_quad_at(c0: f32, c1: f32, c2: f32, target: f32) -> Option<f32> {
    let a = c0 - c1 - c1 + c2;
    let b = 2.0 * (c1 - c0);
    let c = c0 - target;
    let mut roots = [0.0; 2];
    (find_unit_quad_roots(a, b, c, &mut roots) > 0).then_some(roots[0])
}

fn chop_quad_in_y(pts: &mut [Point; 3], clip: &Rect) {
    if pts[0].y < clip.top() {
        if let Some(t) = chop_mono_quad_at(pts[0].y, pts[1].y, pts[2].y, clip.top()) {
            let mut tmp = chop_quad_at(pts, t);
            tmp[2].y = clip.top();
            tmp[3].y = tmp[3].y.max(clip.top());
            pts[0] = tmp[2];
            pts[1] = tmp[3];
        } else {
            for p in pts.iter_mut() {
                if p.y < clip.top() {
                    p.y = clip.top();
                }
            }
        }
    }
    if pts[2].y > clip.bottom() {
        if let Some(t) = chop_mono_quad_at(pts[0].y, pts[1].y, pts[2].y, clip.bottom()) {
            let mut tmp = chop_quad_at(pts, t);
            tmp[1].y = tmp[1].y.min(clip.bottom());
            tmp[2].y = clip.bottom();
            pts[1] = tmp[1];
            pts[2] = tmp[2];
        } else {
            for p in pts.iter_mut() {
                if p.y > clip.bottom() {
                    p.y = clip.bottom();
                }
            }
        }
    }
}

/// `mono_cubic_closestT`: the t whose coordinate is nearest `x`, by bisection.
fn mono_cubic_closest_t(src: [f32; 4], mut x: f32) -> f32 {
    let mut t = 0.5f32;
    let mut best_t = t;
    let mut step = 0.25f32;
    let d = src[0];
    let a = src[3] + 3.0 * (src[1] - src[2]) - d;
    let b = 3.0 * (src[2] - src[1] - src[1] + d);
    let c = 3.0 * (src[1] - d);
    x -= d;
    let mut closest = f32::MAX;
    loop {
        let loc = ((a * t + b) * t + c) * t;
        let dist = (loc - x).abs();
        if closest > dist {
            closest = dist;
            best_t = t;
        }
        let last_t = t;
        t += if loc < x { step } else { -step };
        step *= 0.5;
        if !(closest > 0.25 && last_t != t) {
            break;
        }
    }
    best_t
}

fn chop_mono_cubic_at(src: &[Point; 4], v: f32, vertical: bool) -> [Point; 7] {
    if let Some(dst) = super::cubics::chop_mono_cubic_at(src, v, vertical) {
        return dst;
    }
    let c = if vertical { src.map(|p| p.y) } else { src.map(|p| p.x) };
    chop_cubic_at(src, mono_cubic_closest_t(c, v))
}

fn chop_cubic_in_y(pts: &mut [Point; 4], clip: &Rect) {
    if pts[0].y < clip.top() {
        let mut tmp = chop_mono_cubic_at(pts, clip.top(), true);
        if tmp[3].y < clip.top() && tmp[4].y < clip.top() && tmp[5].y < clip.top() {
            let tmp2 = [tmp[3], tmp[4], tmp[5], tmp[6]];
            tmp = chop_mono_cubic_at(&tmp2, clip.top(), true);
        }
        tmp[3].y = clip.top();
        tmp[4].y = tmp[4].y.max(clip.top());
        pts[0] = tmp[3];
        pts[1] = tmp[4];
        pts[2] = tmp[5];
    }
    if pts[3].y > clip.bottom() {
        let mut tmp = chop_mono_cubic_at(pts, clip.bottom(), true);
        tmp[3].y = clip.bottom();
        tmp[2].y = tmp[2].y.min(clip.bottom());
        pts[1] = tmp[1];
        pts[2] = tmp[2];
        pts[3] = tmp[3];
    }
}

fn bounds_of(pts: &[Point]) -> (f32, f32, f32, f32) {
    let (mut l, mut t, mut r, mut b) = (pts[0].x, pts[0].y, pts[0].x, pts[0].y);
    for p in &pts[1..] {
        l = l.min(p.x);
        t = t.min(p.y);
        r = r.max(p.x);
        b = b.max(p.y);
    }
    (l, t, r, b)
}

impl Clipper<'_> {
    fn line(&mut self, p0: Point, p1: Point) {
        self.out.push(PathEdge::Line([p0, p1]));
    }

    fn vline(&mut self, x: f32, mut y0: f32, mut y1: f32, reverse: bool) {
        if reverse {
            std::mem::swap(&mut y0, &mut y1);
        }
        self.line(pt(x, y0), pt(x, y1));
    }

    fn quad(&mut self, pts: &[Point; 3], reverse: bool) {
        self.out.push(PathEdge::Quad(if reverse { [pts[2], pts[1], pts[0]] } else { *pts }));
    }

    fn cubic(&mut self, pts: &[Point; 4], reverse: bool) {
        self.out.push(PathEdge::Cubic(if reverse { [pts[3], pts[2], pts[1], pts[0]] } else { *pts }));
    }

    fn clip_line(&mut self, p0: Point, p1: Point) {
        let mut lines = Vec::new();
        clip_line([p0, p1], &self.clip, self.cull_right, &mut lines);
        for l in lines {
            self.line(l[0], l[1]);
        }
    }

    fn clip_mono_quad(&mut self, src: &[Point; 3]) {
        let clip = self.clip;
        let (mut pts, mut reverse) = sort_increasing_y(src);
        if pts[2].y <= clip.top() || pts[0].y >= clip.bottom() {
            return;
        }
        chop_quad_in_y(&mut pts, &clip);
        if pts[0].x > pts[2].x {
            pts.swap(0, 2);
            reverse = !reverse;
        }
        if pts[2].x <= clip.left() {
            self.vline(clip.left(), pts[0].y, pts[2].y, reverse);
            return;
        }
        if pts[0].x >= clip.right() {
            if !self.cull_right {
                self.vline(clip.right(), pts[0].y, pts[2].y, reverse);
            }
            return;
        }
        if pts[0].x < clip.left() {
            if let Some(t) = chop_mono_quad_at(pts[0].x, pts[1].x, pts[2].x, clip.left()) {
                let mut tmp = chop_quad_at(&pts, t);
                self.vline(clip.left(), tmp[0].y, tmp[2].y, reverse);
                tmp[2].x = clip.left();
                tmp[3].x = tmp[3].x.max(clip.left());
                pts[0] = tmp[2];
                pts[1] = tmp[3];
            } else {
                self.vline(clip.left(), pts[0].y, pts[2].y, reverse);
                return;
            }
        }
        if pts[2].x > clip.right() {
            if let Some(t) = chop_mono_quad_at(pts[0].x, pts[1].x, pts[2].x, clip.right()) {
                let mut tmp = chop_quad_at(&pts, t);
                tmp[1].x = tmp[1].x.min(clip.right());
                tmp[2].x = clip.right();
                self.quad(&[tmp[0], tmp[1], tmp[2]], reverse);
                self.vline(clip.right(), tmp[2].y, tmp[4].y, reverse);
            } else {
                pts[1].x = pts[1].x.min(clip.right());
                pts[2].x = pts[2].x.min(clip.right());
                self.quad(&pts, reverse);
            }
        } else {
            self.quad(&pts, reverse);
        }
    }

    fn clip_quad(&mut self, src: &[Point; 3]) {
        let (_, t, _, b) = bounds_of(src);
        if t >= self.clip.bottom() || b <= self.clip.top() {
            return;
        }
        let mut mono_y = [Point::zero(); 5];
        let count_y = chop_quad_at_y_extrema(src, &mut mono_y);
        for y in 0..=count_y {
            let q = [mono_y[y * 2], mono_y[y * 2 + 1], mono_y[y * 2 + 2]];
            let mut mono_x = [Point::zero(); 5];
            let count_x = chop_quad_at_x_extrema(&q, &mut mono_x);
            for x in 0..=count_x {
                self.clip_mono_quad(&[mono_x[x * 2], mono_x[x * 2 + 1], mono_x[x * 2 + 2]]);
            }
        }
    }

    fn clip_mono_cubic(&mut self, src: &[Point; 4]) {
        let clip = self.clip;
        let (mut pts, mut reverse) = sort_increasing_y(src);
        if pts[3].y <= clip.top() || pts[0].y >= clip.bottom() {
            return;
        }
        chop_cubic_in_y(&mut pts, &clip);
        if pts[0].x > pts[3].x {
            pts.swap(0, 3);
            pts.swap(1, 2);
            reverse = !reverse;
        }
        if pts[3].x <= clip.left() {
            self.vline(clip.left(), pts[0].y, pts[3].y, reverse);
            return;
        }
        if pts[0].x >= clip.right() {
            if !self.cull_right {
                self.vline(clip.right(), pts[0].y, pts[3].y, reverse);
            }
            return;
        }
        if pts[0].x < clip.left() {
            let mut tmp = chop_mono_cubic_at(&pts, clip.left(), false);
            self.vline(clip.left(), tmp[0].y, tmp[3].y, reverse);
            tmp[3].x = clip.left();
            tmp[4].x = tmp[4].x.max(clip.left());
            pts[0] = tmp[3];
            pts[1] = tmp[4];
            pts[2] = tmp[5];
        }
        if pts[3].x > clip.right() {
            let mut tmp = chop_mono_cubic_at(&pts, clip.right(), false);
            tmp[3].x = clip.right();
            tmp[2].x = tmp[2].x.min(clip.right());
            self.cubic(&[tmp[0], tmp[1], tmp[2], tmp[3]], reverse);
            self.vline(clip.right(), tmp[3].y, tmp[6].y, reverse);
        } else {
            self.cubic(&pts, reverse);
        }
    }

    fn clip_cubic(&mut self, src: &[Point; 4]) {
        let (l, t, r, b) = bounds_of(src);
        if b > self.clip.top() && t < self.clip.bottom() {
            let limit = (1 << 22) as f32;
            if l < -limit || t < -limit || r > limit || b > limit {
                self.clip_line(src[0], src[3]);
                return;
            }
            let mut mono_y = [Point::zero(); 10];
            let count_y = chop_cubic_at_y_extrema(src, &mut mono_y);
            for y in 0..=count_y {
                let c = [mono_y[y * 3], mono_y[y * 3 + 1], mono_y[y * 3 + 2], mono_y[y * 3 + 3]];
                let mut mono_x = [Point::zero(); 10];
                let count_x = chop_cubic_at_x_extrema(&c, &mut mono_x);
                for x in 0..=count_x {
                    self.clip_mono_cubic(&[mono_x[x * 3], mono_x[x * 3 + 1], mono_x[x * 3 + 2], mono_x[x * 3 + 3]]);
                }
            }
        }
    }
}

// --- SkAnalyticEdgeBuilder -----------------------------------------------------------------------------------------

enum Combine {
    No,
    Partial,
    Total,
}

/// `SkAnalyticEdgeBuilder::combineVertical`.
fn combine_vertical(edge: &Edge, last: &mut Edge) -> Combine {
    let approx = |a: i32, b: i32| a.wrapping_sub(b).wrapping_abs() < 0x100;
    if last.edge_type != EdgeType::Line || last.dx != 0 || edge.x != last.x {
        return Combine::No;
    }
    if edge.winding == last.winding {
        if edge.lower_y == last.upper_y {
            last.upper_y = edge.upper_y;
            last.y = last.upper_y;
            return Combine::Partial;
        }
        if approx(edge.upper_y, last.lower_y) {
            last.lower_y = edge.lower_y;
            return Combine::Partial;
        }
        return Combine::No;
    }
    if approx(edge.upper_y, last.upper_y) {
        if approx(edge.lower_y, last.lower_y) {
            return Combine::Total;
        }
        if edge.lower_y < last.lower_y {
            last.upper_y = edge.lower_y;
            last.y = last.upper_y;
            return Combine::Partial;
        }
        last.upper_y = last.lower_y;
        last.y = last.upper_y;
        last.lower_y = edge.lower_y;
        last.winding = edge.winding;
        return Combine::Partial;
    }
    if approx(edge.lower_y, last.lower_y) {
        if edge.upper_y > last.upper_y {
            last.lower_y = edge.upper_y;
            return Combine::Partial;
        }
        last.lower_y = last.upper_y;
        last.upper_y = edge.upper_y;
        last.y = last.upper_y;
        last.winding = edge.winding;
        return Combine::Partial;
    }
    Combine::No
}

fn add_line(list: &mut Vec<Edge>, p0: Point, p1: Point) {
    let Some(edge) = Edge::set_line(p0, p1) else { return };
    let combine = if edge.dx == 0 && edge.edge_type == EdgeType::Line && !list.is_empty() {
        combine_vertical(&edge, list.last_mut().unwrap())
    } else {
        Combine::No
    };
    match combine {
        Combine::Total => {
            list.pop();
        }
        Combine::Partial => {}
        Combine::No => list.push(edge),
    }
}

/// The path's segments as `SkEdgeBuilder::build` hands them to its edges: cut to `clip` by the clippers when given
/// (lines alone, as `buildPoly` does, when the path has nothing else), else with quads and cubics chopped where they
/// turn in y. `None` when a clipped point is not finite.
pub fn primitives(path: &Path, clip: Option<&Rect>, convex: bool) -> Option<Vec<PathEdge>> {
    let cull_right = !convex;
    let edges = path_edges(path);
    let mut out = Vec::new();
    match clip {
        Some(clip) if edges.iter().all(|e| matches!(e, PathEdge::Line(_))) => {
            for e in &edges {
                let PathEdge::Line(l) = e else { unreachable!() };
                let mut lines = Vec::new();
                clip_line(*l, clip, cull_right, &mut lines);
                out.extend(lines.into_iter().map(PathEdge::Line));
            }
        }
        Some(clip) => {
            let mut clipper = Clipper { clip: *clip, cull_right, out: &mut out };
            for e in &edges {
                match e {
                    PathEdge::Line(l) => clipper.clip_line(l[0], l[1]),
                    PathEdge::Quad(q) => clipper.clip_quad(q),
                    PathEdge::Cubic(c) => clipper.clip_cubic(c),
                }
            }
            let finite = |e: &PathEdge| match e {
                PathEdge::Line(p) => p.iter().all(|p| p.is_finite()),
                PathEdge::Quad(p) => p.iter().all(|p| p.is_finite()),
                PathEdge::Cubic(p) => p.iter().all(|p| p.is_finite()),
            };
            if !out.iter().all(finite) {
                return None;
            }
        }
        None => {
            for e in &edges {
                match e {
                    PathEdge::Line(l) => out.push(PathEdge::Line(*l)),
                    PathEdge::Quad(q) => {
                        let mut mono = [Point::zero(); 5];
                        let n = chop_quad_at_y_extrema(q, &mut mono);
                        for i in 0..=n {
                            out.push(PathEdge::Quad([mono[i * 2], mono[i * 2 + 1], mono[i * 2 + 2]]));
                        }
                    }
                    PathEdge::Cubic(c) => {
                        let mut mono = [Point::zero(); 10];
                        let n = chop_cubic_at_y_extrema(c, &mut mono);
                        for i in 0..=n {
                            out.push(PathEdge::Cubic([mono[i * 3], mono[i * 3 + 1], mono[i * 3 + 2], mono[i * 3 + 3]]));
                        }
                    }
                }
            }
        }
    }
    Some(out)
}

/// `SkEdgeBuilder::buildEdges` for analytic edges: the path's edges, clipped to `clip` when given, or `None` when a
/// clipped point is not finite.
pub fn build_edges(path: &Path, clip: Option<&Rect>, convex: bool) -> Option<Vec<Edge>> {
    let mut list = Vec::new();
    for e in primitives(path, clip, convex)? {
        match e {
            PathEdge::Line(p) => add_line(&mut list, p[0], p[1]),
            PathEdge::Quad(p) => list.extend(Edge::set_quadratic(&p)),
            PathEdge::Cubic(p) => list.extend(Edge::set_cubic(&p)),
        }
    }
    Some(list)
}
