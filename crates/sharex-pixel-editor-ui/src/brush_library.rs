//! `BrushLibrary`: brushes made from selections, kept in the settings as text so they can be picked again, and the
//! pictures that show them (the options bar's picker and its menu).

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use gpui::RenderImage;
use sharex_pixel_editor::PointI;
use sharex_pixel_editor::sprite::Sprite;

/// At most this many brushes are kept (`MaxBrushes`).
pub const MAX_BRUSHES: usize = 32;

/// `Encode`: `x,y` pairs separated by spaces.
pub fn encode(tip: &[PointI]) -> String {
    tip.iter().map(|p| format!("{},{}", p.x, p.y)).collect::<Vec<_>>().join(" ")
}

/// `Decode`: the points, or `None` when a pair isn't two integers or there are none. A brush is cut from a sprite, so
/// one reaching further from its middle than a sprite is big (a hand-edited setting) is refused too, which keeps the
/// sums on its bounds small.
pub fn decode(text: &str) -> Option<Vec<PointI>> {
    let mut points = Vec::new();
    for part in text.split(' ').filter(|p| !p.is_empty()) {
        let mut xy = part.split(',');
        let (Some(x), Some(y), None) = (xy.next(), xy.next(), xy.next()) else { return None };
        let (x, y) = (parse_int(x)?, parse_int(y)?);
        if x.unsigned_abs() > Sprite::MAX_SIZE as u32 || y.unsigned_abs() > Sprite::MAX_SIZE as u32 {
            return None;
        }
        points.push(PointI::new(x, y));
    }
    (!points.is_empty()).then_some(points)
}

/// `int.TryParse(s, NumberStyles.Integer, CultureInfo.InvariantCulture)`: optional white space round an optional sign
/// and digits.
fn parse_int(s: &str) -> Option<i32> {
    let t = s.trim_matches(|c: char| c.is_whitespace());
    let digits = t.strip_prefix(['+', '-']).unwrap_or(t);
    if digits.is_empty() || !digits.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    t.parse().ok()
}

/// `Add`: puts a brush first, removing an identical one, keeping [`MAX_BRUSHES`].
pub fn add(brushes: &mut Vec<String>, tip: &[PointI]) {
    let encoded = encode(tip);
    brushes.retain(|b| *b != encoded);
    brushes.insert(0, encoded);
    brushes.truncate(MAX_BRUSHES);
}

/// `Bounds`: the tip's bounding box (left, top, right, bottom, exclusive).
pub fn bounds(tip: &[PointI]) -> (i32, i32, i32, i32) {
    let (l, t) = (tip.iter().map(|p| p.x).min().unwrap_or(0), tip.iter().map(|p| p.y).min().unwrap_or(0));
    let (r, b) = (tip.iter().map(|p| p.x).max().unwrap_or(0) + 1, tip.iter().map(|p| p.y).max().unwrap_or(0) + 1);
    (l, t, r, b)
}

/// `Preview`: the tip in light grey, fitted to a `size` square (by whole steps when it grows) with nearest pixels and
/// centred in it, drawn `shown` wide (a menu's 16px icon box shrinks the 24px previews). The picture is the whole
/// square at `scale` device pixels per logical one, so it is drawn at `shown` by `shown` without stretching.
pub fn preview(tip: &[PointI], size: f32, shown: f32, scale: f32) -> Option<Arc<RenderImage>> {
    let (l, t, r, b) = bounds(tip);
    let (w, h) = (r - l, b - t);
    // No brush cut from a sprite is bigger than the sprite.
    if w <= 0 || h <= 0 || w > Sprite::MAX_SIZE || h > Sprite::MAX_SIZE {
        return None;
    }
    let mut fit = (size / w as f32).min(size / h as f32);
    if fit >= 1.0 {
        fit = fit.floor();
    }
    let (lw, lh) = ((w as f32 * fit).max(1.0), (h as f32 * fit).max(1.0));
    let k = shown / size * scale;
    let side = ((shown * scale).round() as i32).max(1);
    let (dw, dh) = (((lw * k).round() as i32).clamp(1, side), ((lh * k).round() as i32).clamp(1, side));
    // Centred as Avalonia's layout rounding puts it: halves to even.
    let (ox, oy) = ((((size - lw) / 2.0) * k).round_ties_even() as i32, (((size - lh) / 2.0) * k).round_ties_even() as i32);
    let (ox, oy) = (ox.clamp(0, side - dw), oy.clamp(0, side - dh));
    let mut mask = vec![false; (w * h) as usize];
    for p in tip {
        mask[((p.y - t) * w + p.x - l) as usize] = true;
    }
    let mut bgra = vec![0u8; (side * side * 4) as usize];
    // Nearest pixels sampled at each device pixel's centre, as Avalonia draws a bitmap with `BitmapInterpolationMode.None`.
    for y in 0..dh {
        let sy = ((2 * y as i64 + 1) * h as i64 / (2 * dh as i64)) as i32;
        for x in 0..dw {
            let sx = ((2 * x as i64 + 1) * w as i64 / (2 * dw as i64)) as i32;
            if mask[(sy * w + sx) as usize] {
                let i = (((oy + y) * side + ox + x) * 4) as usize;
                bgra[i..i + 4].copy_from_slice(&[0xE0, 0xE0, 0xE0, 0xFF]);
            }
        }
    }
    let image = image::RgbaImage::from_raw(side as u32, side as u32, bgra)?;
    Some(Arc::new(RenderImage::new([image::Frame::new(image)])))
}

/// What a preview is made for: the tip, the square, the size it is drawn and the device scale.
type Key = (String, u32, u32, u32);

/// The previews the window draws, made once and dropped from the GPU when a frame no longer uses them (GPUI keeps a
/// drawn image until `drop_image`).
#[derive(Default)]
pub(crate) struct PreviewCache {
    images: HashMap<Key, Arc<RenderImage>>,
    used: HashSet<Key>,
    /// The previews of the open menu, kept while it is open.
    pub(crate) pinned: Vec<Key>,
}

impl PreviewCache {
    pub(crate) fn get(&mut self, tip: &[PointI], size: f32, shown: f32, scale: f32) -> (Key, Option<Arc<RenderImage>>) {
        let key = (encode(tip), size.to_bits(), shown.to_bits(), scale.to_bits());
        self.used.insert(key.clone());
        if let Some(image) = self.images.get(&key) {
            return (key, Some(image.clone()));
        }
        let image = preview(tip, size, shown, scale);
        if let Some(image) = &image {
            self.images.insert(key.clone(), image.clone());
        }
        (key, image)
    }

    /// Drops the previews this frame didn't use (nor the open menu).
    pub(crate) fn end_frame(&mut self, window: &mut gpui::Window) {
        let used = std::mem::take(&mut self.used);
        let pinned = &self.pinned;
        self.images.retain(|key, image| {
            let keep = used.contains(key) || pinned.contains(key);
            if !keep {
                let _ = window.drop_image(image.clone());
            }
            keep
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brushes_are_text_that_round_trips() {
        let tip = vec![PointI::new(0, 0), PointI::new(-1, 2)];
        assert_eq!(encode(&tip), "0,0 -1,2");
        assert_eq!(decode("0,0 -1,2"), Some(tip));
        assert_eq!(decode("  1,2  "), Some(vec![PointI::new(1, 2)]));
        assert_eq!(decode("1,2,3"), None);
        assert_eq!(decode("a,1"), None);
        assert_eq!(decode(""), None);
        assert_eq!(decode("2147483646,0 2147483647,0"), None);
        assert_eq!(decode("-2147483648,0"), None);
    }

    #[test]
    fn adding_a_brush_puts_it_first_once() {
        let mut brushes = vec!["1,1".to_owned(), "0,0".to_owned()];
        add(&mut brushes, &[PointI::new(0, 0)]);
        assert_eq!(brushes, ["0,0", "1,1"]);
        let mut many: Vec<String> = (0..40).map(|i| format!("{i},0")).collect();
        add(&mut many, &[PointI::new(99, 0)]);
        assert_eq!((many.len(), many[0].as_str()), (MAX_BRUSHES, "99,0"));
    }

    #[test]
    fn a_preview_fits_its_square_by_whole_steps() {
        // 3 by 2 in 16: five times, 15 by 10, centred: 0.5 and 3 in, rounded to 0 and 3.
        let image = preview(&[PointI::new(0, 0), PointI::new(2, 1)], 16.0, 16.0, 1.0).unwrap();
        let frame = image.as_bytes(0).unwrap();
        let lit = |x: usize, y: usize| frame[(y * 16 + x) * 4 + 3] != 0;
        assert_eq!(image.size(0).width.0, 16);
        assert!(lit(0, 3) && lit(4, 3) && !lit(5, 3) && !lit(0, 2) && lit(14, 12) && !lit(15, 12) && !lit(0, 8) && !lit(14, 13));
        // A 3 by 3 ring in 24 drawn in 16: its rows and columns split 5, 6, 5 (centre sampling), as in C#.
        let ring: Vec<PointI> = (0..3).flat_map(|y| (0..3).map(move |x| PointI::new(x, y))).filter(|p| *p != PointI::new(1, 1)).collect();
        let image = preview(&ring, 24.0, 16.0, 1.0).unwrap();
        let frame = image.as_bytes(0).unwrap();
        let lit = |x: usize, y: usize| frame[(y * 16 + x) * 4 + 3] != 0;
        assert!(lit(4, 7) && !lit(5, 7) && !lit(10, 7) && lit(11, 7) && lit(7, 4) && !lit(7, 5) && !lit(7, 10) && lit(7, 11));
        // A 24px preview drawn in 16 at 150%: 24 device pixels.
        assert_eq!(preview(&[PointI::new(0, 0)], 24.0, 16.0, 1.5).unwrap().size(0).width.0, 24);
        // Wider than a sprite: not drawn.
        assert!(preview(&[PointI::new(-8192, -8192), PointI::new(8192, 8192)], 16.0, 16.0, 1.0).is_none());
    }
}
