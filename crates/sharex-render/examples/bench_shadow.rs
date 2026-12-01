//! Times drawing one rectangle annotation with and without its drop shadow on a 1920 x 1080 target, at a few sizes,
//! blur radii and zooms, while it is dragged (its blurred shadow cached) and resized (blurred every frame), and the
//! shadow's alpha blur on its own:
//! `cargo run --release -p sharex-render --example bench_shadow`.

use std::hint::black_box;
use std::time::Instant;

use image::RgbaImage;
use sharex_annotate::{Editor, EditorOptions, EditorTool, Modifiers, Point};
use sharex_render::effects::{blur_alpha, radius_to_sigma};
use sharex_render::{Renderer, View};
use tiny_skia::{Color, Paint, Pixmap, Rect, Transform};

const W: u32 = 1920;
const H: u32 = 1080;
const RUNS: u32 = 50;

fn time(mut f: impl FnMut()) -> f64 {
    for _ in 0..5 {
        f();
    }
    let start = Instant::now();
    for _ in 0..RUNS {
        f();
    }
    start.elapsed().as_secs_f64() * 1000.0 / RUNS as f64
}

fn main() {
    let shapes = [("400 x 300 at 1x", 300.0, 200.0, 700.0, 500.0, 1.0f32), ("400 x 300 at 2x", 300.0, 200.0, 700.0, 500.0, 2.0), ("1600 x 900 at 1x", 100.0, 80.0, 1700.0, 980.0, 1.0)];
    for (label, x0, y0, x1, y1, scale) in shapes {
        for blur in [None, Some(4.0), Some(15.0), Some(40.0)] {
            let mut e = Editor::new(RgbaImage::new(W, H), EditorOptions::default());
            e.options.shadow = blur.is_some();
            e.set_tool(EditorTool::Rectangle);
            e.press(Point::new(x0, y0), Modifiers::default());
            e.drag(Point::new(x1, y1), Modifiers::default());
            e.release(Point::new(x1, y1), Modifiers::default());
            let mut a = e.document.annotations[0].clone();
            if let (Some(s), Some(b)) = (a.shadow.as_mut(), blur) {
                s.blur_radius = b;
            }
            let mut r = Renderer::new();
            let mut target = Pixmap::new(W, H).unwrap();
            // Dragged: moved a pixel each frame, so the shadow's coverage repeats (or cycles through the sub-pixel
            // positions of a zoom). Resized: a slightly different blur every frame, so nothing repeats.
            let mut frame = 0;
            let mut run = |dragged: bool| {
                time(|| {
                    frame += 1;
                    let mut a = a.clone();
                    if let (false, Some(s)) = (dragged, a.shadow.as_mut()) {
                        s.blur_radius += (frame % 16) as f32 * 0.01;
                    }
                    let dx = if dragged { (frame % 40) as f32 * scale } else { 0.0 };
                    let view = View { transform: Transform::from_row(scale, 0.0, 0.0, scale, dx, 0.0), scale };
                    target.fill(Color::TRANSPARENT);
                    r.draw(&mut target, &e.document, [&a], view, &|a| e.step_radius(a));
                    black_box(&target);
                })
            };
            let (dragged, resized) = (run(true), run(false));
            let shadow = blur.map_or("no shadow".to_string(), |b| format!("blur {b}"));
            println!("rectangle {label}, {shadow}: dragged {dragged:.2} ms, resized {resized:.2} ms");
        }
    }
    // The alpha blur alone, on a filled 1700 x 1000 layer (the 1600 x 900 shape's shadow area).
    let mut layer = Pixmap::new(1700, 1000).unwrap();
    let mut paint = Paint::default();
    paint.set_color(Color::BLACK);
    layer.fill_rect(Rect::from_xywh(50.0, 50.0, 1600.0, 900.0).unwrap(), &paint, Transform::identity(), None);
    for radius in [4.0, 15.0, 40.0] {
        let sigma = radius_to_sigma(radius);
        let ms = time(|| {
            black_box(blur_alpha(&layer, sigma));
        });
        println!("blur_alpha 1700 x 1000, blur {radius}: {ms:.2} ms");
    }
}
