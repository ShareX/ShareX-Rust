//! Path filling as Skia m119 does it (`SkScan::AntiFillPath`), so masks and shapes match SkiaSharp's pixel for pixel:
//! the analytic rasterizer (`SkScan_AAAPath`, ported here) for paths with few points against their size, Skia's 4x
//! supersampling (tiny-skia's port) for the rest, and tiny-skia's aliased fill without antialiasing.
//!
//! Ported from Skia (BSD-3-Clause, Copyright Google Inc. and The Android Open Source Project): `SkScan_AAAPath.cpp`,
//! `SkAnalyticEdge.cpp`, `SkEdgeBuilder.cpp`, `SkEdgeClipper.cpp`, `SkLineClipper.cpp`, `SkGeometry.cpp`,
//! `SkPath.cpp` (convexity, `isRect`), `SkBlitter.cpp` and `SkTSort.h`, as of the m119 branch SkiaSharp 3.119 builds.

mod aaa;
mod builder;
mod cubics;
mod edge;
mod fixed;
mod geometry;
mod path_info;
mod target;

use tiny_skia::{FillRule, IntRect, Path, PathSegment, Point};

/// A path verb (`SkPath::Verb`), from tiny-skia's segments, which keep the points the way `SkPath` stores them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Verb {
    Move,
    Line,
    Quad,
    Cubic,
    Close,
}

/// The path's verbs and points (`SkPathRef`): a move's point, a line's end, a quad's two and a cubic's three.
pub(crate) fn verbs_and_points(path: &Path) -> (Vec<Verb>, Vec<Point>) {
    let (mut verbs, mut points) = (Vec::new(), Vec::new());
    for seg in path.segments() {
        match seg {
            PathSegment::MoveTo(p) => {
                verbs.push(Verb::Move);
                points.push(p);
            }
            PathSegment::LineTo(p) => {
                verbs.push(Verb::Line);
                points.push(p);
            }
            PathSegment::QuadTo(a, b) => {
                verbs.push(Verb::Quad);
                points.extend([a, b]);
            }
            PathSegment::CubicTo(a, b, c) => {
                verbs.push(Verb::Cubic);
                points.extend([a, b, c]);
            }
            PathSegment::Close => verbs.push(Verb::Close),
        }
    }
    (verbs, points)
}

/// `ShouldUseAAA`: a rectangle, or fewer points than half the larger side of the bounds less 10.
fn should_use_aaa(path: &Path) -> bool {
    if path_info::is_rect(path).is_some() {
        return true;
    }
    let b = path.bounds();
    (path.points().len() as f32) < b.width().max(b.height()) / 2.0 - 10.0
}

/// The coverage of `path` on a `width` x `height` mask, as SkiaSharp draws it with a white paint into a cleared
/// `Alpha8` bitmap (`SKCanvas.DrawPath`): one byte a pixel, rows top to bottom. `inverse` fills everything outside.
pub fn fill_path_mask(path: Option<&Path>, rule: FillRule, inverse: bool, anti_alias: bool, width: u32, height: u32) -> Vec<u8> {
    let (w, h) = (width.max(1) as i32, height.max(1) as i32);
    let full = || vec![255u8; (w * h) as usize];
    let Some(path) = path else {
        return if inverse { full() } else { vec![0; (w * h) as usize] };
    };
    if !anti_alias {
        let mut mask = tiny_skia::Mask::new(w as u32, h as u32).expect("mask size");
        mask.fill_path(path, rule, false, tiny_skia::Transform::identity());
        let mut data = mask.data().to_vec();
        if inverse {
            data.iter_mut().for_each(|v| *v = 255 - *v);
        }
        return data;
    }
    let b = path.bounds();
    let clip = IntRect::from_xywh(0, 0, w as u32, h as u32).expect("clip");
    let ir = IntRect::from_ltrb(b.left().floor() as i32, b.top().floor() as i32, b.right().ceil() as i32, b.bottom().ceil() as i32);
    let Some(ir) = ir.filter(|r| r.width() > 0 && r.height() > 0) else {
        return if inverse { full() } else { vec![0; (w * h) as usize] };
    };
    if ir.intersect(&clip).is_none() {
        return if inverse { full() } else { vec![0; (w * h) as usize] };
    }
    if !should_use_aaa(path) {
        // Skia's supersampling: tiny-skia's port of it.
        let mut mask = tiny_skia::Mask::new(w as u32, h as u32).expect("mask size");
        mask.fill_path(path, rule, true, tiny_skia::Transform::identity());
        let mut data = mask.data().to_vec();
        if inverse {
            data.iter_mut().for_each(|v| *v = 255 - *v);
        }
        return data;
    }
    let mut t = target::Target::new(w, h);
    if inverse && ir.top() > clip.top() {
        t.blit_rect(clip.left(), clip.top(), clip.width() as i32, ir.top() - clip.top());
    }
    aaa::fill(path, rule, inverse, ir, clip, &mut t);
    if inverse && ir.bottom() < clip.bottom() {
        t.blit_rect(clip.left(), ir.bottom(), clip.width() as i32, clip.bottom() - ir.bottom());
    }
    t.data
}
