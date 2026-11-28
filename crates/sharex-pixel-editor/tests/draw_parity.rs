//! PE-04 part 3 against the C# core: the twins of `scripts/pixel-editor-parity/DrawScenarios.cs` (rasterizers,
//! selection shapes, the painter and the image effects), compared with `tests/golden/{raster,painter,effects}.json`.
//! Everything is exact except the smooth resize, which C# runs in Skia's raster pipeline (see
//! `effects_match_csharp` for the tolerance).

mod common;

use std::sync::Arc;

use common::{GoldenFile, Rng, buffer, f, hex, mask, rect};
use serde_json::{Map, Value, json};
use sharex_pixel_editor::effects::{self, ResizeMethod};
use sharex_pixel_editor::painter::{BrushPattern, DitherMode, Ink, Painter, SymmetryMode};
use sharex_pixel_editor::{PixelBuffer, PointI, RectI, SelectionMask, palettes, raster};

fn points(draw: impl FnOnce(&mut dyn FnMut(i32, i32))) -> Value {
    let mut text = String::new();
    draw(&mut |x, y| {
        if !text.is_empty() {
            text.push(' ');
        }
        text.push_str(&format!("{x},{y}"));
    });
    Value::String(text)
}

fn region(r: &[bool]) -> Value {
    Value::String(r.iter().map(|&v| if v { '1' } else { '0' }).collect())
}

fn point_list(points: &[PointI]) -> Value {
    Value::Array(points.iter().map(|p| Value::String(format!("{},{}", p.x, p.y))).collect())
}

fn polygons() -> Vec<Vec<PointI>> {
    let p = PointI::new;
    vec![
        vec![],
        vec![p(2, 3)],
        vec![p(1, 1), p(6, 4)],
        vec![p(0, 0), p(9, 2), p(3, 8)],
        vec![p(0, 0), p(10, 0), p(10, 10), p(5, 4), p(0, 10)],
        vec![p(5, 0), p(7, 4), p(11, 4), p(8, 7), p(9, 11), p(5, 9), p(1, 11), p(2, 7), p(-1, 4), p(3, 4)],
        vec![p(0, 0), p(8, 8), p(8, 0), p(0, 8)],
    ]
}

#[test]
fn raster_matches_csharp() {
    let mut g = GoldenFile::load("raster");
    let mut rng = Rng::new(8);

    let mut lines = Vec::new();
    let ends = [[0, 0, 0, 0], [0, 0, 7, 3], [7, 3, 0, 0], [2, 9, 2, -4], [-3, 1, 5, 1], [0, 0, 5, 5], [6, 1, 1, 8], [0, 0, 3, 11]];
    for e in ends {
        lines.push(points(|p| raster::line(e[0], e[1], e[2], e[3], &mut |x, y| p(x, y))));
    }
    for _ in 0..20 {
        let (x0, y0, x1, y1) = (rng.int(41) - 20, rng.int(41) - 20, rng.int(41) - 20, rng.int(41) - 20);
        lines.push(points(|p| raster::line(x0, y0, x1, y1, &mut |x, y| p(x, y))));
    }
    g.check("line", Value::Array(lines));
    g.check("line_points", point_list(&raster::line_points(1, 2, 6, -1)));

    let (mut rects, mut ellipses) = (Vec::new(), Vec::new());
    for w in 0..9 {
        let mut h = 0;
        while h < 9 {
            for filled in [false, true] {
                rects.push(points(|p| raster::rect(1 + w, 2 + h, 1, 2, filled, &mut |x, y| p(x, y))));
                ellipses.push(points(|p| raster::ellipse(3, 1, 3 + w, 1 + h, filled, &mut |x, y| p(x, y))));
            }
            h += if w % 2 == 0 { 1 } else { 2 };
        }
    }
    ellipses.push(points(|p| raster::ellipse(20, 15, 0, 0, false, &mut |x, y| p(x, y))));
    ellipses.push(points(|p| raster::ellipse(0, 0, 31, 6, true, &mut |x, y| p(x, y))));
    g.check("rect", Value::Array(rects));
    g.check("ellipse", Value::Array(ellipses));
    g.check("fill_polygon", Value::Array(polygons().iter().map(|poly| points(|p| raster::fill_polygon(poly, &mut |x, y| p(x, y)))).collect()));

    let mut image = PixelBuffer::new(16, 12);
    let colors = [0xFF10_2030u32, 0xFF11_2131, 0xFF40_5060, 0x0000_0000, 0x8010_2030];
    for y in 0..12 {
        for x in 0..16 {
            image.set(x, y, colors[((x / 3 + y / 4 + (x * y) % 3) % colors.len() as i32) as usize]);
        }
    }
    image.set(5, 5, 0x00FF_FFFF);
    let clip: Vec<bool> = (0..16 * 12).map(|i| i % 16 < 11).collect();
    let mut flood = Vec::new();
    for (x, y) in [(0, 0), (5, 5), (9, 3), (15, 11), (-1, 0)] {
        for tolerance in [0, 4, 60] {
            for contiguous in [true, false] {
                for diagonal in [false, true] {
                    flood.push(region(&raster::flood_region(&image, x, y, tolerance, contiguous, diagonal, None)));
                    flood.push(region(&raster::flood_region(&image, x, y, tolerance, contiguous, diagonal, Some(&clip))));
                }
            }
        }
    }
    g.check("flood_region", Value::Array(flood));

    let mut tips = Vec::new();
    for size in [-2, 1, 2, 3, 4, 5, 6, 7, 8, 9, 16] {
        for round in [false, true] {
            tips.push(point_list(&raster::brush_tip(size, round)));
        }
    }
    g.check("brush_tip", Value::Array(tips));
    g.check("brush_tip_clamped", json!([raster::brush_tip(300, false).len(), raster::brush_tip(300, true).len()]));

    let mut bayer = Vec::new();
    for y in -2..10 {
        for x in -2..10 {
            bayer.push(Value::String(format!("{} {}", f(raster::bayer_threshold(x, y, false)), f(raster::bayer_threshold(x, y, true)))));
        }
    }
    g.check("bayer_threshold", Value::Array(bayer));

    g.check(
        "selection_ellipse",
        json!([
            mask(Some(&SelectionMask::from_ellipse(14, 10, RectI::new(1, 1, 12, 9)))),
            mask(Some(&SelectionMask::from_ellipse(14, 10, RectI::new(-4, -3, 6, 5)))),
            mask(Some(&SelectionMask::from_ellipse(14, 10, RectI::new(3, 3, 3, 8)))),
            mask(Some(&SelectionMask::from_ellipse(14, 10, RectI::new(5, 2, 6, 3)))),
        ]),
    );
    g.check("selection_polygon", Value::Array(polygons().iter().map(|poly| mask(Some(&SelectionMask::from_polygon(14, 10, poly)))).collect()));
    g.finish();
}

// ------------------------------------------------------------------ painter

/// The twin of `DrawScenarios.Paint`.
fn paint(original: &PixelBuffer, setup: impl FnOnce(&mut Painter), draw: impl FnOnce(&mut Painter, &mut PixelBuffer)) -> Value {
    let mut target = original.clone();
    let mut painter = Painter::new(Arc::new(original.clone()));
    setup(&mut painter);
    draw(&mut painter, &mut target);
    let dirty = painter.take_dirty();
    json!({"pixels": buffer(&target), "dirty": rect(dirty), "after_take": rect(painter.take_dirty()), "total": rect(painter.total_dirty())})
}

const INKS: [(Ink, &str); 8] = [
    (Ink::Normal, "Normal"),
    (Ink::Replace, "Replace"),
    (Ink::LockAlpha, "LockAlpha"),
    (Ink::Behind, "Behind"),
    (Ink::Erase, "Erase"),
    (Ink::Lighten, "Lighten"),
    (Ink::Darken, "Darken"),
    (Ink::ReplaceColor, "ReplaceColor"),
];

#[test]
fn painter_matches_csharp() {
    let mut g = GoldenFile::load("painter");
    let mut rng = Rng::new(9);
    let mut original = rng.buffer(12, 10, false);
    let palette = palettes::presets()[1].colors.clone();
    for _ in 0..30 {
        let i = rng.int(original.pixels().len() as i32) as usize;
        let c = palette[rng.int(palette.len() as i32) as usize];
        let keep = if rng.int(2) == 0 { 0xFFFF_FFFF } else { 0x80FF_FFFF };
        original.pixels_mut()[i] = c & keep;
    }
    g.check("original", buffer(&original));

    let mut inks = Map::new();
    for (ink, name) in INKS {
        for opacity in [255, 128, 0] {
            for color in [0xFFC0_3020u32, 0x80C0_3020, 0x0000_0000] {
                let secondary = original.get(4, 4);
                let pal = palette.clone();
                inks.insert(
                    format!("{name}_{opacity}_{color:08X}"),
                    paint(
                        &original,
                        |p| {
                            p.ink = ink;
                            p.opacity = opacity;
                            p.color = color;
                            p.secondary_color = secondary;
                            p.tolerance = 30;
                            p.palette = Some(pal);
                        },
                        |p, t| p.rect(t, 0, 0, 11, 9, true),
                    ),
                );
            }
        }
    }
    g.check("inks", Value::Object(inks));
    g.check("shade_without_palette", paint(&original, |p| p.ink = Ink::Lighten, |p, t| p.rect(t, 0, 0, 11, 9, true)));

    let mut patterns = Map::new();
    for (pattern, name) in [
        (BrushPattern::Solid, "Solid"),
        (BrushPattern::Checker, "Checker"),
        (BrushPattern::Sparse, "Sparse"),
        (BrushPattern::Dense, "Dense"),
        (BrushPattern::HorizontalLines, "HorizontalLines"),
        (BrushPattern::VerticalLines, "VerticalLines"),
        (BrushPattern::Diagonal, "Diagonal"),
        (BrushPattern::Dots, "Dots"),
    ] {
        patterns.insert(name.to_owned(), paint(&original, |p| p.pattern = pattern, |p, t| p.rect(t, 0, 0, 11, 9, true)));
    }
    g.check("patterns", Value::Object(patterns));

    let mut symmetry = Map::new();
    for (mode, name) in [(SymmetryMode::None, "None"), (SymmetryMode::Horizontal, "Horizontal"), (SymmetryMode::Vertical, "Vertical"), (SymmetryMode::Both, "Both")] {
        for (ax, ay) in [(12, 10), (11, 9), (5, 14)] {
            symmetry.insert(
                format!("{name}_{ax}_{ay}"),
                paint(
                    &original,
                    |p| {
                        p.symmetry = mode;
                        p.axis_x2 = ax;
                        p.axis_y2 = ay;
                        p.tip = raster::brush_tip(2, false);
                    },
                    |p, t| p.line(t, 1, 1, 4, 7),
                ),
            );
        }
    }
    g.check("symmetry", Value::Object(symmetry));

    g.check(
        "tiled",
        json!([
            paint(&original, |p| { p.tiled_x = true; p.tip = raster::brush_tip(4, true); }, |p, t| p.line(t, -3, 2, 14, 5)),
            paint(&original, |p| { p.tiled_y = true; p.tip = raster::brush_tip(4, true); }, |p, t| p.line(t, 2, -3, 5, 12)),
            paint(&original, |p| { p.tiled_x = true; p.tiled_y = true; }, |p, t| p.rect(t, -2, -2, 13, 11, false)),
        ]),
    );

    let selection = Arc::new(SelectionMask::from_ellipse(12, 10, RectI::new(2, 1, 10, 9)));
    g.check("clip", paint(&original, |p| p.clip = Some(selection.clone()), |p, t| p.rect(t, 0, 0, 11, 9, true)));
    let snap = palettes::presets()[6].colors.clone();
    g.check(
        "snap_palette",
        json!([
            paint(&original, |p| { p.snap_palette = Some(snap.clone()); p.color = 0xFF70_90A0; }, |p, t| p.rect(t, 0, 0, 11, 9, true)),
            paint(&original, |p| { p.snap_palette = Some(snap.clone()); p.color = 0x60FF_FFFF; p.ink = Ink::Replace; }, |p, t| p.rect(t, 0, 0, 5, 9, true)),
            paint(&original, |p| { p.snap_palette = Some(snap.clone()); p.ink = Ink::Erase; p.opacity = 100; }, |p, t| p.rect(t, 0, 0, 11, 9, true)),
        ]),
    );

    let tri = [PointI::new(1, 1), PointI::new(10, 2), PointI::new(4, 8)];
    let flood = raster::flood_region(&original, 0, 0, 80, true, false, None);
    g.check(
        "shapes",
        json!([
            paint(&original, |p| p.tip = raster::brush_tip(3, true), |p, t| p.line(t, 0, 9, 11, 0)),
            paint(&original, |p| p.tip = raster::brush_tip(3, false), |p, t| p.rect(t, 2, 2, 9, 7, false)),
            paint(&original, |p| p.tip = raster::brush_tip(3, false), |p, t| p.rect(t, 2, 2, 9, 7, true)),
            paint(&original, |p| p.tip = raster::brush_tip(2, false), |p, t| p.ellipse(t, 1, 1, 10, 8, false)),
            paint(&original, |p| p.tip = raster::brush_tip(2, false), |p, t| p.ellipse(t, 1, 1, 10, 8, true)),
            paint(&original, |p| p.tip = raster::brush_tip(2, false), |p, t| p.polygon(t, &tri, false)),
            paint(&original, |p| p.opacity = 200, |p, t| p.polygon(t, &tri, true)),
            paint(&original, |p| p.color = 0xFF00_FF00, |p, t| p.fill_region(t, &flood)),
            paint(&original, |_| {}, |p, t| p.stamp(t, 5, 5)),
        ]),
    );

    let mut gradients = Vec::new();
    for radial in [false, true] {
        for dither in [DitherMode::None, DitherMode::Bayer4, DitherMode::Bayer8] {
            gradients.push(paint(&original, |_| {}, |p, t| p.gradient(t, 1.5, 2.0, 10.0, 7.25, 0xFFFF_0000, 0x4000_00FF, radial, dither, None)));
            gradients.push(paint(&original, |p| p.ink = Ink::LockAlpha, |p, t| p.gradient(t, 6.0, 5.0, 6.0, 5.0, 0xFF00_FF00, 0xFF00_0000, radial, dither, None)));
        }
    }
    let half: Vec<bool> = (0..120).map(|i| i % 12 < 6).collect();
    let mut restored = Value::Null;
    gradients.push(paint(
        &original,
        |p| {
            p.ink = Ink::Erase;
            p.color = 0xFF12_3456;
        },
        |p, t| {
            p.gradient(t, 0.0, 0.0, 12.0, 10.0, 0xFFFF_FFFF, 0x0000_0000, false, DitherMode::None, Some(&half));
            restored = json!([if p.ink == Ink::Erase { "Erase" } else { "other" }, hex(p.color)]);
        },
    ));
    gradients.push(paint(
        &original,
        |p| {
            p.clip = Some(Arc::new(SelectionMask::from_rect(12, 10, RectI::new(2, 2, 9, 8))));
            p.snap_palette = Some(palettes::presets()[6].colors.clone());
        },
        |p, t| p.gradient(t, 0.0, 0.0, 12.0, 0.0, 0xFF00_0000, 0xFFFF_FFFF, false, DitherMode::None, None),
    ));
    g.check("gradient_restores_ink", restored);
    g.check("gradients", Value::Array(gradients));

    g.check(
        "restore",
        json!([
            paint(&original, |p| p.tip = raster::brush_tip(3, false), |p, t| {
                p.line(t, 0, 0, 11, 9);
                p.take_dirty();
                p.restore(t, RectI::new(2, 2, 8, 6));
            }),
            paint(&original, |p| p.tip = raster::brush_tip(3, false), |p, t| {
                p.line(t, 0, 0, 11, 9);
                p.restore_all(t);
                p.line(t, 0, 9, 11, 0);
            }),
            paint(
                &original,
                |p| {
                    p.tip = raster::brush_tip(2, false);
                    p.symmetry = SymmetryMode::Both;
                    p.axis_x2 = 12;
                    p.axis_y2 = 10;
                    p.tiled_x = true;
                },
                |p, t| {
                    p.line(t, 0, 0, 13, 3);
                    p.take_dirty();
                    p.restore_stamp(t, 2, 0);
                    p.restore_stamp(t, 13, 3);
                }
            ),
            paint(&original, |_| {}, |p, t| {
                p.restore_all(t);
                p.restore(t, RectI::new(-5, -5, -1, -1));
            }),
        ]),
    );
    g.finish();
}

// ------------------------------------------------------------------ effects

/// The largest differences between a golden buffer and ours: of alpha, and of the colour channels premultiplied by
/// alpha (what is seen; a straight colour under alpha 1 can differ by anything and not show).
fn smooth_difference(expected: &Value, actual: &PixelBuffer) -> (i32, i32) {
    let text = expected.as_str().expect("buffer");
    let (size, hexes) = text.split_once(':').expect("size");
    assert_eq!(size, format!("{}x{}", actual.width(), actual.height()));
    let (mut alpha, mut color) = (0, 0);
    for (i, &p) in actual.pixels().iter().enumerate() {
        let e = u32::from_str_radix(&hexes[i * 8..i * 8 + 8], 16).unwrap();
        let (ea, pa) = ((e >> 24) as i32, (p >> 24) as i32);
        alpha = alpha.max((ea - pa).abs());
        for shift in [0, 8, 16] {
            let premul = |c: u32, a: i32| ((c >> shift) & 0xFF) as i32 * a / 255;
            color = color.max((premul(e, ea) - premul(p, pa)).abs());
        }
    }
    (alpha, color)
}

#[test]
fn effects_match_csharp() {
    let mut g = GoldenFile::load("effects");
    let mut rng = Rng::new(10);
    let source = rng.buffer(10, 8, false);
    let m: Vec<bool> = (0..80).map(|i| (i * 7) % 5 != 0).collect();
    let m = Some(m.as_slice());
    g.check("source", buffer(&source));

    g.check("invert", json!([buffer(&effects::map(&source, None, effects::invert)), buffer(&effects::map(&source, m, effects::invert))]));
    g.check("grayscale", buffer(&effects::map(&source, None, effects::grayscale)));
    let hsl: Vec<Value> = [(0.0f32, 0.0f32, 0.0f32), (45.0, 30.0, -20.0), (-200.0, -100.0, 100.0), (370.0, 100.0, -100.0), (12.5, -37.5, 62.5)]
        .iter()
        .map(|&(h, s, l)| buffer(&effects::map(&source, None, |c| effects::hue_saturation(c, h, s, l))))
        .collect();
    g.check("hue_saturation", Value::Array(hsl));
    let bc: Vec<Value> = [(0.0f32, 0.0f32), (50.0, 0.0), (-50.0, 30.0), (20.0, -60.0), (100.0, 100.0), (-100.0, -100.0), (33.3, 66.6)]
        .iter()
        .map(|&(b, c)| buffer(&effects::map(&source, None, |x| effects::brightness_contrast(x, b, c))))
        .collect();
    g.check("brightness_contrast", Value::Array(bc));
    g.check("posterize", Value::Array([0, 2, 3, 4, 7, 16, 64, 99].iter().map(|&n| buffer(&effects::map(&source, None, |c| effects::posterize(c, n)))).collect()));
    g.check("map_to_transparent", buffer(&effects::map(&source, m, |c| c & 0x00FF_FFFF)));

    let from = source.get(3, 3);
    g.check(
        "replace_color",
        json!([
            buffer(&effects::replace_color(&source, None, from, 0xFF00_FF00, 0)),
            buffer(&effects::replace_color(&source, m, from, 0xFF00_FF00, 90)),
            buffer(&effects::replace_color(&source, None, from, 0x00FF_00FF, 200)),
        ]),
    );
    g.check(
        "alpha_threshold",
        Value::Array([0, 1, 128, 255, 256].iter().map(|&t| buffer(&effects::alpha_threshold(&source, if t == 128 { m } else { None }, t))).collect()),
    );

    let mut shape = PixelBuffer::new(10, 8);
    for (x, y) in [(2, 2), (3, 2), (4, 2), (2, 3), (3, 3), (4, 3), (3, 4), (7, 6), (0, 0), (9, 7)] {
        shape.set(x, y, 0xFF33_6699);
    }
    shape.set(5, 5, 0x40FF_FFFF);
    let mut outlines = Vec::new();
    for inside in [false, true] {
        for corners in [false, true] {
            outlines.push(buffer(&effects::outline(&shape, None, 0xFFFF_0000, inside, corners)));
            outlines.push(buffer(&effects::outline(&shape, m, 0x80FF_0000, inside, corners)));
        }
    }
    g.check("outline", Value::Array(outlines));
    g.check(
        "drop_shadow",
        json!([
            buffer(&effects::drop_shadow(&shape, None, 0xFF00_0000, 1, 1)),
            buffer(&effects::drop_shadow(&shape, m, 0x8020_2020, -2, 3)),
            buffer(&effects::drop_shadow(&source, None, 0xC000_0000, 1, 0)),
        ]),
    );

    let mut art = PixelBuffer::new(7, 5);
    for (x, y) in [(1, 1), (2, 1), (1, 2), (3, 2), (4, 3), (5, 3), (5, 2), (2, 3), (6, 4), (0, 4)] {
        art.set(x, y, 0xFF22_3344);
    }
    art.set(3, 3, 0x80FF_0000);
    g.check("scale2x", json!([buffer(&effects::scale2x(&art)), buffer(&effects::scale2x(&source))]));
    let mut resized = Vec::new();
    for (w, h) in [(7, 5), (14, 10), (28, 20), (21, 15), (3, 2), (30, 7), (56, 40)] {
        resized.push(buffer(&effects::resize(&art, w, h, ResizeMethod::Nearest)));
        resized.push(buffer(&effects::resize(&art, w, h, ResizeMethod::PixelArtScale)));
    }
    g.check("resize", Value::Array(resized));

    // Smooth: C# resizes in Skia's raster pipeline, ours is the same Mitchell filter in f32. Alpha is exact; colour,
    // compared premultiplied, is within 2 levels (measured: 2 at most). A straight colour under a low alpha can differ
    // more and not show.
    let expected = g.take("resize_smooth");
    let (mut worst_alpha, mut worst_color) = (0, 0);
    for (i, (w, h)) in [(20, 16), (5, 4), (17, 9), (10, 8), (31, 3), (3, 31), (20, 8), (10, 3)].into_iter().enumerate() {
        let (a, c) = smooth_difference(&expected[i], &effects::resize(&source, w, h, ResizeMethod::Smooth));
        println!("smooth resize to {w}x{h}: alpha within {a}, premultiplied colour within {c}");
        worst_alpha = worst_alpha.max(a);
        worst_color = worst_color.max(c);
    }
    assert!(worst_alpha == 0 && worst_color <= 2, "smooth resize differs from C#: alpha {worst_alpha}, colour {worst_color}");
    g.check(
        "resize_smooth_empty",
        json!([buffer(&effects::resize(&source, 0, 5, ResizeMethod::Smooth)), buffer(&effects::resize(&source, 4, -2, ResizeMethod::Smooth))]),
    );

    let sprite = rng.buffer(5, 4, false);
    let sprite_mask: Vec<bool> = (0..20).map(|i| i % 4 != 1).collect();
    let mut transformed = Vec::new();
    for (x, y, w, h, angle, fx, fy) in [
        (2.0, 1.0, 5.0, 4.0, 0.0, false, false),
        (0.5, 0.25, 7.5, 6.0, 0.0, true, false),
        (3.0, 2.0, 5.0, 4.0, 90.0, false, true),
        (2.0, 2.0, 6.0, 5.0, 33.0, true, true),
        (-2.0, -1.0, 10.0, 8.0, -147.5, false, false),
        (4.0, 3.0, 0.4, 3.0, 10.0, false, false),
    ] {
        let mut target = Rng::new(77).buffer(12, 10, false);
        let mut covered = vec![false; 120];
        effects::draw_transformed(&mut target, &sprite, Some(&sprite_mask), x, y, w, h, angle, fx, fy, Some(&mut covered), None);
        transformed.push(json!({"pixels": buffer(&target), "covered": region(&covered)}));
        let (big, big_mask) = effects::upscale_for_rotation(&sprite, Some(&sprite_mask));
        let mut smooth_target = Rng::new(78).buffer(12, 10, false);
        effects::draw_transformed(&mut smooth_target, &sprite, Some(&sprite_mask), x, y, w, h, angle, fx, fy, None, Some((&big, big_mask.as_deref())));
        transformed.push(buffer(&smooth_target));
    }
    let (plain_big, plain_mask) = effects::upscale_for_rotation(&sprite, None);
    let mut plain_target = Rng::new(79).buffer(12, 10, false);
    effects::draw_transformed(&mut plain_target, &sprite, None, 1.5, 0.5, 8.0, 7.0, 21.0, false, true, None, Some((&plain_big, plain_mask.as_deref())));
    transformed.push(buffer(&plain_target));
    g.check("draw_transformed", Value::Array(transformed));
    let (up, up_mask) = effects::upscale_for_rotation(&sprite, Some(&sprite_mask));
    let (up_no_mask, none) = effects::upscale_for_rotation(&sprite, None);
    let (up_large, large_mask) = effects::upscale_for_rotation(&PixelBuffer::new(800, 700), Some(&vec![false; 800 * 700]));
    g.check(
        "upscale_for_rotation",
        json!([
            buffer(&up),
            region(up_mask.as_deref().unwrap()),
            buffer(&up_no_mask),
            none.is_none(),
            up_large.width(),
            up_large.height(),
            large_mask.map_or(-1, |m| m.len() as i64),
        ]),
    );
    g.finish();
}
