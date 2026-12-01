//! Times the whole-image copies the effect annotations draw from (Blur, Pixelate, Highlight) on a 1920 x 1080 and a
//! 3840 x 2160 screenshot: `cargo run --release -p sharex-render --example bench_effects`.

use std::hint::black_box;
use std::time::Instant;

use sharex_annotate::Rgba8;
use sharex_render::effects::{gaussian_blur, highlight, pixelate, radius_to_sigma};
use tiny_skia::{Pixmap, PremultipliedColorU8};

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
    }
}
