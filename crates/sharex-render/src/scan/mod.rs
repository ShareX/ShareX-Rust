//! Path filling as Skia m119 does it (`SkScan::AntiFillPath`), so masks and shapes match SkiaSharp's pixel for pixel:
//! the analytic rasterizer (`SkScan_AAAPath`) for paths with few points against their size and Skia's 4x supersampling
//! (`SkScan_SAAPath`) for the rest, both ported here, and its aliased fill without antialiasing (`SkScan::FillPath`).
//!
//! Ported from Skia (BSD-3-Clause, Copyright Google Inc. and The Android Open Source Project): `SkScan_AAAPath.cpp`,
//! `SkAnalyticEdge.cpp`, `SkScan_SAAPath.cpp`, `SkScan_Path.cpp`, `SkEdge.cpp`, `SkEdgeBuilder.cpp`, `SkEdgeClipper.cpp`, `SkLineClipper.cpp`, `SkGeometry.cpp`,
//! `SkPath.cpp` (convexity, `isRect`), `SkBlitter.cpp` and `SkTSort.h`, as of the m119 branch SkiaSharp 3.119 builds.

mod aaa;
mod builder;
mod cubics;
mod edge;
mod fixed;
mod geometry;
mod path_info;
mod saa;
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

/// `SkDrawTiler::kMaxDim`: SkiaSharp's raster device draws onto bitmaps wider or taller than this in tiles of this
/// size, so the scan converters' fixed point never sees larger coordinates.
const MAX_DIM: i64 = 8192 - 1;

/// The coverage of `path` on a `width` x `height` mask, as SkiaSharp draws it with a white paint into a cleared
/// `Alpha8` bitmap (`SKCanvas.DrawPath`): one byte a pixel, rows top to bottom. `inverse` fills everything outside.
pub fn fill_path_mask(path: Option<&Path>, rule: FillRule, inverse: bool, anti_alias: bool, width: u32, height: u32) -> Vec<u8> {
    let (w, h) = (width.max(1) as usize, height.max(1) as usize);
    let mut out = vec![0u8; w * h];
    let Some(path) = path else {
        if inverse {
            out.fill(255);
        }
        return out;
    };
    let (wi, hi) = (w as i64, h as i64);
    // `SkBitmapDevice::drawPath`: an inverse fill tiles the whole device, any other the path's bounds on it.
    let mut src = (0i64, 0i64, wi, hi);
    let mut tiled = wi > MAX_DIM || hi > MAX_DIM;
    if tiled && !inverse {
        let b = path.bounds();
        let (l, t, r, bt) = (b.left().floor() as i32 as i64, b.top().floor() as i32 as i64, b.right().ceil() as i32 as i64, b.bottom().ceil() as i32 as i64);
        let (l, t, r, bt) = (l.max(0), t.max(0), r.min(wi), bt.min(hi));
        if l >= r || t >= bt {
            return out;
        }
        src = (l, t, r, bt);
        tiled = r > MAX_DIM || bt > MAX_DIM;
    }
    if !tiled {
        // Untiled: the whole device is the clip, but nothing is drawn past MAX_DIM, so the tile need not be larger.
        let (tw, th) = (wi.min(MAX_DIM + 1) as i32, hi.min(MAX_DIM + 1) as i32);
        let tw = if wi > MAX_DIM { tw } else { wi as i32 };
        let th = if hi > MAX_DIM { th } else { hi as i32 };
        let clip = (0, 0, wi.min(i32::MAX as i64) as i32, hi.min(i32::MAX as i64) as i32);
        let tile = draw_tile(path, rule, inverse, anti_alias, tw, th, clip);
        copy_tile(&mut out, w, &tile, 0, 0);
        return out;
    }
    let mut origin = (src.0 - MAX_DIM, src.1);
    loop {
        if origin.0 >= src.2 - MAX_DIM {
            origin = (src.0, origin.1 + MAX_DIM);
        } else {
            origin.0 += MAX_DIM;
        }
        let done = origin.0 >= src.2 - MAX_DIM && origin.1 >= src.3 - MAX_DIM;
        let (tw, th) = ((wi - origin.0).min(MAX_DIM), (hi - origin.1).min(MAX_DIM));
        if tw > 0 && th > 0 {
            let moved = path.clone().transform(tiny_skia::Transform::from_translate(-origin.0 as f32, -origin.1 as f32));
            if let Some(moved) = moved {
                let tile = draw_tile(&moved, rule, inverse, anti_alias, tw as i32, th as i32, (0, 0, tw as i32, th as i32));
                copy_tile(&mut out, w, &tile, origin.0 as usize, origin.1 as usize);
            }
        }
        if done {
            break;
        }
    }
    out
}

fn copy_tile(out: &mut [u8], stride: usize, tile: &target::Target, x: usize, y: usize) {
    let tw = tile.width as usize;
    for (row, line) in tile.data.chunks_exact(tw.max(1)).enumerate() {
        let start = (y + row) * stride + x;
        let n = tw.min(stride - x);
        out[start..start + n].copy_from_slice(&line[..n]);
    }
}

/// `SkDraw::drawPath` onto one tile: `SkScan::AntiFillPath` or `SkScan::FillPath` with the device clip `clip`
/// (left, top, right, bottom), into a `tw` x `th` buffer at the device's origin.
fn draw_tile(path: &Path, rule: FillRule, inverse: bool, anti_alias: bool, tw: i32, th: i32, clip: (i32, i32, i32, i32)) -> target::Target {
    let mut t = target::Target::new(tw, th);
    let clip = IntRect::from_ltrb(clip.0, clip.1, clip.2, clip.3).expect("clip");
    if !anti_alias {
        saa::fill_aliased(path, rule, inverse, clip, &mut t);
        return t;
    }
    // `safeRoundOut`: the bounds rounded out, pinned to 32 bits, then cut to a quarter of that range.
    let b = path.bounds();
    let limit = (i32::MAX >> 2) as i64;
    let pin = |v: f32| (v as i32 as i64).clamp(-limit, limit) as i32;
    let ir = IntRect::from_ltrb(pin(b.left().floor()), pin(b.top().floor()), pin(b.right().ceil()), pin(b.bottom().ceil()));
    let full = |t: &mut target::Target| t.blit_rect(clip.left(), clip.top(), clip.width() as i32, clip.height() as i32);
    let Some(ir) = ir.filter(|r| r.width() > 0 && r.height() > 0) else {
        if inverse {
            full(&mut t);
        }
        return t;
    };
    let clipped = if inverse { Some(clip) } else { ir.intersect(&clip) };
    let Some(clipped) = clipped else {
        if inverse {
            full(&mut t);
        }
        return t;
    };
    // `rect_overflows_short_shift`: past what supersampling's fixed point holds, Skia fills without antialiasing.
    let overflows = |v: i32| !(-8192..8192).contains(&v);
    if overflows(clipped.left()) || overflows(clipped.top()) || overflows(clipped.right()) || overflows(clipped.bottom()) {
        saa::fill_aliased(path, rule, inverse, clip, &mut t);
        return t;
    }
    // The antialiasing can't take a clip past 32767 (`kMaxClipCoord`), so it is cut there.
    let clip = clip.intersect(&IntRect::from_ltrb(0, 0, 32767, 32767).expect("limit")).unwrap_or(clip);
    if inverse && ir.top() > clip.top() {
        t.blit_rect(clip.left(), clip.top(), clip.width() as i32, ir.top() - clip.top());
    }
    if should_use_aaa(path) {
        aaa::fill(path, rule, inverse, ir, clip, &mut t);
    } else {
        saa::fill(path, rule, inverse, ir, clip, &mut t);
    }
    if inverse && ir.bottom() < clip.bottom() {
        t.blit_rect(clip.left(), ir.bottom(), clip.width() as i32, clip.bottom() - ir.bottom());
    }
    t
}
