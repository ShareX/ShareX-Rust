//! `SkChopMonoCubicAtY` / `SkChopMonoCubicAtX`: a monotonic cubic cut where it crosses a horizontal or vertical line,
//! found with Skia m119's double-precision solvers (`SkCubics`, `SkQuads`, `SkBezierCubic`, `SkFloatingPoint.cpp`).

use tiny_skia::Point;

/// `sk_double_nearly_zero`.
fn nearly_zero(a: f64) -> bool {
    a == 0.0 || a.abs() < f32::EPSILON as f64
}

/// `sk_doubles_nearly_equal_ulps` with 16 ulps.
fn nearly_equal_ulps(a: f64, b: f64) -> bool {
    let magnitude = |x: f64| f64::from_bits(x.to_bits() & 0x7FF0_0000_0000_0000);
    let max_magnitude = magnitude(a).max(f64::MIN_POSITIVE).max(magnitude(b));
    let tolerance = max_magnitude * (f64::EPSILON * 17.0);
    a == b || (b - a).abs() < tolerance
}

fn nearly_equal(x: f64, y: f64) -> bool {
    if nearly_zero(x) { nearly_zero(y) } else { nearly_equal_ulps(x, y) }
}

// --- SkQuads ---------------------------------------------------------------------------------------------------------

fn solve_linear(m: f64, b: f64, solution: &mut [f64]) -> usize {
    if nearly_zero(m) {
        solution[0] = 0.0;
        return if nearly_zero(b) { 1 } else { 0 };
    }
    solution[0] = -b / m;
    if solution[0].is_finite() { 1 } else { 0 }
}

fn close_to_linear(a: f64, b: f64) -> bool {
    if a != 0.0 { (b / a).abs() >= 1.0e16 } else { true }
}

fn discriminant(a: f64, b: f64, c: f64) -> f64 {
    let b2 = b * b;
    let ac = a * c;
    let rough = b2 - ac;
    if 3.0 * rough.abs() >= b2 + ac {
        return rough;
    }
    let b2_err = b.mul_add(b, -b2);
    let ac_err = a.mul_add(c, -ac);
    (b2 - ac) + (b2_err - ac_err)
}

/// `SkQuads::Roots(A, B, C)`: the roots of `A x^2 - 2 B x + C`.
fn quad_roots(a: f64, b: f64, c: f64) -> (f64, f64, f64) {
    let d = discriminant(a, b, c);
    if a == 0.0 {
        let root = if b == 0.0 { if c == 0.0 { f64::INFINITY } else { f64::NAN } } else { c / (2.0 * b) };
        return (d, root, root);
    }
    if d == 0.0 {
        return (d, b / a, b / a);
    }
    if d > 0.0 {
        let s = d.sqrt();
        let r = if b > 0.0 { b + s } else { b - s };
        return (d, r / a, c / r);
    }
    (d, f64::NAN, f64::NAN)
}

/// `SkQuads::RootsReal`.
fn quads_roots_real(a: f64, b: f64, c: f64, solution: &mut [f64]) -> usize {
    if close_to_linear(a, b) {
        return solve_linear(b, c, solution);
    }
    let (d, r0, r1) = quad_roots(a, -0.5 * b, c);
    if !d.is_finite() || d < 0.0 {
        return 0;
    }
    let zero_if_tiny = |x: f64| if nearly_zero(x) { 0.0 } else { x };
    let mut n = 0;
    for r in [zero_if_tiny(r0), zero_if_tiny(r1)] {
        if r.is_finite() {
            solution[n] = r;
            n += 1;
        }
    }
    if n == 2 && nearly_equal_ulps(solution[0], solution[1]) {
        n = 1;
    }
    n
}

// --- SkCubics --------------------------------------------------------------------------------------------------------

fn close_to_a_quadratic(a: f64, b: f64) -> bool {
    if nearly_zero(b) { nearly_zero(a) } else { (a / b).abs() < 1.0e-7 }
}

/// `SkCubics::RootsReal`.
fn cubic_roots_real(a: f64, b: f64, c: f64, d: f64, solution: &mut [f64; 3]) -> usize {
    if close_to_a_quadratic(a, b) {
        return quads_roots_real(b, c, d, solution);
    }
    if nearly_zero(d) {
        let mut num = quads_roots_real(a, b, c, solution);
        if solution[..num].iter().any(|s| nearly_zero(*s)) {
            return num;
        }
        solution[num] = 0.0;
        num += 1;
        return num;
    }
    if nearly_zero(a + b + c + d) {
        let mut num = quads_roots_real(a, a + b, -d, solution);
        if solution[..num].iter().any(|s| nearly_equal_ulps(*s, 1.0)) {
            return num;
        }
        solution[num] = 1.0;
        num += 1;
        return num;
    }
    let inv_a = 1.0 / a;
    let (a, b, c) = (b * inv_a, c * inv_a, d * inv_a);
    let a2 = a * a;
    let q = (a2 - b * 3.0) / 9.0;
    let r = (2.0 * a2 * a - 9.0 * a * b + 27.0 * c) / 54.0;
    let r2 = r * r;
    let q3 = q * q * q;
    let r2_minus_q3 = r2 - q3;
    if !r2_minus_q3.is_finite() {
        return 0;
    }
    let adiv3 = a / 3.0;
    const PI: f64 = std::f64::consts::PI;
    let mut n = 0;
    if r2_minus_q3 < 0.0 {
        let theta = (r / q3.sqrt()).clamp(-1.0, 1.0).acos();
        let neg2_root_q = -2.0 * q.sqrt();
        solution[n] = neg2_root_q * (theta / 3.0).cos() - adiv3;
        n += 1;
        let r = neg2_root_q * ((theta + 2.0 * PI) / 3.0).cos() - adiv3;
        if !nearly_equal(solution[0], r) {
            solution[n] = r;
            n += 1;
        }
        let r = neg2_root_q * ((theta - 2.0 * PI) / 3.0).cos() - adiv3;
        if !nearly_equal(solution[0], r) && (n == 1 || !nearly_equal(solution[1], r)) {
            solution[n] = r;
            n += 1;
        }
    } else {
        let sqrt_r2_minus_q3 = r2_minus_q3.sqrt();
        let mut big_a = r.abs() + sqrt_r2_minus_q3;
        big_a = big_a.cbrt();
        if r > 0.0 {
            big_a = -big_a;
        }
        if !nearly_zero(big_a) {
            big_a += q / big_a;
        }
        solution[n] = big_a - adiv3;
        n += 1;
        if !nearly_zero(r2) && nearly_equal_ulps(r2, q3) {
            let r = -big_a / 2.0 - adiv3;
            if !nearly_equal(solution[0], r) {
                solution[n] = r;
                n += 1;
            }
        }
    }
    n
}

/// `SkCubics::RootsValidT`: the real roots in 0..1, with values just outside snapped onto 0 or 1.
fn roots_valid_t(a: f64, b: f64, c: f64, d: f64, solution: &mut [f64; 3]) -> usize {
    let mut all = [0.0; 3];
    let real = cubic_roots_real(a, b, c, d, &mut all);
    let mut found = 0;
    for &t in &all[..real] {
        if (1.0..=1.00005).contains(&t) {
            if (found < 1 || !nearly_equal_ulps(solution[0], 1.0)) && (found < 2 || !nearly_equal_ulps(solution[1], 1.0)) {
                solution[found] = 1.0;
                found += 1;
            }
        } else if t >= -0.00005 && (t <= 0.0 || nearly_zero(t)) {
            if (found < 1 || !nearly_zero(solution[0])) && (found < 2 || !nearly_zero(solution[1])) {
                solution[found] = 0.0;
                found += 1;
            }
        } else if t > 0.0 && t < 1.0 {
            solution[found] = t;
            found += 1;
        }
    }
    found
}

/// `SkCubics::EvalAt`, with fused multiply-adds as Skia writes it.
fn eval_at(a: f64, b: f64, c: f64, d: f64, t: f64) -> f64 {
    t.mul_add(t.mul_add(t.mul_add(a, b), c), d)
}

fn approximately_zero(x: f64) -> bool {
    x.abs() < 0.00000001
}

fn binary_search(a: f64, b: f64, c: f64, d: f64, mut start: f64, mut stop: f64) -> f64 {
    let left = eval_at(a, b, c, d, start);
    if approximately_zero(left) {
        return start;
    }
    let right = eval_at(a, b, c, d, stop);
    if !left.is_finite() || !right.is_finite() {
        return -1.0;
    }
    if (left > 0.0 && right > 0.0) || (left < 0.0 && right < 0.0) {
        return -1.0;
    }
    for _ in 0..1000 {
        let step = (start + stop) / 2.0;
        let curr = eval_at(a, b, c, d, step);
        if approximately_zero(curr) {
            return step;
        }
        if (curr < 0.0 && left < 0.0) || (curr > 0.0 && left > 0.0) {
            start = step;
        } else {
            stop = step;
        }
    }
    -1.0
}

/// `SkCubics::BinarySearchRootsValidT`.
fn binary_search_roots_valid_t(a: f64, b: f64, c: f64, d: f64, solution: &mut [f64; 3]) -> usize {
    if !a.is_finite() || !b.is_finite() || !c.is_finite() || !d.is_finite() {
        return 0;
    }
    let mut regions = [0.0, 0.0, 0.0, 1.0];
    let mut min_max = [0.0; 2];
    let mut roots = [0.0; 2];
    let num = quads_roots_real(3.0 * a, 2.0 * b, c, &mut roots);
    let mut extrema = 0;
    for &t in &roots[..num] {
        if (0.0..=1.0).contains(&t) {
            min_max[extrema] = t;
            extrema += 1;
        }
    }
    let mut start = 2 - extrema;
    if extrema == 1 {
        regions[start + 1] = min_max[0];
    }
    if extrema == 2 {
        regions[start + 1] = min_max[0].min(min_max[1]);
        regions[start + 2] = min_max[0].max(min_max[1]);
    }
    let mut found = 0;
    while start < 3 {
        let root = binary_search(a, b, c, d, regions[start], regions[start + 1]);
        if root >= 0.0
            && (found < 1 || !approximately_zero(solution[0] - root))
            && (found < 2 || !approximately_zero(solution[1] - root))
        {
            solution[found] = root;
            found += 1;
        }
        start += 1;
    }
    found
}

/// `first_axis_intersection`: the t where the cubic's x (or y) is `intercept`.
fn first_axis_intersection(coeffs: &[f64; 8], y_direction: bool, intercept: f64) -> Option<f64> {
    let o = y_direction as usize;
    let p = |n: usize| coeffs[2 * n + o];
    let a = -p(0) + 3.0 * p(1) - 3.0 * p(2) + p(3);
    let b = 3.0 * p(0) - 6.0 * p(1) + 3.0 * p(2);
    let c = -3.0 * p(0) + 3.0 * p(1);
    let d = p(0) - intercept;
    let mut roots = [0.0; 3];
    let count = roots_valid_t(a, b, c, d, &mut roots);
    if count == 0 {
        return None;
    }
    let close = |t: f64| eval_at(a, b, c, d, t).abs() < 0.00001;
    if let Some(&t) = roots[..count].iter().find(|t| close(**t)) {
        return Some(t);
    }
    let count = binary_search_roots_valid_t(a, b, c, d, &mut roots);
    roots[..count].iter().copied().find(|t| close(*t))
}

fn interpolate(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

/// `SkChopMonoCubicAtY` (`vertical`) or `SkChopMonoCubicAtX`: the two halves, `None` when no root is close enough.
pub fn chop_mono_cubic_at(src: &[Point; 4], value: f32, vertical: bool) -> Option<[Point; 7]> {
    let c: [f64; 8] = std::array::from_fn(|i| if i % 2 == 0 { src[i / 2].x as f64 } else { src[i / 2].y as f64 });
    let t = first_axis_intersection(&c, vertical, value as f64)?;
    // SkBezierCubic::Subdivide.
    let (x, y) = (|n: usize| c[2 * n], |n: usize| c[2 * n + 1]);
    let (x01, y01) = (interpolate(x(0), x(1), t), interpolate(y(0), y(1), t));
    let (x12, y12) = (interpolate(x(1), x(2), t), interpolate(y(1), y(2), t));
    let (x23, y23) = (interpolate(x(2), x(3), t), interpolate(y(2), y(3), t));
    let (ax2, ay2) = (interpolate(x01, x12, t), interpolate(y01, y12, t));
    let (bx1, by1) = (interpolate(x12, x23, t), interpolate(y12, y23, t));
    let (mx, my) = (interpolate(ax2, bx1, t), interpolate(ay2, by1, t));
    let p = |x: f64, y: f64| Point::from_xy(x as f32, y as f32);
    Some([p(x(0), y(0)), p(x01, y01), p(ax2, ay2), p(mx, my), p(bx1, by1), p(x23, y23), p(x(3), y(3))])
}
