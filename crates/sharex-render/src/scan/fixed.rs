//! Skia's fixed-point types (`SkFixed` 16.16, `SkFDot6` 26.6) and their helpers (`SkFixed.h`, `SkFDot6.h`).

pub type Fixed = i32;
pub type FDot6 = i32;

pub const FIXED1: Fixed = 1 << 16;
pub const FIXED_HALF: Fixed = 1 << 15;
pub const MAX_S32: i32 = i32::MAX;
pub const MIN_S32: i32 = -i32::MAX;

/// `SkLeftShift`: a left shift done on the unsigned bits, as Skia does to keep negative values defined.
#[inline]
pub fn left_shift(v: i32, s: u32) -> i32 {
    ((v as u32) << s) as i32
}

#[inline]
pub fn int_to_fixed(n: i32) -> Fixed {
    ((n as u32) << 16) as i32
}

#[inline]
pub fn fixed_round_to_int(x: Fixed) -> i32 {
    x.wrapping_add(FIXED_HALF) >> 16
}

#[inline]
pub fn fixed_ceil_to_int(x: Fixed) -> i32 {
    x.wrapping_add(FIXED1 - 1) >> 16
}

#[inline]
pub fn fixed_floor_to_int(x: Fixed) -> i32 {
    x >> 16
}

#[inline]
pub fn fixed_round_to_fixed(x: Fixed) -> Fixed {
    ((x.wrapping_add(FIXED_HALF) as u32) & 0xFFFF_0000) as i32
}

#[inline]
pub fn fixed_ceil_to_fixed(x: Fixed) -> Fixed {
    ((x.wrapping_add(FIXED1 - 1) as u32) & 0xFFFF_0000) as i32
}

#[inline]
pub fn fixed_floor_to_fixed(x: Fixed) -> Fixed {
    ((x as u32) & 0xFFFF_0000) as i32
}

/// `SkFixedMul`: `(int64)a * b >> 16`.
#[inline]
pub fn fixed_mul(a: Fixed, b: Fixed) -> Fixed {
    ((a as i64 * b as i64) >> 16) as i32
}

/// `SkFixedDiv`: the 16.16 quotient, clamped to 32 bits.
#[inline]
pub fn fixed_div(numer: i32, denom: i32) -> Fixed {
    ((numer as i64) << 16).checked_div(denom as i64).unwrap_or(0).clamp(MIN_S32 as i64, MAX_S32 as i64) as i32
}

#[inline]
pub fn fdot6_round(x: FDot6) -> i32 {
    (x + 32) >> 6
}

#[inline]
pub fn fixed_to_fdot6(x: Fixed) -> FDot6 {
    x >> 10
}

#[inline]
pub fn fdot6_to_fixed(x: FDot6) -> Fixed {
    left_shift(x, 10)
}

/// `SkFDot6ToFixedDiv2`.
#[inline]
pub fn fdot6_to_fixed_div2(x: FDot6) -> Fixed {
    left_shift(x, 16 - 6 - 1)
}

/// `SkScalarToFDot6`: `(SkFDot6)(x * 64)`, truncated (C's float to int conversion, saturating here).
#[inline]
pub fn scalar_to_fdot6(x: f32) -> FDot6 {
    (x * 64.0) as i32
}

/// `SkFDot6Div`.
#[inline]
pub fn fdot6_div(a: FDot6, b: FDot6) -> Fixed {
    if a == a as i16 as i32 { left_shift(a, 16).checked_div(b).unwrap_or(0) } else { fixed_div(a, b) }
}

/// `SkCLZ`.
#[inline]
pub fn clz(x: u32) -> u32 {
    x.leading_zeros()
}

fn cheap_distance(dx: FDot6, dy: FDot6) -> FDot6 {
    let (dx, dy) = (dx.wrapping_abs(), dy.wrapping_abs());
    if dx > dy { dx + (dy >> 1) } else { dy + (dx >> 1) }
}

/// `diff_to_shift`: how many times to halve a curve of this extent before it is flat enough.
pub fn diff_to_shift(dx: FDot6, dy: FDot6, shift_aa: i32) -> i32 {
    let mut dist = cheap_distance(dx, dy);
    dist = (dist + (1 << 4)) >> (3 + shift_aa);
    (32 - clz(dist as u32) as i32) >> 1
}

/// `cubic_delta_from_line`: how far a cubic strays from its chord.
pub fn cubic_delta_from_line(a: FDot6, b: FDot6, c: FDot6, d: FDot6) -> FDot6 {
    let one_third = ((a * 8 - b * 15 + 6 * c + d) * 19) >> 9;
    let two_third = ((a + 6 * b - c * 15 + d * 8) * 19) >> 9;
    one_third.wrapping_abs().max(two_third.wrapping_abs())
}
