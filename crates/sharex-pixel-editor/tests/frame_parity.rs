//! PE-04 part 2 against the C# core: the twins of `scripts/pixel-editor-parity/FrameScenarios.cs` (frames, their
//! timing, tags, frame and cel operations and the playback sequences), compared exactly with `tests/golden/frames.json`.

mod common;

use common::{GoldenFile, Rng, dump, ints};
use serde_json::{Map, Value, json};
use sharex_pixel_editor::sprite_ops;
use sharex_pixel_editor::{Cel, CelImage, FrameInfo, GroupLayer, Layer, LayerId, Sprite, Tag, TagDirection};

/// The twin of `FrameScenarios.Dump`.
fn frame_dump(sprite: &Sprite) -> Value {
    let mut value = dump(sprite);
    value["total_duration"] = json!(sprite.total_duration());
    value["tag_at"] = Value::Array((-1..sprite.frame_count() + 1).map(|f| sprite.tag_at(f).map_or(Value::Null, |t| json!(t.name))).collect());
    value
}

/// The twin of `FrameScenarios.FrameSprite`.
fn frame_sprite(rng: &mut Rng) -> Sprite {
    let mut sprite = Sprite::new(6, 4);
    sprite.title = "Frames".to_owned();
    let shared = sprite.add_image(CelImage::new(rng.buffer(6, 4, false)));
    let mut body = Layer::pixel(LayerId(0), "Body");
    for f in 0..6 {
        let cel = if f == 1 || f == 2 {
            Cel { image: shared, opacity: 200 + f }
        } else {
            Cel::new(sprite.add_image(CelImage::new(rng.buffer(6, 4, false))))
        };
        body.as_pixel_mut().unwrap().cels.push(Some(cel));
    }
    let mut hat = Layer::pixel(LayerId(0), "Hat");
    hat.opacity = 180;
    for f in 0..6 {
        let cel = if matches!(f, 0 | 3 | 5) { Some(Cel::new(sprite.add_image(CelImage::new(rng.buffer(6, 4, false))))) } else { None };
        hat.as_pixel_mut().unwrap().cels.push(cel);
    }
    let mut props = Layer::group(LayerId(0), "Props");
    props.as_group_mut().unwrap().children.push(hat);
    let empty = Layer::pixel(LayerId(0), "Empty");
    let frames = (1..=6).map(|i| FrameInfo { duration: i * 100 }).collect();
    let tags = vec![
        Tag { name: "Walk".to_owned(), from: 0, to: 2, ..Tag::default() },
        Tag { name: "Jump".to_owned(), from: 2, to: 4, direction: TagDirection::PingPong, repeat: 2, color: 0xFFAA_2200 },
        Tag { name: "Idle".to_owned(), from: 5, to: 5, direction: TagDirection::Reverse, ..Tag::default() },
        Tag { name: "Long".to_owned(), from: 0, to: 5, direction: TagDirection::PingPongReverse, ..Tag::default() },
    ];
    sprite.adopt(GroupLayer { children: vec![body, props, empty], collapsed: false }, frames, tags, Vec::new());
    sprite.init_history("Open");
    sprite
}

fn layer(sprite: &Sprite, name: &str) -> LayerId {
    sprite.all_layers().iter().find(|l| l.name == name).unwrap().id
}

/// `FrameScenarios.Paint`: three random opaque pixels.
fn paint3(sprite: &mut Sprite, layer: LayerId, frame: i32, rng: &mut Rng) {
    common::paint(sprite, layer, frame, rng, 3);
}

#[test]
fn frames_match_csharp() {
    let mut g = GoldenFile::load("frames");
    let mut rng = Rng::new(7);

    let mut s = frame_sprite(&mut rng);
    g.check("start", frame_dump(&s));
    s.insert_frame(2, None, false);
    g.check("insert_empty", frame_dump(&s));
    s.insert_frame(0, None, false);
    g.check("insert_empty_first", frame_dump(&s));
    s.insert_frame(99, Some(2), false);
    g.check("insert_copy_end", frame_dump(&s));
    s.insert_frame(-4, Some(4), true);
    g.check("insert_linked_first", frame_dump(&s));
    let body = layer(&s, "Body");
    paint3(&mut s, body, 0, &mut rng);
    g.check("insert_linked_painted", frame_dump(&s));
    let last = s.frame_count() - 1;
    paint3(&mut s, body, last, &mut rng);
    g.check("insert_copy_painted", frame_dump(&s));
    s.push_history("Insert");

    let mut r = frame_sprite(&mut rng);
    r.set_active_frame(4, false);
    r.remove_frames(1, 2);
    g.check("remove_middle", frame_dump(&r));
    r.remove_frames(3, 99);
    g.check("remove_to_end", frame_dump(&r));
    r.remove_frames(-2, 0);
    g.check("remove_first", frame_dump(&r));
    let mut all = frame_sprite(&mut rng);
    all.remove_frames(0, 5);
    g.check("remove_all", frame_dump(&all));
    let body = layer(&all, "Body");
    paint3(&mut all, body, 0, &mut rng);
    let before = all.version();
    all.remove_frames(0, 0);
    g.check("remove_last_one", frame_dump(&all));
    g.check("remove_last_one_touched", json!([all.version() - before]));
    let mut tagged = frame_sprite(&mut rng);
    tagged.remove_frames(2, 2);
    g.check("remove_tag_edges", frame_dump(&tagged));
    tagged.remove_frames(4, 4);
    g.check("remove_single_frame_tag", frame_dump(&tagged));

    let mut m = frame_sprite(&mut rng);
    m.move_frames(1, 2, 3);
    g.check("move_right", frame_dump(&m));
    m.move_frames(3, 5, 0);
    g.check("move_left", frame_dump(&m));
    m.move_frames(0, 1, 50);
    g.check("move_past_end", frame_dump(&m));
    let version = m.version();
    m.move_frames(2, 3, 2);
    g.check("move_in_place_untouched", json!([m.version() == version]));

    let mut v = frame_sprite(&mut rng);
    v.reverse_frames(1, 4);
    g.check("reverse", frame_dump(&v));
    v.reverse_frames(0, 5);
    g.check("reverse_all", frame_dump(&v));

    let mut c = frame_sprite(&mut rng);
    sprite_ops::copy_frames(&mut c, 1, 3, 5);
    g.check("copy_frames", frame_dump(&c));
    sprite_ops::copy_frames(&mut c, 0, 0, 99);
    g.check("copy_frames_end", frame_dump(&c));
    sprite_ops::copy_frames(&mut c, 4, 5, -3);
    g.check("copy_frames_start", frame_dump(&c));
    let body = layer(&c, "Body");
    paint3(&mut c, body, 0, &mut rng);
    g.check("copy_frames_painted", frame_dump(&c));

    let mut mc = frame_sprite(&mut rng);
    let (body, hat, empty) = (layer(&mc, "Body"), layer(&mc, "Hat"), layer(&mc, "Empty"));
    sprite_ops::move_cels(&mut mc, body, 0, 2, hat, 2, false);
    g.check("move_cels", frame_dump(&mc));
    sprite_ops::move_cels(&mut mc, hat, 3, 5, empty, 4, true);
    g.check("copy_cels_past_end", frame_dump(&mc));
    sprite_ops::move_cels(&mut mc, body, 3, 4, body, 4, false);
    g.check("move_cels_overlapping", frame_dump(&mc));
    sprite_ops::move_cels(&mut mc, empty, 4, 5, body, -1, true);
    g.check("copy_cels_before_start", frame_dump(&mc));
    paint3(&mut mc, empty, 5, &mut rng);
    g.check("copied_cel_painted", frame_dump(&mc));

    let mut l = frame_sprite(&mut rng);
    let (hat, empty) = (layer(&l, "Hat"), layer(&l, "Empty"));
    sprite_ops::link(&mut l, hat, 1, 4);
    g.check("link", frame_dump(&l));
    paint3(&mut l, hat, 2, &mut rng);
    g.check("link_painted", frame_dump(&l));
    sprite_ops::link(&mut l, empty, 0, 5);
    g.check("link_nothing", frame_dump(&l));
    sprite_ops::unlink(&mut l, hat, 3);
    paint3(&mut l, hat, 3, &mut rng);
    g.check("unlink_painted", frame_dump(&l));
    sprite_ops::unlink(&mut l, empty, 0);
    g.check("unlink_nothing", frame_dump(&l));

    let mut sequences = Map::new();
    for direction in [TagDirection::Forward, TagDirection::Reverse, TagDirection::PingPong, TagDirection::PingPongReverse] {
        let name = direction.name();
        sequences.insert(format!("{name}_2_5"), ints(sprite_ops::frame_sequence(2, 5, direction)));
        sequences.insert(format!("{name}_3_3"), ints(sprite_ops::frame_sequence(3, 3, direction)));
        sequences.insert(format!("{name}_3_4"), ints(sprite_ops::frame_sequence(3, 4, direction)));
    }
    g.check("frame_sequence", Value::Object(sequences));
    let mut p = frame_sprite(&mut rng);
    g.check("animation_sequence", ints(sprite_ops::animation_sequence(&p)));
    let mut playback = Vec::new();
    for f in 0..6 {
        p.set_active_frame(f, false);
        playback.push(ints(sprite_ops::playback_sequence(&p, true)));
    }
    playback.push(ints(sprite_ops::playback_sequence(&p, false)));
    g.check("playback_sequence", Value::Array(playback));
    p.tags.clear();
    p.tags.push(Tag { name: "Over".to_owned(), from: 4, to: 9, repeat: 3, ..Tag::default() });
    p.tags.push(Tag { name: "Back".to_owned(), from: 1, to: 2, direction: TagDirection::Reverse, ..Tag::default() });
    p.tags.push(Tag { name: "Same bounds".to_owned(), from: 1, to: 2, direction: TagDirection::PingPong, repeat: 2, ..Tag::default() });
    p.tags.push(Tag { name: "Inside".to_owned(), from: 1, to: 1, repeat: 2, ..Tag::default() });
    p.tags.push(Tag { name: "Broken".to_owned(), from: 3, to: 2, ..Tag::default() });
    g.check("animation_sequence_odd_tags", ints(sprite_ops::animation_sequence(&p)));
    p.set_active_frame(4, false);
    g.check("playback_sequence_past_end", ints(sprite_ops::playback_sequence(&p, true)));

    let mut u = frame_sprite(&mut rng);
    u.insert_frame(1, Some(1), true);
    u.push_history("New Frame");
    u.remove_frames(3, 4);
    u.push_history("Delete Frames");
    sprite_ops::copy_frames(&mut u, 0, 1, 2);
    u.push_history("Copy Frames");
    u.undo();
    u.undo();
    g.check("undo_frames", frame_dump(&u));
    u.redo();
    g.check("redo_frames", frame_dump(&u));
    g.finish();
}
