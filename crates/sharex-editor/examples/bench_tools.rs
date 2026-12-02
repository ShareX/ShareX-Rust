//! Times one frame of every annotation tool on a 1920 x 1080 screenshot through the canvas's layers, as the editor
//! draws them: while the shape is resized, while it is moved, at rest while the view scrolls by whole pixels, and at
//! rest drawn again (the view moved by half pixels, as a zoom draws everything again), with and without a shadow:
//! `cargo run --release -p sharex-editor --example bench_tools`.

use gpui::{point, px};
use image::RgbaImage;
use sharex_annotate::{Annotation, Editor, EditorOptions, EditorTool, Handle, Kind, Modifiers, Point, SharedImage};
use sharex_editor::annotation_layers::{AnnotationLayers, EffectTextures, LayerTarget};
use sharex_render::{EngineMeasure, Renderer, View};
use std::time::Instant;

const FRAMES: usize = 30;

fn target(dx: f32) -> LayerTarget {
    LayerTarget { width: 1920, height: 1080, view: View::new(1.0, dx, 0.0), origin: point(px(0.0), px(0.0)), scale: 1.0 }
}

fn screenshot() -> RgbaImage {
    RgbaImage::from_fn(1920, 1080, |x, y| image::Rgba([(x * 7 % 256) as u8, (y * 3 % 256) as u8, ((x ^ y) % 256) as u8, 255]))
}

/// An editor holding one `tool` annotation over (300, 200) to (1100, 700), selected.
fn editor(tool: EditorTool, shadow: bool) -> Editor {
    let mut e = Editor::new(screenshot(), EditorOptions { shadow, ..Default::default() });
    e.set_text_measure(Box::new(EngineMeasure));
    let (a, b) = (Point::new(300.0, 200.0), Point::new(1100.0, 700.0));
    let manual = |kind: Kind| {
        let mut x = Annotation::new(tool, kind, a);
        x.end = b;
        x
    };
    let made = match tool {
        EditorTool::Image | EditorTool::Cursor => Some(manual(Kind::Image { image: SharedImage::new(RgbaImage::from_fn(640, 400, |x, y| image::Rgba([x as u8, y as u8, 200, 255]))), path: None })),
        EditorTool::Emoji => Some(manual(Kind::Emoji { unicode: "1f600".into(), name: "grinning face".into() })),
        _ => None,
    };
    if let Some(mut x) = made {
        if shadow {
            x.shadow = Some(sharex_annotate::Shadow { color: sharex_annotate::Rgba8::argb(0x80000000), blur_radius: 4.0, opacity: 1.0, offset_x: 3.0, offset_y: 3.0 });
        }
        let id = x.id;
        e.document.annotations.push(x);
        e.select(Some(id));
        return e;
    }
    e.set_tool(tool);
    let m = Modifiers::default();
    if tool == EditorTool::Freehand {
        e.press(a, m);
        for i in 0..=2000 {
            let t = i as f32 / 2000.0;
            e.drag(Point::new(300.0 + 800.0 * t, 450.0 + 250.0 * (t * 40.0).sin()), m);
        }
        e.release(b, m);
    } else if tool == EditorTool::Step {
        e.press(Point::new(700.0, 450.0), m);
        e.release(Point::new(700.0, 450.0), m);
    } else {
        e.press(a, m);
        e.drag(Point::new(500.0, 400.0), m);
        e.drag(b, m);
        e.release(b, m);
    }
    if matches!(tool, EditorTool::Text | EditorTool::SpeechBalloon) {
        e.finish_text_edit("The quick brown fox jumps over the lazy dog", |_| (600.0, 120.0));
    }
    let id = e.document.annotations.last().unwrap().id;
    e.select(Some(id));
    e
}

fn time(mut frame: impl FnMut(usize)) -> f64 {
    frame(0);
    let start = Instant::now();
    for i in 1..=FRAMES {
        frame(i);
    }
    start.elapsed().as_secs_f64() * 1000.0 / FRAMES as f64
}

fn main() {
    let tools = [
        EditorTool::Rectangle,
        EditorTool::Ellipse,
        EditorTool::Line,
        EditorTool::Arrow,
        EditorTool::Freehand,
        EditorTool::Text,
        EditorTool::SpeechBalloon,
        EditorTool::Step,
        EditorTool::Image,
        EditorTool::Emoji,
        EditorTool::Highlight,
        EditorTool::SmartEraser,
        EditorTool::Blur,
        EditorTool::Pixelate,
        EditorTool::Magnify,
        EditorTool::Spotlight,
    ];
    let only: Option<String> = std::env::args().nth(1);
    println!("{:<14} {:>7} {:>9} {:>9} {:>9} {:>9}", "tool", "shadow", "resize", "move", "scroll", "redraw");
    for tool in tools {
        if only.as_ref().is_some_and(|o| !format!("{tool:?}").eq_ignore_ascii_case(o)) {
            continue;
        }
        for shadow in [false, true] {
            let m = Modifiers::default();
            let mut textures = EffectTextures::default();
            let mut stale = Vec::new();

            // Resized by its last handle, a pixel each frame.
            let mut e = editor(tool, shadow);
            let handle = e.handles().into_iter().filter(|(h, _)| *h != Handle::SegmentCenter).max_by(|a, b| (a.1.x + a.1.y).total_cmp(&(b.1.x + b.1.y)));
            let (mut layers, mut r) = (AnnotationLayers::default(), Renderer::new());
            let resize = handle.map(|(h, p)| {
                e.press_handle(h, p);
                time(|i| {
                    e.drag(Point::new(p.x + 1.0 + i as f32, p.y + 1.0 + i as f32 * 0.5), m);
                    layers.update(&mut r, &e, &mut textures, &target(0.0), &mut stale);
                    stale.clear();
                })
            });

            // Moved, a pixel and a half each frame.
            let mut e = editor(tool, shadow);
            // On the shape's outline for lines, arrows and freehand, away from a line's middle handle.
            let c = match &e.selected().unwrap().kind {
                Kind::Freehand { points, .. } => points[points.len() / 3],
                Kind::Line { .. } | Kind::Arrow { .. } => Point::new(500.0, 325.0),
                _ => e.selected().map(|a| e.bounds_of(a).center()).unwrap(),
            };
            e.press(c, m);
            let (mut layers, mut r) = (AnnotationLayers::default(), Renderer::new());
            let moved = time(|i| {
                e.drag(Point::new(c.x + 1.5 * (i + 1) as f32, c.y + 1.0), m);
                layers.update(&mut r, &e, &mut textures, &target(0.0), &mut stale);
                stale.clear();
            });

            // At rest while the view scrolls a pixel each frame.
            let e = editor(tool, shadow);
            let (mut layers, mut r) = (AnnotationLayers::default(), Renderer::new());
            let scroll = time(|i| {
                layers.update(&mut r, &e, &mut textures, &target(i as f32), &mut stale);
                stale.clear();
            });
            // At rest, drawn again each frame.
            let (mut layers, mut r) = (AnnotationLayers::default(), Renderer::new());
            let redraw = time(|i| {
                layers.update(&mut r, &e, &mut textures, &target(i as f32 * 0.5 + 0.25), &mut stale);
                stale.clear();
            });
            let resize = resize.map_or("-".to_string(), |t| format!("{t:.2} ms"));
            println!("{:<14} {:>7} {:>9} {:>6.2} ms {:>6.2} ms {:>6.2} ms", format!("{tool:?}"), shadow, resize, moved, scroll, redraw);
        }
    }

    // The frames that start dragging an effect on a 3840 x 2160 screenshot: the press, and the first move, which
    // waited for the whole-image copy before it was made on a background thread from the press; at once, and 50 ms
    // after the press.
    println!();
    println!("{:<14} {:>9} {:>11} {:>11}", "4K drag start", "press", "first move", "after 50 ms");
    for (tool, wait) in [EditorTool::Blur, EditorTool::Pixelate, EditorTool::Highlight, EditorTool::Spotlight].into_iter().flat_map(|t| [(t, false), (t, true)]) {
        let mut e = Editor::new(RgbaImage::from_fn(3840, 2160, |x, y| image::Rgba([(x * 7 % 256) as u8, (y * 3 % 256) as u8, ((x ^ y) % 256) as u8, 255])), EditorOptions::default());
        let m = Modifiers::default();
        e.set_tool(tool);
        e.press(Point::new(300.0, 200.0), m);
        e.drag(Point::new(1100.0, 700.0), m);
        e.release(Point::new(1100.0, 700.0), m);
        let t = LayerTarget { width: 3840, height: 2160, view: View::new(1.0, 0.0, 0.0), origin: point(px(0.0), px(0.0)), scale: 1.0 };
        let (mut layers, mut r, mut textures, mut stale) = (AnnotationLayers::default(), Renderer::new(), EffectTextures::default(), Vec::new());
        layers.update(&mut r, &e, &mut textures, &t, &mut stale);
        let start = Instant::now();
        e.press(Point::new(700.0, 450.0), m);
        layers.update(&mut r, &e, &mut textures, &t, &mut stale);
        let press = start.elapsed().as_secs_f64() * 1000.0;
        if wait {
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        let start = Instant::now();
        e.drag(Point::new(701.0, 451.0), m);
        layers.update(&mut r, &e, &mut textures, &t, &mut stale);
        let first = start.elapsed().as_secs_f64() * 1000.0;
        let (now, later) = if wait { (String::new(), format!("{first:.2} ms")) } else { (format!("{first:.2} ms"), String::new()) };
        println!("{:<14} {:>6.2} ms {:>11} {:>11}", format!("{tool:?}"), press, now, later);
    }
}
