//! Points, rectangles and the box geometry of text detection (`Geometry.cs`).

use std::ops::{Add, Sub};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

impl Point {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    pub fn length(self) -> f32 {
        self.x.hypot(self.y)
    }

    pub fn distance(self, other: Point) -> f32 {
        (self - other).length()
    }
}

impl Add for Point {
    type Output = Point;
    fn add(self, other: Point) -> Point {
        Point::new(self.x + other.x, self.y + other.y)
    }
}

impl Sub for Point {
    type Output = Point;
    fn sub(self, other: Point) -> Point {
        Point::new(self.x - other.x, self.y - other.y)
    }
}

/// A rectangle by its edges, as `SKRect`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl Rect {
    pub fn width(&self) -> f32 {
        self.right - self.left
    }

    pub fn height(&self) -> f32 {
        self.bottom - self.top
    }

    pub fn mid_y(&self) -> f32 {
        self.top + self.height() / 2.0
    }

    pub fn union(&self, other: &Rect) -> Rect {
        Rect {
            left: self.left.min(other.left),
            top: self.top.min(other.top),
            right: self.right.max(other.right),
            bottom: self.bottom.max(other.bottom),
        }
    }

    /// Whether the point is inside, the right and bottom edges left out (`SKRect.Contains`).
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }
}

pub fn bounds(points: &[Point]) -> Rect {
    let mut rect = Rect { left: f32::MAX, top: f32::MAX, right: f32::MIN, bottom: f32::MIN };
    for p in points {
        rect.left = rect.left.min(p.x);
        rect.top = rect.top.min(p.y);
        rect.right = rect.right.max(p.x);
        rect.bottom = rect.bottom.max(p.y);
    }
    rect
}

fn cross(origin: Point, a: Point, b: Point) -> f32 {
    (a.x - origin.x) * (b.y - origin.y) - (a.y - origin.y) * (b.x - origin.x)
}

/// Andrew's monotone chain. Returns the hull in counter-clockwise order (in y-up terms) without repeating the first
/// point.
pub fn convex_hull(mut points: Vec<Point>) -> Vec<Point> {
    if points.len() < 3 {
        return points;
    }
    points.sort_by(|a, b| if a.x != b.x { a.x.total_cmp(&b.x) } else { a.y.total_cmp(&b.y) });
    let mut hull: Vec<Point> = Vec::with_capacity(points.len() * 2);
    for &p in &points {
        while hull.len() >= 2 && cross(hull[hull.len() - 2], hull[hull.len() - 1], p) <= 0.0 {
            hull.pop();
        }
        hull.push(p);
    }
    let lower_count = hull.len() + 1;
    for &p in points.iter().rev().skip(1) {
        while hull.len() >= lower_count && cross(hull[hull.len() - 2], hull[hull.len() - 1], p) <= 0.0 {
            hull.pop();
        }
        hull.push(p);
    }
    hull.pop();
    hull
}

/// The smallest rotated rectangle around a convex hull, found by trying each hull edge as a side (rotating calipers).
/// Returns the four corners and the length of the shorter side.
pub fn min_area_rect(hull: &[Point]) -> ([Point; 4], f32) {
    match hull.len() {
        0 => return ([Point::default(); 4], 0.0),
        1 => return ([hull[0]; 4], 0.0),
        _ => {}
    }
    let mut best_area = f32::MAX;
    let mut best_axis = Point::new(1.0, 0.0);
    let (mut best_min_u, mut best_max_u, mut best_min_v, mut best_max_v) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
    for i in 0..hull.len() {
        let edge = hull[(i + 1) % hull.len()] - hull[i];
        let length = edge.length();
        if length < 1e-6 {
            continue;
        }
        let axis = Point::new(edge.x / length, edge.y / length);
        let (mut min_u, mut max_u, mut min_v, mut max_v) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
        for p in hull {
            let u = p.x * axis.x + p.y * axis.y;
            let v = p.y * axis.x - p.x * axis.y;
            min_u = min_u.min(u);
            max_u = max_u.max(u);
            min_v = min_v.min(v);
            max_v = max_v.max(v);
        }
        let area = (max_u - min_u) * (max_v - min_v);
        if area < best_area {
            best_area = area;
            best_axis = axis;
            (best_min_u, best_max_u, best_min_v, best_max_v) = (min_u, max_u, min_v, max_v);
        }
    }
    let corner = |u: f32, v: f32| Point::new(u * best_axis.x - v * best_axis.y, u * best_axis.y + v * best_axis.x);
    let corners = [
        corner(best_min_u, best_min_v),
        corner(best_max_u, best_min_v),
        corner(best_max_u, best_max_v),
        corner(best_min_u, best_max_v),
    ];
    (order_box(corners), (best_max_u - best_min_u).min(best_max_v - best_min_v))
}

/// Orders the corners of a rectangle as top-left, top-right, bottom-right, bottom-left, the same way PaddleOCR does:
/// the two leftmost points are the left side and the higher of each pair is the top.
pub fn order_box(corners: [Point; 4]) -> [Point; 4] {
    let mut sorted = corners;
    sorted.sort_by(|a, b| a.x.total_cmp(&b.x));
    let (top_left, bottom_left) = if sorted[0].y <= sorted[1].y { (sorted[0], sorted[1]) } else { (sorted[1], sorted[0]) };
    let (top_right, bottom_right) = if sorted[2].y <= sorted[3].y { (sorted[2], sorted[3]) } else { (sorted[3], sorted[2]) };
    [top_left, top_right, bottom_right, bottom_left]
}

/// Grows a rectangle outwards by the distance PaddleOCR's unclip uses (area * ratio / perimeter). Offsetting a
/// rectangle with rounded corners and taking the smallest rectangle around the result gives the same rectangle grown
/// by that distance on every side.
pub fn unclip(corners: [Point; 4], unclip_ratio: f32) -> ([Point; 4], f32) {
    let center = Point::new(
        (corners[0].x + corners[1].x + corners[2].x + corners[3].x) / 4.0,
        (corners[0].y + corners[1].y + corners[2].y + corners[3].y) / 4.0,
    );
    let width_vector = corners[1] - corners[0];
    let height_vector = corners[3] - corners[0];
    let width = width_vector.length();
    let height = height_vector.length();
    let perimeter = 2.0 * (width + height);
    if perimeter < 1e-6 || width < 1e-6 || height < 1e-6 {
        return (corners, 0.0);
    }
    let distance = width * height * unclip_ratio / perimeter;
    let width_axis = Point::new(width_vector.x / width, width_vector.y / width);
    let height_axis = Point::new(height_vector.x / height, height_vector.y / height);
    let half_width = width / 2.0 + distance;
    let half_height = height / 2.0 + distance;
    let corner = |u: f32, v: f32| {
        Point::new(center.x + width_axis.x * u + height_axis.x * v, center.y + width_axis.y * u + height_axis.y * v)
    };
    let result = [
        corner(-half_width, -half_height),
        corner(half_width, -half_height),
        corner(half_width, half_height),
        corner(-half_width, half_height),
    ];
    (order_box(result), half_width.min(half_height) * 2.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(x: f32, y: f32) -> Point {
        Point::new(x, y)
    }

    #[test]
    fn hull_drops_inner_and_collinear_points() {
        let hull = convex_hull(vec![p(0.0, 0.0), p(2.0, 0.0), p(1.0, 0.0), p(2.0, 2.0), p(0.0, 2.0), p(1.0, 1.0)]);
        assert_eq!(hull, vec![p(0.0, 0.0), p(2.0, 0.0), p(2.0, 2.0), p(0.0, 2.0)]);
    }

    #[test]
    fn min_area_rect_of_an_upright_rectangle() {
        let hull = convex_hull(vec![p(1.0, 1.0), p(5.0, 1.0), p(5.0, 3.0), p(1.0, 3.0)]);
        let (corners, short_side) = min_area_rect(&hull);
        assert_eq!(corners, [p(1.0, 1.0), p(5.0, 1.0), p(5.0, 3.0), p(1.0, 3.0)]);
        assert_eq!(short_side, 2.0);
    }

    #[test]
    fn min_area_rect_of_a_rotated_rectangle() {
        // A 4 x 2 rectangle turned 45 degrees.
        let s = std::f32::consts::FRAC_1_SQRT_2;
        let points = vec![p(0.0, 0.0), p(4.0 * s, 4.0 * s), p(4.0 * s - 2.0 * s, 4.0 * s + 2.0 * s), p(-2.0 * s, 2.0 * s)];
        let (corners, short_side) = min_area_rect(&convex_hull(points));
        assert!((short_side - 2.0).abs() < 1e-4);
        assert!((corners[0].distance(corners[1]).max(corners[1].distance(corners[2])) - 4.0).abs() < 1e-4);
    }

    #[test]
    fn order_box_starts_top_left_and_goes_clockwise() {
        assert_eq!(
            order_box([p(5.0, 3.0), p(1.0, 1.0), p(1.0, 3.0), p(5.0, 1.0)]),
            [p(1.0, 1.0), p(5.0, 1.0), p(5.0, 3.0), p(1.0, 3.0)]
        );
    }

    #[test]
    fn unclip_grows_every_side_by_the_paddle_distance() {
        // 10 x 4 box, ratio 1.5: distance = 40 * 1.5 / 28.
        let (corners, short_side) = unclip([p(0.0, 0.0), p(10.0, 0.0), p(10.0, 4.0), p(0.0, 4.0)], 1.5);
        let d = 40.0 * 1.5 / 28.0;
        assert!((corners[0].x + d).abs() < 1e-4 && (corners[0].y + d).abs() < 1e-4);
        assert!((corners[2].x - 10.0 - d).abs() < 1e-4 && (corners[2].y - 4.0 - d).abs() < 1e-4);
        assert!((short_side - (4.0 + 2.0 * d)).abs() < 1e-4);
    }

    #[test]
    fn rect_contains_leaves_out_right_and_bottom_edges() {
        let r = bounds(&[p(0.0, 0.0), p(2.0, 2.0)]);
        assert!(r.contains(0.0, 0.0) && r.contains(1.9, 1.9));
        assert!(!r.contains(2.0, 1.0) && !r.contains(1.0, 2.0));
    }
}
