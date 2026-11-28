//! PE-04 part 4 against the C# core: the twins of `scripts/pixel-editor-parity/OpsScenarios.cs` (whole-sprite
//! operations, tilemaps and the built-in pixel font), compared exactly with
//! `tests/golden/{sprite_ops,tilemap,pixel_font}.json`.

mod common;

use std::sync::Arc;

use common::{GoldenFile, Rng, buffer, dump, ints, opt_rect};
use serde_json::{Map, Value, json};
use sharex_pixel_editor::effects::{self, ResizeMethod};
use sharex_pixel_editor::sprite_ops::{self, CelScope};
use sharex_pixel_editor::{
    BlendMode, Cel, CelImage, FrameInfo, GroupLayer, Layer, LayerId, PixelBuffer, PointI, RectI, SelectionMask, Slice, Sprite, Tag, Tileset, pixel_font,
    tilemap,
};

/// The twin of `OpsScenarios.OpsSprite`.
fn ops_sprite(rng: &mut Rng) -> Sprite {
    let mut sprite = Sprite::new(8, 6);
    sprite.title = "Ops".to_owned();
    let image = |sprite: &mut Sprite, rng: &mut Rng| sprite.add_image(CelImage::new(rng.buffer(8, 6, false)));
    let mut back = Layer::pixel(LayerId(0), "Back");
    let shared = image(&mut sprite, rng);
    let first = image(&mut sprite, rng);
    back.as_pixel_mut().unwrap().cels = vec![Some(Cel::new(first)), Some(Cel::new(shared)), Some(Cel { image: shared, opacity: 170 })];
    let mut group = Layer::group(LayerId(0), "Group");
    group.opacity = 200;
    group.blend = BlendMode::Multiply;
    let mut inner = Layer::pixel(LayerId(0), "Inner");
    inner.blend = BlendMode::Screen;
    inner.opacity = 180;
    for f in 0..3 {
        let id = image(&mut sprite, rng);
        inner.as_pixel_mut().unwrap().cels.push(Some(Cel { image: id, opacity: if f == 0 { 120 } else { 255 } }));
    }
    let mut hidden = Layer::pixel(LayerId(0), "Hidden");
    hidden.visible = false;
    for _ in 0..3 {
        let id = image(&mut sprite, rng);
        hidden.as_pixel_mut().unwrap().cels.push(Some(Cel::new(id)));
    }
    group.as_group_mut().unwrap().children = vec![inner, hidden];
    let mut top = Layer::pixel(LayerId(0), "Top");
    let t0 = image(&mut sprite, rng);
    let t1 = image(&mut sprite, rng);
    top.as_pixel_mut().unwrap().cels = vec![Some(Cel::new(t0)), Some(Cel { image: t1, opacity: 90 }), None];
    let mut reference = Layer::pixel(LayerId(0), "Ref");
    reference.as_pixel_mut().unwrap().is_reference = true;
    for _ in 0..3 {
        let id = image(&mut sprite, rng);
        reference.as_pixel_mut().unwrap().cels.push(Some(Cel::new(id)));
    }
    let slices = vec![
        Slice {
            name: "Body".to_owned(),
            bounds: RectI::new(1, 1, 6, 5),
            center: Some(RectI::from_xywh(1, 1, 2, 2)),
            pivot: Some(PointI::new(2, 3)),
            ..Slice::default()
        },
        Slice { name: "Corner".to_owned(), bounds: RectI::new(6, 4, 8, 6), ..Slice::default() },
    ];
    sprite.adopt(
        GroupLayer { children: vec![back, group, top, reference], collapsed: false },
        vec![FrameInfo::default(), FrameInfo { duration: 150 }, FrameInfo { duration: 50 }],
        vec![Tag { name: "All".to_owned(), from: 0, to: 2, ..Tag::default() }],
        slices,
    );
    sprite.selection = Some(Arc::new(SelectionMask::from_rect(8, 6, RectI::new(2, 1, 7, 5))));
    sprite.init_history("Open");
    sprite
}

fn find(sprite: &Sprite, name: &str) -> LayerId {
    sprite.all_layers().iter().find(|l| l.name == name).unwrap().id
}

fn cels(sprite: &Sprite, scope: CelScope) -> Value {
    Value::Array(sprite_ops::cels(sprite, scope).iter().map(|(l, f)| Value::String(format!("{}:{f}", l.0))).collect())
}

/// The twin of `OpsScenarios.Dump`.
fn ops_dump(sprite: &Sprite) -> Value {
    let mut value = dump(sprite);
    value["total_duration"] = json!(sprite.total_duration());
    value["tag_at"] = Value::Array((-1..sprite.frame_count() + 1).map(|f| sprite.tag_at(f).map_or(Value::Null, |t| json!(t.name))).collect());
    let mut tilesets = Vec::new();
    for id in sprite.pixel_layer_ids() {
        let layer = sprite.pixel_layer(id).unwrap();
        let Some(set) = &layer.tileset else { continue };
        let images: Vec<Option<&CelImage>> = layer.cels.iter().map(|c| c.and_then(|c| sprite.image(c.image))).collect();
        tilesets.push(json!({
            "layer": id.0,
            "tile_width": set.tile_width,
            "tile_height": set.tile_height,
            "tiles": Value::Array(set.tiles.iter().map(|t| buffer(t)).collect()),
            "maps": Value::Array(images.iter().map(|i| i.and_then(|i| i.map.as_ref()).map_or(Value::Null, |m| ints(m.iter().copied()))).collect()),
            "rendered": Value::Array(images.iter().map(|i| i.map_or(Value::Null, |i| json!(i.rendered.as_ref().is_some_and(|r| Arc::ptr_eq(r, &i.buffer))))).collect()),
        }));
    }
    value["tilesets"] = Value::Array(tilesets);
    value
}

fn paint(sprite: &mut Sprite, layer: LayerId, frame: i32, rng: &mut Rng, count: i32) {
    common::paint(sprite, layer, frame, rng, count);
}

fn id_or(id: Option<LayerId>) -> i32 {
    id.map_or(-1, |l| l.0)
}

#[test]
fn sprite_ops_match_csharp() {
    let mut g = GoldenFile::load("sprite_ops");
    let mut rng = Rng::new(11);

    let mut s = ops_sprite(&mut rng);
    g.check("start", ops_dump(&s));
    let mut scopes = Map::new();
    for (scope, name) in [(CelScope::Cel, "Cel"), (CelScope::SelectedFrames, "SelectedFrames"), (CelScope::Layer, "Layer"), (CelScope::Sprite, "Sprite")] {
        s.set_active_layer(Some(find(&s, "Inner")));
        s.set_range(1, 2, 2);
        scopes.insert(format!("{name}_inner"), cels(&s, scope));
        s.set_active_layer(Some(find(&s, "Group")));
        scopes.insert(format!("{name}_group"), cels(&s, scope));
    }
    g.check("cels", Value::Object(scopes));

    let mut a = ops_sprite(&mut rng);
    a.set_active_layer(Some(find(&a, "Back")));
    a.set_range(0, 2, 1);
    let changed = sprite_ops::apply(&mut a, CelScope::SelectedFrames, |b, mask| effects::map(b, mask, effects::invert));
    g.check("apply_selected_frames", json!({"changed": changed, "sprite": ops_dump(&a)}));
    let group = find(&a, "Group");
    a.find_layer_mut(group).unwrap().locked = true;
    let changed = sprite_ops::apply(&mut a, CelScope::Sprite, |b, _| effects::map(b, None, effects::grayscale));
    g.check("apply_sprite_locked_group", json!({"changed": changed, "sprite": ops_dump(&a)}));
    let changed = sprite_ops::apply(&mut a, CelScope::Layer, |b, _| b.clone());
    g.check("apply_no_change", json!([changed]));
    a.set_active_layer(Some(group));
    g.check("apply_group_active", json!([sprite_ops::apply(&mut a, CelScope::Cel, |b, _| PixelBuffer::new(b.width(), b.height()))]));

    let mut r = ops_sprite(&mut rng);
    sprite_ops::resize(&mut r, 16, 9, ResizeMethod::Nearest);
    g.check("resize_nearest", ops_dump(&r));
    sprite_ops::resize(&mut r, 5, 4, ResizeMethod::PixelArtScale);
    g.check("resize_down", ops_dump(&r));
    let mut c = ops_sprite(&mut rng);
    sprite_ops::resize_canvas(&mut c, 11, 4, 2, -1);
    g.check("resize_canvas", ops_dump(&c));
    sprite_ops::crop(&mut c, RectI::new(1, 0, 7, 3));
    g.check("crop", ops_dump(&c));
    let e = ops_sprite(&mut rng);
    g.check("content_bounds", json!([opt_rect(sprite_ops::content_bounds(&e)), opt_rect(sprite_ops::content_bounds(&Sprite::new(4, 4)))]));
    let mut sparse = Sprite::create(9, 7, "Sparse", "L", 0);
    let l = sparse.active_layer().unwrap();
    sparse.get_writable(l, 0).set(2, 3, 0xFF00_FF00);
    sparse.insert_frame(1, Some(0), true);
    let second = sparse.create_pixel_layer("L2");
    let second_id = second.id;
    sparse.add_layer(second, None);
    sparse.get_writable(second_id, 1).set(7, 1, 0x10FF_FFFF);
    g.check("content_bounds_sparse", opt_rect(sprite_ops::content_bounds(&sparse)));

    let mut f = ops_sprite(&mut rng);
    sprite_ops::flip(&mut f, true);
    g.check("flip_horizontal", ops_dump(&f));
    sprite_ops::flip(&mut f, false);
    g.check("flip_vertical", ops_dump(&f));
    let mut t = ops_sprite(&mut rng);
    sprite_ops::rotate(&mut t, 1);
    g.check("rotate_1", ops_dump(&t));
    sprite_ops::rotate(&mut t, -1);
    g.check("rotate_minus_1", ops_dump(&t));
    sprite_ops::rotate(&mut t, 2);
    g.check("rotate_2", ops_dump(&t));

    let mut m = ops_sprite(&mut rng);
    let top = find(&m, "Top");
    g.check("merge_down_onto_group_fails", json!([id_or(sprite_ops::merge_down(&mut m, top))]));
    let group = find(&m, "Group");
    m.remove_layer(group);
    let merged = sprite_ops::merge_down(&mut m, top);
    g.check("merge_down", json!({"merged": id_or(merged), "sprite": ops_dump(&m)}));
    let back = find(&m, "Back");
    g.check("merge_down_bottom_fails", json!([id_or(sprite_ops::merge_down(&mut m, back))]));
    let mut mg = ops_sprite(&mut rng);
    let upper = mg.create_group("Upper");
    let upper_id = upper.id;
    mg.insert_layer(upper, LayerId::ROOT, 1);
    let child = mg.create_pixel_layer("Upper child");
    let child_id = child.id;
    mg.insert_layer(child, upper_id, 0);
    paint(&mut mg, child_id, 0, &mut rng, 6);
    paint(&mut mg, child_id, 2, &mut rng, 6);
    mg.find_layer_mut(upper_id).unwrap().opacity = 150;
    mg.find_layer_mut(upper_id).unwrap().blend = BlendMode::Difference;
    let merged = sprite_ops::merge_down(&mut mg, upper_id);
    g.check("merge_down_group", json!({"merged": id_or(merged), "sprite": ops_dump(&mg)}));
    let mut hidden_top = ops_sprite(&mut rng);
    let reference = find(&hidden_top, "Ref");
    hidden_top.find_layer_mut(reference).unwrap().visible = false;
    let merged = sprite_ops::merge_down(&mut hidden_top, reference);
    g.check("merge_down_hidden_reference", json!({"merged": id_or(merged), "sprite": ops_dump(&hidden_top)}));

    let mut nested = ops_sprite(&mut rng);
    let hidden = find(&nested, "Hidden");
    let merged = sprite_ops::merge_down(&mut nested, hidden);
    g.check("merge_down_in_group", json!({"merged": id_or(merged), "sprite": ops_dump(&nested)}));
    let inner = find(&nested, "Inner");
    let inner_copy = sprite_ops::duplicate(&mut nested, inner, "Inner copy");
    g.check("duplicate_in_group", json!({"copy": id_or(inner_copy), "sprite": ops_dump(&nested)}));
    let mut empty_frame = ops_sprite(&mut rng);
    let group = find(&empty_frame, "Group");
    empty_frame.remove_layer(group);
    let back = find(&empty_frame, "Back");
    empty_frame.set_buffer(back, 2, None);
    let top = find(&empty_frame, "Top");
    let merged = sprite_ops::merge_down(&mut empty_frame, top);
    g.check("merge_down_empty_frame", json!({"merged": id_or(merged), "sprite": ops_dump(&empty_frame)}));

    let mut fg = ops_sprite(&mut rng);
    let group = find(&fg, "Group");
    fg.find_layer_mut(group).unwrap().visible = false;
    let flat = sprite_ops::flatten_group(&mut fg, group);
    g.check("flatten_group", json!({"flat": id_or(flat), "sprite": ops_dump(&fg)}));
    let mut fl = ops_sprite(&mut rng);
    sprite_ops::flatten(&mut fl, "Flattened");
    g.check("flatten", ops_dump(&fl));
    let mut d = ops_sprite(&mut rng);
    let back = find(&d, "Back");
    let copy = sprite_ops::duplicate(&mut d, back, "Back copy").unwrap();
    paint(&mut d, copy, 1, &mut rng, 4);
    g.check("duplicate", ops_dump(&d));
    let group = find(&d, "Group");
    let group_copy = sprite_ops::duplicate(&mut d, group, "Group copy");
    g.check("duplicate_group", json!({"copy": id_or(group_copy), "sprite": ops_dump(&d)}));
    d.push_history("Duplicate");
    d.undo();
    g.check("duplicate_undo", ops_dump(&d));
    g.finish();
}

#[test]
fn tilemaps_match_csharp() {
    let mut g = GoldenFile::load("tilemap");
    let mut rng = Rng::new(12);

    let mut set = Tileset::new(3, 2);
    let a = rng.buffer(3, 2, false);
    let b = rng.buffer(3, 2, false);
    let index = |i: Option<usize>| i.map_or(-1, |i| i as i64);
    let find_empty = index(set.find(&PixelBuffer::new(3, 2)));
    let find_a = index(set.find(&a));
    let add_a = set.add_or_find(a.clone()) as i64;
    let add_b = set.add_or_find(b.clone()) as i64;
    let add_a_again = set.add_or_find(a.clone()) as i64;
    let find_b = index(set.find(&b));
    let add_empty = set.add_or_find(PixelBuffer::new(3, 2)) as i64;
    g.check("find", json!([find_empty, find_a, add_a, add_b, add_a_again, find_b, add_empty]));
    g.check("tileset_clamps", json!([Tileset::new(0, 900).tile_width, Tileset::new(0, 900).tile_height]));

    let mut s = Sprite::new(10, 7);
    s.title = "Tiles".to_owned();
    let mut pattern = PixelBuffer::new(10, 7);
    let colors = [0xFF20_4060u32, 0xFF60_A020, 0x0000_0000, 0xFFE0_E0E0];
    for y in 0..7 {
        for x in 0..10 {
            pattern.set(x, y, colors[(((x / 4) * 3 + (y / 3) + (x % 2)) % colors.len() as i32) as usize]);
        }
    }
    let first = s.add_image(CelImage::new(pattern.clone()));
    let third = s.add_image(CelImage::new(rng.buffer(10, 7, false)));
    let mut tiles_layer = Layer::pixel(LayerId(0), "Tiles");
    tiles_layer.as_pixel_mut().unwrap().tileset = Some(Tileset::new(4, 3));
    tiles_layer.as_pixel_mut().unwrap().cels = vec![Some(Cel::new(first)), Some(Cel::new(first)), Some(Cel::new(third))];
    let plain_image = s.add_image(CelImage::new(rng.buffer(10, 7, false)));
    let mut plain = Layer::pixel(LayerId(0), "Plain");
    plain.as_pixel_mut().unwrap().cels = vec![Some(Cel::new(plain_image))];
    s.adopt(GroupLayer { children: vec![tiles_layer, plain], collapsed: false }, vec![FrameInfo::default(); 3], Vec::new(), Vec::new());
    s.init_history("Open");
    let tiles = find(&s, "Tiles");
    g.check("start", ops_dump(&s));

    tilemap::sync(&mut s, false);
    g.check("sync_builds_maps", ops_dump(&s));
    tilemap::sync(&mut s, false);
    g.check("sync_again_nothing_changes", ops_dump(&s));
    s.push_history("Sync");

    let canvas = s.get_writable(tiles, 0);
    canvas.set(1, 1, 0xFFFF_0000);
    canvas.set(9, 6, 0xFF00_00FF);
    tilemap::sync(&mut s, false);
    g.check("sync_own_tile", ops_dump(&s));
    s.push_history("Pencil");
    let canvas = s.get_writable(tiles, 2);
    canvas.set(5, 4, 0xFF00_FF00);
    canvas.set(0, 0, 0x0000_0000);
    tilemap::sync(&mut s, true);
    g.check("sync_shared_tile", ops_dump(&s));
    s.push_history("Pencil");
    s.get_writable(tiles, 1).clear();
    tilemap::sync(&mut s, true);
    g.check("sync_cleared_cell", ops_dump(&s));
    s.push_history("Clear");

    let image = s.get_cel(tiles, 2).unwrap().image;
    tilemap::set_tile(&mut s, tiles, image, 1, 1, 2);
    tilemap::set_tile(&mut s, tiles, image, 2, 2, 999);
    tilemap::set_tile(&mut s, tiles, image, 3, 0, -5);
    tilemap::set_tile(&mut s, tiles, image, 9, 0, 1);
    g.check("set_tile", ops_dump(&s));
    let plain = find(&s, "Plain");
    let mut at = Vec::new();
    for row in -1..4 {
        for column in -1..4 {
            at.push(tilemap::tile_at(&s, tiles, Some(image), column, row));
        }
    }
    at.push(tilemap::tile_at(&s, tiles, None, 0, 0));
    at.push(tilemap::tile_at(&s, plain, Some(image), 0, 0));
    g.check("tile_at", ints(at));

    let removed = tilemap::remove_unused(&mut s, tiles);
    g.check("remove_unused", json!({"removed": removed, "sprite": ops_dump(&s)}));
    g.check("remove_unused_again", json!([tilemap::remove_unused(&mut s, tiles), tilemap::remove_unused(&mut s, plain)]));

    let own = s.pixel_layer(tiles).unwrap().tileset.clone().unwrap();
    g.check(
        "render_tileset",
        json!([
            buffer(&tilemap::render_tileset(&own, 1)),
            buffer(&tilemap::render_tileset(&own, 3)),
            buffer(&tilemap::render_tileset(&own, 99)),
            buffer(&tilemap::render_tileset(&Tileset::new(2, 2), 4)),
        ]),
    );
    g.check("render", json!([buffer(&tilemap::render(&own, &[1, 2, 0, -1, 99, 1], 9, 5)), buffer(&tilemap::render(&own, &[], 4, 4))]));
    g.check(
        "read_tile",
        json!([
            buffer(&tilemap::read_tile(&pattern, &own, 0, 0)),
            buffer(&tilemap::read_tile(&pattern, &own, 2, 2)),
        ]),
    );

    s.undo();
    s.undo();
    g.check("undo", ops_dump(&s));

    sprite_ops::resize(&mut s, 12, 8, ResizeMethod::Nearest);
    tilemap::sync(&mut s, false);
    g.check("sync_after_resize", ops_dump(&s));
    let wrong_size = s.add_image(CelImage::new(rng.buffer(5, 5, false)));
    let unrendered = s.add_image(CelImage { buffer: Arc::new(rng.buffer(12, 8, false)), map: Some(vec![1, 0, 2, 0, 1, 0, 2, 0, 1]), rendered: None });
    s.pixel_layer_mut(tiles).unwrap().cels[1] = Some(Cel::new(wrong_size));
    s.pixel_layer_mut(tiles).unwrap().cels[2] = Some(Cel::new(unrendered));
    tilemap::sync(&mut s, false);
    g.check("sync_wrong_size_and_unrendered", ops_dump(&s));
    let fresh = s.add_image(CelImage::new(rng.buffer(12, 8, false)));
    s.pixel_layer_mut(tiles).unwrap().cels[0] = Some(Cel::new(fresh));
    tilemap::set_tile(&mut s, tiles, fresh, 1, 1, 1);
    g.check("set_tile_unsynced", ops_dump(&s));
    g.finish();
}

fn opt_buffer(b: Option<PixelBuffer>) -> Value {
    b.map_or(Value::String("null".to_owned()), |b| buffer(&b))
}

#[test]
fn pixel_font_matches_csharp() {
    let mut g = GoldenFile::load("pixel_font");
    g.check(
        "names",
        json!([
            pixel_font::BUILT_IN_NAME,
            pixel_font::BUILT_IN_MONO_NAME,
            pixel_font::is_built_in(pixel_font::BUILT_IN_NAME),
            pixel_font::is_built_in(pixel_font::BUILT_IN_MONO_NAME),
            pixel_font::is_built_in("Arial"),
        ]),
    );
    let texts = ["A", "Hi!", "ShareX 1.0", "a b", " ", "  ", "", "\n", "line one\r\nline 2", "{}|~`", "é€😀", "Wide  gap", "i.l"];
    let mut rendered = Vec::new();
    for text in texts {
        for mono in [false, true] {
            for scale in [1, 2] {
                rendered.push(opt_buffer(pixel_font::render_built_in(text, 0xFF33_6699, scale, mono)));
            }
        }
    }
    g.check("render_built_in", Value::Array(rendered));
    let huge = pixel_font::render_built_in("o", 0xFF00_FF00, 40, true).unwrap();
    g.check(
        "render_built_in_scale",
        json!([
            opt_buffer(pixel_font::render_built_in("Ok", 0x80FF_0000, 0, false)),
            huge.width(),
            huge.height(),
            huge.pixels().iter().filter(|&&p| p != 0).count(),
        ]),
    );
    let all: String = (32u8..127).map(char::from).collect();
    g.check(
        "all_glyphs",
        json!([opt_buffer(pixel_font::render_built_in(&all, 0xFFFF_FFFF, 1, true)), opt_buffer(pixel_font::render_built_in(&all, 0xFFFF_FFFF, 1, false))]),
    );
    g.finish();
}

#[test]
fn system_text_is_laid_out_as_render_system_does() {
    // Two lines, Segoe-like metrics at size 16: ascent -14.2, descent 3.6, leading 0.4 -> line height ceil(18.2) = 19.
    let layout = pixel_font::system_text_layout(&[30.4, 41.0], -14.2, 3.6, 0.4, 16).unwrap();
    assert_eq!((layout.width, layout.height, layout.line_height), (41 + 16, 19 * 2 + 4, 19.0));
    assert_eq!(layout.origins, vec![(8.0, 2.0 + 14.2), (8.0, 2.0 + 19.0 + 14.2)]);
    assert!(pixel_font::system_text_layout(&[9000.0], -10.0, 2.0, 0.0, 12).is_none());
    assert!(pixel_font::system_text_layout(&[], -10.0, 2.0, 0.0, 12).is_none());
    assert_eq!(pixel_font::text_lines("a\r\nb\n"), vec!["a", "b", ""]);
}

#[test]
fn system_text_is_coloured_hard_edged_and_cropped() {
    // `RenderSystem` after Skia drew the text: coverage to the text colour, cut at alpha 128 unless antialiased.
    let mut coverage = PixelBuffer::new(5, 4);
    coverage.set(1, 1, 0xFFFF_FFFF);
    coverage.set(2, 1, 0x80FF_FFFF);
    coverage.set(3, 2, 0x7FFF_FFFF);
    let hard = pixel_font::finish_system_text(&coverage, false, 0x80FF_0000).unwrap();
    assert_eq!((hard.width(), hard.height()), (2, 1));
    assert_eq!(hard.pixels(), &[0x80FF_0000, 0x80FF_0000]);
    let soft = pixel_font::finish_system_text(&coverage, true, 0xFFFF_0000).unwrap();
    assert_eq!((soft.width(), soft.height()), (3, 2));
    assert_eq!(soft.get(0, 0), 0xFFFF_0000);
    assert_eq!(soft.get(1, 0), 0x80FF_0000);
    assert_eq!(soft.get(2, 1), 0x7FFF_0000);
    assert!(pixel_font::finish_system_text(&PixelBuffer::new(3, 3), true, 0xFFFF_FFFF).is_none());
}
