//! Times what the first tools do per event on a 1920 x 1080 document, as `scripts/photo-editor-parity`'s
//! `bench tools` mode does in C#: `cargo run --release -p sharex-photo-editor --example bench_tools`.

use std::time::Instant;

use sharex_photo_editor::imaging::image_ops;
use sharex_photo_editor::tiny_skia::Pixmap;
use sharex_photo_editor::tools::{DocumentView, ScreenPoint};
use sharex_photo_editor::color;

const W: i32 = 1920;
const H: i32 = 1080;

fn pattern(x: i32, y: i32) -> u32 {
    let a = [255, 255, 200, 128, 64, 0][((x / 3 + y / 5) % 6) as usize];
    let (r, g, b) = (x * 255 / (W - 1), y * 255 / (H - 1), ((x ^ y) * 16) & 255);
    let p = |c: i32| ((c * a + 127) / 255) as u32;
    ((a as u32) << 24) | (p(r) << 16) | (p(g) << 8) | p(b)
}

fn main() {
    let mut image = Pixmap::new(W as u32, H as u32).unwrap();
    for (i, px) in image.data_mut().chunks_exact_mut(4).enumerate() {
        color::store(px, pattern(i as i32 % W, i as i32 / W));
    }
    for size in [1, 11, 101] {
        let start = Instant::now();
        let mut c = None;
        for i in 0..1000 {
            c = Some(image_ops::sample_average(&image, 900 + i % 50, 500 + i % 30, size));
        }
        println!("eyedropper sample {size} x {size}, 1000 times: {:.1} ms ({:?})", start.elapsed().as_secs_f64() * 1000.0, c.unwrap());
    }
    let mut view = DocumentView::new(W, H);
    (view.viewport_width, view.viewport_height, view.render_scaling, view.zoom, view.rotation) = (1600.0, 900.0, 1.25, 0.37, 90.0);
    let start = Instant::now();
    let mut sum = 0.0;
    for i in 0..100000 {
        sum += view.screen_to_doc(ScreenPoint::new((i % 1600) as f64, (i % 900) as f64)).x as f64;
    }
    println!("view screen to document, 100000 points: {:.1} ms ({sum:.0})", start.elapsed().as_secs_f64() * 1000.0);
}
