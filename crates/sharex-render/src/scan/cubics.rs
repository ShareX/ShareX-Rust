//! `SkChopMonoCubicAtY` / `SkChopMonoCubicAtX`: a monotonic cubic cut where it crosses a horizontal or vertical line,
//! found with Skia's double-precision cubic solver (`SkCubics`, `SkBezierCubic`).
//!
//! Not ported yet: `None` makes the clipper fall back to `mono_cubic_closestT`, as Skia does when its solver finds no
//! root.

use tiny_skia::Point;

pub fn chop_mono_cubic_at(_src: &[Point; 4], _value: f32, _vertical: bool) -> Option<[Point; 7]> {
    None
}
