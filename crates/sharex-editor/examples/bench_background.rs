//! Times the CPU parts of the Background frame: `cargo run --release -p sharex-editor --example bench_background`.

use sharex_annotate::Rgba8;
use sharex_render::background::{self, Fill, Settings};
use std::time::Instant;

fn time<T>(name: &str, runs: u32, mut f: impl FnMut() -> T) -> T {
    let mut out = f();
    let start = Instant::now();
    for _ in 0..runs {
        out = f();
    }
    println!("{name:<48} {:>9.3} ms", start.elapsed().as_secs_f64() * 1000.0 / runs as f64);
    out
}

fn main() {
    let (w, h) = (3840u32, 2160u32);
    let mut image = image::RgbaImage::from_pixel(w, h, image::Rgba([250, 250, 250, 255]));
    for y in 200..h - 200 {
        for x in 300..w - 300 {
            image.put_pixel(x, y, image::Rgba([(x % 256) as u8, (y % 256) as u8, 90, 255]));
        }
    }
    let s = Settings {
        margin: 80.0,
        padding: 0.0,
        smart_padding: false,
        corner_radius: 60.0,
        shadow_radius: 30.0,
        shadow_color: Rgba8::argb(0x80000000),
        ratio: None,
        fill: Fill::Gradient(Rgba8::rgb(0xFF7E5F), Rgba8::rgb(0xFEB47B)),
    };
    let layout = background::layout(w, h, (0, 0, 0, 0), &s);
    time("smart_insets 4K", 5, || background::smart_insets(&image));
    time("desktop_wallpaper lookup", 50, sharex_capture::desktop_wallpaper);
    for radius in [20.0, 60.0, 150.0] {
        let s = Settings { corner_radius: radius, ..s.clone() };
        time(&format!("corner_patches radius {radius}"), 20, || background::corner_patches(&layout, &s, Some((Rgba8::rgb(0xffffff), Rgba8::rgb(0xcccccc)))));
    }
    for (name, (iw, ih)) in [("4K", (w, h)), ("1080p", (1920, 1080))] {
        let image = image::imageops::crop_imm(&image, 0, 0, iw, ih).to_image();
        let fills = [("transparent", Fill::Transparent), ("color", Fill::Color(Rgba8::rgb(0x222222))), ("gradient", s.fill.clone())];
        for (fill_name, fill) in fills {
            for shadow in [0.0, 30.0] {
                let s = Settings { fill: fill.clone(), shadow_radius: shadow, ..s.clone() };
                time(&format!("compose {name} {fill_name}, shadow {shadow}"), 5, || background::compose(&image, &image, &s));
            }
        }
    }
}
