//! Times the document's main operations at a few sprite sizes (AGENTS.md rule 9: measured, not estimated).
//!
//!   cargo run --release -p sharex-pixel-editor --example bench_document

use std::time::Instant;

use sharex_pixel_editor::palettes::{self, RemapDither};
use sharex_pixel_editor::{BlendMode, PixelBuffer, Sprite, compositor};

fn random_buffer(w: i32, h: i32, seed: &mut u32) -> PixelBuffer {
    let mut b = PixelBuffer::new(w, h);
    for p in b.pixels_mut() {
        *seed ^= *seed << 13;
        *seed ^= *seed >> 17;
        *seed ^= *seed << 5;
        *p = *seed | 0xFF00_0000;
    }
    b
}

/// The median time of `runs` runs of `f`, in microseconds.
fn time(runs: usize, mut f: impl FnMut()) -> f64 {
    let mut samples: Vec<f64> = (0..runs)
        .map(|_| {
            let start = Instant::now();
            f();
            start.elapsed().as_secs_f64() * 1e6
        })
        .collect();
    samples.sort_by(f64::total_cmp);
    samples[runs / 2]
}

fn main() {
    let mut seed = 12345u32;
    println!("| Size | Layers | Paint a pixel after a push (copy on write) | Push a history state | Undo | Flatten a frame | Palette from image (256) | Remap, Floyd-Steinberg |");
    println!("|---|---|---|---|---|---|---|---|");
    for size in [64, 256, 1024] {
        let layers = 8;
        let mut sprite = Sprite::create(size, size, "Bench", "Layer 1", 0);
        let mut ids = vec![sprite.active_layer().unwrap()];
        for i in 1..layers {
            let layer = sprite.create_pixel_layer(&format!("Layer {}", i + 1));
            ids.push(layer.id);
            sprite.add_layer(layer, None);
        }
        for (i, &id) in ids.iter().enumerate() {
            sprite.set_buffer(id, 0, Some(random_buffer(size, size, &mut seed)));
            if let Some(layer) = sprite.find_layer_mut(id) {
                layer.blend = if i % 3 == 1 { BlendMode::Multiply } else { BlendMode::Normal };
                layer.opacity = 200;
            }
        }
        sprite.init_history("New");
        let first = ids[0];
        // Only the first write after a push copies the buffer the history shares.
        let mut copies: Vec<f64> = (0..21)
            .map(|_| {
                sprite.push_history("Pencil");
                let start = Instant::now();
                sprite.get_writable(first, 0).set(1, 1, 0xFFFF_0000);
                start.elapsed().as_secs_f64() * 1e6
            })
            .collect();
        copies.sort_by(f64::total_cmp);
        let paint = copies[10];
        let push = time(21, || sprite.push_history("Pencil"));
        let undo = time(21, || {
            sprite.undo();
            sprite.redo();
        }) / 2.0;
        let flatten = time(11, || {
            std::hint::black_box(compositor::flatten(&sprite, 0, false, None));
        });
        let image = compositor::flatten(&sprite, 0, false, None);
        let palette_runs = if size >= 1024 { 3 } else { 7 };
        let from_image = time(palette_runs, || {
            std::hint::black_box(palettes::from_image(&image, 256));
        });
        let db32 = palettes::default_palette();
        let remap = time(palette_runs, || {
            std::hint::black_box(palettes::remap(&image, db32, RemapDither::FloydSteinberg, false, None));
        });
        let ms = |us: f64| if us >= 1000.0 { format!("{:.1} ms", us / 1000.0) } else { format!("{us:.0} µs") };
        println!(
            "| {size} x {size} | {layers} | {} | {} | {} | {} | {} | {} |",
            ms(paint),
            ms(push),
            ms(undo),
            ms(flatten),
            ms(from_image),
            ms(remap)
        );
    }
}
