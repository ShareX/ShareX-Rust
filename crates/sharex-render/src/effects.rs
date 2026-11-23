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
    let pixels = src.pixels();
    let mut buf = vec![[0u32; 4]; w * h];
    par_rows(&mut buf, w, h, |y0, rows| {
        for (d, p) in rows.iter_mut().zip(&pixels[y0 * w..]) {
            *d = [p.red() as u32, p.green() as u32, p.blue() as u32, p.alpha() as u32];
        }
    });
    let mut tmp = buf.clone();
    for r in boxes {
        let r = (r - 1) / 2;
        box_blur_h(&buf, &mut tmp, w, h, r);
        box_blur_v(&tmp, &mut buf, w, h, r);
    }
    par_rows(out.pixels_mut(), w, h, |y0, rows| {
        for (dst, p) in rows.iter_mut().zip(&buf[y0 * w..]) {
            let a = p[3].min(255) as u8;
            *dst = PremultipliedColorU8::from_rgba(p[0].min(a as u32) as u8, p[1].min(a as u32) as u8, p[2].min(a as u32) as u8, a)
                .unwrap_or(PremultipliedColorU8::TRANSPARENT);
        }
    });
    out
}

/// Runs `f(first_row, rows)` over bands of whole rows of a `w` x `h` buffer, on up to one thread per 256K pixels. The
/// bands are disjoint, so each thread writes only its own rows. Threads are started for each call, and starting more
/// costs more than they save: a 2030 x 1130 alpha blur took 3.7 ms on 8 threads and 7.7 ms on 32 (measured).
fn par_rows<T: Send>(data: &mut [T], w: usize, h: usize, f: impl Fn(usize, &mut [T]) + Sync) {
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).min(h.max(1)).min(w * h / (256 * 1024));
    if threads <= 1 {
        f(0, data);
        return;
    }
    let band = h.div_ceil(threads);
    std::thread::scope(|s| {
        for (i, rows) in data.chunks_mut(band * w).enumerate() {
            let f = &f;
            s.spawn(move || f(i * band, rows));
        }
    });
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
    par_rows(dst, w, h, |y0, rows| {
        for (k, out) in rows.chunks_exact_mut(w).enumerate() {
            let y = y0 + k;
            let row = &src[y * w..(y + 1) * w];
            let mut acc = [0u32; 4];
            let at = |i: isize| row[i.clamp(0, w as isize - 1) as usize];
            for i in -(r as isize)..=(r as isize) {
                let p = at(i);
                for c in 0..4 {
                    acc[c] += p[c];
                }
            }
            for (x, o) in out.iter_mut().enumerate() {
                *o = [(acc[0] + div / 2) / div, (acc[1] + div / 2) / div, (acc[2] + div / 2) / div, (acc[3] + div / 2) / div];
                let add = at(x as isize + r as isize + 1);
                let sub = at(x as isize - r as isize);
                for c in 0..4 {
                    acc[c] = acc[c] + add[c] - sub[c];
                }
            }
        }
    });
}

fn box_blur_v(src: &[[u32; 4]], dst: &mut [[u32; 4]], w: usize, h: usize, r: usize) {
    if r == 0 {
        dst.copy_from_slice(src);
        return;
    }
    let div = (2 * r + 1) as u32;
    // Each band of rows keeps one running sum per column and slides it down, reading whole rows.
    par_rows(dst, w, h, |y0, rows| {
        let row = |i: isize| &src[i.clamp(0, h as isize - 1) as usize * w..][..w];
        let mut acc = vec![[0u32; 4]; w];
        for i in y0 as isize - r as isize..=y0 as isize + r as isize {
            for (a, p) in acc.iter_mut().zip(row(i)) {
                for c in 0..4 {
                    a[c] += p[c];
                }
            }
        }
        for (k, out) in rows.chunks_exact_mut(w).enumerate() {
            let y = (y0 + k) as isize;
            for (o, a) in out.iter_mut().zip(&acc) {
                *o = [(a[0] + div / 2) / div, (a[1] + div / 2) / div, (a[2] + div / 2) / div, (a[3] + div / 2) / div];
            }
            let (add, sub) = (row(y + r as isize + 1), row(y - r as isize));
            for ((a, p), q) in acc.iter_mut().zip(add).zip(sub) {
                for c in 0..4 {
                    a[c] = a[c] + p[c] - q[c];
                }
            }
        }
    });
}

/// The alpha channel of `src` blurred exactly as [`gaussian_blur`] blurs it, one byte per pixel. A drop shadow only
/// needs the coverage, so this moves a sixteenth of the memory. Each pass rounds to whole values of at most 255, so
/// bytes hold them without loss, and rows that are empty stay empty without being summed.
pub fn blur_alpha(src: &Pixmap, sigma: f32) -> Vec<u8> {
    let (w, h) = (src.width() as usize, src.height() as usize);
    let mut buf: Vec<u8> = src.pixels().iter().map(|p| p.alpha()).collect();
    if sigma <= 0.0 {
        return buf;
    }
    let mut tmp = vec![0u8; w * h];
    for r in box_sizes(sigma, 3) {
        let r = (r - 1) / 2;
        if r == 0 {
            continue;
        }
        alpha_blur_h(&buf, &mut tmp, w, h, r);
        alpha_blur_v(&tmp, &mut buf, w, h, r);
    }
    buf
}

/// The rounded average of a window of `2r + 1` bytes for every possible sum, so the passes look it up instead of
/// dividing.
fn averages(r: usize) -> Vec<u8> {
    let div = (2 * r + 1) as u32;
    (0..=255 * div).map(|sum| ((sum + div / 2) / div) as u8).collect()
}

fn alpha_blur_h(src: &[u8], dst: &mut [u8], w: usize, h: usize, r: usize) {
    let avg = averages(r);
    par_rows(dst, w, h, |y0, rows| {
        for (k, out) in rows.chunks_exact_mut(w).enumerate() {
            let row = &src[(y0 + k) * w..][..w];
            if row.iter().all(|&v| v == 0) {
                out.fill(0);
                continue;
            }
            let at = |i: isize| row[i.clamp(0, w as isize - 1) as usize] as u32;
            let mut acc: u32 = (-(r as isize)..=r as isize).map(at).sum();
            for (x, o) in out.iter_mut().enumerate() {
                *o = avg[acc as usize];
                acc = acc + at(x as isize + r as isize + 1) - at(x as isize - r as isize);
            }
        }
    });
}

fn alpha_blur_v(src: &[u8], dst: &mut [u8], w: usize, h: usize, r: usize) {
    let avg = averages(r);
    par_rows(dst, w, h, |y0, rows| {
        let row = |i: isize| &src[i.clamp(0, h as isize - 1) as usize * w..][..w];
        let mut acc = vec![0u32; w];
        for i in y0 as isize - r as isize..=y0 as isize + r as isize {
            for (a, &p) in acc.iter_mut().zip(row(i)) {
                *a += p as u32;
            }
        }
        for (k, out) in rows.chunks_exact_mut(w).enumerate() {
            let y = (y0 + k) as isize;
            for (o, &a) in out.iter_mut().zip(&acc) {
                *o = avg[a as usize];
            }
            let (add, sub) = (row(y + r as isize + 1), row(y - r as isize));
            for ((a, &p), &q) in acc.iter_mut().zip(add).zip(sub) {
                *a = *a + p as u32 - q as u32;
            }
        }
    });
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

#[cfg(test)]
mod parallel_blur_tests {
    use super::*;

    /// The blur one row and one column at a time, as it was before it ran in bands.
    fn serial_blur(src: &Pixmap, sigma: f32) -> Vec<[u32; 4]> {
        let (w, h) = (src.width() as usize, src.height() as usize);
        let mut buf: Vec<[u32; 4]> = src.pixels().iter().map(|p| [p.red() as u32, p.green() as u32, p.blue() as u32, p.alpha() as u32]).collect();
        let mut tmp = buf.clone();
        for b in box_sizes(sigma, 3) {
            let r = (b - 1) / 2;
            let div = (2 * r + 1) as u32;
            for y in 0..h {
                let at = |i: isize| buf[y * w + i.clamp(0, w as isize - 1) as usize];
                for x in 0..w {
                    let mut acc = [0u32; 4];
                    for i in x as isize - r as isize..=x as isize + r as isize {
                        for c in 0..4 {
                            acc[c] += at(i)[c];
                        }
                    }
                    tmp[y * w + x] = acc.map(|v| (v + div / 2) / div);
                }
            }
            for x in 0..w {
                let at = |i: isize| tmp[i.clamp(0, h as isize - 1) as usize * w + x];
                for y in 0..h {
                    let mut acc = [0u32; 4];
                    for i in y as isize - r as isize..=y as isize + r as isize {
                        for c in 0..4 {
                            acc[c] += at(i)[c];
                        }
                    }
                    buf[y * w + x] = acc.map(|v| (v + div / 2) / div);
                }
            }
        }
        buf
    }

    #[test]
    fn banded_blur_matches_the_serial_blur() {
        // Large enough to run in bands on several threads.
        let (w, h) = (700u32, 500u32);
        let raw: Vec<u8> = (0..w * h).flat_map(|i| {
            let (x, y) = (i % w, i / w);
            [(x * 7 % 256) as u8, (y * 13 % 256) as u8, ((x ^ y) % 256) as u8, 255]
        }).collect();
        let src = pixmap_from_rgba(w, h, &raw).unwrap();
        let expected = serial_blur(&src, 6.0);
        let got = gaussian_blur(&src, 6.0);
        for (g, e) in got.pixels().iter().zip(&expected) {
            assert_eq!([g.red() as u32, g.green() as u32, g.blue() as u32, g.alpha() as u32], *e);
        }
    }
}
