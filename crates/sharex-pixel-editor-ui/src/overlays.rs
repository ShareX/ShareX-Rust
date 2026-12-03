//! What `CanvasView.Render` draws over the sprite: the grid and the tile grid, the frame round the real sprite in
//! tiled mode, the symmetry axes, the guides, the slices (`OverlayContext.Slice`) and the selection's marching ants.
//! The geometry is worked out here without a window (canvas coordinates, logical pixels); [`paint`] draws it.

use gpui::{Bounds, Corners, Edges, Pixels, Point, Window, fill, point, px, quad, size};
use sharex_photo_editor_ui::text_image::text_image;
use sharex_pixel_editor::layers::Slice;
use sharex_theme::Rgba8;
use sharex_theme::pixel_editor::{colors as pc, metrics as pm};
use sharex_ui::hairline::line;
use sharex_ui::hsla;

use crate::canvas::GridLines;

/// A colour with a brush's opacity applied (`new SolidColorBrush(color, opacity)`).
pub(crate) fn with_opacity(c: Rgba8, opacity: f64) -> Rgba8 {
    Rgba8 { a: (c.a as f64 * opacity).round() as u8, ..c }
}

/// An ARGB colour as [`Rgba8`] (`Argb.ToAvalonia`).
pub(crate) fn rgba(c: u32) -> Rgba8 {
    Rgba8 { r: (c >> 16) as u8, g: (c >> 8) as u8, b: c as u8, a: (c >> 24) as u8 }
}

/// Segoe UI's line height relative to its size ((ascender 2210 + descender 514) / 2048), `FormattedText.Height`.
const SEGOE_LINE_HEIGHT: f32 = 2724.0 / 2048.0;

/// A slice as `OverlayContext.Slice` draws it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SliceOverlay {
    /// Left, top, right and bottom, on pixel centres (`Snap`).
    pub rect: (f64, f64, f64, f64),
    pub fill: Rgba8,
    pub pen: Rgba8,
    pub pen_width: f64,
    /// The 9-slice guides across the slice: vertical, where, from, to.
    pub center: Vec<(bool, f64, f64, f64)>,
    /// The pivot and its colour.
    pub pivot: Option<(f64, f64, Rgba8)>,
    /// The name, shown from 200% or when the slice is selected.
    pub label: Option<String>,
}

/// `OverlayContext.Snap`: a sprite point on the canvas, rounded to a pixel centre.
fn snap(zoom: f64, pan: (f64, f64), x: f64, y: f64) -> (f64, f64) {
    ((x * zoom + pan.0).round_ties_even() + 0.5, (y * zoom + pan.1).round_ties_even() + 0.5)
}

pub(crate) fn slice_overlay(slice: &Slice, selected: bool, zoom: f64, pan: (f64, f64)) -> SliceOverlay {
    let color = rgba(slice.color);
    let b = slice.bounds;
    let a = snap(zoom, pan, b.left as f64, b.top as f64);
    let e = snap(zoom, pan, b.right as f64, b.bottom as f64);
    let center = match slice.center {
        Some(c) => {
            let c0 = snap(zoom, pan, (b.left + c.left) as f64, (b.top + c.top) as f64);
            let c1 = snap(zoom, pan, (b.left + c.right) as f64, (b.top + c.bottom) as f64);
            vec![(true, c0.0, a.1, e.1), (true, c1.0, a.1, e.1), (false, c0.1, a.0, e.0), (false, c1.1, a.0, e.0)]
        }
        None => Vec::new(),
    };
    let pivot = slice.pivot.map(|p| {
        let (x, y) = snap(zoom, pan, (b.left + p.x) as f64, (b.top + p.y) as f64);
        (x, y, color)
    });
    SliceOverlay {
        rect: (a.0, a.1, e.0, e.1),
        fill: with_opacity(color, if selected { 0.22 } else { 0.08 }),
        pen: color,
        pen_width: if selected { 2.0 } else { 1.0 },
        center,
        pivot,
        label: (zoom >= 2.0 || selected).then(|| slice.name.clone()),
    }
}

/// An edge between two canvas points: x0, y0, x1, y1.
pub(crate) type Edge = (f64, f64, f64, f64);

/// The selection's outline on the canvas: each edge run of the mask (`SelectionMask.Outline`) through the view.
pub(crate) fn selection_edges(segments: &[(i32, i32, i32, i32)], zoom: f64, pan: (f64, f64)) -> Vec<Edge> {
    segments
        .iter()
        .map(|&(x0, y0, x1, y1)| (x0 as f64 * zoom + pan.0, y0 as f64 * zoom + pan.1, x1 as f64 * zoom + pan.0, y1 as f64 * zoom + pan.1))
        .collect()
}

/// An edge cut to the canvas (with a pixel to spare), and how far along it the cut starts, so a dash pattern keeps its
/// place; `None` when none of it is on the canvas.
pub(crate) fn clip_edge((x0, y0, x1, y1): Edge, canvas: (f64, f64)) -> Option<(Edge, f64)> {
    let (horizontal, across, from, to, extent_along, extent_across) =
        if y0 == y1 { (true, y0, x0, x1, canvas.0, canvas.1) } else { (false, x0, y0, y1, canvas.1, canvas.0) };
    if across < -1.0 || across > extent_across + 1.0 {
        return None;
    }
    let (start, end) = (from.max(-1.0), to.min(extent_along + 1.0));
    if end <= start {
        return None;
    }
    let edge = if horizontal { (start, across, end, across) } else { (across, start, across, end) };
    Some((edge, start - from))
}

/// The dashes of a dashed line `length` long: `on` drawn, `off` skipped, starting `phase` into the pattern (Skia's
/// dash phase). Each is (start, length) along the line.
pub(crate) fn dashes(length: f64, on: f64, off: f64, phase: f64) -> Vec<(f64, f64)> {
    let period = on + off;
    let mut out = Vec::new();
    let (mut d, mut p) = (0.0, phase.rem_euclid(period));
    while d < length {
        if p < on {
            let seg = (on - p).min(length - d);
            out.push((d, seg));
            d += seg;
            p += seg;
        } else {
            let gap = (period - p).min(length - d);
            d += gap;
            p += gap;
        }
        if p >= period {
            p -= period;
        }
    }
    out
}

/// Everything drawn over the sprite, in canvas coordinates.
#[derive(Clone, Debug)]
pub(crate) struct Overlays {
    pub grid: Option<(GridLines, Rgba8)>,
    pub tile_grid: Option<GridLines>,
    /// The frame's left, top, right and bottom edges, on pixel centres.
    pub tiled_frame: Option<(f64, f64, f64, f64)>,
    /// The symmetry axes: the x of the vertical one and the y of the horizontal one.
    pub symmetry: (Option<f64>, Option<f64>),
    pub symmetry_color: Rgba8,
    /// The guides: vertical, where.
    pub guides: Vec<(bool, f64)>,
    pub slices: Vec<SliceOverlay>,
    /// The selection's edges and the ants' phase.
    pub selection: Option<(Vec<Edge>, i32)>,
}

impl Default for Overlays {
    fn default() -> Self {
        Overlays {
            grid: None,
            tile_grid: None,
            tiled_frame: None,
            symmetry: (None, None),
            symmetry_color: Rgba8::rgb(0x000000),
            guides: Vec::new(),
            slices: Vec::new(),
            selection: None,
        }
    }
}

/// Lines with a pen 1px wide: along `vertical` at `center` across, from `start` for `length` (`run`), dashed when
/// `dash` is given (on, off, phase).
fn pen_line(window: &mut Window, o: Point<Pixels>, vertical: bool, center: f64, (start, length): (f64, f64), color: Rgba8, dash: Option<(f64, f64, f64)>) {
    let (ox, oy) = (f32::from(o.x) as f64, f32::from(o.y) as f64);
    let (across, along) = if vertical { (ox, oy) } else { (oy, ox) };
    let draw = |window: &mut Window, from: f64, len: f64| line(window, vertical, (across + center) as f32, (along + start + from) as f32, len as f32, color);
    match dash {
        None => draw(window, 0.0, length),
        Some((on, off, phase)) => {
            for (from, len) in dashes(length, on, off, phase) {
                draw(window, from, len);
            }
        }
    }
}

/// A selection edge between two canvas points along one axis, from the first to the second (`Outline`'s runs go left
/// to right and top to bottom), so a dash pattern starts at its first point.
pub(crate) fn paint_edge(window: &mut Window, o: Point<Pixels>, (x0, y0, x1, y1): Edge, color: Rgba8, dash: Option<(f64, f64, f64)>) {
    if y0 == y1 {
        pen_line(window, o, false, y0, (x0, x1 - x0), color, dash);
    } else {
        pen_line(window, o, true, x0, (y0, y1 - y0), color, dash);
    }
}

/// A rectangle's outline with a pen `width` wide centred on its edges, drawn as one path, so corners aren't doubled.
fn rect_outline(window: &mut Window, o: Point<Pixels>, (l, t, r, b): (f64, f64, f64, f64), color: Rgba8, width: f64) {
    let h = width / 2.0;
    // A wide pen is two 1px lines side by side.
    let offsets: Vec<f64> = if width > 1.0 { vec![-0.5, 0.5] } else { vec![0.0] };
    for &d in &offsets {
        pen_line(window, o, false, t + d, (l - h, r - l + width), color, None);
        pen_line(window, o, false, b + d, (l - h, r - l + width), color, None);
        pen_line(window, o, true, l + d, (t + h, b - t - width), color, None);
        pen_line(window, o, true, r + d, (t + h, b - t - width), color, None);
    }
}

fn paint_grid(window: &mut Window, o: Point<Pixels>, lines: &GridLines, color: Rgba8, dash: Option<(f64, f64, f64)>) {
    for &x in &lines.xs {
        pen_line(window, o, true, x, (lines.y_span.0, lines.y_span.1 - lines.y_span.0), color, dash);
    }
    for &y in &lines.ys {
        pen_line(window, o, false, y, (lines.x_span.0, lines.x_span.1 - lines.x_span.0), color, dash);
    }
}

pub(crate) fn paint_slice(window: &mut Window, o: Point<Pixels>, s: &SliceOverlay) {
    let (ox, oy) = (f32::from(o.x), f32::from(o.y));
    let (l, t, r, b) = s.rect;
    let rect = Bounds::new(point(px(ox + l as f32), px(oy + t as f32)), size(px((r - l) as f32), px((b - t) as f32)));
    window.paint_quad(fill(rect, hsla(s.fill)));
    rect_outline(window, o, s.rect, s.pen, s.pen_width);
    let black = Rgba8::rgb(0x000000);
    let white_dash = Some((4.0, 4.0, 0.0));
    for &(vertical, at, from, to) in &s.center {
        pen_line(window, o, vertical, at, (from, to - from), black, None);
        pen_line(window, o, vertical, at, (from, to - from), pc::RULER_MARKER, white_dash);
    }
    if let Some((x, y, color)) = s.pivot {
        // `DrawEllipse(color, Dark, p, 3.5, 3.5)`: a 1px black ring round the slice's colour.
        let (cx, cy) = (ox + x as f32, oy + y as f32);
        let ring = Bounds::new(point(px(cx - 4.0), px(cy - 4.0)), size(px(8.0), px(8.0)));
        window.paint_quad(quad(ring, Corners::all(px(4.0)), hsla(color), Edges::all(px(1.0)), hsla(black), Default::default()));
        let white = Rgba8::rgb(0xFFFFFF);
        line(window, false, cy, cx - 7.0, 14.0, white);
        line(window, true, cx, cy - 7.0, 14.0, white);
    }
    if let Some(name) = &s.label {
        let scale = window.scale_factor();
        if let Some((image, w, h)) = text_image(name, pm::SLICE_LABEL_SIZE, pc::SLICE_LABEL_TEXT, false, scale) {
            let (w, h) = (w as f32 / scale, h as f32 / scale);
            // `new Rect(a.X, a.Y - text.Height - 2, text.Width + 6, text.Height + 2)`, the text 3 in and 1 down.
            // `text.Height` is Segoe UI's line height ((2210 + 514) / 2048 of the size), less than the glyph image's;
            // measured against the reference, the glyph image then sits 2px below the label's top.
            let line = pm::SLICE_LABEL_SIZE * SEGOE_LINE_HEIGHT;
            let (lx, ly) = (ox + l as f32, oy + t as f32 - line - 2.0);
            window.paint_quad(fill(Bounds::new(point(px(lx), px(ly)), size(px(w + 6.0), px(line + 2.0))), hsla(s.pen)));
            let tb = Bounds::new(point(px(lx + 3.0), px(ly + 2.0)), size(px(w), px(h)));
            let _ = window.paint_image(tb, tb, Corners::default(), image, 0, false);
        }
    }
}

/// Draws the overlays in `CanvasView.Render`'s order over a canvas `size` big at `o`.
pub(crate) fn paint(window: &mut Window, o: Point<Pixels>, canvas: (f64, f64), ov: &Overlays) {
    if let Some((grid, color)) = &ov.grid {
        paint_grid(window, o, grid, *color, None);
    }
    if let Some(tiles) = &ov.tile_grid {
        paint_grid(window, o, tiles, pc::TILE_GRID, Some((4.0, 2.0, 0.0)));
    }
    if let Some(frame) = ov.tiled_frame {
        rect_outline(window, o, frame, pc::TILED_FRAME, 1.0);
    }
    let axis_dash = Some((6.0, 3.0, 0.0));
    if let Some(x) = ov.symmetry.0 {
        pen_line(window, o, true, x, (0.0, canvas.1), ov.symmetry_color, axis_dash);
    }
    if let Some(y) = ov.symmetry.1 {
        pen_line(window, o, false, y, (0.0, canvas.0), ov.symmetry_color, axis_dash);
    }
    for &(vertical, at) in &ov.guides {
        pen_line(window, o, vertical, at, (0.0, if vertical { canvas.1 } else { canvas.0 }), pc::GUIDE, None);
    }
    for s in &ov.slices {
        paint_slice(window, o, s);
    }
    if let Some((edges, phase)) = &ov.selection {
        let black = Rgba8::rgb(0x000000);
        // Only the parts on the canvas: a large selection at a high zoom would otherwise make dashes far off it.
        let visible: Vec<(Edge, f64)> = edges.iter().filter_map(|&e| clip_edge(e, canvas)).collect();
        for &(e, _) in &visible {
            paint_edge(window, o, e, black, None);
        }
        for &(e, skipped) in &visible {
            paint_edge(window, o, e, pc::RULER_MARKER, Some((4.0, 4.0, *phase as f64 + skipped)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sharex_pixel_editor::{PointI, RectI};

    #[test]
    fn dashes_follow_the_pattern_from_its_phase() {
        assert_eq!(dashes(10.0, 4.0, 2.0, 0.0), vec![(0.0, 4.0), (6.0, 4.0)]);
        // Two into a 4-on 4-off pattern: the first dash is half done.
        assert_eq!(dashes(12.0, 4.0, 4.0, 2.0), vec![(0.0, 2.0), (6.0, 4.0)]);
        // Starting in the gap.
        assert_eq!(dashes(8.0, 4.0, 4.0, 6.0), vec![(2.0, 4.0)]);
        assert_eq!(dashes(3.0, 6.0, 3.0, 0.0), vec![(0.0, 3.0)]);
    }

    #[test]
    fn selection_edges_are_cut_to_the_canvas_keeping_the_dash_phase() {
        assert_eq!(clip_edge((-500.0, 10.0, 50.0, 10.0), (100.0, 100.0)), Some(((-1.0, 10.0, 50.0, 10.0), 499.0)));
        assert_eq!(clip_edge((5.0, -10.0, 5.0, 900.0), (100.0, 100.0)), Some(((5.0, -1.0, 5.0, 101.0), 9.0)));
        assert_eq!(clip_edge((0.0, 500.0, 50.0, 500.0), (100.0, 100.0)), None);
        assert_eq!(clip_edge((200.0, 5.0, 300.0, 5.0), (100.0, 100.0)), None);
    }

    #[test]
    fn slices_snap_to_pixel_centres_and_label_from_200_percent() {
        let slice = Slice {
            name: "a".into(),
            bounds: RectI::from_xywh(1, 2, 4, 3),
            color: 0xFF3F_B950,
            center: Some(RectI::from_xywh(1, 1, 2, 1)),
            pivot: Some(PointI::new(2, 1)),
        };
        let s = slice_overlay(&slice, false, 3.0, (10.0, 20.0));
        assert_eq!(s.rect, (13.5, 26.5, 25.5, 35.5));
        assert_eq!(s.fill, Rgba8 { r: 0x3F, g: 0xB9, b: 0x50, a: 20 });
        assert_eq!(s.pen_width, 1.0);
        assert_eq!(s.center[0], (true, 16.5, 26.5, 35.5));
        assert_eq!(s.center[3], (false, 32.5, 13.5, 25.5));
        assert_eq!(s.pivot.map(|p| (p.0, p.1)), Some((19.5, 29.5)));
        assert_eq!(s.label.as_deref(), Some("a"));
        let small = slice_overlay(&slice, false, 1.0, (0.0, 0.0));
        assert_eq!(small.label, None);
        let picked = slice_overlay(&slice, true, 1.0, (0.0, 0.0));
        assert_eq!((picked.label.as_deref(), picked.pen_width, picked.fill.a), (Some("a"), 2.0, 56));
    }
}
