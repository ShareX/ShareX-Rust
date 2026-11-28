//! Integer rectangles and points with SkiaSharp's `SKRectI` and `SKPointI` semantics, which the C# core uses
//! throughout. Two details differ from most rectangle types and are kept on purpose: a rectangle is empty only when
//! all four edges are 0 (`SKRectI.IsEmpty` is `this == Empty`), and [`RectI::union`] does not skip an empty side.

/// A rectangle from `left`/`top` (inclusive) to `right`/`bottom` (exclusive), as `SKRectI`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct RectI {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl RectI {
    /// `SKRectI.Empty`.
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

    /// True only for (0, 0, 0, 0), as `SKRectI.IsEmpty`.
    pub fn is_empty(&self) -> bool {
        *self == Self::EMPTY
    }

    /// `SKRectI.Union`: the smallest rectangle holding both, with no special case for an empty one.
    pub fn union(a: RectI, b: RectI) -> RectI {
        RectI {
            left: a.left.min(b.left),
            top: a.top.min(b.top),
            right: a.right.max(b.right),
            bottom: a.bottom.max(b.bottom),
        }
    }

    /// `SKRectI.Offset`.
    pub fn offset(&mut self, dx: i32, dy: i32) {
        self.left += dx;
        self.top += dy;
        self.right += dx;
        self.bottom += dy;
    }
}

/// `SKPointI`.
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_zero_rectangle_is_empty() {
        // Checked against SkiaSharp 3.119.4: (5,5,5,5) and (5,5,3,9) are not empty.
        assert!(RectI::EMPTY.is_empty());
        assert!(!RectI::new(5, 5, 5, 5).is_empty());
        assert!(!RectI::new(5, 5, 3, 9).is_empty());
    }

    #[test]
    fn union_keeps_an_empty_side() {
        // SKRectI.Union(Empty, (2,2,4,4)) is (0,0,4,4).
        assert_eq!(RectI::union(RectI::EMPTY, RectI::new(2, 2, 4, 4)), RectI::new(0, 0, 4, 4));
    }
}
