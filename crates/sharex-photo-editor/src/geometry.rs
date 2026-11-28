//! Integer and float rectangles and points with the semantics of SkiaSharp's `SKRectI`, `SKRect` and `SKPointI`, which
//! the C# core relies on: a rectangle is empty only when it is all zeros (`IsEmpty => this == Empty`), intersecting
//! rectangles that do not touch gives the empty rectangle, touching ones give a zero-width rectangle, and a union does
//! not skip empty rectangles.

/// An integer point (`SKPointI`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct PointI {
    pub x: i32,
    pub y: i32,
}

impl PointI {
    pub const fn new(x: i32, y: i32) -> Self {
        Self { x, y }
    }
}

/// An integer rectangle, left and top inclusive, right and bottom exclusive (`SKRectI`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct RectI {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl RectI {
    pub const EMPTY: RectI = RectI { left: 0, top: 0, right: 0, bottom: 0 };

    pub const fn new(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self { left, top, right, bottom }
    }

    /// `SKRectI.Create(x, y, width, height)`.
    pub const fn from_xywh(x: i32, y: i32, width: i32, height: i32) -> Self {
        Self { left: x, top: y, right: x + width, bottom: y + height }
    }

    pub const fn width(&self) -> i32 {
        self.right - self.left
    }

    pub const fn height(&self) -> i32 {
        self.bottom - self.top
    }

    /// `SKRectI.IsEmpty`: true only for the all-zero rectangle, as in SkiaSharp.
    pub fn is_empty(&self) -> bool {
        *self == Self::EMPTY
    }

    /// `SKRectI.Intersect`: the overlap, or the empty rectangle when the two do not touch.
    pub fn intersect(&mut self, other: RectI) {
        *self = Self::intersection(*self, other);
    }

    pub fn intersection(a: RectI, b: RectI) -> RectI {
        let touches = a.left <= b.right && a.right >= b.left && a.top <= b.bottom && a.bottom >= b.top;
        if !touches {
            return Self::EMPTY;
        }
        RectI::new(a.left.max(b.left), a.top.max(b.top), a.right.min(b.right), a.bottom.min(b.bottom))
    }

    /// `SKRectI.IntersectsWith`: the two overlap by at least one pixel.
    pub fn intersects_with(&self, other: RectI) -> bool {
        self.left < other.right && self.right > other.left && self.top < other.bottom && self.bottom > other.top
    }

    /// `SKRectI.Union`: the bounding rectangle, empty rectangles included.
    pub fn union(a: RectI, b: RectI) -> RectI {
        RectI::new(a.left.min(b.left), a.top.min(b.top), a.right.max(b.right), a.bottom.max(b.bottom))
    }

    pub fn inflate(&mut self, dx: i32, dy: i32) {
        self.left -= dx;
        self.top -= dy;
        self.right += dx;
        self.bottom += dy;
    }

    pub fn offset(&mut self, dx: i32, dy: i32) {
        self.left += dx;
        self.top += dy;
        self.right += dx;
        self.bottom += dy;
    }

    pub fn to_rect(self) -> Rect {
        Rect::new(self.left as f32, self.top as f32, self.right as f32, self.bottom as f32)
    }
}

/// A float rectangle (`SKRect`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl Rect {
    pub const EMPTY: Rect = Rect { left: 0.0, top: 0.0, right: 0.0, bottom: 0.0 };

    pub const fn new(left: f32, top: f32, right: f32, bottom: f32) -> Self {
        Self { left, top, right, bottom }
    }

    pub fn from_xywh(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self { left: x, top: y, right: x + width, bottom: y + height }
    }

    pub fn width(&self) -> f32 {
        self.right - self.left
    }

    pub fn height(&self) -> f32 {
        self.bottom - self.top
    }

    pub fn mid_x(&self) -> f32 {
        self.left + self.width() / 2.0
    }

    pub fn mid_y(&self) -> f32 {
        self.top + self.height() / 2.0
    }

    /// `SKRect.IsEmpty`: true only for the all-zero rectangle, as in SkiaSharp.
    pub fn is_empty(&self) -> bool {
        *self == Self::EMPTY
    }

    pub fn union(a: Rect, b: Rect) -> Rect {
        Rect::new(a.left.min(b.left), a.top.min(b.top), a.right.max(b.right), a.bottom.max(b.bottom))
    }

    pub fn inflate(&mut self, dx: f32, dy: f32) {
        self.left -= dx;
        self.top -= dy;
        self.right += dx;
        self.bottom += dy;
    }

    pub fn offset(&mut self, dx: f32, dy: f32) {
        self.left += dx;
        self.top += dy;
        self.right += dx;
        self.bottom += dy;
    }

    /// `SKRectI.Round`: each edge rounded half to even, as `MathF.Round` does.
    pub fn round(&self) -> RectI {
        RectI::new(round_i(self.left), round_i(self.top), round_i(self.right), round_i(self.bottom))
    }
}

/// `MathF.Round` (half to even) as an integer.
pub fn round_i(v: f32) -> i32 {
    v.round_ties_even() as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rect_semantics_match_skiasharp() {
        // Checked against SkiaSharp 3.119.4.
        assert!(!RectI::new(5, 5, 5, 10).is_empty());
        let mut touch = RectI::new(0, 0, 4, 4);
        touch.intersect(RectI::new(4, 0, 8, 4));
        assert_eq!(touch, RectI::new(4, 0, 4, 4));
        let mut apart = RectI::new(0, 0, 4, 4);
        apart.intersect(RectI::new(6, 0, 8, 4));
        assert!(apart.is_empty());
        assert_eq!(RectI::union(RectI::EMPTY, RectI::new(2, 2, 4, 4)), RectI::new(0, 0, 4, 4));
        assert!(!RectI::new(0, 0, 4, 4).intersects_with(RectI::new(4, 0, 8, 4)));
    }
}
