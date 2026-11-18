//! Annotation outlines as tiny-skia paths, built the way the Avalonia visuals of ShareX build their geometry.

use sharex_annotate::{Annotation, ArrowStyle, BorderStyle, Kind, Point, Rect};
use tiny_skia::{LineCap, LineJoin, Path, PathBuilder, Stroke, StrokeDash};

/// A figure of a path: filled (closed) figures take the fill brush, every figure takes the stroke.
pub struct Figure {
    pub path: Path,
    pub filled: bool,
}

/// The pen of an annotation outline.
#[derive(Clone, Debug)]
pub struct Pen {
    pub width: f32,
    pub cap: LineCap,
    pub join: LineJoin,
    pub dash: Option<Vec<f32>>,
}

impl Pen {
    pub fn new(width: f32, cap: LineCap, join: LineJoin, border: BorderStyle) -> Self {
        let pattern = border.dash_pattern();
        let dash = (!pattern.is_empty()).then(|| pattern.iter().map(|d| d * width).collect());
        Pen { width, cap, join, dash }
    }

    pub fn to_stroke(&self) -> Stroke {
        Stroke {
            width: self.width,
            line_cap: self.cap,
            line_join: self.join,
            miter_limit: 10.0,
            dash: self.dash.as_ref().and_then(|d| StrokeDash::new(d.clone(), 0.0)),
        }
    }
}

fn pt(p: Point) -> tiny_skia::Point {
    tiny_skia::Point::from_xy(p.x, p.y)
}

/// A rectangle deflated by half the pen, as Avalonia's `Rectangle` and `Ellipse` shapes stroke inside bounds.
fn deflated(r: Rect, stroke: f32) -> Rect {
    let h = stroke / 2.0;
    let mut d = r.inflate(-h, -h);
    if d.width() < 0.0 {
        let c = r.center().x;
        d.left = c;
        d.right = c;
    }
    if d.height() < 0.0 {
        let c = r.center().y;
        d.top = c;
        d.bottom = c;
    }
    d
}

/// A rounded rectangle path (Avalonia `RectangleGeometry` with RadiusX/RadiusY).
pub fn rounded_rect(r: Rect, radius: f32) -> Option<Path> {
    if r.width() <= 0.0 && r.height() <= 0.0 {
        return None;
    }
    let rx = radius.min(r.width() / 2.0).max(0.0);
    let ry = radius.min(r.height() / 2.0).max(0.0);
    let mut pb = PathBuilder::new();
    if rx <= 0.0 || ry <= 0.0 {
        pb.push_rect(tiny_skia::Rect::from_ltrb(r.left, r.top, r.right.max(r.left + 0.001), r.bottom.max(r.top + 0.001))?);
        return pb.finish();
    }
    // Cubic approximation of quarter ellipses.
    const K: f32 = 0.552_284_8;
    let (l, t, rr, b) = (r.left, r.top, r.right, r.bottom);
    pb.move_to(l + rx, t);
    pb.line_to(rr - rx, t);
    pb.cubic_to(rr - rx + rx * K, t, rr, t + ry - ry * K, rr, t + ry);
    pb.line_to(rr, b - ry);
    pb.cubic_to(rr, b - ry + ry * K, rr - rx + rx * K, b, rr - rx, b);
    pb.line_to(l + rx, b);
    pb.cubic_to(l + rx - rx * K, b, l, b - ry + ry * K, l, b - ry);
    pb.line_to(l, t + ry);
    pb.cubic_to(l, t + ry - ry * K, l + rx - rx * K, t, l + rx, t);
    pb.close();
    pb.finish()
}

pub fn ellipse(r: Rect) -> Option<Path> {
    if r.width() <= 0.0 || r.height() <= 0.0 {
        return None;
    }
    PathBuilder::from_oval(tiny_skia::Rect::from_ltrb(r.left, r.top, r.right, r.bottom)?)
}

fn dot(center: Point) -> Option<Path> {
    PathBuilder::from_circle(center.x, center.y, 2.0)
}

/// Builds the figures and pen of an outline annotation. Effects and steps are drawn elsewhere.
pub fn outline(a: &Annotation) -> Option<(Vec<Figure>, Pen)> {
    let w = a.stroke_width;
    match &a.kind {
        Kind::Rectangle { corner_radius, border_style } => {
            let r = deflated(a.rect(), w);
            let path = rounded_rect(r, corner_radius.max(0.0))?;
            let pen = Pen::new(w, cap_for(*border_style), LineJoin::Miter, *border_style);
            Some((vec![Figure { path, filled: true }], pen))
        }
        Kind::Ellipse { border_style } => {
            let r = deflated(a.rect(), w);
            let path = ellipse(r).or_else(|| line_path(r.top_left(), r.bottom_right()))?;
            let pen = Pen::new(w, cap_for(*border_style), LineJoin::Miter, *border_style);
            Some((vec![Figure { path, filled: true }], pen))
        }
        Kind::Line { border_style, .. } => {
            let path = segment_path(a)?;
            let pen = Pen::new(w, cap_for(*border_style), LineJoin::Round, *border_style);
            Some((vec![Figure { path, filled: false }], pen))
        }
        Kind::Arrow { style, rounded_corners, .. } => {
            let (cap, join) = if *rounded_corners { (LineCap::Round, LineJoin::Round) } else { (LineCap::Butt, LineJoin::Miter) };
            let pen = Pen { width: w, cap, join, dash: None };
            Some((arrow_figures(a, *style, w * style.head_width_multiplier()), pen))
        }
        Kind::Freehand { points, border_style, arrow_head } => {
            let mut figures = Vec::new();
            figures.push(Figure { path: smoothed_path(points)?, filled: false });
            if *arrow_head {
                if let Some(head) = freehand_head(points, w) {
                    figures.push(head);
                }
            }
            let pen = Pen::new(w, cap_for(*border_style), LineJoin::Round, *border_style);
            Some((figures, pen))
        }
        _ => None,
    }
}

fn cap_for(border: BorderStyle) -> LineCap {
    if border.round_cap() { LineCap::Round } else { LineCap::Butt }
}

fn line_path(a: Point, b: Point) -> Option<Path> {
    let mut pb = PathBuilder::new();
    pb.move_to(a.x, a.y);
    pb.line_to(b.x, b.y);
    pb.finish()
}

fn segment_path(a: &Annotation) -> Option<Path> {
    let mut pb = PathBuilder::new();
    pb.move_to(a.start.x, a.start.y);
    if a.has_curve() {
        let c = a.quadratic_control();
        pb.quad_to(c.x, c.y, a.end.x, a.end.y);
    } else {
        pb.line_to(a.end.x, a.end.y);
    }
    pb.finish()
}

/// `FreehandAnnotation.CreateSmoothedGeometry`: quadratic segments through the midpoints.
pub fn smoothed_path(points: &[Point]) -> Option<Path> {
    if points.len() < 2 {
        return None;
    }
    let mut pb = PathBuilder::new();
    pb.move_to(points[0].x, points[0].y);
    if points.len() == 2 {
        pb.line_to(points[1].x, points[1].y);
    } else {
        let mid = points[0].midpoint(points[1]);
        pb.line_to(mid.x, mid.y);
        for i in 1..points.len() - 1 {
            let c = points[i];
            let next_mid = c.midpoint(points[i + 1]);
            pb.quad_to(c.x, c.y, next_mid.x, next_mid.y);
        }
        let last = points[points.len() - 1];
        pb.line_to(last.x, last.y);
    }
    pb.finish()
}

fn freehand_head(points: &[Point], width: f32) -> Option<Figure> {
    let half = width * 2.0;
    let tip = *points.last()?;
    let head_length = half * 3.0;
    let mut from = points[0];
    let mut travelled = 0.0;
    for i in (0..points.len() - 1).rev() {
        travelled += points[i + 1].distance(points[i]);
        if travelled >= head_length {
            from = points[i];
            break;
        }
    }
    let cap = cap_points(tip, tip - from, half)?;
    Some(Figure { path: cap_figure(tip, &cap)?, filled: true })
}

struct CapPoints {
    left: Point,
    right: Point,
    back_control: Point,
}

/// `ArrowAnnotation.ComputeArrowCapPointsFromTangent`.
fn cap_points(tip: Point, tangent: Point, half_width: f32) -> Option<CapPoints> {
    let len = tangent.length();
    if len <= 0.0 {
        return None;
    }
    let u = tangent * (1.0 / len);
    let perp = Point::new(-u.y, u.x);
    let head_length = half_width * 3.0;
    let base = tip - u * head_length;
    Some(CapPoints {
        left: base + perp * half_width,
        right: base - perp * half_width,
        back_control: tip - u * (half_width * 2.0),
    })
}

fn cap_figure(tip: Point, cap: &CapPoints) -> Option<Path> {
    let mut pb = PathBuilder::new();
    pb.move_to(tip.x, tip.y);
    pb.line_to(cap.left.x, cap.left.y);
    pb.quad_to(cap.back_control.x, cap.back_control.y, cap.right.x, cap.right.y);
    pb.close();
    pb.finish()
}

/// Head with straight back (`Basic` and `Line` styles): left and right base points.
fn straight_head(tip: Point, tangent: Point, half_width: f32) -> Option<(Point, Point)> {
    let len = tangent.length();
    if len <= 0.0 {
        return None;
    }
    let u = tangent * (1.0 / len);
    let perp = Point::new(-u.y, u.x);
    let base = tip - u * (half_width * 3.0);
    Some((base + perp * half_width, base - perp * half_width))
}

fn modern_wings(tip: Point, tangent: Point, head_size: f32) -> Option<(Point, Point)> {
    let len = tangent.length();
    if len <= 0.0 {
        return None;
    }
    let u = tangent * (1.0 / len);
    let perp = Point::new(-u.y, u.x);
    let head_height = head_size * 2.5;
    let wing = head_size * 1.5 * (std::f32::consts::PI / 5.14).tan();
    let base = tip - u * head_height;
    Some((base + perp * wing, base - perp * wing))
}

fn tangent_at_end(a: &Annotation) -> Point {
    let t = if a.has_curve() { a.end - a.quadratic_control() } else { a.end - a.start };
    if t.x.abs() < 0.001 && t.y.abs() < 0.001 { a.end - a.start } else { t }
}

fn tangent_at_start(a: &Annotation) -> Point {
    let t = if a.has_curve() { a.quadratic_control() - a.start } else { a.end - a.start };
    if t.x.abs() < 0.001 && t.y.abs() < 0.001 { a.end - a.start } else { t }
}

fn arrow_figures(a: &Annotation, style: ArrowStyle, head: f32) -> Vec<Figure> {
    let (start, end) = (a.start, a.end);
    let shaft = |figures: &mut Vec<Figure>| {
        if let Some(path) = segment_path(a) {
            figures.push(Figure { path, filled: false });
        }
    };
    let mut figures = Vec::new();
    let degenerate = start.distance(end) <= 0.0;
    if degenerate {
        if let Some(path) = dot(start) {
            figures.push(Figure { path, filled: true });
        }
        return figures;
    }
    match style {
        ArrowStyle::Classic | ArrowStyle::Double => {
            shaft(&mut figures);
            if style == ArrowStyle::Double {
                if let Some(cap) = cap_points(start, Point::ZERO - tangent_at_start(a), head) {
                    if let Some(path) = cap_figure(start, &cap) {
                        figures.push(Figure { path, filled: true });
                    }
                }
            }
            if let Some(cap) = cap_points(end, tangent_at_end(a), head) {
                if let Some(path) = cap_figure(end, &cap) {
                    figures.push(Figure { path, filled: true });
                }
            }
        }
        ArrowStyle::Basic => {
            shaft(&mut figures);
            if let Some((l, r)) = straight_head(end, tangent_at_end(a), head) {
                let mut pb = PathBuilder::new();
                pb.move_to(end.x, end.y);
                pb.line_to(l.x, l.y);
                pb.line_to(r.x, r.y);
                pb.close();
                if let Some(path) = pb.finish() {
                    figures.push(Figure { path, filled: true });
                }
            }
        }
        ArrowStyle::Line => {
            shaft(&mut figures);
            if let Some((l, r)) = straight_head(end, tangent_at_end(a), head) {
                let mut pb = PathBuilder::new();
                pb.move_to(l.x, l.y);
                pb.line_to(end.x, end.y);
                pb.line_to(r.x, r.y);
                if let Some(path) = pb.finish() {
                    figures.push(Figure { path, filled: false });
                }
            }
        }
        ArrowStyle::Modern => {
            // `ComputeArrowPoints`: a single closed outline of the tapered shaft and head.
            let d = end - start;
            let u = d * (1.0 / d.length());
            let perp = Point::new(-u.y, u.x);
            let head_height = head * 2.5;
            let base_width = head * 1.5;
            let wing = base_width * (std::f32::consts::PI / 5.14).tan();
            let shaft_width = base_width * 0.25;
            let base = end - u * head_height;
            let mut pb = PathBuilder::new();
            pb.move_to(start.x, start.y);
            let p = |q: Point| (q.x, q.y);
            let (x, y) = p(base + perp * shaft_width);
            pb.line_to(x, y);
            let (x, y) = p(base + perp * wing);
            pb.line_to(x, y);
            pb.line_to(end.x, end.y);
            let (x, y) = p(base - perp * wing);
            pb.line_to(x, y);
            let (x, y) = p(base - perp * shaft_width);
            pb.line_to(x, y);
            pb.close();
            if let Some(path) = pb.finish() {
                figures.push(Figure { path, filled: true });
            }
            let _ = modern_wings;
        }
    }
    figures
}

/// The outline of an effect or highlight region (rectangle or ellipse), unrotated.
pub fn region_path(r: Rect, ellipse_shape: bool) -> Option<Path> {
    if ellipse_shape { ellipse(r) } else { rounded_rect(r, 0.0) }
}

/// The step circle with its optional tail, as `StepControl`.
pub fn step_path(center: Point, radius: f32, tail: Option<Point>) -> Option<Path> {
    let mut pb = PathBuilder::new();
    let r = radius.max(1.0);
    pb.push_circle(center.x, center.y, r);
    if let Some(tip) = tail {
        let d = tip - center;
        let len = d.length();
        if len > r + 0.001 {
            let n = d * (1.0 / len);
            let perp = Point::new(-n.y, n.x);
            let projection = r * r / len;
            let offset = r * (len * len - r * r).sqrt() / len;
            let tangent_center = center + n * projection;
            let a = tangent_center + perp * offset;
            let b = tangent_center - perp * offset;
            pb.move_to(a.x, a.y);
            pb.line_to(tip.x, tip.y);
            pb.line_to(b.x, b.y);
            // Close through the circle center so the union with the circle has no gap.
            pb.line_to(center.x, center.y);
            pb.close();
        }
    }
    pb.finish()
}

#[allow(dead_code)]
fn _pt(p: Point) -> tiny_skia::Point {
    pt(p)
}
