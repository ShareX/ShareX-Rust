//! PE-04 part 1 against the C# core: the twins of `scripts/pixel-editor-parity/DocumentScenarios.cs`, compared with
//! the golden files it wrote. Every result is exact (pixels, palette indices and the bits of every float).

mod common;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use common::{GoldenFile, Rng, buffer, colors, f, hex, ints, mask, opt_rect, rect};
use serde_json::{Map, Value, json};
use sharex_pixel_editor::compositor;
use sharex_pixel_editor::palettes::{self, RemapDither, SortBy};
use sharex_pixel_editor::{
    BlendMode, Cel, CelImage, CelImageId, FrameInfo, GroupLayer, Layer, LayerId, LayerKind, PixelBuffer, PointI, RectI, SelectionMask, SelectionMode,
    Slice, Sprite, Tag, argb,
};

// ------------------------------------------------------------------ colours

#[test]
fn argb_matches_csharp() {
    let mut g = GoldenFile::load("argb");
    let mut rng = Rng::new(1);
    let opacities = [0, 1, 64, 127, 128, 200, 254, 255];

    let mut over = Vec::new();
    for i in 0..800 {
        let dst = rng.color();
        let src = rng.color();
        let opacity = if i % 3 == 0 { rng.int(256) } else { opacities[rng.int(opacities.len() as i32) as usize] };
        over.push(hex(argb::over(dst, src, opacity)));
    }
    g.check("over", Value::Array(over));

    let mut cs: Vec<u32> = vec![0, 0xFF00_0000, 0xFFFF_FFFF, 0x80FF_0000, 0x01AB_CDEF, 0xFE12_3456, 0x00FF_FFFF, 0xFF80_8080];
    for _ in 0..200 {
        cs.push(rng.color());
    }
    g.check("premultiply", colors(&cs.iter().map(|&c| argb::premultiply(c)).collect::<Vec<_>>()));
    g.check("luma", ints(cs.iter().map(|&c| argb::luma(c))));
    g.check("to_hex", Value::Array(cs.iter().map(|&c| Value::String(argb::to_hex(c))).collect()));
    g.check(
        "to_hsv",
        Value::Array(
            cs.iter()
                .map(|&c| {
                    let (h, s, v) = argb::to_hsv(c);
                    Value::String(format!("{} {} {}", f(h), f(s), f(v)))
                })
                .collect(),
        ),
    );
    g.check(
        "to_hsl",
        Value::Array(
            cs.iter()
                .map(|&c| {
                    let (h, s, l) = argb::to_hsl(c);
                    Value::String(format!("{} {} {}", f(h), f(s), f(l)))
                })
                .collect(),
        ),
    );

    let mut distance = Vec::new();
    for _ in 0..300 {
        let (a, b) = (rng.color(), rng.color());
        distance.push(Value::from(argb::distance(a, b)));
    }
    g.check("distance", Value::Array(distance));

    let ts = [-0.5f32, 0.0, 0.25, 0.5, 1.0 / 3.0, 1.0, 1.5];
    let mut lerp = Vec::new();
    for i in 0..400 {
        let (a, b) = (rng.color(), rng.color());
        let t = if i % 2 == 0 { ts[rng.int(ts.len() as i32) as usize] } else { rng.unit() };
        lerp.push(hex(argb::lerp(a, b, t)));
    }
    g.check("lerp", Value::Array(lerp));

    let (mut from_hsv, mut from_hsl) = (Vec::new(), Vec::new());
    for _ in 0..400 {
        let h = rng.int(14401) as f32 / 10.0 - 720.0;
        let s = rng.int(1401) as f32 / 1000.0 - 0.2;
        let v = rng.int(1401) as f32 / 1000.0 - 0.2;
        let a = rng.int(300) - 20;
        from_hsv.push(hex(argb::from_hsv(h, s, v, a)));
        from_hsl.push(hex(argb::from_hsl(h, s, v, a)));
    }
    g.check("from_hsv", Value::Array(from_hsv));
    g.check("from_hsl", Value::Array(from_hsl));
    g.check(
        "hsv_round_trip",
        colors(
            &cs.iter()
                .map(|&c| {
                    let (h, s, v) = argb::to_hsv(c);
                    argb::from_hsv(h, s, v, argb::a(c))
                })
                .collect::<Vec<_>>(),
        ),
    );
    g.check(
        "hsl_round_trip",
        colors(
            &cs.iter()
                .map(|&c| {
                    let (h, s, l) = argb::to_hsl(c);
                    argb::from_hsl(h, s, l, argb::a(c))
                })
                .collect::<Vec<_>>(),
        ),
    );

    let mut make = Vec::new();
    for _ in 0..100 {
        let (a, r, gg, b) = (rng.int(400) - 70, rng.int(400) - 70, rng.int(400) - 70, rng.int(400) - 70);
        make.push(hex(argb::make(a, r, gg, b)));
    }
    g.check("make", Value::Array(make));
    let mut with_alpha = Vec::new();
    for _ in 0..50 {
        let c = rng.color();
        with_alpha.push(hex(argb::with_alpha(c, rng.int(400) - 70)));
    }
    g.check("with_alpha", Value::Array(with_alpha));

    let hexes = [
        "", "   ", "#fff", "fff", "#FFF", "#123456", "123456", " #abcdef ", "#12345678", "1234567", "#12", "#ggg", "#1234567g", "0x123456", "##123456",
        "  12 34 56  ", "#  123456", "#123456  ", "abc", "ABCDEF80",
    ];
    g.check("try_parse_hex", Value::Array(hexes.iter().map(|h| argb::try_parse_hex(h).map_or(Value::Null, hex)).collect()));
    g.finish();
}

// ------------------------------------------------------------------ buffers

#[test]
fn buffers_match_csharp() {
    let mut g = GoldenFile::load("buffer");
    let mut rng = Rng::new(2);
    let b = rng.buffer(13, 9, false);
    g.check("source", buffer(&b));

    let rects = [
        RectI::new(0, 0, 13, 9),
        RectI::new(2, 3, 7, 8),
        RectI::new(-3, -2, 4, 5),
        RectI::new(10, 6, 16, 12),
        RectI::new(20, 20, 25, 23),
        RectI::new(5, 5, 5, 9),
        RectI::new(5, 5, 3, 9),
    ];
    g.check("clip", Value::Array(rects.iter().map(|&r| rect(b.clip(r))).collect()));
    g.check("crop", Value::Array(rects.iter().filter(|r| r.width() > 0 && r.height() > 0).map(|&r| buffer(&b.crop(r))).collect()));

    let offsets = [(0, 0), (-3, -2), (5, 4), (12, 8), (-13, 0), (2, -9)];
    let mut blit = Vec::new();
    for (x, y) in offsets {
        for blend in [false, true] {
            for opacity in [255, 128] {
                let mut dst = Rng::new((100 + x * 7 + y) as u32).buffer(11, 7, false);
                dst.blit(&b, x, y, blend, opacity);
                blit.push(buffer(&dst));
            }
        }
    }
    g.check("blit", Value::Array(blit));

    let sizes = [(26, 18), (5, 4), (13, 9), (1, 1), (40, 3), (7, 30)];
    g.check("scale_nearest", Value::Array(sizes.iter().map(|&(w, h)| buffer(&b.scale_nearest(w, h))).collect()));
    g.check("flip_horizontal", buffer(&b.flip_horizontal()));
    g.check("flip_vertical", buffer(&b.flip_vertical()));
    g.check("rotate", Value::Array((-1..6).map(|t| buffer(&b.rotate90(t))).collect()));

    let mut sparse = PixelBuffer::new(10, 8);
    sparse.set(3, 2, 0xFF00_FF00);
    sparse.set(7, 5, 0x10FF_FFFF);
    sparse.set(4, 6, 0x00FF_FFFF);
    g.check(
        "content_bounds",
        json!([opt_rect(sparse.content_bounds()), opt_rect(PixelBuffer::new(4, 4).content_bounds()), opt_rect(b.content_bounds())]),
    );
    g.check("is_empty", json!([sparse.is_empty(), PixelBuffer::new(3, 3).is_empty()]));

    let mut copy = PixelBuffer::new(13, 9);
    copy.copy_from(&b, RectI::new(-2, 3, 6, 20));
    g.check("copy_from", buffer(&copy));
    g.check("new_clamps", buffer(&PixelBuffer::new(0, -4)));
    g.finish();
}

// ------------------------------------------------------------------ compositor

#[test]
fn compositor_matches_csharp() {
    let mut g = GoldenFile::load("compositor");
    let mut rng = Rng::new(3);
    let mut blend_color = Map::new();
    for mode in BlendMode::ALL {
        let mut results = Vec::new();
        for _ in 0..150 {
            let (b, s) = (rng.color(), rng.color());
            results.push(hex(compositor::blend_color(b, s, mode)));
        }
        blend_color.insert(mode.name().to_owned(), Value::Array(results));
    }
    g.check("blend_color", Value::Object(blend_color));

    let src = rng.buffer(10, 10, false);
    let dst_base = rng.buffer(10, 10, false);
    let mut blend_buffer = Map::new();
    for mode in BlendMode::ALL {
        let mut results = Vec::new();
        for opacity in [255, 100] {
            for area in [RectI::new(0, 0, 10, 10), RectI::new(3, 2, 8, 9)] {
                let mut dst = dst_base.clone();
                compositor::blend_buffer(&mut dst, &src, area, opacity, mode);
                results.push(buffer(&dst));
            }
        }
        blend_buffer.insert(mode.name().to_owned(), Value::Array(results));
    }
    g.check("blend_buffer", Value::Object(blend_buffer));

    let sprite = composite_sprite(&mut rng);
    let mut flat = Vec::new();
    let not_e = |l: &Layer| l.name != "E";
    for frame in 0..3 {
        flat.push(buffer(&compositor::flatten(&sprite, frame, false, None)));
        flat.push(buffer(&compositor::flatten(&sprite, frame, true, None)));
        flat.push(buffer(&compositor::flatten(&sprite, frame, false, Some(&not_e))));
    }
    g.check("flatten", Value::Array(flat));

    let mut target = rng.buffer(16, 12, false);
    compositor::compose(&sprite, 0, &mut target, RectI::new(-2, 3, 9, 30), true, None);
    g.check("compose_area", buffer(&target));
    let mut outside = rng.buffer(16, 12, false);
    compositor::compose(&sprite, 7, &mut outside, RectI::new(4, 4, 8, 8), true, None);
    g.check("compose_missing_frame", buffer(&outside));
    g.finish();
}

/// The twin of `DocumentScenarios.CompositeSprite`.
fn composite_sprite(rng: &mut Rng) -> Sprite {
    let mut sprite = Sprite::new(16, 12);
    let pixel = |sprite: &mut Sprite, rng: &mut Rng, name: &str, blend: BlendMode, opacity: i32| {
        let mut layer = Layer::pixel(LayerId(0), name);
        layer.blend = blend;
        layer.opacity = opacity;
        for _ in 0..3 {
            let image = sprite.add_image(CelImage::new(rng.buffer(16, 12, false)));
            layer.as_pixel_mut().unwrap().cels.push(Some(Cel::new(image)));
        }
        layer
    };
    let mut root = GroupLayer::default();
    let mut a = pixel(&mut sprite, rng, "A", BlendMode::Normal, 255);
    a.as_pixel_mut().unwrap().cels[2] = None;
    root.children.push(a);
    let mut group = Layer::group(LayerId(0), "G");
    group.opacity = 180;
    group.blend = BlendMode::Multiply;
    let mut b = pixel(&mut sprite, rng, "B", BlendMode::Screen, 200);
    b.as_pixel_mut().unwrap().cels[0].as_mut().unwrap().opacity = 150;
    group.as_group_mut().unwrap().children.push(b);
    let mut c = pixel(&mut sprite, rng, "C", BlendMode::Normal, 255);
    c.visible = false;
    group.as_group_mut().unwrap().children.push(c);
    root.children.push(group);
    let mut d = pixel(&mut sprite, rng, "D", BlendMode::Difference, 255);
    d.as_pixel_mut().unwrap().is_reference = true;
    root.children.push(d);
    let mut h = Layer::group(LayerId(0), "H");
    let e = pixel(&mut sprite, rng, "E", BlendMode::Overlay, 255);
    h.as_group_mut().unwrap().children.push(e);
    root.children.push(h);
    sprite.adopt(root, vec![FrameInfo::default(); 3], Vec::new(), Vec::new());
    sprite
}

// ------------------------------------------------------------------ palettes

#[test]
fn palettes_match_csharp() {
    let mut g = GoldenFile::load("palettes");
    let mut rng = Rng::new(4);
    g.check("presets", Value::Array(palettes::presets().iter().map(|p| json!({"name": p.name, "colors": colors(&p.colors)})).collect()));

    let few = [0xFF10_2030u32, 0x8010_2030, 0xFFFF_FFFF, 0x0012_3456, 0xFF00_0000, 0x40FF_0000];
    let mut small = PixelBuffer::new(32, 32);
    for p in small.pixels_mut() {
        *p = few[rng.int(few.len() as i32) as usize];
    }
    g.check("from_image_few", colors(&palettes::from_image(&small, 256)));

    let coarse = rng.buffer(48, 48, true);
    let fine = rng.buffer(64, 64, false);
    let mut reduced = Map::new();
    for max in [255, 32, 16, 7, 2, 1] {
        reduced.insert(format!("coarse_{max}"), colors(&palettes::from_image(&coarse, max)));
        reduced.insert(format!("fine_{max}"), colors(&palettes::from_image(&fine, max)));
    }
    reduced.insert("both_12".to_owned(), colors(&palettes::from_images([&coarse, &fine], 12)));
    g.check("from_image_reduced", Value::Object(reduced));

    let db32 = &palettes::presets()[0].colors;
    let mut nearest = Vec::new();
    for _ in 0..300 {
        nearest.push(Value::from(palettes::nearest(db32, rng.color())));
    }
    g.check("nearest", Value::Array(nearest));
    g.check("nearest_empty", Value::from(palettes::nearest(&[], 0xFF12_3456)));

    let image = rng.buffer(24, 24, false);
    let checker: Vec<bool> = (0..24 * 24).map(|i| (i / 24 + i % 24) % 3 != 0).collect();
    let pico = &palettes::presets().iter().find(|p| p.name == "PICO-8").unwrap().colors;
    let mut remap = Map::new();
    for (dither, name) in [(RemapDither::None, "None"), (RemapDither::Ordered, "Ordered"), (RemapDither::FloydSteinberg, "FloydSteinberg")] {
        for (binary, b) in [(false, "False"), (true, "True")] {
            remap.insert(format!("{name}_{b}"), buffer(&palettes::remap(&image, pico, dither, binary, None)));
            remap.insert(format!("{name}_{b}_mask"), buffer(&palettes::remap(&image, pico, dither, binary, Some(&checker))));
        }
    }
    remap.insert("empty_palette".to_owned(), buffer(&palettes::remap(&image, &[], RemapDither::FloydSteinberg, true, None)));
    g.check("remap", Value::Object(remap));

    let mut mixed = vec![0xFF80_8080u32, 0xFF7F_7F80, 0xFFFF_FFFF, 0xFF00_0000];
    for i in 0..60 {
        mixed.push(if i % 4 == 0 { rng.coarse_color() } else { rng.color() | 0xFF00_0000 });
    }
    let mut sorted = Map::new();
    for (by, name) in [(SortBy::Hue, "hue"), (SortBy::Saturation, "saturation"), (SortBy::Reverse, "reverse"), (SortBy::Luma, "luma")] {
        sorted.insert(name.to_owned(), colors(&palettes::sort(&mixed, by)));
        sorted.insert(format!("{name}_endesga"), colors(&palettes::sort(&palettes::presets()[2].colors, by)));
    }
    g.check("sort", Value::Object(sorted));

    let ends = [
        (0xFFFF_0000u32, 0xFF00_00FFu32),
        (0xFF00_0000, 0xFFFF_FFFF),
        (0xFF80_8080, 0xFF00_FF00),
        (0xFF00_FF00, 0xFF80_8080),
        (0xFFFF_00FF, 0xFFFF_FF00),
        (0x8012_3456, 0xFF65_4321),
    ];
    let mut ramps = Vec::new();
    for (from, to) in ends {
        for steps in [0, 1, 2, 5, 9] {
            ramps.push(colors(&palettes::ramp(from, to, steps)));
        }
    }
    g.check("ramp", Value::Array(ramps));
    g.finish();
}

// ------------------------------------------------------------------ selections

#[test]
fn selections_match_csharp() {
    let mut g = GoldenFile::load("selection");
    let mut rng = Rng::new(5);
    const W: i32 = 20;
    const H: i32 = 14;
    let mut blob = vec![false; (W * H) as usize];
    for y in 0..H {
        for x in 0..W {
            blob[(y * W + x) as usize] = (x - 9) * (x - 9) + (y - 6) * (y - 6) * 2 < 40 || rng.int(9) == 0;
        }
    }
    let a = SelectionMask::new(W, H, blob);
    let rect_mask = SelectionMask::from_rect(W, H, RectI::new(4, 3, 15, 11));
    let edge = SelectionMask::from_rect(W, H, RectI::new(-5, -5, 3, 30));
    let none = SelectionMask::new(W, H, vec![false; (W * H) as usize]);
    g.check("blob", mask(Some(&a)));
    g.check("rect", mask(Some(&rect_mask)));
    g.check("edge", mask(Some(&edge)));
    g.check("all", mask(Some(&SelectionMask::all(W, H))));

    let mut combine = Map::new();
    for (mode, name) in [
        (SelectionMode::Replace, "Replace"),
        (SelectionMode::Add, "Add"),
        (SelectionMode::Subtract, "Subtract"),
        (SelectionMode::Intersect, "Intersect"),
    ] {
        combine.insert(format!("{name}_null"), mask(SelectionMask::combine(None, &rect_mask, mode).as_ref()));
        combine.insert(format!("{name}_blob"), mask(SelectionMask::combine(Some(&a), &rect_mask, mode).as_ref()));
        combine.insert(format!("{name}_none"), mask(SelectionMask::combine(Some(&a), &none, mode).as_ref()));
        combine.insert(format!("{name}_null_none"), mask(SelectionMask::combine(None, &none, mode).as_ref()));
    }
    g.check("combine", Value::Object(combine));
    g.check("invert", json!([mask(a.invert().as_ref()), mask(SelectionMask::all(W, H).invert().as_ref())]));
    g.check("offset", json!([mask(a.offset(3, -2).as_ref()), mask(a.offset(-7, 5).as_ref()), mask(a.offset(40, 0).as_ref())]));
    let mut grow = Vec::new();
    for amount in [1, 2, -1, -2, -10, 0] {
        for diagonal in [false, true] {
            grow.push(mask(a.grow(amount, diagonal).as_ref()));
        }
    }
    g.check("grow", Value::Array(grow));
    let (a_arc, rect_arc) = (Arc::new(a.clone()), Arc::new(rect_mask.clone()));
    let unchanged = rect_arc.border(20).unwrap();
    g.check("border", json!([mask(a_arc.border(1).as_deref()), mask(a_arc.border(2).as_deref()), mask(Some(&unchanged))]));
    g.check("border_unchanged_is_same", json!([Arc::ptr_eq(&unchanged, &rect_arc)]));
    g.check(
        "resized",
        json!([mask(a.resized(30, 10, 4, -2).as_ref()), mask(a.resized(8, 8, -5, -3).as_ref()), mask(a.resized(5, 5, 50, 50).as_ref())]),
    );
    g.check(
        "outline",
        Value::Array([&a, &rect_mask, &edge].iter().map(|m| Value::Array(m.outline().iter().map(|s| json!([s.0, s.1, s.2, s.3])).collect())).collect()),
    );
    g.check("get", Value::Array([(-1, 0), (0, -1), (9, 6), (19, 13), (20, 0), (0, 14)].iter().map(|&(x, y)| Value::Bool(a.get(x, y))).collect()));
    g.finish();
}

// ------------------------------------------------------------------ sprite and history

/// The twin of `DocumentScenarios.Dump`.
fn dump(sprite: &Sprite) -> Value {
    let mut numbers: HashMap<CelImageId, usize> = HashMap::new();
    let mut images = Vec::new();
    let mut layers = Vec::new();
    for layer in sprite.all_layers() {
        let mut item = json!({
            "id": layer.id.0,
            "name": layer.name,
            "parent": sprite.parent_of(layer.id).map_or(-1, |p| p.0),
            "depth": sprite.depth(layer.id),
            "visible": layer.visible,
            "locked": layer.locked,
            "opacity": layer.opacity,
            "blend": layer.blend.name(),
            "effectively_visible": sprite.is_effectively_visible(layer.id),
            "effectively_locked": sprite.is_effectively_locked(layer.id),
        });
        match &layer.kind {
            LayerKind::Group(group) => item["collapsed"] = json!(group.collapsed),
            LayerKind::Pixel(pixels) => {
                item["reference"] = json!(pixels.is_reference);
                let mut cels = Vec::new();
                for cel in &pixels.cels {
                    let Some(cel) = cel else {
                        cels.push(Value::Null);
                        continue;
                    };
                    let next = numbers.len();
                    let number = *numbers.entry(cel.image).or_insert_with(|| {
                        images.push(buffer(&sprite.image(cel.image).unwrap().buffer));
                        next
                    });
                    cels.push(json!([number, cel.opacity]));
                }
                item["cels"] = Value::Array(cels);
                item["linked"] = Value::Array((0..pixels.cels.len() as i32).map(|f| Value::Bool(sprite.is_linked(layer.id, f))).collect());
            }
        }
        layers.push(item);
    }
    let h = sprite.history();
    json!({
        "w": sprite.width(),
        "h": sprite.height(),
        "active_layer": sprite.active_layer().map_or(-1, |l| l.0),
        "active_pixel_layer": sprite.active_pixel_layer().map_or(-1, |l| l.0),
        "active_frame": sprite.active_frame(),
        "range": [sprite.range_from(), sprite.range_to()],
        "frames": ints(sprite.frames.iter().map(|f| f.duration)),
        "palette": colors(&sprite.palette),
        "selection": mask(sprite.selection.as_deref()),
        "layers": layers,
        "rows": ints(sprite.root().rows(false).iter().map(|l| l.id.0)),
        "rows_all": ints(sprite.root().rows(true).iter().map(|l| l.id.0)),
        "images": images,
        "flat": Value::Array((0..sprite.frame_count()).map(|f| buffer(&compositor::flatten(sprite, f, false, None))).collect()),
        "history": {
            "index": h.index(),
            "count": h.count(),
            "names": h.names().collect::<Vec<_>>(),
            "can_undo": h.can_undo(),
            "can_redo": h.can_redo(),
            "undo_name": h.undo_name(),
            "redo_name": h.redo_name(),
            "modified": h.is_modified(),
        },
        "tags": Value::Array(sprite.tags.iter().map(|t| json!({
            "name": t.name, "from": t.from, "to": t.to, "color": hex(t.color), "direction": t.direction.name(), "repeat": t.repeat,
        })).collect()),
        "slices": Value::Array(sprite.slices.iter().map(|s| json!({
            "name": s.name, "bounds": rect(s.bounds), "color": hex(s.color), "center": opt_rect(s.center),
            "pivot": s.pivot.map_or(Value::Null, |p| json!([p.x, p.y])),
        })).collect()),
        "dirty": sprite.is_dirty(),
        "display_name": sprite.display_name(),
    })
}

fn paint(sprite: &mut Sprite, layer: LayerId, frame: i32, rng: &mut Rng, count: i32) {
    let (w, h) = (sprite.width(), sprite.height());
    let target = sprite.get_writable(layer, frame);
    for _ in 0..count {
        let x = rng.int(w);
        let y = rng.int(h);
        let c = rng.color() | 0xFF00_0000;
        target.set(x, y, c);
    }
}

fn add_new_pixel_layer(sprite: &mut Sprite, name: &str, above: Option<LayerId>) -> LayerId {
    let layer = sprite.create_pixel_layer(name);
    let id = layer.id;
    sprite.add_layer(layer, above);
    id
}

fn frame_state(sprite: &Sprite) -> Value {
    json!([sprite.active_frame(), sprite.range_from(), sprite.range_to()])
}

#[test]
fn sprite_and_history_match_csharp() {
    let mut g = GoldenFile::load("sprite");
    let mut rng = Rng::new(6);

    let mut sprite = Sprite::create(8, 6, "Untitled 1", "Layer 1", 0xFF11_2233);
    sprite.palette = palettes::presets()[6].colors.clone();
    sprite.init_history("New");
    g.check("created", dump(&sprite));

    let layer1 = sprite.active_layer().unwrap();
    let layer2 = add_new_pixel_layer(&mut sprite, "Layer 2", None);
    let group_layer = sprite.create_group("Group 1");
    let group = group_layer.id;
    sprite.add_layer(group_layer, Some(layer1));
    let l3 = sprite.create_pixel_layer("Layer 3");
    let layer3 = l3.id;
    sprite.insert_layer(l3, group, 0);
    let layer4 = add_new_pixel_layer(&mut sprite, "Layer 4", Some(layer3));
    let inner_layer = sprite.create_group("Inner");
    let inner = inner_layer.id;
    sprite.insert_layer(inner_layer, group, 99);
    let layer5 = add_new_pixel_layer(&mut sprite, "Layer 5", Some(inner));
    let stray = sprite.create_pixel_layer("Stray");
    let not_in_sprite = sprite.create_pixel_layer("Not in the sprite").id;
    sprite.add_layer(stray, Some(not_in_sprite));
    sprite.set_active_layer(Some(layer3));
    sprite.push_history("New Layers");
    g.check("layers", dump(&sprite));

    paint(&mut sprite, layer3, 0, &mut rng, 12);
    sprite.push_history("Pencil");
    paint(&mut sprite, layer2, 0, &mut rng, 5);
    sprite.push_history("Brush");
    let pasted = rng.buffer(8, 6, false);
    sprite.set_buffer(layer4, 0, Some(pasted));
    sprite.push_history("Paste");
    sprite.set_buffer(layer1, 0, None);
    sprite.push_history("Clear");
    g.check("edits", dump(&sprite));

    sprite.find_layer_mut(group).unwrap().visible = false;
    sprite.find_layer_mut(inner).unwrap().locked = true;
    sprite.find_layer_mut(layer4).unwrap().opacity = 90;
    sprite.find_layer_mut(layer4).unwrap().blend = BlendMode::Lighten;
    sprite.find_layer_mut(group).unwrap().as_group_mut().unwrap().collapsed = true;
    g.check("properties", dump(&sprite));
    sprite.find_layer_mut(group).unwrap().visible = true;
    sprite.find_layer_mut(inner).unwrap().locked = false;
    sprite.find_layer_mut(group).unwrap().as_group_mut().unwrap().collapsed = false;
    sprite.push_history("Properties");

    sprite.undo();
    g.check("undo_1", dump(&sprite));
    sprite.undo();
    sprite.undo();
    g.check("undo_3", dump(&sprite));
    sprite.redo();
    g.check("redo", dump(&sprite));
    let index = sprite.history().index();
    g.check("jump_out_of_range", json!([sprite.jump_to(-1), sprite.jump_to(99), sprite.jump_to(index)]));
    sprite.jump_to(0);
    g.check("jump_0", dump(&sprite));
    sprite.jump_to(5);
    sprite.undo();
    sprite.undo();
    let active = sprite.active_pixel_layer().unwrap_or_else(|| sprite.pixel_layer_ids()[0]);
    paint(&mut sprite, active, 0, &mut rng, 4);
    sprite.push_history("Pencil 2");
    g.check("push_after_undo", dump(&sprite));

    paint(&mut sprite, active, 0, &mut rng, 9);
    g.check("before_revert", dump(&sprite));
    sprite.revert();
    g.check("reverted", dump(&sprite));

    sprite.history_mut().mark_saved();
    g.check("saved", json!([sprite.is_dirty(), sprite.history().is_modified()]));
    sprite.undo();
    g.check("saved_then_undo", json!([sprite.is_dirty()]));
    sprite.redo();
    g.check("saved_then_redo", json!([sprite.is_dirty()]));
    sprite.history_mut().mark_modified();
    g.check("mark_modified", json!([sprite.is_dirty()]));

    sprite.set_active_layer(sprite.find_layer(layer5).map(|l| l.id));
    let group_now = sprite.all_layers().iter().find(|l| l.name == "Group 1").unwrap().id;
    sprite.remove_layer(group_now);
    sprite.push_history("Delete Layer");
    g.check("removed_group", dump(&sprite));
    let top = sprite.root().children.last().unwrap().id;
    sprite.set_active_layer(Some(top));
    sprite.remove_layer(top);
    g.check("removed_active", dump(&sprite));
    let never = sprite.create_pixel_layer("Never added").id;
    sprite.remove_layer(never);
    g.check("removed_unknown", dump(&sprite));

    let mut capped = Sprite::create(8, 6, "Capped", "Layer 1", 0);
    capped.init_history("New");
    capped.history_mut().set_max_states(3);
    let capped_layer = capped.active_layer().unwrap();
    for i in 0..5 {
        paint(&mut capped, capped_layer, 0, &mut rng, 3);
        capped.push_history(&format!("Step {i}"));
    }
    g.check("max_states", dump(&capped));
    capped.history_mut().set_max_states(1);
    paint(&mut capped, capped_layer, 0, &mut rng, 3);
    capped.push_history("Step 5");
    g.check("max_states_floor", dump(&capped));

    let mut budget = Sprite::create(8, 6, "Budget", "Layer 1", 0);
    budget.init_history("New");
    budget.history_mut().set_memory_budget(8 * 6 * 4 * 4 + 10);
    let budget_layer = budget.active_layer().unwrap();
    let second = add_new_pixel_layer(&mut budget, "Layer 2", None);
    for i in 0..6 {
        paint(&mut budget, if i % 2 == 0 { budget_layer } else { second }, 0, &mut rng, 2);
        budget.push_history(&format!("Step {i}"));
    }
    g.check("memory_budget", dump(&budget));

    let mut linked = Sprite::new(6, 5);
    linked.title = "Linked".to_owned();
    linked.file_path = Some(PathBuf::from("folder").join("walk.sxpixel"));
    let shared = linked.add_image(CelImage::new(rng.buffer(6, 5, false)));
    let mut walk_layer = Layer::pixel(LayerId(0), "Walk");
    let third = linked.add_image(CelImage::new(rng.buffer(6, 5, false)));
    let sixth = linked.add_image(CelImage::new(rng.buffer(6, 5, false)));
    walk_layer.as_pixel_mut().unwrap().cels = vec![
        Some(Cel::new(shared)),
        Some(Cel { image: shared, opacity: 128 }),
        Some(Cel::new(third)),
        Some(Cel::new(shared)),
        None,
        Some(Cel::new(sixth)),
    ];
    let mut short_layer = Layer::pixel(LayerId(0), "Short");
    let short_image = linked.add_image(CelImage::new(rng.buffer(6, 5, false)));
    short_layer.as_pixel_mut().unwrap().is_reference = true;
    short_layer.as_pixel_mut().unwrap().cels = vec![Some(Cel::new(short_image))];
    let root = GroupLayer { children: vec![walk_layer, short_layer], collapsed: false };
    linked.adopt(
        root,
        vec![FrameInfo { duration: 80 }, FrameInfo::default(), FrameInfo { duration: 250 }, FrameInfo { duration: 1 }],
        vec![Tag { name: "Run".to_owned(), from: 1, to: 2, ..Tag::default() }],
        vec![
            Slice {
                name: "Head".to_owned(),
                bounds: RectI::new(1, 0, 5, 3),
                color: 0xFF12_3456,
                center: Some(RectI::from_xywh(1, 1, 2, 1)),
                pivot: Some(PointI::new(2, 2)),
            },
            Slice { name: "Feet".to_owned(), bounds: RectI::new(0, 3, 6, 5), ..Slice::default() },
        ],
    );
    let walk = linked.root().children[0].id;
    linked.init_history("Open");
    g.check("linked", dump(&linked));
    paint(&mut linked, walk, 3, &mut rng, 6);
    linked.push_history("Pencil");
    g.check("linked_painted", dump(&linked));
    paint(&mut linked, walk, 1, &mut rng, 6);
    g.check("linked_painted_again", dump(&linked));
    linked.undo();
    g.check("linked_undo", dump(&linked));

    let original = linked.find_layer(walk).unwrap().clone();
    let mut copy = linked.clone_layer(original);
    linked.assign_new_ids(&mut copy);
    copy.name = "Walk copy".to_owned();
    let copy_id = copy.id;
    linked.add_layer(copy, Some(walk));
    linked.set_active_layer(Some(copy_id));
    paint(&mut linked, copy_id, 0, &mut rng, 5);
    g.check("cloned_layer", dump(&linked));

    linked.set_active_frame(2, false);
    linked.set_active_frame(0, true);
    g.check("range_extend_left", frame_state(&linked));
    linked.set_active_frame(3, true);
    g.check("range_extend_right", frame_state(&linked));
    linked.set_active_frame(-5, false);
    g.check("range_clamped", frame_state(&linked));
    linked.set_range(5, 1, 0);
    g.check("set_range", frame_state(&linked));
    linked.set_range(2, 2, 3);
    g.check("set_range_active_outside", frame_state(&linked));

    linked.push_history("Copy");
    let state = linked.history().current_state().unwrap().clone();
    let mut recovered = Sprite::new(state.width, state.height);
    recovered.title = linked.title.clone();
    recovered.restore(&state);
    g.check("recovered", dump(&recovered));

    linked.selection = Some(Arc::new(SelectionMask::from_rect(6, 5, RectI::new(1, 1, 4, 3))));
    let map = |s: Option<&SelectionMask>| s.and_then(|m| m.resized(5, 6, 1, 0));
    linked.replace_content(5, 6, |b| b.rotate90(1), Some(&map));
    g.check("replace_content", dump(&linked));
    linked.replace_content(5, 6, |b| b.flip_horizontal(), None);
    g.check("replace_content_clears_selection", dump(&linked));

    let mut moved = Sprite::create(4, 3, "Moved", "L1", 0xFF10_2030);
    let l1 = moved.active_layer().unwrap();
    let l2 = add_new_pixel_layer(&mut moved, "L2", None);
    let g1_layer = moved.create_group("G1");
    let g1 = g1_layer.id;
    moved.add_layer(g1_layer, None);
    let l3_layer = moved.create_pixel_layer("L3");
    let l3 = l3_layer.id;
    moved.insert_layer(l3_layer, g1, 0);
    paint(&mut moved, l3, 0, &mut rng, 4);
    moved.init_history("New");
    moved.set_active_layer(Some(l2));
    // The index counts the group's children without the moved layer, as C# reads it after RemoveLayer.
    let after_l3 = moved.find_layer(g1).unwrap().as_group().unwrap().children.iter().position(|c| c.id == l3).unwrap() as i32 + 1;
    assert!(moved.move_layer(l1, g1, after_l3));
    moved.set_active_layer(Some(l1));
    moved.push_history("Reorder Layer");
    g.check("move_into_group", dump(&moved));
    let g2_layer = moved.create_group("G2");
    let g2 = g2_layer.id;
    moved.add_layer(g2_layer, Some(l2));
    assert!(moved.move_layer(l2, g2, 0));
    moved.set_active_layer(Some(l2));
    moved.push_history("New Group");
    g.check("move_into_new_group", dump(&moved));
    assert!(moved.move_layer(g1, LayerId::ROOT, 0));
    moved.set_active_layer(Some(g1));
    moved.push_history("Reorder Layer");
    g.check("move_group_to_bottom", dump(&moved));
    moved.undo();
    g.check("move_undo", dump(&moved));

    let from_buffer = Sprite::from_buffer(rng.buffer(7, 3, false), "Pasted", "Background");
    g.check("from_buffer", dump(&from_buffer));
    let huge = Sprite::new(9000, -3);
    g.check("new_clamps", json!([huge.width(), huge.height(), huge.frames.len()]));
    g.finish();
}
