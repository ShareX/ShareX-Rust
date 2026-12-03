//! Times drawing a 2x Magnify annotation of a few sizes, rectangle and ellipse, on a 1920 x 1080 screenshot: while it
//! is dragged (bilinear) and at rest (bicubic), both on the render thread pool as on screen:
//! `cargo run --release -p sharex-render --example bench_magnify`.

use image::RgbaImage;
use sharex_annotate::{Annotation, Document, EditorTool, Kind, Point};
use sharex_render::{Renderer, View};
use std::time::Instant;
use tiny_skia::{Pixmap, Transform};

fn main() {
    let document = Document::new(RgbaImage::from_fn(1920, 1080, |x, y| image::Rgba([(x % 256) as u8, (y % 256) as u8, 128, 255])));
    for (w, h) in [(300.0f32, 200.0f32), (800.0, 500.0), (1400.0, 800.0)] {
        for ellipse in [false, true] {
            for (interacting, label) in [(true, "dragged (bilinear)"), (false, "at rest (bicubic)")] {
                let mut a = Annotation::new(EditorTool::Magnify, Kind::Magnify { zoom: 2.0, ellipse, border_style: Default::default() }, Point::new(200.0, 150.0));
                a.end = Point::new(200.0 + w, 150.0 + h);
                let mut r = Renderer::new();
                r.set_interacting(interacting.then_some(a.id));
                let mut target = Pixmap::new(w as u32 + 20, h as u32 + 20).unwrap();
                let view = View { transform: Transform::from_translate(-190.0, -140.0), scale: 1.0 };
                r.draw(&mut target, &document, [&a], view, &|_| 0.0);
                let n = 20;
                let start = Instant::now();
                for _ in 0..n {
                    target.fill(tiny_skia::Color::TRANSPARENT);
                    r.draw(&mut target, &document, [&a], view, &|_| 0.0);
                }
                let shape = if ellipse { "ellipse" } else { "rectangle" };
                println!("{w} x {h} {shape} magnify, {label}: {:.2} ms", start.elapsed().as_secs_f64() * 1000.0 / n as f64);
            }
        }
    }
}
