//! Straight (not premultiplied) `0xAARRGGBB` colours, the pixel format of every sprite buffer (`Core/Argb.cs`).

use crate::dotnet::{clamp, clamp_f32, round_to_i32};

pub const TRANSPARENT: u32 = 0;
pub const BLACK: u32 = 0xFF00_0000;
pub const WHITE: u32 = 0xFFFF_FFFF;

pub const fn a(c: u32) -> i32 {
    (c >> 24) as i32
}

pub const fn r(c: u32) -> i32 {
    ((c >> 16) & 0xFF) as i32
}

pub const fn g(c: u32) -> i32 {
    ((c >> 8) & 0xFF) as i32
}

pub const fn b(c: u32) -> i32 {
    (c & 0xFF) as i32
}

/// A colour from channels, each clamped to 0..255.
pub fn make(a: i32, r: i32, g: i32, b: i32) -> u32 {
    ((clamp(a, 0, 255) as u32) << 24) | ((clamp(r, 0, 255) as u32) << 16) | ((clamp(g, 0, 255) as u32) << 8) | clamp(b, 0, 255) as u32
}

pub fn with_alpha(c: u32, a: i32) -> u32 {
    (c & 0x00FF_FFFF) | ((clamp(a, 0, 255) as u32) << 24)
}

pub const fn opaque(c: u32) -> u32 {
    c | 0xFF00_0000
}

/// `RRGGBB`, or `RRGGBBAA` when the colour is not opaque, in upper case.
pub fn to_hex(c: u32) -> String {
    if a(c) == 255 { format!("{:06X}", c & 0xFF_FFFF) } else { format!("{:06X}{:02X}", c & 0xFF_FFFF, a(c)) }
}

/// Reads `RGB`, `RRGGBB` or `RRGGBBAA`, with or without `#`, ignoring surrounding white space.
pub fn try_parse_hex(text: &str) -> Option<u32> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    let s = trimmed.trim_start_matches('#');
    let expanded: String;
    let s = if s.encode_utf16().count() == 3 && s.chars().count() == 3 {
        let c: Vec<char> = s.chars().collect();
        expanded = [c[0], c[0], c[1], c[1], c[2], c[2]].iter().collect();
        expanded.as_str()
    } else {
        s
    };
    // The length is counted in UTF-16 units, as `string.Length`.
    let length = s.encode_utf16().count();
    if length != 6 && length != 8 {
        return None;
    }
    // uint.TryParse with NumberStyles.HexNumber: hex digits, with white space allowed before and after them.
    let digits = s.trim_matches(|c| matches!(c, '\t'..='\r' | ' '));
    if digits.is_empty() || !digits.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let value = u32::from_str_radix(digits, 16).ok()?;
    Some(if length == 6 { 0xFF00_0000 | value } else { ((value & 0xFF) << 24) | (value >> 8) })
}

pub fn premultiply(c: u32) -> u32 {
    let a = c >> 24;
    if a == 255 {
        return c;
    }
    if a == 0 {
        return 0;
    }
    let r = (((c >> 16) & 0xFF) * a + 127) / 255;
    let g = (((c >> 8) & 0xFF) * a + 127) / 255;
    let b = ((c & 0xFF) * a + 127) / 255;
    (a << 24) | (r << 16) | (g << 8) | b
}

/// Source-over compositing of `src` on `dst` with an extra 0..255 opacity (`Argb.Over`).
pub fn over(dst: u32, src: u32, opacity: i32) -> u32 {
    let mut sa = a(src);
    if opacity != 255 {
        sa = (sa * opacity + 127) / 255;
    }
    if sa <= 0 {
        return dst;
    }
    let da = a(dst);
    if sa == 255 || da == 0 {
        return (src & 0x00FF_FFFF) | ((sa as u32) << 24);
    }
    let rest = da * (255 - sa);
    let out_a255 = sa * 255 + rest;
    let r = (r(src) * sa * 255 + r(dst) * rest + out_a255 / 2) / out_a255;
    let g = (g(src) * sa * 255 + g(dst) * rest + out_a255 / 2) / out_a255;
    let b = (b(src) * sa * 255 + b(dst) * rest + out_a255 / 2) / out_a255;
    make((out_a255 + 127) / 255, r, g, b)
}

/// Interpolates premultiplied, so transparent ends do not bleed their hidden colour.
pub fn lerp(ca: u32, cb: u32, t: f32) -> u32 {
    let t = clamp_f32(t, 0.0, 1.0);
    let (aa, ba) = (a(ca), a(cb));
    let out_a = aa as f32 + (ba - aa) as f32 * t;
    if out_a <= 0.0 {
        return 0;
    }
    let wa = aa as f32 * (1.0 - t);
    let wb = ba as f32 * t;
    let sum = wa + wb;
    if sum <= 0.0 {
        return 0;
    }
    make(
        round_to_i32(out_a),
        round_to_i32((r(ca) as f32 * wa + r(cb) as f32 * wb) / sum),
        round_to_i32((g(ca) as f32 * wa + g(cb) as f32 * wb) / sum),
        round_to_i32((b(ca) as f32 * wa + b(cb) as f32 * wb) / sum),
    )
}

/// Squared colour distance that also weighs alpha; fully transparent colours are all equal.
pub fn distance(ca: u32, cb: u32) -> i32 {
    let (aa, ba) = (a(ca), a(cb));
    if aa == 0 && ba == 0 {
        return 0;
    }
    let (dr, dg, db, da) = (r(ca) - r(cb), g(ca) - g(cb), b(ca) - b(cb), aa - ba);
    2 * dr * dr + 4 * dg * dg + 3 * db * db + 3 * da * da
}

pub fn luma(c: u32) -> i32 {
    (r(c) * 299 + g(c) * 587 + b(c) * 114) / 1000
}

fn hue(r: f32, g: f32, b: f32, max: f32, d: f32) -> f32 {
    let mut h = if max == r {
        60.0 * (((g - b) / d) % 6.0)
    } else if max == g {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    if h < 0.0 {
        h += 360.0;
    }
    h
}

fn channels(c: u32) -> (f32, f32, f32) {
    (r(c) as f32 / 255.0, g(c) as f32 / 255.0, b(c) as f32 / 255.0)
}

/// Hue 0..360, saturation and value 0..1.
pub fn to_hsv(c: u32) -> (f32, f32, f32) {
    let (r, g, b) = channels(c);
    let max = r.max(g.max(b));
    let min = r.min(g.min(b));
    let d = max - min;
    let h = if d > 0.0 { hue(r, g, b, max, d) } else { 0.0 };
    (h, if max <= 0.0 { 0.0 } else { d / max }, max)
}

fn sector(h: f32, c: f32, x: f32) -> (f32, f32, f32) {
    match (h / 60.0) as i32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    }
}

pub fn from_hsv(h: f32, s: f32, v: f32, alpha: i32) -> u32 {
    let h = ((h % 360.0) + 360.0) % 360.0;
    let s = clamp_f32(s, 0.0, 1.0);
    let v = clamp_f32(v, 0.0, 1.0);
    let c = v * s;
    let x = c * (1.0 - (h / 60.0 % 2.0 - 1.0).abs());
    let m = v - c;
    let (r, g, b) = sector(h, c, x);
    make(alpha, round_to_i32((r + m) * 255.0), round_to_i32((g + m) * 255.0), round_to_i32((b + m) * 255.0))
}

/// Hue 0..360, saturation and lightness 0..1.
pub fn to_hsl(c: u32) -> (f32, f32, f32) {
    let (r, g, b) = channels(c);
    let max = r.max(g.max(b));
    let min = r.min(g.min(b));
    let d = max - min;
    let l = (max + min) / 2.0;
    if d <= 0.0 {
        return (0.0, 0.0, l);
    }
    let s = d / (1.0 - (2.0 * l - 1.0).abs());
    (hue(r, g, b, max, d), clamp_f32(s, 0.0, 1.0), l)
}

pub fn from_hsl(h: f32, s: f32, l: f32, alpha: i32) -> u32 {
    let h = ((h % 360.0) + 360.0) % 360.0;
    let s = clamp_f32(s, 0.0, 1.0);
    let l = clamp_f32(l, 0.0, 1.0);
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - (h / 60.0 % 2.0 - 1.0).abs());
    let m = l - c / 2.0;
    let (r, g, b) = sector(h, c, x);
    make(alpha, round_to_i32((r + m) * 255.0), round_to_i32((g + m) * 255.0), round_to_i32((b + m) * 255.0))
}
