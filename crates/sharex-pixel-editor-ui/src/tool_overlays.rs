//! What the active tool draws over the canvas (`ToolBase.DrawOverlay` through `OverlayContext`) and the brush preview
//! (`DrawBrushPreview`): lines, outlines, pixel paths and handles in a dark pen with a light dashed one over it, and the
//! outline of the brush tip under the pointer.

use std::collections::HashSet;

use gpui::{Bounds, Corners, Edges, PathBuilder, Pixels, Point, Window, point, px, quad, size};
use sharex_pixel_editor::PointI;
use sharex_pixel_editor::tools::Overlay;
use sharex_theme::Rgba8;
use sharex_ui::hsla;

use crate::overlays::{self, Edge};

const BLACK: Rgba8 = Rgba8::rgb(0x000000);
const WHITE: Rgba8 = Rgba8::rgb(0xFFFFFF);

/// A tool overlay placed on the canvas (canvas coordinates, snapped to pixel centres as `OverlayContext.Snap` does).
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Placed {
    /// A polyline, closed or not, drawn as one figure.
    Path { points: Vec<(f64, f64)>, closed: bool },
    /// An ellipse in the box (left, top, right, bottom).
    Ellipse((f64, f64, f64, f64)),
    /// A transform handle at a point; round for the rotation handle.
    Handle { x: f64, y: f64, round: bool },
    Slice(overlays::SliceOverlay),
}

/// The brush preview: the tip's outline (edges in sprite pixels, relative to the tip's pixel) at each place.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Preview {
    pub edges: Vec<(i32, i32, i32, i32)>,
    pub at: Vec<(i32, i32)>,
}

/// `OverlayContext.Snap`: a sprite point on the canvas, on the nearest pixel centre.
fn snap(zoom: f64, pan: (f64, f64), x: f64, y: f64) -> (f64, f64) {
    ((x * zoom + pan.0).round_ties_even() + 0.5, (y * zoom + pan.1).round_ties_even() + 0.5)
}

/// Places the active tool's overlays on the canvas. Slices come from the sprite's list.
pub(crate) fn place(items: &[Overlay], slices: &[sharex_pixel_editor::Slice], zoom: f64, pan: (f64, f64)) -> Vec<Placed> {
    items
        .iter()
        .filter_map(|item| {
            Some(match item {
                Overlay::Line { x0, y0, x1, y1 } => Placed::Path { points: vec![snap(zoom, pan, *x0, *y0), snap(zoom, pan, *x1, *y1)], closed: false },
                Overlay::RectOutline(r) => {
                    let (a, b) = (snap(zoom, pan, r.left as f64, r.top as f64), snap(zoom, pan, r.right as f64, r.bottom as f64));
                    // `DrawRectangle` from the top left, clockwise.
                    Placed::Path { points: vec![a, (b.0, a.1), b, (a.0, b.1)], closed: true }
                }
                Overlay::EllipseOutline(r) => {
                    let (a, b) = (snap(zoom, pan, r.left as f64, r.top as f64), snap(zoom, pan, r.right as f64, r.bottom as f64));
                    Placed::Ellipse((a.0, a.1, b.0, b.1))
                }
                Overlay::PixelPath { points, closed } => {
                    if points.is_empty() {
                        return None;
                    }
                    let points = points.iter().map(|p| snap(zoom, pan, p.x as f64 + 0.5, p.y as f64 + 0.5)).collect();
                    Placed::Path { points, closed: *closed }
                }
                Overlay::Handle { x, y, round } => {
                    let (x, y) = snap(zoom, pan, *x, *y);
                    Placed::Handle { x, y, round: *round }
                }
                Overlay::Slice { index, selected } => Placed::Slice(overlays::slice_overlay(slices.get(*index)?, *selected, zoom, pan)),
            })
        })
        .collect()
}

/// `DrawBrushPreview`'s outline of a tip: the edges between a tip pixel and a pixel outside it.
pub(crate) fn tip_edges(tip: &[PointI]) -> Vec<(i32, i32, i32, i32)> {
    let set: HashSet<(i32, i32)> = tip.iter().map(|p| (p.x, p.y)).collect();
    let mut edges = Vec::new();
    for p in tip {
        let (x, y) = (p.x, p.y);
        if !set.contains(&(x, y - 1)) {
            edges.push((x, y, x + 1, y));
        }
        if !set.contains(&(x, y + 1)) {
            edges.push((x, y + 1, x + 1, y + 1));
        }
        if !set.contains(&(x - 1, y)) {
            edges.push((x, y, x, y + 1));
        }
        if !set.contains(&(x + 1, y)) {
            edges.push((x + 1, y, x + 1, y + 1));
        }
    }
    edges
}

/// Where the brush preview shows: the pixel under the pointer and, for a painting tool, its mirrors across the
/// symmetry axes (twice their positions) when they are on.
pub(crate) fn preview_places(hover: (i32, i32), paint: bool, mirror: (bool, bool), axes2: (i32, i32)) -> Vec<(i32, i32)> {
    let mut at = vec![hover];
    if !paint {
        return at;
    }
    let (mx, my) = (axes2.0 - 1 - hover.0, axes2.1 - 1 - hover.1);
    if mirror.0 {
        at.push((mx, hover.1));
    }
    if mirror.1 {
        at.push((hover.0, my));
    }
    if mirror.0 && mirror.1 {
        at.push((mx, my));
    }
    at
}

/// A stroke 1px wide along a path, dashed (on, off) from its start when asked.
fn stroke(window: &mut Window, o: Point<Pixels>, build: impl Fn(&mut PathBuilder, Point<Pixels>), color: Rgba8, dash: Option<(f32, f32)>) {
    let mut path = PathBuilder::stroke(px(1.0));
    if let Some((on, off)) = dash {
        path = path.dash_array(&[px(on), px(off)]);
    }
    build(&mut path, o);
    if let Ok(path) = path.build() {
        window.paint_path(path, hsla(color));
    }
}

fn at(o: Point<Pixels>, (x, y): (f64, f64)) -> Point<Pixels> {
    point(o.x + px(x as f32), o.y + px(y as f32))
}

fn path_of(points: &[(f64, f64)], closed: bool) -> impl Fn(&mut PathBuilder, Point<Pixels>) + '_ {
    move |p, o| {
        p.move_to(at(o, points[0]));
        for &q in &points[1..] {
            p.line_to(at(o, q));
        }
        if closed {
            p.close();
        }
    }
}

fn ellipse_of((l, t, r, b): (f64, f64, f64, f64)) -> impl Fn(&mut PathBuilder, Point<Pixels>) {
    move |p, o| {
        let (rx, ry) = (((r - l) / 2.0) as f32, ((b - t) / 2.0) as f32);
        let (cx, cy) = ((l + r) / 2.0, (t + b) / 2.0);
        let radii = point(px(rx), px(ry));
        // From the right, round the bottom and back.
        p.move_to(at(o, (cx + rx as f64, cy)));
        p.arc_to(radii, px(0.0), false, true, at(o, (cx - rx as f64, cy)));
        p.arc_to(radii, px(0.0), false, true, at(o, (cx + rx as f64, cy)));
        p.close();
    }
}

/// Draws the tool's overlays: each in the dark pen, then the light dashed pen (`Line`, `RectOutline`,
/// `EllipseOutline`, `PixelPath`), the handles, and slices as the canvas draws them.
pub(crate) fn paint(window: &mut Window, o: Point<Pixels>, items: &[Placed]) {
    for item in items {
        match item {
            Placed::Path { points, closed } => {
                stroke(window, o, path_of(points, *closed), BLACK, None);
                stroke(window, o, path_of(points, *closed), WHITE, Some((4.0, 4.0)));
            }
            Placed::Ellipse(r) => {
                stroke(window, o, ellipse_of(*r), BLACK, None);
                stroke(window, o, ellipse_of(*r), WHITE, Some((4.0, 4.0)));
            }
            Placed::Handle { x, y, round } => {
                // `DrawEllipse(White, Dark, p, 4.5, 4.5)` or `DrawRectangle(White, Dark, Rect(p - 4, 8, 8))`: a white
                // fill inside a 1px black pen centred on the edge.
                let (half, radius) = if *round { (5.0, 5.0) } else { (4.5, 0.0) };
                let b = Bounds::new(point(o.x + px(*x as f32 - half), o.y + px(*y as f32 - half)), size(px(half * 2.0), px(half * 2.0)));
                window.paint_quad(quad(b, Corners::all(px(radius)), hsla(WHITE), Edges::all(px(1.0)), hsla(BLACK), Default::default()));
            }
            Placed::Slice(s) => overlays::paint_slice(window, o, s),
        }
    }
}

/// Draws the brush preview: each tip edge in black at 0.8 and white at 0.9 dashed 2 on 2 off, each edge its own
/// figure.
pub(crate) fn paint_preview(window: &mut Window, o: Point<Pixels>, preview: &Preview, zoom: f64, pan: (f64, f64), canvas: (f64, f64)) {
    let dark = overlays::with_opacity(BLACK, 0.8);
    let light = overlays::with_opacity(WHITE, 0.9);
    let edges: Vec<(Edge, f64)> = preview
        .at
        .iter()
        .flat_map(|&(hx, hy)| {
            preview.edges.iter().map(move |&(x0, y0, x1, y1)| {
                let s = |x: i32, y: i32| ((hx + x) as f64 * zoom + pan.0, (hy + y) as f64 * zoom + pan.1);
                let (a, b) = (s(x0, y0), s(x1, y1));
                (a.0, a.1, b.0, b.1)
            })
        })
        .filter_map(|e| overlays::clip_edge(e, canvas))
        .collect();
    for &(e, _) in &edges {
        overlays::paint_edge(window, o, e, dark, None);
    }
    for &(e, skipped) in &edges {
        overlays::paint_edge(window, o, e, light, Some((2.0, 2.0, skipped)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sharex_pixel_editor::RectI;

    #[test]
    fn a_tip_outline_is_the_edges_between_the_tip_and_the_rest() {
        // A single pixel: four edges.
        assert_eq!(tip_edges(&[PointI::new(0, 0)]), vec![(0, 0, 1, 0), (0, 1, 1, 1), (0, 0, 0, 1), (1, 0, 1, 1)]);
        // Two pixels side by side: six edges, none between them.
        let e = tip_edges(&[PointI::new(0, 0), PointI::new(1, 0)]);
        assert_eq!(e.len(), 6);
        assert!(!e.contains(&(1, 0, 1, 1)));
    }

    #[test]
    fn the_preview_is_mirrored_for_painting_tools_only() {
        // A 16-wide sprite has its vertical axis at 8 (twice: 16): pixel 3 mirrors to 12.
        assert_eq!(preview_places((3, 4), true, (true, false), (16, 10)), vec![(3, 4), (12, 4)]);
        assert_eq!(preview_places((3, 4), true, (true, true), (16, 10)), vec![(3, 4), (12, 4), (3, 5), (12, 5)]);
        assert_eq!(preview_places((3, 4), false, (true, true), (16, 10)), vec![(3, 4)]);
    }

    #[test]
    fn overlays_snap_to_pixel_centres() {
        let placed = place(&[Overlay::RectOutline(RectI::new(1, 2, 3, 5)), Overlay::Handle { x: 2.0, y: 2.0, round: false }], &[], 4.0, (10.0, 20.0));
        assert_eq!(placed[0], Placed::Path { points: vec![(14.5, 28.5), (22.5, 28.5), (22.5, 40.5), (14.5, 40.5)], closed: true });
        assert_eq!(placed[1], Placed::Handle { x: 18.5, y: 28.5, round: false });
        let path = place(&[Overlay::PixelPath { points: vec![PointI::new(0, 0)], closed: false }], &[], 2.0, (0.0, 0.0));
        assert_eq!(path[0], Placed::Path { points: vec![(1.5, 1.5)], closed: false });
    }
}
