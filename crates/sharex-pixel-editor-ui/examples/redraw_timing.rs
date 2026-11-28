//! Times a canvas redraw, as rule 9 asks: compositing the change (`SpriteView::update`), bringing the canvas picture up
//! to date (`picture::update`, or `picture::visible` for everything) and copying out the tiles the canvas uploads
//! again, after a one-pixel change and after a full invalidation, for a 64x64 and a 1024x1024 sprite at high zoom (and
//! the 1024x1024 one at 25%) in the canvas of a default 1400x880 window (about 1300x700 logical pixels).
//!
//!   cargo run --release -p sharex-pixel-editor-ui --example redraw_timing

use std::time::Instant;

use sharex_pixel_editor::settings::EditorSettings;
use sharex_pixel_editor::view::SpriteView;
use sharex_pixel_editor::{RectI, Sprite};
use sharex_pixel_editor_ui::picture::{self, Checker, Placement, Updated};

fn time(label: &str, runs: u32, mut f: impl FnMut()) {
    f();
    let start = Instant::now();
    for _ in 0..runs {
        f();
    }
    let ms = start.elapsed().as_secs_f64() * 1000.0 / runs as f64;
    println!("{label:<52} {ms:>8.3} ms");
}

fn main() {
    let settings = EditorSettings::default();
    let checker = Checker { color1: 0xFF8C_8C8C, color2: 0xFFA6_A6A6, size: 8 };
    for (size, zoom, scale) in [(64, 16.0, 1.0), (64, 16.0, 1.5), (1024, 8.0, 1.0), (1024, 8.0, 1.5), (1024, 0.25, 1.0), (1024, 0.25, 1.5)] {
        let mut sprite = Sprite::create(size, size, "t", "Layer 1", 0);
        let layer = sprite.active_layer().unwrap();
        let buffer = sprite.get_writable(layer, 0);
        for y in 0..size {
            for x in 0..size {
                buffer.set(x, y, 0xFF00_0000 | ((x * 37 + y * 11) as u32 & 0xFFFFFF));
            }
        }
        let mut view = SpriteView::new(sprite);
        view.update(&settings);
        let viewport = (1300.0, 700.0);
        // Centred, as `Center()` puts it.
        let pan = ((viewport.0 - size as f64 * zoom) / 2.0, (viewport.1 - size as f64 * zoom) / 2.0);
        let place = Placement { zoom, pan, viewport, scale, repeat: (false, false) };
        let label = format!("{size}x{size} at {}% on a {}% display", zoom * 100.0, scale * 100.0);
        let mut shown = picture::visible(view.display(), place, checker).unwrap();
        time(&format!("{label}: one pixel"), 200, || {
            view.sprite.get_writable(layer, 0).set(size / 2, size / 2, 0xFFFF_0000);
            view.mark_dirty(Some(RectI::from_xywh(size / 2, size / 2, 1, 1)));
            if let Some(a) = view.update(&settings) {
                let Updated::Changed(rects) = picture::update(&mut shown, view.display(), place, checker, (a.left, a.top, a.right, a.bottom)) else {
                    panic!("the placement didn't change")
                };
                for t in rects.into_iter().flat_map(|r| shown.tiles_touching(r)).collect::<std::collections::BTreeSet<_>>() {
                    std::hint::black_box(shown.tile_pixels(t));
                }
            }
        });
        time(&format!("{label}: everything"), 20, || {
            view.mark_dirty(None);
            view.update(&settings);
            let p = picture::visible(view.display(), place, checker).unwrap();
            for t in 0..p.tile_count() {
                std::hint::black_box(p.tile_pixels(t));
            }
        });
    }
}
