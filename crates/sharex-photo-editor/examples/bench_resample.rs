//! Times the resampler (`resample.rs`) on a 1920 x 1080 layer, the calls #762 measured against SkiaSharp, and the
//! antialiased rotated, skewed and perspective draws whose edges come from Skia's path fill (#732):
//! `cargo run --release -p sharex-photo-editor --example bench_resample`.

use std::hint::black_box;
use std::time::Instant;

use sharex_photo_editor::geometry::Matrix;
use sharex_photo_editor::imaging::image_ops;
use sharex_photo_editor::resample::ResampleMethod;
use sharex_photo_editor::tiny_skia::Pixmap;
use sharex_photo_editor::{Mask, Point, Rect, SmartObjectContent, Surface, color, transforms};
use sharex_photo_editor::tiny_skia::Transform;

const W: i32 = 1920;
const H: i32 = 1080;

fn pattern(x: i32, y: i32) -> u32 {
    let a = [255, 255, 200, 128, 64, 0][((x / 3 + y / 5) % 6) as usize];
    let (r, g, b) = (x * 255 / (W - 1), y * 255 / (H - 1), ((x ^ y) * 16) & 255);
    let p = |c: i32| ((c * a + 127) / 255) as u32;
    ((a as u32) << 24) | (p(r) << 16) | (p(g) << 8) | p(b)
}

/// The best of five runs, after one to warm up.
fn time(name: &str, mut run: impl FnMut()) {
    run();
    let best = (0..5)
        .map(|_| {
            let start = Instant::now();
            run();
            start.elapsed().as_secs_f64() * 1000.0
        })
        .fold(f64::MAX, f64::min);
    println!("{name}: {best:.2} ms");
}

fn main() {
    let mut surface = Pixmap::new(W as u32, H as u32).unwrap();
    for (i, px) in surface.data_mut().chunks_exact_mut(4).enumerate() {
        color::store(px, pattern(i as i32 % W, i as i32 / W));
    }
    let mask = Mask::from_data(W, H, (0..W * H).map(|i| if (i % W - 960).abs() < 200 && (i / W - 540).abs() < 150 { 255 } else { 0 }).collect());
    time("ImageOps.Rotate (30 degrees)", || drop(black_box(image_ops::rotate(&surface, 30.0, None))));
    time("Resize to half, bicubic", || drop(black_box(transforms::resize_image_pixels(&surface, W / 2, H / 2, ResampleMethod::Bicubic))));
    time("Resize to double, bilinear", || drop(black_box(transforms::resize_image_pixels(&surface, W * 2, H * 2, ResampleMethod::Bilinear))));
    let flip = Matrix::new([-1.0, 0.0, W as f32, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]);
    time("Flip horizontal (matrix)", || drop(black_box(transforms::transform_image(&surface, &flip, W, H, ResampleMethod::Bicubic))));
    let rotate = Matrix::rotation_degrees(10.0);
    time("Transform 10 degrees, bicubic", || drop(black_box(transforms::transform_image(&surface, &rotate, W, H, ResampleMethod::Bicubic))));
    let nudge = Matrix::translation(3.0, -2.0);
    time("Mask moved by whole pixels", || drop(black_box(transforms::transform_mask(&mask, &nudge, W, H, false))));
    time("Mask rotated 10 degrees, antialiased", || drop(black_box(transforms::transform_mask(&mask, &rotate, W, H, true))));
    let skew = Matrix::new([1.0, 0.3, 2.0, 0.0, 1.0, 3.5, 0.0, 0.0, 1.0]);
    time("Skew, bicubic", || drop(black_box(transforms::transform_image(&surface, &skew, W, H, ResampleMethod::Bicubic))));
    let quad = [Point::new(40.0, 20.0), Point::new(1800.0, 90.0), Point::new(1700.0, 1000.0), Point::new(120.0, 1060.0)];
    let warp = transforms::rect_to_quad(Rect::from_xywh(0.0, 0.0, W as f32, H as f32), &quad);
    time("Perspective warp, bicubic", || drop(black_box(transforms::transform_image(&surface, &warp, W, H, ResampleMethod::Bicubic))));
    // A smart object drawn by the compositor (`RenderContent`): rotated, then through perspective.
    let mut smart = SmartObjectContent::new(Surface::from_pixmap(surface.clone()));
    let mut target = Pixmap::new(W as u32, H as u32).unwrap();
    smart.transform = Matrix::rotation_degrees(10.0);
    time("Smart object rotated 10 degrees", || {
        target.fill(sharex_photo_editor::tiny_skia::Color::TRANSPARENT);
        smart.render(black_box(&mut target), Transform::identity());
    });
    smart.transform = warp;
    time("Smart object through perspective", || {
        target.fill(sharex_photo_editor::tiny_skia::Color::TRANSPARENT);
        smart.render(black_box(&mut target), Transform::identity());
    });
}
