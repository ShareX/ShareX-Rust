//! Operations on whole sprites, layers and groups of cels (`Core/SpriteOps.cs`). For now the frame and cel
//! operations and the playback sequences; the effects, transforms, merging and flattening come with the drawing part
//! of PE-04.

use crate::dotnet::clamp;
use crate::layers::{Cel, LayerId, TagDirection};
use crate::sprite::Sprite;

/// The frames an animation range plays, in order, for one pass of the given direction.
pub fn frame_sequence(from: i32, to: i32, direction: TagDirection) -> Vec<i32> {
    let mut frames: Vec<i32> = (from..=to).collect();
    match direction {
        TagDirection::Forward => {}
        TagDirection::Reverse => frames.reverse(),
        TagDirection::PingPong => frames.extend((from + 1..to).rev()),
        TagDirection::PingPongReverse => {
            frames.reverse();
            frames.extend(from + 1..to);
        }
    }
    frames
}

/// An independent copy of a cel that shares the pixels until one of them is painted.
fn copy_cel(sprite: &mut Sprite, cel: Option<Cel>) -> Option<Cel> {
    let cel = cel?;
    Some(Cel { image: sprite.share_image(cel.image)?, opacity: cel.opacity })
}

fn cels_of(sprite: &Sprite, layer: LayerId, from: i32, count: i32) -> Vec<Option<Cel>> {
    sprite.pixel_layer(layer).map_or_else(Vec::new, |p| p.cels[from as usize..(from + count) as usize].to_vec())
}

/// Inserts copies of frames `from..=to` at `insert_at`, an index before the copies are added. The copies keep their
/// durations, and their cels share the pixels until painted. The range selects the copies.
pub fn copy_frames(sprite: &mut Sprite, from: i32, to: i32, insert_at: i32) {
    let count = to - from + 1;
    let insert_at = clamp(insert_at, 0, sprite.frame_count());
    let infos = sprite.frames[from as usize..(from + count) as usize].to_vec();
    let cels: Vec<(LayerId, Vec<Option<Cel>>)> = sprite.pixel_layer_ids().into_iter().map(|id| (id, cels_of(sprite, id, from, count))).collect();
    for (i, info) in infos.into_iter().enumerate() {
        sprite.insert_frame(insert_at + i as i32, None, false);
        sprite.frames[insert_at as usize + i] = info;
    }
    for (layer, source) in cels {
        for (i, cel) in source.into_iter().enumerate() {
            let copy = copy_cel(sprite, cel);
            if let Some(pixels) = sprite.pixel_layer_mut(layer) {
                pixels.cels[insert_at as usize + i] = copy;
            }
        }
    }
    sprite.set_range(insert_at, insert_at + count - 1, insert_at);
    sprite.touch();
}

/// Moves or copies the cels of frames `from..=to` of `source` so they start at `target_frame` of `target` (which may
/// be the same layer). Cels that would land outside the frames are dropped. The range selects where they landed.
pub fn move_cels(sprite: &mut Sprite, source: LayerId, from: i32, to: i32, target: LayerId, target_frame: i32, copy: bool) {
    let count = to - from + 1;
    let block = cels_of(sprite, source, from, count);
    if !copy && let Some(pixels) = sprite.pixel_layer_mut(source) {
        for cel in &mut pixels.cels[from as usize..(from + count) as usize] {
            *cel = None;
        }
    }
    let frame_count = sprite.frame_count();
    for (i, cel) in block.into_iter().enumerate() {
        let frame = target_frame + i as i32;
        if frame < 0 || frame >= frame_count {
            continue;
        }
        let cel = if copy { copy_cel(sprite, cel) } else { cel };
        if let Some(pixels) = sprite.pixel_layer_mut(target) {
            pixels.cels[frame as usize] = cel;
        }
    }
    let last = clamp(target_frame + count - 1, 0, frame_count - 1);
    let first = clamp(target_frame, 0, last);
    sprite.set_range(first, last, first);
    sprite.touch();
}

/// The frames the whole animation plays: untagged frames in order, and each tagged range in its direction, repeated as
/// many times as its tag asks.
pub fn animation_sequence(sprite: &Sprite) -> Vec<i32> {
    let mut frames = Vec::new();
    let count = sprite.frame_count();
    let mut f = 0;
    while f < count {
        // The longest tag starting here (the first of equally long ones).
        let mut tag = None;
        for t in sprite.tags.iter().filter(|t| t.from == f && t.to >= t.from) {
            if tag.is_none_or(|b: &crate::layers::Tag| t.to > b.to) {
                tag = Some(t);
            }
        }
        let Some(tag) = tag else {
            frames.push(f);
            f += 1;
            continue;
        };
        let to = tag.to.min(count - 1);
        let pass = frame_sequence(f, to, tag.direction);
        for _ in 0..tag.repeat.max(1) {
            frames.extend_from_slice(&pass);
        }
        f = to + 1;
    }
    frames
}

/// The frames playback cycles through: the tag under the active frame when only tags play, else the whole animation.
pub fn playback_sequence(sprite: &Sprite, tag_only: bool) -> Vec<i32> {
    match tag_only.then(|| sprite.tag_at(sprite.active_frame())).flatten() {
        Some(tag) => frame_sequence(tag.from, tag.to.min(sprite.frame_count() - 1), tag.direction),
        None => animation_sequence(sprite),
    }
}

/// Makes a cel independent of the cels it was linked to.
pub fn unlink(sprite: &mut Sprite, layer: LayerId, frame: i32) {
    let Some(cel) = sprite.get_cel(layer, frame) else { return };
    let Some(image) = sprite.share_image(cel.image) else { return };
    if let Some(pixels) = sprite.pixel_layer_mut(layer) {
        pixels.cels[frame as usize] = Some(Cel { image, opacity: cel.opacity });
    }
    sprite.touch();
}

/// Links the cels of frames `from..=to` to the first cel in the range, so they share its image and opacity.
pub fn link(sprite: &mut Sprite, layer: LayerId, from: i32, to: i32) {
    let Some(source) = (from..=to).find_map(|f| sprite.get_cel(layer, f)) else { return };
    if let Some(pixels) = sprite.pixel_layer_mut(layer) {
        for f in from..=to {
            pixels.cels[f as usize] = Some(source);
        }
    }
    sprite.touch();
}
