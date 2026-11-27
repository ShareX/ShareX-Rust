//! Pixels into model inputs (`ImageTensor.cs`): the image drawn on white, scaled and cropped with the sampling Skia
//! uses in the C# engine (Catmull-Rom when enlarging, linear filtering over every covered pixel when shrinking), and
//! written into NCHW tensors in the BGR channel order PaddleOCR models are trained on.

use image::RgbaImage;

use crate::geometry::Point;

/// An opaque image, three bytes a pixel in B, G, R order.
pub(crate) struct BgrImage {
    pub width: usize,
    pub height: usize,
    pub data: Vec<u8>,
}

impl BgrImage {
    fn new(width: usize, height: usize) -> Self {
        Self { width, height, data: vec![0; width * height * 3] }
    }

    fn pixel(&self, x: isize, y: isize) -> [f32; 3] {
        // Pixels outside the image repeat the edge (`SKShaderTileMode.Clamp`).
        let x = x.clamp(0, self.width as isize - 1) as usize;
        let y = y.clamp(0, self.height as isize - 1) as usize;
        let i = (y * self.width + x) * 3;
        [self.data[i] as f32, self.data[i + 1] as f32, self.data[i + 2] as f32]
    }
}

/// Draws the image on white so transparent pixels read as background.
pub(crate) fn to_opaque_bgr(source: &RgbaImage) -> BgrImage {
    let mut result = BgrImage::new(source.width() as usize, source.height() as usize);
    for (out, px) in result.data.chunks_exact_mut(3).zip(source.pixels()) {
        let [r, g, b, a] = px.0;
        let a = a as u32;
        let over = |c: u8| ((c as u32 * a + 255 * (255 - a) + 127) / 255) as u8;
        out.copy_from_slice(&[over(b), over(g), over(r)]);
    }
    result
}

fn quantize(v: f32) -> u8 {
    v.round().clamp(0.0, 255.0) as u8
}

fn catmull_rom(t: f32) -> [f32; 4] {
    let t2 = t * t;
    let t3 = t2 * t;
    [
        (-t3 + 2.0 * t2 - t) / 2.0,
        (3.0 * t3 - 5.0 * t2 + 2.0) / 2.0,
        (-3.0 * t3 + 4.0 * t2 + t) / 2.0,
        (t3 - t2) / 2.0,
    ]
}

/// The source pixels and weights that make each output pixel along one axis, for a scale of `scale` source pixels per
/// output pixel. Pixel centres sit at half pixels, as in Skia.
fn axis_weights(src_len: usize, dst_len: usize, downscale: bool) -> Vec<Vec<(usize, f32)>> {
    let scale = src_len as f32 / dst_len as f32;
    let clamp = |i: isize| i.clamp(0, src_len as isize - 1) as usize;
    (0..dst_len)
        .map(|i| {
            let mut taps: Vec<(usize, f32)> = Vec::new();
            let mut add = |index: usize, weight: f32| match taps.iter_mut().find(|(j, _)| *j == index) {
                Some(tap) => tap.1 += weight,
                None => taps.push((index, weight)),
            };
            if downscale {
                let n = scale.ceil().max(1.0) as usize;
                for k in 0..n {
                    let p = (i as f32 + (k as f32 + 0.5) / n as f32) * scale - 0.5;
                    let f = p.floor();
                    let t = p - f;
                    add(clamp(f as isize), (1.0 - t) / n as f32);
                    add(clamp(f as isize + 1), t / n as f32);
                }
            } else {
                let p = (i as f32 + 0.5) * scale - 0.5;
                let f = p.floor();
                for (k, w) in catmull_rom(p - f).into_iter().enumerate() {
                    add(clamp(f as isize - 1 + k as isize), w);
                }
            }
            taps
        })
        .collect()
}

/// Scales the whole image to the given size.
pub(crate) fn resize(source: &BgrImage, width: usize, height: usize) -> BgrImage {
    let downscale = width < source.width || height < source.height;
    let columns = axis_weights(source.width, width, downscale);
    let rows = axis_weights(source.height, height, downscale);
    // Rows first, into floats, then columns.
    let mut horizontal = vec![0.0f32; width * source.height * 3];
    for y in 0..source.height {
        let src_row = &source.data[y * source.width * 3..(y + 1) * source.width * 3];
        let dst_row = &mut horizontal[y * width * 3..(y + 1) * width * 3];
        for (x, taps) in columns.iter().enumerate() {
            let mut sum = [0.0f32; 3];
            for &(sx, w) in taps {
                for c in 0..3 {
                    sum[c] += src_row[sx * 3 + c] as f32 * w;
                }
            }
            dst_row[x * 3..x * 3 + 3].copy_from_slice(&sum);
        }
    }
    let mut result = BgrImage::new(width, height);
    for (y, taps) in rows.iter().enumerate() {
        let dst_row = &mut result.data[y * width * 3..(y + 1) * width * 3];
        for x in 0..width {
            let mut sum = [0.0f32; 3];
            for &(sy, w) in taps {
                let i = (sy * width + x) * 3;
                for c in 0..3 {
                    sum[c] += horizontal[i + c] * w;
                }
            }
            for c in 0..3 {
                dst_row[x * 3 + c] = quantize(sum[c]);
            }
        }
    }
    result
}

fn sample_linear(source: &BgrImage, x: f32, y: f32) -> [f32; 3] {
    let (px, py) = (x - 0.5, y - 0.5);
    let (fx, fy) = (px.floor(), py.floor());
    let (tx, ty) = (px - fx, py - fy);
    let (ix, iy) = (fx as isize, fy as isize);
    let mut sum = [0.0f32; 3];
    for (dy, wy) in [(0, 1.0 - ty), (1, ty)] {
        for (dx, wx) in [(0, 1.0 - tx), (1, tx)] {
            let p = source.pixel(ix + dx, iy + dy);
            for c in 0..3 {
                sum[c] += p[c] * wx * wy;
            }
        }
    }
    sum
}

fn sample_cubic(source: &BgrImage, x: f32, y: f32) -> [f32; 3] {
    let (px, py) = (x - 0.5, y - 0.5);
    let (fx, fy) = (px.floor(), py.floor());
    let (wx, wy) = (catmull_rom(px - fx), catmull_rom(py - fy));
    let (ix, iy) = (fx as isize - 1, fy as isize - 1);
    let mut sum = [0.0f32; 3];
    for (dy, wy) in wy.into_iter().enumerate() {
        for (dx, wx) in wx.into_iter().enumerate() {
            let p = source.pixel(ix + dx as isize, iy + dy as isize);
            for c in 0..3 {
                sum[c] += p[c] * wx * wy;
            }
        }
    }
    sum
}

/// Draws the area inside a rectangle as an upright image of the given size, from its origin corner and the two edges
/// that become the x and y axes. The area is a rectangle, so this affine mapping is exact. Pixels outside the image
/// repeat the edge.
pub(crate) fn crop(source: &BgrImage, origin: Point, x_edge: Point, y_edge: Point, width: usize, height: usize) -> BgrImage {
    let mut result = BgrImage::new(width, height);
    let x_step = Point::new(x_edge.x / width as f32, x_edge.y / width as f32);
    let y_step = Point::new(y_edge.x / height as f32, y_edge.y / height as f32);
    let downscale = x_edge.length() > width as f32 * 1.01 || y_edge.length() > height as f32 * 1.01;
    let (nx, ny) = if downscale {
        (x_step.length().ceil().max(1.0) as usize, y_step.length().ceil().max(1.0) as usize)
    } else {
        (1, 1)
    };
    let at = |u: f32, v: f32| Point::new(origin.x + x_step.x * u + y_step.x * v, origin.y + x_step.y * u + y_step.y * v);
    for j in 0..height {
        for i in 0..width {
            let value = if downscale {
                let mut sum = [0.0f32; 3];
                for b in 0..ny {
                    for a in 0..nx {
                        let p = at(i as f32 + (a as f32 + 0.5) / nx as f32, j as f32 + (b as f32 + 0.5) / ny as f32);
                        let s = sample_linear(source, p.x, p.y);
                        for c in 0..3 {
                            sum[c] += s[c];
                        }
                    }
                }
                sum.map(|v| v / (nx * ny) as f32)
            } else {
                let p = at(i as f32 + 0.5, j as f32 + 0.5);
                sample_cubic(source, p.x, p.y)
            };
            let o = (j * width + i) * 3;
            for c in 0..3 {
                result.data[o + c] = quantize(value[c]);
            }
        }
    }
    result
}

/// Writes an image into one image of an NCHW tensor in BGR channel order. Columns past the image width are left as
/// they are (zero), which is how PaddleOCR pads recognition batches.
pub(crate) fn fill(tensor: &mut [f32], batch_index: usize, tensor_width: usize, tensor_height: usize, image: &BgrImage, mean: [f32; 3], std: [f32; 3]) {
    let plane = tensor_width * tensor_height;
    let image_offset = batch_index * plane * 3;
    let width = image.width.min(tensor_width);
    let height = image.height.min(tensor_height);
    let scale = std.map(|s| 1.0 / (255.0 * s));
    let offset = [mean[0] / std[0], mean[1] / std[1], mean[2] / std[2]];
    for y in 0..height {
        let row = image_offset + y * tensor_width;
        for x in 0..width {
            let p = (y * image.width + x) * 3;
            for c in 0..3 {
                tensor[row + x + plane * c] = image.data[p + c] as f32 * scale[c] - offset[c];
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gradient(width: usize, height: usize) -> BgrImage {
        let mut image = BgrImage::new(width, height);
        for y in 0..height {
            for x in 0..width {
                let i = (y * width + x) * 3;
                image.data[i..i + 3].copy_from_slice(&[(x * 10) as u8, (y * 10) as u8, 128]);
            }
        }
        image
    }

    #[test]
    fn transparent_pixels_become_white() {
        let mut rgba = RgbaImage::new(2, 1);
        rgba.put_pixel(0, 0, image::Rgba([255, 0, 0, 0]));
        rgba.put_pixel(1, 0, image::Rgba([255, 0, 0, 255]));
        assert_eq!(to_opaque_bgr(&rgba).data, [255, 255, 255, 0, 0, 255]);
    }

    #[test]
    fn resize_to_the_same_size_keeps_the_pixels() {
        let image = gradient(7, 5);
        assert_eq!(resize(&image, 7, 5).data, image.data);
    }

    #[test]
    fn halving_averages_pixel_pairs() {
        let mut image = BgrImage::new(4, 1);
        image.data = vec![0, 0, 0, 100, 100, 100, 200, 200, 200, 200, 200, 200];
        assert_eq!(resize(&image, 2, 1).data, [50, 50, 50, 200, 200, 200]);
    }

    #[test]
    fn upright_crop_copies_pixels() {
        let image = gradient(8, 6);
        let crop = crop(&image, Point::new(2.0, 1.0), Point::new(3.0, 0.0), Point::new(0.0, 2.0), 3, 2);
        assert_eq!(&crop.data[0..3], &[20, 10, 128]);
        assert_eq!(&crop.data[crop.data.len() - 3..], &[40, 20, 128]);
    }

    #[test]
    fn fill_normalizes_bgr_planes_and_leaves_padding() {
        let mut image = BgrImage::new(1, 1);
        image.data = vec![255, 0, 51];
        let mut tensor = vec![0.0; 2 * 3];
        fill(&mut tensor, 0, 2, 1, &image, [0.5; 3], [0.5; 3]);
        assert_eq!(tensor[0], 1.0);
        assert_eq!(tensor[2], -1.0);
        assert!((tensor[4] - (51.0 / 127.5 - 1.0)).abs() < 1e-6);
        assert_eq!([tensor[1], tensor[3], tensor[5]], [0.0; 3]);
    }
}
