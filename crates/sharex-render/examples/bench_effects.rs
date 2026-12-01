//! Times the whole-image copies the effect annotations draw from (Blur, Pixelate, Highlight), and a frame of a
//! spotlight being dragged at 100% and zoomed, on a 1920 x 1080 and a 3840 x 2160 screenshot:
//! `cargo run --release -p sharex-render --example bench_effects`.

use std::hint::black_box;
use std::time::Instant;

use image::RgbaImage;
use sharex_annotate::{Annotation, Document, EditorTool, Kind, Point, Rgba8};
use sharex_render::effects::{gaussian_blur, highlight, pixelate, radius_to_sigma};
use sharex_render::{Renderer, View};
use tiny_skia::{Pixmap, PremultipliedColorU8, Transform};

fn time(mut f: impl FnMut()) -> f64 {
    f();
    let runs = 10;
    let start = Instant::now();
    for _ in 0..runs {
        f();
    }
    start.elapsed().as_secs_f64() * 1000.0 / runs as f64
}

fn main() {
    for (w, h) in [(1920u32, 1080u32), (3840, 2160)] {
        let mut image = Pixmap::new(w, h).unwrap();
        for (i, p) in image.pixels_mut().iter_mut().enumerate() {
            let (x, y) = (i as u32 % w, i as u32 / w);
            *p = PremultipliedColorU8::from_rgba((x * 255 / w) as u8, (y * 255 / h) as u8, ((x ^ y) & 255) as u8, 255).unwrap();
        }
        for strength in [3.0, 15.0, 40.0] {
            let ms = time(|| {
                black_box(gaussian_blur(&image, radius_to_sigma(strength)));
            });
            println!("{w} x {h} blur {strength}: {ms:.1} ms");
        }
        let ms = time(|| {
            black_box(pixelate(&image, 15.0));
        });
        println!("{w} x {h} pixelate 15: {ms:.1} ms");
        let ms = time(|| {
            black_box(highlight(&image, Rgba8::rgb(0xFFFF00)));
        });
        println!("{w} x {h} highlight: {ms:.1} ms");
        let document = Document::new(RgbaImage::from_fn(w, h, |x, y| image::Rgba([(x % 256) as u8, (y % 256) as u8, 128, 255])));
        for (zoom, scale) in [("100%", 1.0f32), ("75%", 0.75)] {
            for blur in [0.0, 10.0] {
                let view = View { transform: Transform::from_scale(scale, scale), scale };
                let mut r = Renderer::new();
                let mut target = Pixmap::new((w as f32 * scale) as u32, (h as f32 * scale) as u32).unwrap();
                let mut frame = 0;
                let ms = time(|| {
                    frame += 1;
                    let at = Point::new(w as f32 / 4.0 + (frame % 40) as f32, h as f32 / 4.0);
                    let mut a = Annotation::new(EditorTool::Spotlight, Kind::Spotlight { darken_opacity: 200, blur, ellipse: false }, at);
                    a.end = Point::new(at.x + w as f32 / 2.0, at.y + h as f32 / 2.0);
                    r.draw(&mut target, &document, [&a], view, &|_| 0.0);
                    black_box(&target);
                });
                println!("{w} x {h} spotlight at {zoom}, blur {blur}: {ms:.1} ms a frame");
            }
        }
    }
}
