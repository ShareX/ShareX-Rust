//! Operations on whole sprites, layers and groups of cels (`Core/SpriteOps.cs`): the frame and cel operations, the
//! playback sequences, applying an effect to a scope of cels, resizing, cropping, flipping and rotating the sprite,
//! merging and flattening layers and duplicating them.

use std::collections::HashSet;
use std::sync::Arc;

use crate::buffer::PixelBuffer;
use crate::compositor;
use crate::dotnet::clamp;
use crate::effects::{self, ResizeMethod};
use crate::geometry::{PointI, RectI};
use crate::layers::{BlendMode, Cel, CelImage, CelImageId, Layer, LayerId, LayerKind, TagDirection};
use crate::selection::SelectionMask;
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

/// Which cels an operation applies to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CelScope {
    /// The active layer's cel in the active frame.
    #[default]
    Cel,
    /// The active layer's cels in the selected frames.
    SelectedFrames,
    /// The active layer's cels in every frame.
    Layer,
    /// Every pixel layer's cels in every frame.
    Sprite,
}

/// The (layer, frame) pairs of a scope, in order; empty when the scope needs an active pixel layer and there is none.
pub fn cels(sprite: &Sprite, scope: CelScope) -> Vec<(LayerId, i32)> {
    if scope == CelScope::Sprite {
        return sprite.pixel_layer_ids().into_iter().flat_map(|layer| (0..sprite.frame_count()).map(move |f| (layer, f))).collect();
    }
    let Some(active) = sprite.active_pixel_layer() else { return Vec::new() };
    let (from, to) = match scope {
        CelScope::Cel => (sprite.active_frame(), sprite.active_frame()),
        CelScope::SelectedFrames => (sprite.range_from(), sprite.range_to()),
        _ => (0, sprite.frame_count() - 1),
    };
    (from..=to).map(|f| (active, f)).collect()
}

/// Runs an effect over the cels of a scope, once per image (linked cels share one), skipping locked layers. The effect
/// gets the cel's pixels and the selection mask. True when anything changed.
pub fn apply(sprite: &mut Sprite, scope: CelScope, mut effect: impl FnMut(&PixelBuffer, Option<&[bool]>) -> PixelBuffer) -> bool {
    let mut done: HashSet<CelImageId> = HashSet::new();
    let mut changed = false;
    let mask = sprite.selection.clone();
    for (layer, frame) in cels(sprite, scope) {
        if sprite.is_effectively_locked(layer) {
            continue;
        }
        let Some(cel) = sprite.get_cel(layer, frame) else { continue };
        if !done.insert(cel.image) {
            continue;
        }
        let Some(buffer) = sprite.get_buffer(layer, frame).cloned() else { continue };
        let result = effect(&buffer, mask.as_deref().map(|m| m.data()));
        if result.content_equals(&buffer) {
            continue;
        }
        sprite.set_buffer(layer, frame, Some(result));
        changed = true;
    }
    changed
}

/// Resizes the sprite and every cel; slices scale with it and the selection is cleared.
pub fn resize(sprite: &mut Sprite, width: i32, height: i32, method: ResizeMethod) {
    let (old_w, old_h) = (sprite.width(), sprite.height());
    sprite.replace_content(width, height, |b| effects::resize(b, width, height, method), None);
    for slice in &mut sprite.slices {
        let b = slice.bounds;
        let (left, top) = (b.left * width / old_w, b.top * height / old_h);
        slice.bounds = RectI::new(left, top, (left + 1).max(b.right * width / old_w), (top + 1).max(b.bottom * height / old_h));
    }
}

/// Changes the canvas size; the old content is placed at the given offset, and so are the selection and the slices.
pub fn resize_canvas(sprite: &mut Sprite, width: i32, height: i32, offset_x: i32, offset_y: i32) {
    let map = move |s: Option<&SelectionMask>| s.and_then(|m| m.resized(width, height, offset_x, offset_y));
    sprite.replace_content(
        width,
        height,
        |b| {
            let mut result = PixelBuffer::new(width, height);
            result.blit(b, offset_x, offset_y, false, 255);
            result
        },
        Some(&map),
    );
    for slice in &mut sprite.slices {
        slice.bounds.offset(offset_x, offset_y);
    }
}

pub fn crop(sprite: &mut Sprite, area: RectI) {
    resize_canvas(sprite, area.width(), area.height(), -area.left, -area.top);
}

/// The bounds of everything drawn in any cel, or `None` when the sprite is empty.
pub fn content_bounds(sprite: &Sprite) -> Option<RectI> {
    let mut bounds: Option<RectI> = None;
    let mut seen: HashSet<*const PixelBuffer> = HashSet::new();
    for layer in sprite.pixel_layer_ids() {
        for frame in 0..sprite.pixel_layer(layer).map_or(0, |p| p.cels.len() as i32) {
            let Some(buffer) = sprite.get_buffer(layer, frame) else { continue };
            if !seen.insert(Arc::as_ptr(buffer)) {
                continue;
            }
            if let Some(b) = buffer.content_bounds() {
                bounds = Some(bounds.map_or(b, |current| RectI::union(current, b)));
            }
        }
    }
    bounds
}

/// The brush the selection defines (`edit.defineBrush`): the drawn pixels of the active layer's cel inside the
/// selection, or the whole selection when none is drawn, as offsets from the middle of the selection's bounds.
/// `None` without a selection.
pub fn selection_brush(sprite: &Sprite) -> Option<Vec<PointI>> {
    let selection = sprite.selection.as_ref()?;
    let buffer = sprite.active_layer().and_then(|layer| sprite.get_buffer(layer, sprite.active_frame()));
    let bounds = selection.bounds();
    let (mut all, mut drawn) = (Vec::new(), Vec::new());
    for y in bounds.top..bounds.bottom {
        for x in bounds.left..bounds.right {
            if !selection.get(x, y) {
                continue;
            }
            let point = PointI::new(x - bounds.left - bounds.width() / 2, y - bounds.top - bounds.height() / 2);
            all.push(point);
            if buffer.is_some_and(|b| b.get(x, y) >> 24 != 0) {
                drawn.push(point);
            }
        }
    }
    Some(if drawn.is_empty() { all } else { drawn })
}

/// Flips every cel; the selection is cleared.
pub fn flip(sprite: &mut Sprite, horizontal: bool) {
    let (w, h) = (sprite.width(), sprite.height());
    sprite.replace_content(w, h, |b| if horizontal { b.flip_horizontal() } else { b.flip_vertical() }, None);
}

/// Rotates every cel by quarter turns clockwise; the selection and the slices are cleared.
pub fn rotate(sprite: &mut Sprite, quarter_turns: i32) {
    let swap = (quarter_turns & 1) != 0;
    let (w, h) = (sprite.width(), sprite.height());
    sprite.replace_content(if swap { h } else { w }, if swap { w } else { h }, |b| b.rotate90(quarter_turns), None);
    sprite.slices.clear();
    sprite.renew_slice_list();
}

/// Draws a layer (a group with its visible children) of one frame onto `target`, as merging does. The layer's own
/// visibility is not checked, and reference layers are included.
fn compose_layer(sprite: &Sprite, layer: &Layer, frame: i32, target: &mut PixelBuffer) {
    let bounds = target.bounds();
    match &layer.kind {
        LayerKind::Pixel(pixels) => {
            if let Some(cel) = pixels.cels[frame as usize]
                && let Some(image) = sprite.image(cel.image)
            {
                compositor::blend_buffer(target, &image.buffer, bounds, (layer.opacity * cel.opacity + 127) / 255, layer.blend);
            }
        }
        LayerKind::Group(group) => {
            let mut temp = PixelBuffer::new(sprite.width(), sprite.height());
            for child in group.children.iter().filter(|c| c.visible) {
                compose_layer(sprite, child, frame, &mut temp);
            }
            compositor::blend_buffer(target, &temp, bounds, layer.opacity, layer.blend);
        }
    }
}

/// One new image per frame from `draw`, or no cel where it drew nothing.
fn bake(sprite: &mut Sprite, mut draw: impl FnMut(&Sprite, i32, &mut PixelBuffer)) -> Vec<Option<Cel>> {
    let mut cels = Vec::new();
    for frame in 0..sprite.frame_count() {
        let mut result = PixelBuffer::new(sprite.width(), sprite.height());
        draw(sprite, frame, &mut result);
        cels.push(if result.is_empty() { None } else { Some(Cel::new(sprite.add_image(CelImage::new(result)))) });
    }
    cels
}

fn siblings(sprite: &Sprite, parent: LayerId) -> Option<&Vec<Layer>> {
    if parent == LayerId::ROOT { Some(&sprite.root().children) } else { Some(&sprite.find_layer(parent)?.as_group()?.children) }
}

/// Merges a layer into the pixel layer below it, which becomes active. The lower layer's cel opacities are baked into
/// its new pixels. `None`, with nothing changed, when there is no pixel layer right below.
pub fn merge_down(sprite: &mut Sprite, upper: LayerId) -> Option<LayerId> {
    let parent = sprite.parent_of(upper)?;
    let children = siblings(sprite, parent)?;
    let index = children.iter().position(|c| c.id == upper)?;
    if index == 0 || children[index - 1].as_pixel().is_none() {
        return None;
    }
    let lower = children[index - 1].id;
    let upper_layer = sprite.find_layer(upper)?.clone();
    let cels = bake(sprite, |sprite, frame, result| {
        let bounds = result.bounds();
        if let Some(below) = sprite.get_cel(lower, frame)
            && let Some(image) = sprite.image(below.image)
        {
            compositor::blend_buffer(result, &image.buffer, bounds, below.opacity, BlendMode::Normal);
        }
        compose_layer(sprite, &upper_layer, frame, result);
    });
    sprite.pixel_layer_mut(lower)?.cels = cels;
    sprite.remove_layer(upper);
    sprite.set_active_layer(Some(lower));
    Some(lower)
}

/// Replaces a group by one pixel layer of the same name and visibility holding its flattened content, in its place;
/// the new layer becomes active.
pub fn flatten_group(sprite: &mut Sprite, group: LayerId) -> Option<LayerId> {
    let group_layer = sprite.find_layer(group).filter(|l| l.is_group())?.clone();
    let parent = sprite.parent_of(group)?;
    let mut flat = sprite.create_pixel_layer(&group_layer.name);
    flat.visible = group_layer.visible;
    let cels = bake(sprite, |sprite, frame, result| compose_layer(sprite, &group_layer, frame, result));
    flat.as_pixel_mut()?.cels = cels;
    let index = siblings(sprite, parent)?.iter().position(|c| c.id == group)? as i32;
    let id = flat.id;
    sprite.remove_layer(group);
    sprite.insert_layer(flat, parent, index);
    sprite.set_active_layer(Some(id));
    Some(id)
}

/// Flattens all visible layers (without reference layers) into a single layer, which becomes active.
pub fn flatten(sprite: &mut Sprite, layer_name: &str) -> LayerId {
    let mut flat = sprite.create_pixel_layer(layer_name);
    let cels = bake(sprite, |sprite, frame, result| *result = compositor::flatten(sprite, frame, false, None));
    if let Some(pixels) = flat.as_pixel_mut() {
        pixels.cels = cels;
    }
    let id = flat.id;
    for child in sprite.root().children.iter().map(|c| c.id).collect::<Vec<_>>() {
        sprite.remove_layer(child);
    }
    sprite.add_layer(flat, None);
    sprite.set_active_layer(Some(id));
    id
}

/// Copies a layer (and what is in it) above itself under a new name; the copy's cels share the pixels until painted
/// and it becomes active.
pub fn duplicate(sprite: &mut Sprite, layer: LayerId, name: &str) -> Option<LayerId> {
    let original = sprite.find_layer(layer)?.clone();
    let mut copy = sprite.clone_layer(original);
    sprite.assign_new_ids(&mut copy);
    copy.name = name.to_owned();
    let id = copy.id;
    sprite.add_layer(copy, Some(layer));
    sprite.set_active_layer(Some(id));
    Some(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_brush_is_the_drawn_pixels_of_the_selection_round_its_middle() {
        let mut sprite = Sprite::create(8, 8, "", "Layer 1", 0);
        assert_eq!(selection_brush(&sprite), None);
        sprite.selection = Some(Arc::new(SelectionMask::from_rect(8, 8, RectI::new(2, 2, 5, 4))));
        // Nothing drawn: the whole 3 by 2 selection, round (1, 1) of it.
        let all = selection_brush(&sprite).unwrap();
        assert_eq!(all.len(), 6);
        assert_eq!((all[0], all[5]), (PointI::new(-1, -1), PointI::new(1, 0)));
        let layer = sprite.active_layer().unwrap();
        sprite.get_writable(layer, 0).set(4, 3, 0xFF00_0000);
        sprite.get_writable(layer, 0).set(6, 3, 0xFF00_0000);
        assert_eq!(selection_brush(&sprite), Some(vec![PointI::new(1, 0)]));
    }
}
