//! Integer rasterizers that report the pixels of lines, rectangles, ellipses, polygons and fills, brush tips and the
//! ordered dithering matrices (`Core/Raster.cs`).

use crate::argb;
use crate::buffer::PixelBuffer;
use crate::geometry::PointI;

/// Bresenham's line from (x0, y0) to (x1, y1), both ends included.
pub fn line(mut x0: i32, mut y0: i32, x1: i32, y1: i32, plot: &mut impl FnMut(i32, i32)) {
    let dx = (x1 - x0).abs();
    let sx = if x0 < x1 { 1 } else { -1 };
    let dy = -(y1 - y0).abs();
    let sy = if y0 < y1 { 1 } else { -1 };
    let mut err = dx + dy;
    loop {
        plot(x0, y0);
        if x0 == x1 && y0 == y1 {
            break;
        }
        let e2 = 2 * err;
        if e2 >= dy {
            err += dy;
            x0 += sx;
        }
        if e2 <= dx {
            err += dx;
            y0 += sy;
        }
    }
}

pub fn line_points(x0: i32, y0: i32, x1: i32, y1: i32) -> Vec<PointI> {
    let mut points = Vec::new();
    line(x0, y0, x1, y1, &mut |x, y| points.push(PointI::new(x, y)));
    points
}

/// A rectangle between two corner pixels, filled or as its outline.
pub fn rect(mut x0: i32, mut y0: i32, mut x1: i32, mut y1: i32, filled: bool, plot: &mut impl FnMut(i32, i32)) {
    if x0 > x1 {
        std::mem::swap(&mut x0, &mut x1);
    }
    if y0 > y1 {
        std::mem::swap(&mut y0, &mut y1);
    }
    if filled {
        for y in y0..=y1 {
            for x in x0..=x1 {
                plot(x, y);
            }
        }
        return;
    }
    for x in x0..=x1 {
        plot(x, y0);
        if y1 != y0 {
            plot(x, y1);
        }
    }
    for y in y0 + 1..y1 {
        plot(x0, y);
        if x1 != x0 {
            plot(x1, y);
        }
    }
}

/// An ellipse that exactly fits the rectangle between two corner pixels, so even sizes stay symmetric.
pub fn ellipse(mut x0: i32, mut y0: i32, mut x1: i32, mut y1: i32, filled: bool, plot: &mut impl FnMut(i32, i32)) {
    if x0 > x1 {
        std::mem::swap(&mut x0, &mut x1);
    }
    if y0 > y1 {
        std::mem::swap(&mut y0, &mut y1);
    }
    let mut a: i64 = (x1 - x0) as i64;
    let b: i64 = (y1 - y0) as i64;
    let mut b1: i64 = b & 1;
    if a == 0 || b == 0 {
        rect(x0, y0, x1, y1, true, plot);
        return;
    }
    let mut dx: f64 = (4 * (1 - a) * b * b) as f64;
    let mut dy: f64 = (4 * (b1 + 1) * a * a) as f64;
    let mut err: f64 = dx + dy + (b1 * a * a) as f64;
    y0 += ((b + 1) / 2) as i32;
    y1 = y0 - b1 as i32;
    a = 8 * a * a;
    b1 = 8 * b * b;

    let row = |left: i32, right: i32, y: i32, plot: &mut dyn FnMut(i32, i32)| {
        if filled {
            for x in left..=right {
                plot(x, y);
            }
        } else {
            plot(left, y);
            if right != left {
                plot(right, y);
            }
        }
    };

    loop {
        row(x0, x1, y0, plot);
        if y1 != y0 {
            row(x0, x1, y1, plot);
        }
        let e2 = 2.0 * err;
        if e2 <= dy {
            y0 += 1;
            y1 -= 1;
            dy += a as f64;
            err += dy;
        }
        if e2 >= dx || 2.0 * err > dy {
            x0 += 1;
            x1 -= 1;
            dx += b1 as f64;
            err += dx;
        }
        if x0 > x1 {
            break;
        }
    }

    while ((y0 - y1) as i64) < b {
        row(x0 - 1, x1 + 1, y0, plot);
        y0 += 1;
        row(x0 - 1, x1 + 1, y1, plot);
        y1 -= 1;
    }
}

/// Fills a polygon with the even-odd rule, sampling at pixel centres, and includes its outline.
pub fn fill_polygon(points: &[PointI], plot: &mut impl FnMut(i32, i32)) {
    if points.is_empty() {
        return;
    }
    if points.len() < 3 {
        let (p, q) = (points[0], points[points.len() - 1]);
        line(p.x, p.y, q.x, q.y, plot);
        return;
    }
    let min_y = points.iter().map(|p| p.y).min().unwrap_or(0);
    let max_y = points.iter().map(|p| p.y).max().unwrap_or(0);
    let mut crossings: Vec<f64> = Vec::new();
    for y in min_y..=max_y {
        crossings.clear();
        let center = y as f64 + 0.5;
        for i in 0..points.len() {
            let (p, q) = (points[i], points[(i + 1) % points.len()]);
            let (py, qy) = (p.y as f64 + 0.5, q.y as f64 + 0.5);
            if py == qy {
                continue;
            }
            if center < py.min(qy) || center >= py.max(qy) {
                continue;
            }
            crossings.push(p.x as f64 + 0.5 + (center - py) * (q.x - p.x) as f64 / (qy - py));
        }
        // List<double>.Sort; equal crossings are interchangeable, so a stable sort gives the same spans.
        crossings.sort_by(|a, b| a.total_cmp(b));
        let mut i = 0;
        while i + 1 < crossings.len() {
            let left = (crossings[i] - 0.5).ceil() as i32;
            let right = (crossings[i + 1] - 0.5).floor() as i32;
            for x in left..=right {
                plot(x, y);
            }
            i += 2;
        }
    }
    for i in 0..points.len() {
        let (p, q) = (points[i], points[(i + 1) % points.len()]);
        line(p.x, p.y, q.x, q.y, plot);
    }
}

/// The region a fill covers: pixels whose colour is within the tolerance of the start pixel. A contiguous fill spreads
/// through neighbours (diagonals too when asked); otherwise every matching pixel of the buffer is taken. `clip` limits
/// it to a mask.
pub fn flood_region(source: &PixelBuffer, start_x: i32, start_y: i32, tolerance: i32, contiguous: bool, diagonal: bool, clip: Option<&[bool]>) -> Vec<bool> {
    let (w, h) = (source.width(), source.height());
    let mut region = vec![false; (w * h) as usize];
    if !source.contains(start_x, start_y) {
        return region;
    }
    let pixels = source.pixels();
    let target = source.get(start_x, start_y);
    // Tolerance 0..255 maps onto the squared distance metric of argb::distance (max 12 * 255^2).
    let limit = tolerance as i64 * tolerance as i64 * 12;
    let matches = |index: usize| {
        if tolerance == 0 {
            pixels[index] == target || (pixels[index] >> 24 == 0 && target >> 24 == 0)
        } else {
            argb::distance(pixels[index], target) as i64 <= limit
        }
    };
    let allowed = |index: usize| clip.is_none_or(|c| c[index]);

    if !contiguous {
        for (i, r) in region.iter_mut().enumerate() {
            *r = allowed(i) && matches(i);
        }
        return region;
    }

    if !allowed((start_y * w + start_x) as usize) {
        return region;
    }
    let mut stack: Vec<(i32, i32)> = vec![(start_x, start_y)];
    while let Some((x, y)) = stack.pop() {
        let row = (y * w) as usize;
        if region[row + x as usize] {
            continue;
        }
        let (mut left, mut right) = (x, x);
        while left > 0 {
            let i = row + left as usize - 1;
            if region[i] || !allowed(i) || !matches(i) {
                break;
            }
            left -= 1;
        }
        while right < w - 1 {
            let i = row + right as usize + 1;
            if region[i] || !allowed(i) || !matches(i) {
                break;
            }
            right += 1;
        }
        for i in left..=right {
            region[row + i as usize] = true;
        }
        let from = if diagonal { (left - 1).max(0) } else { left };
        let to = if diagonal { (right + 1).min(w - 1) } else { right };
        for ny in [y - 1, y + 1] {
            if (ny as u32) >= h as u32 {
                continue;
            }
            let nrow = (ny * w) as usize;
            let mut in_run = false;
            for i in from..=to {
                let index = nrow + i as usize;
                let ok = !region[index] && allowed(index) && matches(index);
                if ok && !in_run {
                    stack.push((i, ny));
                }
                in_run = ok;
            }
        }
    }
    region
}

/// Offsets of the pixels of a brush tip, relative to the pixel under the cursor.
pub fn brush_tip(size: i32, round: bool) -> Vec<PointI> {
    let size = size.clamp(1, 256);
    let mut points = Vec::new();
    let origin = -(size / 2);
    let radius = size as f64 / 2.0;
    let center = size as f64 / 2.0;
    for y in 0..size {
        for x in 0..size {
            if round && size > 2 {
                let dx = x as f64 + 0.5 - center;
                let dy = y as f64 + 0.5 - center;
                if dx * dx + dy * dy > radius * radius {
                    continue;
                }
            }
            points.push(PointI::new(origin + x, origin + y));
        }
    }
    points
}

/// The 4x4 Bayer matrix; values are 0..15.
pub const BAYER4: [i32; 16] = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];

/// The 8x8 Bayer matrix; values are 0..63.
pub const BAYER8: [i32; 64] = [
    0, 32, 8, 40, 2, 34, 10, 42, 48, 16, 56, 24, 50, 18, 58, 26, 12, 44, 4, 36, 14, 46, 6, 38, 60, 28, 52, 20, 62, 30, 54, 22,
    3, 35, 11, 43, 1, 33, 9, 41, 51, 19, 59, 27, 49, 17, 57, 25, 15, 47, 7, 39, 13, 45, 5, 37, 63, 31, 55, 23, 61, 29, 53, 21,
];

/// The ordered dithering threshold in 0..1 for a pixel position, from the 8x8 matrix when `large`, else the 4x4 one.
pub fn bayer_threshold(x: i32, y: i32, large: bool) -> f32 {
    if large {
        (BAYER8[((y & 7) * 8 + (x & 7)) as usize] as f32 + 0.5) / 64.0
    } else {
        (BAYER4[((y & 3) * 4 + (x & 3)) as usize] as f32 + 0.5) / 16.0
    }
}
