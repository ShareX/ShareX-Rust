//! Pixel effects for the effect annotations (blur, pixelate, highlight, magnify) and drop shadows.
//! All functions work on premultiplied tiny-skia pixmaps.

use sharex_annotate::{IntRect, Rgba8};
use tiny_skia::{IntSize, Pixmap, PremultipliedColorU8};

/// Gaussian blur with standard deviation `sigma`, approximated by three box blurs (as Skia does for large
/// sigmas). Edges are clamped, like `SKShaderTileMode.Clamp` padding in `BlurAnnotation`.
pub fn gaussian_blur(src: &Pixmap, sigma: f32) -> Pixmap {
    let mut out = src.clone();
    if sigma <= 0.0 {
        return out;
    }
    let boxes = box_sizes(sigma, 3);
    let (w, h) = (src.width() as usize, src.height() as usize);
    let mut buf: Vec<[u32; 4]> = out.pixels().iter().map(|p| [p.red() as u32, p.green() as u32, p.blue() as u32, p.alpha() as u32]).collect();
    let mut tmp = buf.clone();
    for r in boxes {
        let r = (r - 1) / 2;
        box_blur_h(&buf, &mut tmp, w, h, r);
        box_blur_v(&tmp, &mut buf, w, h, r);
    }
    for (dst, p) in out.pixels_mut().iter_mut().zip(buf) {
        let a = p[3].min(255) as u8;
        *dst = PremultipliedColorU8::from_rgba(p[0].min(a as u32) as u8, p[1].min(a as u32) as u8, p[2].min(a as u32) as u8, a)
            .unwrap_or(PremultipliedColorU8::TRANSPARENT);
    }
    out
}

/// How far, in pixels, [`gaussian_blur`] reaches: the sum of its box radii.
pub fn blur_reach(sigma: f32) -> u32 {
    if sigma <= 0.0 {
        return 0;
    }
    box_sizes(sigma, 3).iter().map(|b| ((b - 1) / 2) as u32).sum()
}

/// Box sizes whose three passes approximate a Gaussian of `sigma` (Kovesi).
fn box_sizes(sigma: f32, n: usize) -> Vec<usize> {
    let w_ideal = ((12.0 * sigma * sigma / n as f32) + 1.0).sqrt();
    let mut wl = w_ideal.floor() as i32;
    if wl % 2 == 0 {
        wl -= 1;
    }
    let wu = wl + 2;
    let m_ideal = (12.0 * sigma * sigma - (n as f32) * (wl * wl) as f32 - 4.0 * n as f32 * wl as f32 - 3.0 * n as f32) / (-4.0 * wl as f32 - 4.0);
    let m = m_ideal.round() as usize;
    (0..n).map(|i| if i < m { wl.max(1) as usize } else { wu.max(1) as usize }).collect()
}

fn box_blur_h(src: &[[u32; 4]], dst: &mut [[u32; 4]], w: usize, h: usize, r: usize) {
    if r == 0 {
        dst.copy_from_slice(src);
        return;
    }
    let div = (2 * r + 1) as u32;
    for y in 0..h {
        let row = &src[y * w..(y + 1) * w];
        let out = &mut dst[y * w..(y + 1) * w];
        let mut acc = [0u32; 4];
        let at = |i: isize| row[i.clamp(0, w as isize - 1) as usize];
        for i in -(r as isize)..=(r as isize) {
            let p = at(i);
            for c in 0..4 {
                acc[c] += p[c];
            }
        }
        for x in 0..w {
            out[x] = [(acc[0] + div / 2) / div, (acc[1] + div / 2) / div, (acc[2] + div / 2) / div, (acc[3] + div / 2) / div];
            let add = at(x as isize + r as isize + 1);
            let sub = at(x as isize - r as isize);
            for c in 0..4 {
                acc[c] = acc[c] + add[c] - sub[c];
            }
        }
    }
}

fn box_blur_v(src: &[[u32; 4]], dst: &mut [[u32; 4]], w: usize, h: usize, r: usize) {
    if r == 0 {
        dst.copy_from_slice(src);
        return;
    }
    let div = (2 * r + 1) as u32;
    for x in 0..w {
        let at = |i: isize| src[i.clamp(0, h as isize - 1) as usize * w + x];
        let mut acc = [0u32; 4];
        for i in -(r as isize)..=(r as isize) {
            let p = at(i);
            for c in 0..4 {
                acc[c] += p[c];
            }
        }
        for y in 0..h {
            dst[y * w + x] = [(acc[0] + div / 2) / div, (acc[1] + div / 2) / div, (acc[2] + div / 2) / div, (acc[3] + div / 2) / div];
            let add = at(y as isize + r as isize + 1);
            let sub = at(y as isize - r as isize);
            for c in 0..4 {
                acc[c] = acc[c] + add[c] - sub[c];
            }
        }
    }
}

/// Copies `rect` (clamped to the pixmap) out of `src`.
pub fn crop(src: &Pixmap, rect: IntRect) -> Option<(Pixmap, IntRect)> {
    let bounds = IntRect { x: 0, y: 0, width: src.width(), height: src.height() };
    let r = rect.intersect(&bounds)?;
    let mut out = Pixmap::new(r.width, r.height)?;
    let sw = src.width() as usize;
    let src_px = src.pixels();
    let dst_px = out.pixels_mut();
    for y in 0..r.height as usize {
        let s = (r.y as usize + y) * sw + r.x as usize;
        dst_px[y * r.width as usize..(y + 1) * r.width as usize].copy_from_slice(&src_px[s..s + r.width as usize]);
    }
    Some((out, r))
}

fn bilinear(src: &Pixmap, x: f32, y: f32) -> [f32; 4] {
    let (w, h) = (src.width() as i32, src.height() as i32);
    let x0 = x.floor() as i32;
    let y0 = y.floor() as i32;
    let (fx, fy) = (x - x0 as f32, y - y0 as f32);
    let px = src.pixels();
    let get = |xx: i32, yy: i32| {
        let p = px[(yy.clamp(0, h - 1) * w + xx.clamp(0, w - 1)) as usize];
        [p.red() as f32, p.green() as f32, p.blue() as f32, p.alpha() as f32]
    };
    let (a, b, c, d) = (get(x0, y0), get(x0 + 1, y0), get(x0, y0 + 1), get(x0 + 1, y0 + 1));
    let mut out = [0.0; 4];
    for i in 0..4 {
        let top = a[i] + (b[i] - a[i]) * fx;
        let bottom = c[i] + (d[i] - c[i]) * fx;
        out[i] = top + (bottom - top) * fy;
    }
    out
}

/// `PixelateAnnotation.UpdateEffect`: a linear downscale to blocks of `pixel_size`, then a nearest upscale.
pub fn pixelate(src: &Pixmap, pixel_size: f32) -> Pixmap {
    let size = pixel_size.max(1.0) as u32;
    let (w, h) = (src.width(), src.height());
    let sw = (w / size).max(1);
    let sh = (h / size).max(1);
    let (sx, sy) = (w as f32 / sw as f32, h as f32 / sh as f32);
    let mut small = Vec::with_capacity((sw * sh) as usize);
    for y in 0..sh {
        for x in 0..sw {
            let c = bilinear(src, (x as f32 + 0.5) * sx - 0.5, (y as f32 + 0.5) * sy - 0.5);
            let a = c[3].round().clamp(0.0, 255.0) as u8;
            let ch = |v: f32| (v.round().clamp(0.0, 255.0) as u8).min(a);
            small.push(PremultipliedColorU8::from_rgba(ch(c[0]), ch(c[1]), ch(c[2]), a).unwrap_or(PremultipliedColorU8::TRANSPARENT));
        }
    }
    let mut out = Pixmap::new(w, h).unwrap();
    let px = out.pixels_mut();
    for y in 0..h {
        let ty = (((y as f32 + 0.5) * sh as f32 / h as f32) as u32).min(sh - 1);
        for x in 0..w {
            let tx = (((x as f32 + 0.5) * sw as f32 / w as f32) as u32).min(sw - 1);
            px[(y * w + x) as usize] = small[(ty * sw + tx) as usize];
        }
    }
    out
}

/// `HighlightAnnotation.ApplyHighlightToBitmap`: each channel limited to the highlight color, blended by its alpha.
pub fn highlight(src: &Pixmap, color: Rgba8) -> Pixmap {
    let mut out = src.clone();
    if color.a == 0 {
        return out;
    }
    let alpha = color.a as i32;
    let limit = |v: u8, l: u8| -> u8 {
        let h = v.min(l);
        if alpha >= 255 {
            return h;
        }
        (v as i32 - (((v as i32 - h as i32) * alpha) + 127) / 255) as u8
    };
    for p in out.pixels_mut() {
        // The source is premultiplied; ShareX works on straight colors of (mostly opaque) screenshots.
        let c = p.demultiply();
        let r = limit(c.red(), color.r);
        let g = limit(c.green(), color.g);
        let b = limit(c.blue(), color.b);
        *p = tiny_skia::ColorU8::from_rgba(r, g, b, c.alpha()).premultiply();
    }
    out
}

/// A straight-alpha RGBA buffer into a premultiplied pixmap.
pub fn pixmap_from_rgba(width: u32, height: u32, rgba: &[u8]) -> Option<Pixmap> {
    let mut pixmap = Pixmap::new(width, height)?;
    for (dst, s) in pixmap.pixels_mut().iter_mut().zip(rgba.chunks_exact(4)) {
        *dst = tiny_skia::ColorU8::from_rgba(s[0], s[1], s[2], s[3]).premultiply();
    }
    Some(pixmap)
}

/// A premultiplied pixmap into straight-alpha RGBA bytes.
pub fn rgba_from_pixmap(pixmap: &Pixmap) -> Vec<u8> {
    let mut out = Vec::with_capacity(pixmap.data().len());
    for p in pixmap.pixels() {
        let c = p.demultiply();
        out.extend_from_slice(&[c.red(), c.green(), c.blue(), c.alpha()]);
    }
    out
}

/// Skia's conversion from a blur radius to a Gaussian sigma (`SkBlurMask::ConvertRadiusToSigma`).
pub fn radius_to_sigma(radius: f32) -> f32 {
    if radius > 0.0 { 0.577_35 * radius + 0.5 } else { 0.0 }
}

pub fn size(w: u32, h: u32) -> Option<IntSize> {
    IntSize::from_wh(w, h)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blur_keeps_uniform_color() {
        let mut p = Pixmap::new(20, 20).unwrap();
        p.fill(tiny_skia::Color::from_rgba8(100, 150, 200, 255));
        let b = gaussian_blur(&p, 5.0);
        let c = b.pixel(10, 10).unwrap();
        assert_eq!((c.red(), c.green(), c.blue(), c.alpha()), (100, 150, 200, 255));
    }

    #[test]
    fn pixelate_makes_blocks() {
        let mut p = Pixmap::new(8, 8).unwrap();
        for (i, px) in p.pixels_mut().iter_mut().enumerate() {
            let v = (i * 4) as u8;
            *px = PremultipliedColorU8::from_rgba(v, v, v, 255).unwrap();
        }
        let out = pixelate(&p, 4.0);
        assert_eq!(out.pixel(0, 0), out.pixel(3, 3));
        assert_ne!(out.pixel(0, 0), out.pixel(4, 4));
    }

    #[test]
    fn highlight_limits_channels() {
        let mut p = Pixmap::new(1, 1).unwrap();
        p.fill(tiny_skia::Color::from_rgba8(200, 200, 200, 255));
        let out = highlight(&p, Rgba8::rgb(0xFFFF00));
        let c = out.pixel(0, 0).unwrap();
        assert_eq!((c.red(), c.green(), c.blue()), (200, 200, 0));
    }
}

#[cfg(test)]
mod reach_tests {
    use super::*;

    #[test]
    fn region_blur_matches_whole_image_blur() {
        // A noisy image; blurring a padded crop gives the same pixels inside as blurring everything.
        let (w, h) = (120u32, 90u32);
        let rgba: Vec<u8> = (0..w * h).flat_map(|i| { let v = ((i * 7919) % 251) as u8; [v, v / 2, 255 - v, 255] }).collect();
        let src = pixmap_from_rgba(w, h, &rgba).unwrap();
        let sigma = 4.0;
        let full = gaussian_blur(&src, sigma);
        let inner = IntRect { x: 40, y: 30, width: 20, height: 15 };
        let reach = blur_reach(sigma) as i32;
        let padded = IntRect { x: inner.x - reach, y: inner.y - reach, width: inner.width + 2 * reach as u32, height: inner.height + 2 * reach as u32 };
        let (crop_px, at) = crop(&src, padded).unwrap();
        let part = gaussian_blur(&crop_px, sigma);
        for y in inner.y..inner.bottom() {
            for x in inner.x..inner.right() {
                let a = full.pixel(x as u32, y as u32).unwrap();
                let b = part.pixel((x - at.x) as u32, (y - at.y) as u32).unwrap();
                assert_eq!(a, b, "pixel {x},{y}");
            }
        }
    }
}
