//! A hard-edged selection the size of the sprite (`Core/SelectionMask.cs`). Masks never change; every operation gives
//! a new one, and an operation whose result selects nothing gives `None`.

use std::sync::{Arc, OnceLock};

use crate::geometry::RectI;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum SelectionMode {
    #[default]
    Replace,
    Add,
    Subtract,
    Intersect,
}

/// A horizontal or vertical piece of the selection edge on pixel boundaries: `(x0, y0, x1, y1)`.
pub type Segment = (i32, i32, i32, i32);

#[derive(Clone, Debug)]
pub struct SelectionMask {
    width: i32,
    height: i32,
    data: Vec<bool>,
    bounds: RectI,
    outline: OnceLock<Vec<Segment>>,
}

impl PartialEq for SelectionMask {
    fn eq(&self, other: &Self) -> bool {
        self.width == other.width && self.height == other.height && self.data == other.data
    }
}

impl Eq for SelectionMask {}

impl SelectionMask {
    /// A mask over `width * height` flags, row by row. Panics when the length does not match.
    pub fn new(width: i32, height: i32, data: Vec<bool>) -> Self {
        assert!(width >= 0 && height >= 0 && data.len() == width as usize * height as usize, "mask size does not match");
        let bounds = compute_bounds(width, height, &data);
        Self { width, height, data, bounds, outline: OnceLock::new() }
    }

    pub fn width(&self) -> i32 {
        self.width
    }

    pub fn height(&self) -> i32 {
        self.height
    }

    pub fn data(&self) -> &[bool] {
        &self.data
    }

    /// The smallest rectangle holding every selected pixel; [`RectI::EMPTY`] when nothing is selected.
    pub fn bounds(&self) -> RectI {
        self.bounds
    }

    pub fn is_empty(&self) -> bool {
        self.bounds.is_empty()
    }

    /// Whether a pixel is selected; outside the mask is never selected.
    pub fn get(&self, x: i32, y: i32) -> bool {
        (x as u32) < self.width as u32 && (y as u32) < self.height as u32 && self.data[(y * self.width + x) as usize]
    }

    pub fn all(width: i32, height: i32) -> Self {
        Self::new(width, height, vec![true; (width * height) as usize])
    }

    pub fn from_rect(width: i32, height: i32, rect: RectI) -> Self {
        let mut data = vec![false; (width * height) as usize];
        let (x0, y0, x1, y1) = (rect.left.max(0), rect.top.max(0), width.min(rect.right), height.min(rect.bottom));
        for y in y0..y1 {
            for x in x0..x1 {
                data[(y * width + x) as usize] = true;
            }
        }
        Self::new(width, height, data)
    }

    /// The pixels of an ellipse that fits the rectangle (right and bottom exclusive), as the ellipse selection tool.
    pub fn from_ellipse(width: i32, height: i32, rect: RectI) -> Self {
        let mut data = vec![false; (width * height) as usize];
        if rect.width() > 0 && rect.height() > 0 {
            crate::raster::ellipse(rect.left, rect.top, rect.right - 1, rect.bottom - 1, true, &mut |x, y| {
                if (x as u32) < width as u32 && (y as u32) < height as u32 {
                    data[(y * width + x) as usize] = true;
                }
            });
        }
        Self::new(width, height, data)
    }

    /// The pixels of a polygon, filled with the even-odd rule and its outline, as the lasso tool.
    pub fn from_polygon(width: i32, height: i32, points: &[crate::geometry::PointI]) -> Self {
        let mut data = vec![false; (width * height) as usize];
        crate::raster::fill_polygon(points, &mut |x, y| {
            if (x as u32) < width as u32 && (y as u32) < height as u32 {
                data[(y * width + x) as usize] = true;
            }
        });
        Self::new(width, height, data)
    }

    /// Combines a new selection with an existing one. `None` when the result selects nothing.
    pub fn combine(current: Option<&SelectionMask>, added: &SelectionMask, mode: SelectionMode) -> Option<SelectionMask> {
        match current {
            Some(current) if mode != SelectionMode::Replace => Self::combine_with(current, added, mode),
            // With no selection, Subtract and Intersect select nothing.
            None if matches!(mode, SelectionMode::Subtract | SelectionMode::Intersect) => None,
            _ => {
                if added.is_empty() {
                    None
                } else {
                    Some(added.clone())
                }
            }
        }
    }

    fn combine_with(current: &SelectionMask, added: &SelectionMask, mode: SelectionMode) -> Option<SelectionMask> {
        let data = current
            .data
            .iter()
            .zip(&added.data)
            .map(|(&a, &b)| match mode {
                SelectionMode::Add => a || b,
                SelectionMode::Subtract => a && !b,
                SelectionMode::Intersect => a && b,
                SelectionMode::Replace => b,
            })
            .collect();
        non_empty(SelectionMask::new(current.width, current.height, data))
    }

    pub fn invert(&self) -> Option<SelectionMask> {
        non_empty(SelectionMask::new(self.width, self.height, self.data.iter().map(|v| !v).collect()))
    }

    pub fn offset(&self, dx: i32, dy: i32) -> Option<SelectionMask> {
        self.resized(self.width, self.height, dx, dy)
    }

    /// Expands (positive) or contracts (negative) the selection by a number of pixels.
    pub fn grow(&self, amount: i32, diagonal: bool) -> Option<SelectionMask> {
        let (w, h) = (self.width, self.height);
        let mut data = self.data.clone();
        let grow = amount > 0;
        for _ in 0..amount.unsigned_abs() {
            let mut next = data.clone();
            for y in 0..h {
                for x in 0..w {
                    let i = (y * w + x) as usize;
                    if data[i] == grow {
                        continue;
                    }
                    let mut hit = false;
                    'search: for oy in -1..=1 {
                        for ox in -1..=1 {
                            if (ox == 0 && oy == 0) || (!diagonal && ox != 0 && oy != 0) {
                                continue;
                            }
                            let (nx, ny) = (x + ox, y + oy);
                            // Outside the sprite counts as unselected, so contracting also eats in from the edges.
                            let value = (nx as u32) < w as u32 && (ny as u32) < h as u32 && data[(ny * w + nx) as usize];
                            if value == grow {
                                hit = true;
                                break 'search;
                            }
                        }
                    }
                    if hit {
                        next[i] = grow;
                    }
                }
            }
            data = next;
        }
        non_empty(SelectionMask::new(w, h, data))
    }

    /// Keeps only a band of the given width along the inside of the selection edge. When nothing is left inside the
    /// band, this same mask comes back (the same `Arc`, as C# returns `this`), which the window takes as "no change".
    pub fn border(self: &Arc<Self>, width: i32) -> Option<Arc<SelectionMask>> {
        match self.grow(-width, false) {
            None => Some(self.clone()),
            Some(inner) => Self::combine(Some(self), &inner, SelectionMode::Subtract).map(Arc::new),
        }
    }

    /// The same selection on a sprite of another size, shifted by an offset.
    pub fn resized(&self, width: i32, height: i32, dx: i32, dy: i32) -> Option<SelectionMask> {
        let mut data = vec![false; (width * height) as usize];
        let b = self.bounds;
        for y in b.top..b.bottom {
            let ny = y + dy;
            if (ny as u32) >= height as u32 {
                continue;
            }
            for x in b.left..b.right {
                let nx = x + dx;
                if (nx as u32) < width as u32 && self.data[(y * self.width + x) as usize] {
                    data[(ny * width + nx) as usize] = true;
                }
            }
        }
        non_empty(SelectionMask::new(width, height, data))
    }

    /// The selection edge as merged horizontal and vertical segments on pixel boundaries: the horizontal ones first,
    /// row by row, then the vertical ones, column by column.
    pub fn outline(&self) -> &[Segment] {
        self.outline.get_or_init(|| {
            let b = self.bounds;
            let mut segments = Vec::new();
            for y in b.top..=b.bottom {
                let mut start = -1;
                for x in b.left..=b.right {
                    let edge = x < b.right && self.get(x, y - 1) != self.get(x, y);
                    if edge && start < 0 {
                        start = x;
                    } else if !edge && start >= 0 {
                        segments.push((start, y, x, y));
                        start = -1;
                    }
                }
            }
            for x in b.left..=b.right {
                let mut start = -1;
                for y in b.top..=b.bottom {
                    let edge = y < b.bottom && self.get(x - 1, y) != self.get(x, y);
                    if edge && start < 0 {
                        start = y;
                    } else if !edge && start >= 0 {
                        segments.push((x, start, x, y));
                        start = -1;
                    }
                }
            }
            segments
        })
    }
}

fn non_empty(mask: SelectionMask) -> Option<SelectionMask> {
    if mask.is_empty() { None } else { Some(mask) }
}

fn compute_bounds(width: i32, height: i32, data: &[bool]) -> RectI {
    let (mut min_x, mut min_y, mut max_x, mut max_y) = (width, height, -1, -1);
    for y in 0..height {
        let row = (y * width) as usize;
        for x in 0..width {
            if !data[row + x as usize] {
                continue;
            }
            min_x = min_x.min(x);
            max_x = max_x.max(x);
            min_y = min_y.min(y);
            max_y = y;
        }
    }
    if max_x < 0 { RectI::EMPTY } else { RectI::new(min_x, min_y, max_x + 1, max_y + 1) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn border_with_nothing_inside_is_the_same_mask() {
        let thin = Arc::new(SelectionMask::from_rect(10, 10, RectI::new(2, 2, 8, 3)));
        assert!(Arc::ptr_eq(&thin.border(1).unwrap(), &thin));
        let thick = Arc::new(SelectionMask::from_rect(10, 10, RectI::new(2, 2, 8, 8)));
        assert!(!Arc::ptr_eq(&thick.border(1).unwrap(), &thick));
    }
}
