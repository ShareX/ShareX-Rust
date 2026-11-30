//! The sprite, layer, frame, cel, palette and instant effect commands of `EditorCommands` that need no dialog or file.

use std::collections::HashSet;

use sharex_l10n::{pixel_editor as text, tr};

use crate::editor::{Editor, format};
use crate::layers::{CelImageId, Layer, LayerId, LayerKind};
use crate::palettes::{self, SortBy};
use crate::sprite::Sprite;
use crate::sprite_ops::{self, CelScope};
use crate::{effects, tilemap};

/// Runs command `id` when it is one of these; returns whether it was.
pub(super) fn run(editor: &mut Editor, id: &str) -> bool {
    match id {
        // ---------------------------------------------------------------- sprite
        "sprite.crop" => {
            let Some(sprite) = editor.sprite_mut() else { return true };
            let Some(area) = sprite.selection.as_ref().map(|s| s.bounds()) else { return true };
            sprite_ops::crop(sprite, area);
            sprite.selection = None;
            commit_and_fit(editor, tr(text::Command_Crop));
        }
        "sprite.trim" => {
            let Some(sprite) = editor.sprite_mut() else { return true };
            let Some(bounds) = sprite_ops::content_bounds(sprite).filter(|&b| b != sprite.bounds()) else { return true };
            sprite_ops::crop(sprite, bounds);
            commit_and_fit(editor, tr(text::Command_Trim));
        }
        "sprite.rotateCW" => whole(editor, tr(text::Command_Rotate90CW), |s| sprite_ops::rotate(s, 1)),
        "sprite.rotateCCW" => whole(editor, tr(text::Command_Rotate90CCW), |s| sprite_ops::rotate(s, 3)),
        "sprite.rotate180" => whole(editor, tr(text::Command_Rotate180), |s| sprite_ops::rotate(s, 2)),
        "sprite.flipHorizontal" => whole(editor, tr(text::Command_FlipHorizontal), |s| sprite_ops::flip(s, true)),
        "sprite.flipVertical" => whole(editor, tr(text::Command_FlipVertical), |s| sprite_ops::flip(s, false)),
        // ---------------------------------------------------------------- layers
        "layer.new" => {
            let Some(sprite) = editor.sprite_mut() else { return true };
            let layer = sprite.create_pixel_layer(&unique_layer_name(sprite, tr(text::Layer_DefaultName)));
            let new = layer.id;
            let active = sprite.active_layer();
            sprite.add_layer(layer, active);
            sprite.set_active_layer(Some(new));
            editor.commit(tr(text::Command_NewLayer));
        }
        "layer.newGroup" => {
            let Some(sprite) = editor.sprite_mut() else { return true };
            let group = sprite.create_group(&unique_layer_name(sprite, tr(text::Layer_GroupName)));
            let group_id = group.id;
            let active = sprite.active_layer();
            sprite.add_layer(group, active);
            // The active layer moves into the new group.
            match active {
                Some(active) => {
                    sprite.move_layer(active, group_id, 0);
                    sprite.set_active_layer(Some(active));
                }
                None => sprite.set_active_layer(Some(group_id)),
            }
            editor.commit(tr(text::Command_NewGroup));
        }
        "layer.duplicate" => {
            let Some(sprite) = editor.sprite_mut() else { return true };
            let Some(active) = sprite.active_layer() else { return true };
            let name = sprite.find_layer(active).map(|l| l.name.clone()).unwrap_or_default();
            sprite_ops::duplicate(sprite, active, &format(tr(text::Layer_CopyName), &[&name]));
            editor.commit(tr(text::Command_DuplicateLayer));
        }
        "layer.convertToPixels" => {
            let Some(sprite) = editor.sprite_mut() else { return true };
            let Some(layer) = sprite.active_layer() else { return true };
            let Some(pixel) = sprite.pixel_layer_mut(layer).filter(|p| p.tileset.is_some()) else { return true };
            pixel.tileset = None;
            let images: Vec<CelImageId> = pixel.cels.iter().flatten().map(|c| c.image).collect();
            for image in images {
                if let Some(image) = sprite.image_mut(image) {
                    image.map = None;
                    image.rendered = None;
                }
            }
            editor.commit(tr(text::Command_ConvertToPixelLayer));
        }
        "tiles.removeUnused" => {
            let Some(sprite) = editor.sprite_mut() else { return true };
            let Some(layer) = sprite.active_layer().filter(|&l| sprite.pixel_layer(l).is_some_and(|p| p.tileset.is_some())) else { return true };
            let removed = tilemap::remove_unused(sprite, layer);
            let tiles = sprite.pixel_layer(layer).and_then(|p| p.tileset.as_ref()).map_or(0, |t| t.tiles.len() as i32);
            let selected = editor.selected_tile().min(tiles - 1);
            editor.set_selected_tile(selected);
            if removed > 0 {
                editor.commit(tr(text::Command_RemoveUnusedTiles));
            }
            editor.set_status(Some(format(tr(text::Status_TilesRemoved), &[&removed])));
        }
        "layer.viaCopy" => layer_via_selection(editor, false),
        "layer.viaCut" => layer_via_selection(editor, true),
        "layer.delete" => {
            let Some(sprite) = editor.sprite_mut() else { return true };
            let Some(layer) = sprite.active_layer() else { return true };
            let index = sprite.root().rows(true).iter().position(|l| l.id == layer).unwrap_or(0);
            sprite.remove_layer(layer);
            let remaining: Vec<LayerId> = sprite.root().rows(true).iter().map(|l| l.id).collect();
            let next = (!remaining.is_empty()).then(|| remaining[index.min(remaining.len() - 1)]);
            sprite.set_active_layer(next);
            editor.commit(tr(text::Command_DeleteLayer));
        }
        "layer.visible" => {
            if let Some(layer) = editor.sprite().and_then(|s| s.active_layer()) {
                toggle_layer_visible(editor, layer, false);
            }
        }
        "layer.lock" => {
            if let Some(layer) = editor.sprite().and_then(|s| s.active_layer()) {
                toggle_layer_locked(editor, layer);
            }
        }
        "layer.reference" => {
            let Some(sprite) = editor.sprite_mut() else { return true };
            let Some(pixel) = sprite.active_layer().and_then(|l| sprite.pixel_layer_mut(l)) else { return true };
            pixel.is_reference = !pixel.is_reference;
            sprite.touch();
            editor.commit(tr(text::Command_LayerReference));
        }
        "layer.mergeDown" => {
            let Some(sprite) = editor.sprite_mut() else { return true };
            let Some(layer) = sprite.active_layer() else { return true };
            let merged = if sprite.find_layer(layer).is_some_and(Layer::is_group) {
                sprite_ops::flatten_group(sprite, layer);
                true
            } else {
                sprite_ops::merge_down(sprite, layer).is_some()
            };
            if merged {
                editor.commit(tr(text::Command_MergeDown));
            } else {
                editor.set_status(Some(tr(text::Status_NothingToMerge).to_owned()));
            }
        }
        "layer.flatten" => {
            let Some(sprite) = editor.sprite_mut() else { return true };
            sprite_ops::flatten(sprite, tr(text::Layer_Flattened));
            editor.commit(tr(text::Command_Flatten));
        }
        "layer.moveUp" => move_layer(editor, 1, false),
        "layer.moveDown" => move_layer(editor, -1, false),
        "layer.moveToTop" => move_layer(editor, 1, true),
        "layer.moveToBottom" => move_layer(editor, -1, true),
        // ---------------------------------------------------------------- frames, cels and tags
        "frame.new" => new_frame(editor, true, false, tr(text::Command_NewFrame)),
        "frame.newEmpty" => new_frame(editor, false, false, tr(text::Command_NewEmptyFrame)),
        "frame.newLinked" => new_frame(editor, true, true, tr(text::Command_NewLinkedFrame)),
        "frame.delete" => {
            let Some(sprite) = editor.sprite_mut() else { return true };
            let (from, to) = (sprite.range_from(), sprite.range_to());
            sprite.remove_frames(from, to);
            editor.commit(tr(text::Command_DeleteFrame));
        }
        "frame.reverse" => {
            let Some(sprite) = editor.sprite_mut() else { return true };
            let (from, to) = (sprite.range_from(), sprite.range_to());
            sprite.reverse_frames(from, to);
            editor.commit(tr(text::Command_ReverseFrames));
        }
        "frame.moveLeft" => move_frames(editor, -1),
        "frame.moveRight" => move_frames(editor, 1),
        "frame.removeTag" => {
            let Some(sprite) = editor.sprite_mut() else { return true };
            let Some(tag) = sprite.tag_at(sprite.active_frame()).map(|t| t as *const _) else { return true };
            if let Some(index) = sprite.tags.iter().position(|t| std::ptr::eq(t, tag)) {
                sprite.tags.remove(index);
            }
            editor.commit(tr(text::Command_RemoveTag));
        }
        "frame.copy" => copy_frames(editor),
        "frame.paste" => paste_frames(editor),
        "cel.clear" => {
            let Some(layer) = editor.editable_layer(false) else { return true };
            let Some(sprite) = editor.sprite_mut() else { return true };
            for frame in sprite.range_from()..=sprite.range_to() {
                sprite.set_buffer(layer, frame, None);
            }
            editor.commit(tr(text::Command_ClearCel));
        }
        "cel.link" => {
            let Some(sprite) = editor.sprite_mut() else { return true };
            let Some(layer) = sprite.active_pixel_layer() else { return true };
            let (from, to) = (sprite.range_from(), sprite.range_to());
            sprite_ops::link(sprite, layer, from, to);
            editor.commit(tr(text::Command_LinkCels));
        }
        "cel.unlink" => {
            let Some(sprite) = editor.sprite_mut() else { return true };
            let Some(layer) = sprite.active_pixel_layer() else { return true };
            for frame in sprite.range_from()..=sprite.range_to() {
                sprite_ops::unlink(sprite, layer, frame);
            }
            editor.commit(tr(text::Command_UnlinkCels));
        }
        // ---------------------------------------------------------------- effects without a dialog
        "fx.invert" => instant(editor, tr(text::Command_Invert), effects::invert),
        "fx.grayscale" => instant(editor, tr(text::Command_Grayscale), effects::grayscale),
        // ---------------------------------------------------------------- palette
        "palette.addForeground" => {
            let color = editor.foreground();
            let Some(sprite) = editor.sprite_mut() else { return true };
            if sprite.palette.contains(&color) {
                return true;
            }
            sprite.palette.push(color);
            editor.commit(tr(text::Palette_AddColor));
        }
        "palette.removeForeground" => {
            let color = editor.foreground();
            if let Some(index) = editor.sprite().and_then(|s| s.palette.iter().position(|&c| c == color)) {
                remove_palette_color(editor, index);
            }
        }
        "palette.fromSprite" => {
            let Some(sprite) = editor.sprite() else { return true };
            let colors = palettes::from_images(cel_buffers(sprite), 256);
            if !colors.is_empty() {
                set_palette(editor, colors, tr(text::Palette_FromSprite));
            }
        }
        "palette.sortHue" => sort_palette(editor, SortBy::Hue, tr(text::Palette_SortHue)),
        "palette.sortBrightness" => sort_palette(editor, SortBy::Luma, tr(text::Palette_SortBrightness)),
        "palette.sortSaturation" => sort_palette(editor, SortBy::Saturation, tr(text::Palette_SortSaturation)),
        "palette.reverse" => sort_palette(editor, SortBy::Reverse, tr(text::Palette_Reverse)),
        "palette.removeUnused" => {
            let Some(sprite) = editor.sprite() else { return true };
            let used: HashSet<u32> = cel_buffers(sprite).flat_map(|b| b.pixels().iter().filter(|&&p| p >> 24 != 0).map(|&p| p & 0xFF_FFFF)).collect();
            let kept: Vec<u32> = sprite.palette.iter().copied().filter(|c| used.contains(&(c & 0xFF_FFFF))).collect();
            if kept.len() != sprite.palette.len() {
                set_palette(editor, kept, tr(text::Palette_RemoveUnused));
            }
        }
        _ => return false,
    }
    true
}

/// `Paste`'s end: the image as moved pixels on the active layer, or on a new layer (`new_layer`, or when the active
/// layer isn't a pixel layer), back at `origin` when it fits there, else centred.
pub fn paste_floating(editor: &mut Editor, tools: &mut crate::tools::ToolManager, image: crate::PixelBuffer, origin: Option<crate::PointI>, new_layer: bool) {
    let Some(sprite) = editor.sprite_mut() else { return };
    if new_layer || sprite.active_pixel_layer().is_none() {
        let layer = sprite.create_pixel_layer(&unique_layer_name(sprite, tr(text::Layer_DefaultName)));
        let id = layer.id;
        let active = sprite.active_layer();
        sprite.add_layer(layer, active);
        sprite.set_active_layer(Some(id));
    }
    if editor.editable_layer(false).is_none() {
        return;
    }
    let Some(sprite) = editor.sprite() else { return };
    let (w, h) = (image.width(), image.height());
    let fits = origin.filter(|o| o.x >= 0 && o.y >= 0 && o.x + w <= sprite.width() && o.y + h <= sprite.height());
    let (x, y) = fits.map_or(((sprite.width() - w) / 2, (sprite.height() - h) / 2), |o| (o.x, o.y));
    tools.paste_floating(editor, image, x, y, tr(text::Command_Paste));
}

/// What `frame.copy` took: the frames and, for each pixel layer by name, its cels in them (a snapshot of each
/// buffer, shared until either side changes, as `CelImage.Share` freezes it, and the cel's opacity).
#[derive(Clone, Debug)]
pub struct CopiedFrames {
    frames: Vec<crate::layers::FrameInfo>,
    layers: Vec<(String, Vec<Option<CopiedCel>>)>,
}

/// A copied cel: its buffer and opacity.
type CopiedCel = (std::sync::Arc<crate::PixelBuffer>, i32);

/// `CopyFrames`: the selected frames with the cels of every pixel layer.
fn copy_frames(editor: &mut Editor) {
    let Some(sprite) = editor.sprite() else { return };
    let (from, to) = (sprite.range_from(), sprite.range_to());
    let count = to - from + 1;
    let layers = sprite
        .pixel_layer_ids()
        .into_iter()
        .filter_map(|id| {
            let layer = sprite.find_layer(id)?;
            let pixel = sprite.pixel_layer(id)?;
            let cels = (from..=to).map(|f| pixel.cels.get(f as usize).copied().flatten().and_then(|c| sprite.image(c.image).map(|i| (i.buffer.clone(), c.opacity)))).collect();
            Some((layer.name.clone(), cels))
        })
        .collect();
    let frames = sprite.frames[from as usize..=to as usize].to_vec();
    editor.copied_frames = Some(CopiedFrames { frames, layers });
    editor.set_status(Some(format(tr(text::Status_FramesCopied), &[&count])));
}

/// `PasteFrames`: the copied frames after the selected ones; each layer's cels go to the pixel layer of the same name,
/// made when missing. Cels from a sprite of another size keep their top left corner. The pasted frames end up
/// selected.
fn paste_frames(editor: &mut Editor) {
    let Some(copied) = editor.copied_frames.clone() else { return };
    editor.commit_floating();
    let Some(sprite) = editor.sprite_mut() else { return };
    let (at, count) = (sprite.range_to() + 1, copied.frames.len() as i32);
    for (i, frame) in copied.frames.iter().enumerate() {
        sprite.insert_frame(at + i as i32, None, false);
        sprite.frames[(at + i as i32) as usize] = *frame;
    }
    for (name, cels) in &copied.layers {
        let found = sprite.pixel_layer_ids().into_iter().find(|&id| sprite.find_layer(id).is_some_and(|l| &l.name == name));
        let target = match found {
            Some(id) => id,
            None => {
                let layer = sprite.create_pixel_layer(name);
                let id = layer.id;
                let active = sprite.active_layer();
                sprite.add_layer(layer, active);
                id
            }
        };
        for (i, cel) in cels.iter().enumerate().take(count as usize) {
            let Some((buffer, opacity)) = cel else { continue };
            let buffer = if buffer.width() != sprite.width() || buffer.height() != sprite.height() {
                let mut fitted = crate::PixelBuffer::new(sprite.width(), sprite.height());
                fitted.blit(buffer, 0, 0, false, 255);
                fitted
            } else {
                (**buffer).clone()
            };
            let frame = at + i as i32;
            sprite.set_buffer(target, frame, Some(buffer));
            if let Some(cel) = sprite.pixel_layer_mut(target).and_then(|p| p.cels[frame as usize].as_mut()) {
                cel.opacity = *opacity;
            }
        }
    }
    sprite.set_active_frame(at, false);
    sprite.set_range(at, at + count - 1, at);
    editor.commit(tr(text::Command_PasteFrames));
    editor.go_to_frame(at, false);
    if let Some(sprite) = editor.sprite_mut() {
        sprite.set_range(at, at + count - 1, at);
    }
}

/// `NewSpriteDialog`'s sprite: one layer filled with `background` (0 for transparent), the palette, and `frames`
/// frames, the extra ones copies of the first so a filled background carries over; the first frame active.
pub fn new_sprite(width: i32, height: i32, title: &str, layer_name: &str, background: u32, palette: &[u32], frames: i32) -> Sprite {
    let mut sprite = Sprite::create(width, height, title, layer_name, background);
    sprite.palette = palette.to_vec();
    for i in 1..frames {
        sprite.insert_frame(i, Some(0), false);
    }
    sprite.set_active_frame(0, false);
    sprite
}

/// The buffers of every pixel layer's cels, each image once, in layer then frame order (`PixelLayers.SelectMany(l =>
/// l.Cels)...Distinct()`).
fn distinct_buffers(sprite: &Sprite) -> Vec<std::sync::Arc<crate::buffer::PixelBuffer>> {
    let mut seen = HashSet::new();
    let mut buffers = Vec::new();
    for layer in sprite.pixel_layer_ids() {
        let Some(pixels) = sprite.pixel_layer(layer) else { continue };
        for (f, cel) in pixels.cels.iter().enumerate() {
            if let Some(cel) = cel
                && seen.insert(cel.image)
                && let Some(buffer) = sprite.get_buffer(layer, f as i32)
            {
                buffers.push(buffer.clone());
            }
        }
    }
    buffers
}

/// `ReduceColorsAsync`: a palette of at most `count` colours from every cel, each cel remapped to it, and the sprite's
/// palette replaced; recorded as one step.
pub fn reduce_colors(editor: &mut Editor, count: i32, dither: palettes::RemapDither, binary_alpha: bool) {
    let Some(sprite) = editor.sprite_mut() else { return };
    let buffers = distinct_buffers(sprite);
    let palette = palettes::from_images(buffers.iter().map(|b| &**b), count.max(1) as usize);
    let (w, h) = (sprite.width(), sprite.height());
    sprite.replace_content(w, h, |b| palettes::remap(b, &palette, dither, binary_alpha, None), Some(&|s: Option<&crate::selection::SelectionMask>| s.cloned()));
    sprite.palette = palette;
    editor.commit(&tr(text::Command_ReduceColors).replace("...", ""));
}

/// `RemapToPaletteAsync`: every cel remapped to the sprite's palette; recorded as one step.
pub fn remap_to_palette(editor: &mut Editor, dither: palettes::RemapDither, binary_alpha: bool) {
    let Some(sprite) = editor.sprite_mut() else { return };
    let palette = sprite.palette.clone();
    let (w, h) = (sprite.width(), sprite.height());
    sprite.replace_content(w, h, |b| palettes::remap(b, &palette, dither, binary_alpha, None), Some(&|s: Option<&crate::selection::SelectionMask>| s.cloned()));
    editor.commit(&tr(text::Palette_RemapSprite).replace("...", ""));
}

/// `SpriteSizeAsync`'s and `CanvasSizeAsync`'s end: recorded, and the view fitted to the new size (`NeedsFit`).
fn commit_resized(editor: &mut Editor, name: &str) {
    editor.commit(name);
    if let Some(view) = editor.view_mut() {
        view.needs_fit = true;
    }
    editor.invalidate_canvas(None);
}

/// `SpriteSizeAsync`: the sprite resized to `width` by `height` with `method`; nothing when the size is the same.
pub fn resize_sprite(editor: &mut Editor, width: i32, height: i32, method: crate::effects::ResizeMethod) {
    let Some(sprite) = editor.sprite_mut() else { return };
    if width == sprite.width() && height == sprite.height() {
        return;
    }
    sprite_ops::resize(sprite, width, height, method);
    commit_resized(editor, &tr(text::Command_SpriteSize).replace("...", ""));
}

/// `CanvasSizeAsync`: the canvas made `width` by `height`, the old one kept at the anchor (0 to 2 across and down);
/// nothing when the size is the same.
pub fn resize_canvas(editor: &mut Editor, width: i32, height: i32, anchor: (i32, i32)) {
    let Some(sprite) = editor.sprite_mut() else { return };
    if width == sprite.width() && height == sprite.height() {
        return;
    }
    let dx = (width - sprite.width()) * anchor.0 / 2;
    let dy = (height - sprite.height()) * anchor.1 / 2;
    sprite_ops::resize_canvas(sprite, width, height, dx, dy);
    commit_resized(editor, &tr(text::Command_CanvasSize).replace("...", ""));
}

/// `Math.Round(percent * 255 / 100.0)`, .NET's ties to even.
fn opacity_of_percent(percent: i32) -> i32 {
    (percent as f64 * 255.0 / 100.0).round_ties_even() as i32
}

/// `LayerPropertiesAsync`'s values.
#[derive(Clone, Debug, PartialEq)]
pub struct LayerProperties {
    pub name: String,
    /// 0 to 100.
    pub opacity: i32,
    pub blend: crate::layers::BlendMode,
    pub visible: bool,
    pub locked: bool,
}

/// `LayerPropertiesAsync`'s end: the layer (found again, as the history may have replaced it) takes the values, a
/// blank name keeping its own; recorded.
pub fn set_layer_properties(editor: &mut Editor, layer: LayerId, p: &LayerProperties) {
    let Some(sprite) = editor.sprite_mut() else { return };
    let Some(target) = sprite.find_layer_mut(layer) else { return };
    if !p.name.trim().is_empty() {
        target.name = p.name.trim().to_owned();
    }
    target.opacity = opacity_of_percent(p.opacity);
    target.blend = p.blend;
    target.visible = p.visible;
    target.locked = p.locked;
    sprite.touch();
    editor.commit(&tr(text::Command_LayerProperties).replace("...", ""));
}

/// `CelPropertiesAsync`'s live preview: the cel of `layer` at `frame` drawn at `percent` opacity, not recorded.
/// The preview is on view `view`'s sprite, active or not (the dialog keeps working on the sprite it was opened for).
pub fn preview_cel_opacity(editor: &mut Editor, view: u64, layer: LayerId, frame: i32, percent: i32) {
    let Some(v) = editor.view_by_id_mut(view) else { return };
    let Some(cel) = v.sprite.pixel_layer_mut(layer).and_then(|p| p.cels.get_mut(frame as usize)).and_then(|c| c.as_mut()) else { return };
    cel.opacity = opacity_of_percent(percent);
    v.sprite.touch();
    v.mark_dirty(None);
    editor.invalidate_canvas(None);
}

/// `TagAsync`'s values: frames 1-based as the boxes show them.
#[derive(Clone, Debug, PartialEq)]
pub struct TagProperties {
    pub name: String,
    pub from: i32,
    pub to: i32,
    pub direction: crate::layers::TagDirection,
    pub repeat: i32,
    pub color: u32,
}

/// `TagAsync.TagColors`: a new tag's colour, by how many tags there are.
pub const TAG_COLORS: [u32; 8] = [0xFF4A90D9, 0xFF3FB950, 0xFFE5534B, 0xFFD29922, 0xFFA371F7, 0xFF39C5CF, 0xFFDB61A2, 0xFF8B949E];

/// `TagAsync`'s end: tag `index` edited, or a new one added, its frames in order and its colour opaque; the tags sorted
/// by their first frame, the longer first; recorded as `title`.
pub fn set_tag(editor: &mut Editor, index: Option<usize>, p: &TagProperties, title: &str) {
    let Some(sprite) = editor.sprite_mut() else { return };
    let existing = index.filter(|&i| i < sprite.tags.len());
    let mut tag = existing.map(|i| sprite.tags[i].clone()).unwrap_or_default();
    if !p.name.trim().is_empty() {
        tag.name = p.name.trim().to_owned();
    }
    tag.from = p.from.min(p.to) - 1;
    tag.to = p.from.max(p.to) - 1;
    tag.direction = p.direction;
    tag.repeat = p.repeat;
    tag.color = p.color | 0xFF00_0000;
    match existing {
        Some(i) => sprite.tags[i] = tag,
        None => sprite.tags.push(tag),
    }
    sprite.tags.sort_by(|a, b| if a.from != b.from { a.from.cmp(&b.from) } else { b.to.cmp(&a.to) });
    sprite.touch();
    editor.commit(title);
}

/// `SliceDialog`'s values.
#[derive(Clone, Debug, PartialEq)]
pub struct SliceProperties {
    pub name: String,
    pub color: u32,
    pub bounds: (i32, i32, i32, i32),
    /// The 9-slice centre (x, y, width, height) when it is one.
    pub center: Option<(i32, i32, i32, i32)>,
    pub pivot: Option<(i32, i32)>,
}

/// `SliceDialog`'s end on slice `index`, while the sprite's slice list is still `list`: the values, the centre kept
/// within the slice; recorded. Returns whether it applied.
pub fn set_slice_properties(editor: &mut Editor, index: usize, list: u64, p: &SliceProperties) -> bool {
    let Some(sprite) = editor.sprite_mut() else { return false };
    if sprite.slice_list_id() != list {
        return false;
    }
    let Some(slice) = sprite.slices.get_mut(index) else { return false };
    if !p.name.trim().is_empty() {
        slice.name = p.name.trim().to_owned();
    }
    slice.color = p.color | 0xFF00_0000;
    let (x, y, w, h) = p.bounds;
    slice.bounds = crate::geometry::RectI::from_xywh(x, y, w, h);
    slice.center = p.center.map(|(cx, cy, cw, ch)| {
        let left = cx.min(w - 1);
        let top = cy.min(h - 1);
        crate::geometry::RectI::from_xywh(left, top, cw.clamp(1, (w - left).max(1)), ch.clamp(1, (h - top).max(1)))
    });
    slice.pivot = p.pivot.map(|(px, py)| crate::geometry::PointI::new(px, py));
    sprite.touch();
    editor.commit(tr(text::History_RenameSlice));
    true
}

/// `ToggleLayerLocked`: locks or unlocks a layer, dropping floating pixels first.
pub fn toggle_layer_locked(editor: &mut Editor, layer: LayerId) {
    editor.commit_floating();
    let Some(sprite) = editor.sprite_mut() else { return };
    let Some(l) = sprite.find_layer_mut(layer) else { return };
    l.locked = !l.locked;
    let locked = l.locked;
    sprite.touch();
    editor.commit(tr(if locked { text::History_LockLayer } else { text::History_UnlockLayer }));
}

/// A press on the timeline's tag row at `frame`: the smallest tag over it becomes the selected frames, the active frame
/// kept within it. Returns whether there was a tag.
pub fn select_tag(editor: &mut Editor, frame: i32) -> bool {
    let Some(sprite) = editor.sprite() else { return false };
    let Some((from, to)) = sprite.tags.iter().filter(|t| frame >= t.from && frame <= t.to).min_by_key(|t| t.to - t.from).map(|t| (t.from, t.to)) else {
        return false;
    };
    editor.commit_floating();
    let Some(sprite) = editor.sprite_mut() else { return false };
    let active = sprite.active_frame().clamp(from, to);
    sprite.set_range(from, to, active);
    let active = sprite.active_frame();
    editor.go_to_frame(active, false);
    if let Some(sprite) = editor.sprite_mut() {
        let active = sprite.active_frame();
        sprite.set_range(from, to, active);
    }
    true
}

/// `DropFrames`: the selected frames dragged to the gap before frame `gap` (the frame count for the end), moved, or
/// copied with Ctrl; they stay selected where they went. A move onto the frames themselves does nothing.
pub fn drop_frames(editor: &mut Editor, gap: i32, copy: bool) {
    let Some(sprite) = editor.sprite() else { return };
    let (from, to) = (sprite.range_from(), sprite.range_to());
    let count = to - from + 1;
    editor.commit_floating();
    editor.stop_playback();
    if copy {
        let Some(sprite) = editor.sprite_mut() else { return };
        sprite_ops::copy_frames(sprite, from, to, gap);
        let active = sprite.active_frame();
        editor.go_to_frame(active, false);
        if let Some(sprite) = editor.sprite_mut() {
            sprite.set_range(gap, gap + count - 1, gap);
        }
        editor.commit(tr(text::History_CopyFrames));
        return;
    }
    if gap >= from && gap <= to + 1 {
        return;
    }
    let Some(sprite) = editor.sprite_mut() else { return };
    sprite.move_frames(from, to, if gap > to { gap - count } else { gap });
    let start = sprite.range_from();
    editor.go_to_frame(start, false);
    if let Some(sprite) = editor.sprite_mut() {
        sprite.set_range(start, start + count - 1, start);
    }
    editor.commit(tr(text::History_MoveFrames));
}

/// `DropCels`: the active layer's selected cels dragged onto row `row` (top to bottom) starting at `frame`, moved, or
/// copied with Ctrl. Nothing happens on a row that isn't a pixel layer or on the cels' own place; a locked target, or
/// a locked source for a move, says so in the status bar instead.
pub fn drop_cels(editor: &mut Editor, row: usize, frame: i32, copy: bool) {
    let Some(sprite) = editor.sprite() else { return };
    let rows: Vec<LayerId> = sprite.root().rows(false).iter().map(|l| l.id).collect();
    let Some(source) = sprite.active_layer().filter(|&l| sprite.pixel_layer(l).is_some()) else { return };
    let Some(&target) = rows.get(row).filter(|&&l| sprite.pixel_layer(l).is_some()) else { return };
    if target == source && frame == sprite.range_from() {
        return;
    }
    if sprite.is_effectively_locked(target) || !copy && sprite.is_effectively_locked(source) {
        editor.set_status(Some(tr(text::Status_LayerLocked).to_owned()));
        return;
    }
    let (from, to) = (sprite.range_from(), sprite.range_to());
    let count = to - from + 1;
    editor.commit_floating();
    editor.stop_playback();
    let Some(sprite) = editor.sprite_mut() else { return };
    sprite_ops::move_cels(sprite, source, from, to, target, frame, copy);
    let start = frame.clamp(0, sprite.frame_count() - 1);
    editor.set_active_layer(target);
    editor.go_to_frame(start, false);
    if let Some(sprite) = editor.sprite_mut() {
        let last = (sprite.frame_count() - 1).min(start + count - 1);
        sprite.set_range(start, last, start);
    }
    editor.commit(tr(if copy { text::History_CopyCels } else { text::History_MoveCels }));
}

/// `SetFrameDuration`: frames `from` to `to` shown for `duration` ms (1 to 65535), recorded when one changed.
pub fn set_frame_duration(editor: &mut Editor, from: i32, to: i32, duration: i32) {
    let Some(sprite) = editor.sprite_mut() else { return };
    let duration = duration.clamp(1, 65535);
    let mut changed = false;
    for f in from.max(0)..=to {
        let Some(frame) = sprite.frames.get_mut(f as usize) else { break };
        if frame.duration == duration {
            continue;
        }
        frame.duration = duration;
        changed = true;
    }
    if changed {
        sprite.touch();
        editor.commit(tr(text::History_FrameDuration));
    }
}

/// `ToggleLayerVisible`: shows or hides a layer; with Alt (`solo`) shows only it (and the groups it is in, and what is
/// in it when it is a group), or, when it is shown alone already, everything again.
pub fn toggle_layer_visible(editor: &mut Editor, layer: LayerId, solo: bool) {
    editor.commit_floating();
    let Some(sprite) = editor.sprite_mut() else { return };
    if sprite.find_layer(layer).is_none() {
        return;
    }
    if solo {
        let is_group = sprite.find_layer(layer).is_some_and(Layer::is_group);
        let others: Vec<LayerId> = sprite
            .all_layers()
            .iter()
            .map(|l| l.id)
            .filter(|&l| l != layer && !(sprite.find_layer(l).is_some_and(Layer::is_group) && sprite.is_descendant_of(layer, l)) && !(is_group && sprite.is_descendant_of(l, layer)))
            .collect();
        let any_shown = others.iter().any(|&l| sprite.find_layer(l).is_some_and(|l| l.visible));
        for id in others {
            if let Some(l) = sprite.find_layer_mut(id) {
                l.visible = !any_shown;
            }
        }
        let mut at = Some(layer);
        while let Some(id) = at.filter(|&id| id != LayerId::ROOT) {
            if let Some(l) = sprite.find_layer_mut(id) {
                l.visible = true;
            }
            at = sprite.parent_of(id);
        }
        sprite.touch();
        editor.commit(tr(text::History_SoloLayer));
        return;
    }
    let Some(l) = sprite.find_layer_mut(layer) else { return };
    l.visible = !l.visible;
    let visible = l.visible;
    sprite.touch();
    editor.commit(tr(if visible { text::History_ShowLayer } else { text::History_HideLayer }));
}

/// `RunEffect`'s preview: view `view`'s sprite goes back to its last recorded state and `effect` runs over the cels of
/// `scope`. Returns whether anything changed; OK records it ([`Editor::commit_in`]), Cancel takes it back
/// ([`Editor::revert_in`]).
pub fn preview_effect(editor: &mut Editor, view: u64, scope: CelScope, effect: impl FnMut(&crate::PixelBuffer, Option<&[bool]>) -> crate::PixelBuffer) -> bool {
    let Some(v) = editor.view_by_id_mut(view) else { return false };
    v.sprite.revert();
    let changed = sprite_ops::apply(&mut v.sprite, scope, effect);
    v.mark_dirty(None);
    editor.invalidate_canvas(None);
    changed
}

/// `palette.ramp`'s change: the colours of a `steps` ramp from the foreground to the background that the palette
/// hasn't got go on its end, recorded as `history_name`.
pub fn add_ramp(editor: &mut Editor, steps: i32, history_name: &str) {
    let (from, to) = (editor.foreground(), editor.background());
    let Some(sprite) = editor.sprite_mut() else { return };
    for color in palettes::ramp(from, to, steps) {
        if !sprite.palette.contains(&color) {
            sprite.palette.push(color);
        }
    }
    editor.commit(history_name);
}

/// `TilemapDialogs.NewLayerAsync`'s change: a tilemap layer of `tile_width` x `tile_height` tiles (named "Tilemap n")
/// above the active layer, made active; the grid takes the tile size and the empty tile is the one to paint with.
pub fn new_tilemap_layer(editor: &mut Editor, tile_width: i32, tile_height: i32, history_name: &str) {
    editor.commit_floating();
    let Some(sprite) = editor.sprite_mut() else { return };
    let mut layer = sprite.create_pixel_layer(&unique_layer_name(sprite, tr(text::Layer_TilemapName)));
    let new = layer.id;
    if let Some(pixel) = layer.as_pixel_mut() {
        pixel.tileset = Some(crate::layers::Tileset::new(tile_width, tile_height));
    }
    let active = sprite.active_layer();
    sprite.add_layer(layer, active);
    sprite.set_active_layer(Some(new));
    editor.settings.grid_width = tile_width;
    editor.settings.grid_height = tile_height;
    editor.set_selected_tile(0);
    editor.commit(history_name);
}

/// `TilemapDialogs.ConvertAsync`'s change: the active pixel layer becomes a tilemap layer of `tile_width` x
/// `tile_height` tiles, cut from its pixels as the change is recorded; the grid takes the tile size and the first tile
/// is the one to paint with. Returns how many tiles were made, or `None` when the active layer is not a plain pixel
/// layer.
pub fn convert_to_tilemap(editor: &mut Editor, tile_width: i32, tile_height: i32, history_name: &str) -> Option<usize> {
    let sprite = editor.sprite()?;
    let layer = sprite.active_layer().filter(|&l| sprite.pixel_layer(l).is_some_and(|p| p.tileset.is_none()))?;
    editor.commit_floating();
    let sprite = editor.sprite_mut()?;
    let images: Vec<CelImageId> = sprite.pixel_layer(layer)?.cels.iter().flatten().map(|c| c.image).collect();
    sprite.pixel_layer_mut(layer)?.tileset = Some(crate::layers::Tileset::new(tile_width, tile_height));
    for image in images {
        if let Some(image) = sprite.image_mut(image) {
            image.map = None;
            image.rendered = None;
        }
    }
    editor.settings.grid_width = tile_width;
    editor.settings.grid_height = tile_height;
    editor.commit(history_name);
    let tiles = editor.sprite().and_then(|s| s.pixel_layer(layer)).and_then(|p| p.tileset.as_ref()).map_or(1, |t| t.tiles.len());
    editor.set_selected_tile(1.min(tiles as i32 - 1));
    Some(tiles - 1)
}

/// `UniqueLayerName`: the base name with the lowest number no layer has (`Layer 3`).
fn unique_layer_name(sprite: &Sprite, base: &str) -> String {
    let names: HashSet<String> = sprite.all_layers().iter().map(|l| l.name.clone()).collect();
    (1..).map(|i| format!("{base} {i}")).find(|n| !names.contains(n)).expect("a free name")
}

/// Commits a change to the whole sprite; the view fits it again (`NeedsFit`).
fn commit_and_fit(editor: &mut Editor, name: &str) {
    editor.commit(name);
    if let Some(view) = editor.view_mut() {
        view.needs_fit = true;
    }
}

/// `Whole`: an operation on the whole sprite.
fn whole(editor: &mut Editor, name: &str, action: impl FnOnce(&mut Sprite)) {
    let Some(sprite) = editor.sprite_mut() else { return };
    action(sprite);
    commit_and_fit(editor, name);
}

/// `LayerViaSelection`: copies, or moves, the selected pixels of the active cel to a new layer above it.
fn layer_via_selection(editor: &mut Editor, cut: bool) {
    let Some(sprite) = editor.sprite() else { return };
    let (Some(selection), Some(source)) = (sprite.selection.clone(), sprite.active_pixel_layer()) else { return };
    if cut && editor.editable_layer(false).is_none() {
        return;
    }
    let Some(sprite) = editor.sprite_mut() else { return };
    let frame = sprite.active_frame();
    let buffer = sprite.get_buffer(source, frame).cloned();
    let layer = sprite.create_pixel_layer(&unique_layer_name(sprite, tr(text::Layer_DefaultName)));
    let new = layer.id;
    sprite.add_layer(layer, Some(source));
    if let Some(buffer) = buffer {
        let mut copy = (*buffer).clone();
        for (i, &selected) in selection.data().iter().enumerate() {
            if !selected {
                copy.pixels_mut()[i] = 0;
            }
        }
        sprite.set_buffer(new, frame, Some(copy));
        if cut {
            let target = sprite.get_writable(source, frame);
            for (i, &selected) in selection.data().iter().enumerate() {
                if selected {
                    target.pixels_mut()[i] = 0;
                }
            }
        }
    }
    sprite.set_active_layer(Some(new));
    editor.commit(tr(if cut { text::Command_LayerViaCut } else { text::Command_LayerViaCopy }));
}

/// The children of a group, bottom to top, with whether each is an open group.
fn children(sprite: &Sprite, group: LayerId) -> Vec<(LayerId, bool)> {
    let list = if group == LayerId::ROOT {
        Some(&sprite.root().children)
    } else {
        sprite.find_layer(group).and_then(|l| match &l.kind {
            LayerKind::Group(g) => Some(&g.children),
            LayerKind::Pixel(_) => None,
        })
    };
    list.map(|c| c.iter().map(|l| (l.id, matches!(&l.kind, LayerKind::Group(g) if !g.collapsed))).collect()).unwrap_or_default()
}

/// `MoveLayer`: one step up or down the stack (at a group's edge it leaves the group, next to an open group it enters
/// it), or to the top or bottom of its group.
fn move_layer(editor: &mut Editor, direction: i32, to_end: bool) {
    let Some(sprite) = editor.sprite_mut() else { return };
    let Some(layer) = sprite.active_layer() else { return };
    let Some(parent) = sprite.parent_of(layer) else { return };
    let siblings = children(sprite, parent);
    let Some(index) = siblings.iter().position(|&(id, _)| id == layer).map(|i| i as i32) else { return };
    let count = siblings.len() as i32;
    if to_end {
        let target = if direction > 0 { count - 1 } else { 0 };
        if target == index {
            return;
        }
        sprite.move_layer(layer, parent, target);
    } else {
        let target = index + direction;
        if target < 0 || target >= count {
            // Out of the group, just above or below it.
            if parent == LayerId::ROOT {
                return;
            }
            let Some(grand) = sprite.parent_of(parent) else { return };
            let Some(group_index) = children(sprite, grand).iter().position(|&(id, _)| id == parent).map(|i| i as i32) else { return };
            sprite.move_layer(layer, grand, if direction > 0 { group_index + 1 } else { group_index });
        } else {
            match siblings[target as usize] {
                (group, true) if group != layer => {
                    let inside = children(sprite, group).len() as i32;
                    sprite.move_layer(layer, group, if direction > 0 { 0 } else { inside });
                }
                _ => {
                    sprite.move_layer(layer, parent, target);
                }
            }
        }
    }
    sprite.touch();
    editor.commit(tr(text::History_ReorderLayer));
}

/// `NewFrame`: a frame after the active one, empty or a copy (linked or not) of it, which becomes active.
fn new_frame(editor: &mut Editor, copy: bool, linked: bool, name: &str) {
    let Some(sprite) = editor.sprite_mut() else { return };
    let index = sprite.active_frame() + 1;
    let active = sprite.active_frame();
    sprite.insert_frame(index, copy.then_some(active), linked);
    sprite.set_active_frame(index, false);
    editor.commit(name);
    editor.go_to_frame(index, false);
}

/// `MoveFrames`: the selected frames one step left or right, still selected.
fn move_frames(editor: &mut Editor, direction: i32) {
    let Some(sprite) = editor.sprite_mut() else { return };
    let (from, to) = (sprite.range_from(), sprite.range_to());
    let active = sprite.active_frame() - from;
    sprite.move_frames(from, to, from + direction);
    sprite.set_range(from + direction, to + direction, from + direction + active);
    editor.commit(tr(text::History_MoveFrames));
}

/// `Instant`: a colour effect with no dialog, on the selected frames when there are several, else on the cel.
fn instant(editor: &mut Editor, name: &str, map: fn(u32) -> u32) {
    if editor.editable_layer(false).is_none() {
        return;
    }
    let Some(sprite) = editor.sprite_mut() else { return };
    let scope = if sprite.range_to() > sprite.range_from() { CelScope::SelectedFrames } else { CelScope::Cel };
    if sprite_ops::apply(sprite, scope, |b, mask| effects::map(b, mask, map)) {
        editor.commit(name);
    }
}

/// The distinct buffers of the pixel layers' cels, as C#'s `Select(c => c.Buffer).Distinct()`: linked cels and images
/// that share a buffer (`CelImage.Share`, copied frames and layers) count once.
fn cel_buffers(sprite: &Sprite) -> impl Iterator<Item = &crate::PixelBuffer> {
    let mut seen: HashSet<*const crate::PixelBuffer> = HashSet::new();
    let images: Vec<CelImageId> = sprite.pixel_layer_ids().into_iter().filter_map(|l| sprite.pixel_layer(l)).flat_map(|p| p.cels.iter().flatten().map(|c| c.image)).collect();
    images.into_iter().filter_map(move |i| sprite.image(i)).map(|i| &i.buffer).filter(move |b| seen.insert(std::sync::Arc::as_ptr(b))).map(|b| b.as_ref())
}

/// `SetPalette`: the colours without repeats, recorded under `name` (without its ellipsis).
pub fn set_palette(editor: &mut Editor, colors: Vec<u32>, name: &str) {
    editor.commit_floating();
    let Some(sprite) = editor.sprite_mut() else { return };
    let mut seen = HashSet::new();
    sprite.palette = colors.into_iter().filter(|c| seen.insert(*c)).collect();
    editor.commit(&name.replace("...", ""));
}

/// `RemovePaletteColor`.
pub fn remove_palette_color(editor: &mut Editor, index: usize) {
    if editor.sprite().is_none_or(|s| index >= s.palette.len()) {
        return;
    }
    editor.commit_floating();
    if let Some(sprite) = editor.sprite_mut() {
        sprite.palette.remove(index);
    }
    editor.commit(tr(text::Palette_RemoveColor));
}

/// `ReplacePaletteColor`: palette colour `index` becomes `color`, and the pixels of unlocked layers that used it
/// (matched without alpha) take it too, keeping their own alpha unless the new colour is translucent; the foreground
/// and background follow.
pub fn replace_palette_color(editor: &mut Editor, index: usize, color: u32) {
    if editor.sprite().is_none_or(|s| index >= s.palette.len() || s.palette[index] == color) {
        return;
    }
    editor.commit_floating();
    let Some(sprite) = editor.sprite_mut() else { return };
    let old = sprite.palette[index];
    sprite.palette[index] = color;
    let mut done = HashSet::new();
    for layer in sprite.pixel_layer_ids() {
        if sprite.is_effectively_locked(layer) {
            continue;
        }
        for frame in 0..sprite.frame_count() {
            let Some(cel) = sprite.get_cel(layer, frame) else { continue };
            if !done.insert(cel.image) {
                continue;
            }
            let uses = sprite.get_buffer(layer, frame).is_some_and(|b| b.pixels().iter().any(|&p| p >> 24 != 0 && (p & 0xFF_FFFF) == (old & 0xFF_FFFF)));
            if !uses {
                continue;
            }
            let target = sprite.get_writable(layer, frame);
            for p in target.pixels_mut() {
                if *p >> 24 != 0 && (*p & 0xFF_FFFF) == (old & 0xFF_FFFF) {
                    *p = if color >> 24 == 255 { (color & 0xFF_FFFF) | (*p & 0xFF00_0000) } else { color };
                }
            }
        }
    }
    if editor.foreground() == old {
        editor.set_foreground(color);
    }
    if editor.background() == old {
        editor.set_background(color);
    }
    editor.commit(tr(text::History_EditPaletteColor));
}

/// `LayersPanel.DropLayer`: a dragged layer goes to a slot between the listed rows: above the row at that slot (in
/// that row's group), or below everything at the root's bottom. Dropping it on itself, into itself, or just below
/// itself in the same group leaves it. Returns whether it moved.
pub fn drop_layer(editor: &mut Editor, layer: LayerId, slot: usize) -> bool {
    let Some(sprite) = editor.sprite() else { return false };
    if sprite.find_layer(layer).is_none() {
        return false;
    }
    let rows: Vec<LayerId> = sprite.root().rows(false).iter().map(|l| l.id).collect();
    let slot = slot.min(rows.len());
    let target = rows.get(slot).copied();
    let is_group = sprite.find_layer(layer).is_some_and(Layer::is_group);
    if target == Some(layer) || target.is_some_and(|t| is_group && sprite.is_descendant_of(t, layer)) {
        return false;
    }
    if slot > 0 && rows[slot - 1] == layer && target.is_none_or(|t| sprite.parent_of(t) == sprite.parent_of(layer)) {
        return false;
    }
    editor.commit_floating();
    let Some(sprite) = editor.sprite_mut() else { return false };
    let (parent, index) = match target {
        None => (LayerId::ROOT, 0),
        Some(t) => {
            let parent = sprite.parent_of(t).unwrap_or(LayerId::ROOT);
            // The target's place without the dragged layer, as C# finds it after `RemoveLayer`.
            let index = children(sprite, parent).iter().filter(|&&(id, _)| id != layer).position(|&(id, _)| id == t).map_or(0, |i| i as i32 + 1);
            (parent, index)
        }
    };
    sprite.move_layer(layer, parent, index);
    sprite.set_active_layer(Some(layer));
    editor.commit(tr(text::History_ReorderLayer));
    true
}

fn sort_palette(editor: &mut Editor, by: SortBy, name: &str) {
    let Some(sprite) = editor.sprite() else { return };
    let sorted = palettes::sort(&sprite.palette, by);
    set_palette(editor, sorted, name);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::ToolManager;

    fn names(editor: &Editor) -> Vec<String> {
        editor.sprite().unwrap().root().rows(false).iter().map(|l| l.name.clone()).collect()
    }

    fn sprite_with_frames(frames: i32) -> (Editor, ToolManager) {
        let mut editor = Editor::new(crate::settings::EditorSettings::default());
        let mut tools = ToolManager::new();
        let mut sprite = Sprite::create(4, 4, "s", "A", 0);
        for f in 1..frames {
            sprite.insert_frame(f, None, false);
        }
        for (f, frame) in sprite.frames.iter_mut().enumerate() {
            frame.duration = 100 + f as i32;
        }
        tools.open_sprite(&mut editor, sprite, None);
        (editor, tools)
    }

    fn durations(editor: &Editor) -> Vec<i32> {
        editor.sprite().unwrap().frames.iter().map(|f| f.duration).collect()
    }

    #[test]
    fn a_new_sprite_copies_its_first_frame_into_the_others() {
        let sprite = new_sprite(8, 4, "t", "L", 0xFF11_2233, &[1, 2, 3], 3);
        assert_eq!((sprite.width(), sprite.height(), sprite.frame_count(), sprite.active_frame()), (8, 4, 3, 0));
        assert_eq!(sprite.palette, [1, 2, 3]);
        let layer = sprite.active_layer().unwrap();
        let last = sprite.get_buffer(layer, 2).unwrap();
        assert!(last.pixels().iter().all(|&p| p == 0xFF11_2233));
        assert!(!sprite.is_linked(layer, 2));
    }

    #[test]
    fn the_canvas_grows_about_its_anchor_and_the_view_fits() {
        let (mut editor, _tools) = sprite_with_frames(1);
        resize_canvas(&mut editor, 8, 6, (1, 2));
        let s = editor.sprite().unwrap();
        assert_eq!((s.width(), s.height()), (8, 6));
        assert!(editor.view().unwrap().needs_fit);
        // The same size: nothing recorded.
        let before = editor.sprite().unwrap().history().revision();
        resize_canvas(&mut editor, 8, 6, (0, 0));
        assert_eq!(editor.sprite().unwrap().history().revision(), before);
    }

    #[test]
    fn reducing_colours_replaces_the_palette() {
        let (mut editor, _tools) = sprite_with_frames(1);
        let sprite = editor.sprite_mut().unwrap();
        let layer = sprite.active_layer().unwrap();
        let mut b = crate::buffer::PixelBuffer::new(4, 4);
        for (i, p) in b.pixels_mut().iter_mut().enumerate() {
            *p = 0xFF00_0000 | (i as u32 * 0x0F0F0F);
        }
        sprite.set_buffer(layer, 0, Some(b));
        reduce_colors(&mut editor, 4, palettes::RemapDither::None, true);
        let s = editor.sprite().unwrap();
        assert!(s.palette.len() <= 4 && !s.palette.is_empty());
        let cel = s.get_buffer(layer, 0).unwrap();
        assert!(cel.pixels().iter().all(|p| s.palette.contains(p)));
    }

    #[test]
    fn a_tag_keeps_its_frames_in_order_and_the_tags_sort() {
        let (mut editor, _tools) = sprite_with_frames(6);
        let p = TagProperties { name: " walk ".into(), from: 5, to: 3, direction: crate::layers::TagDirection::PingPong, repeat: 2, color: 0x0011_2233 };
        set_tag(&mut editor, None, &p, "New Tag");
        let q = TagProperties { name: "".into(), from: 1, to: 6, ..p.clone() };
        set_tag(&mut editor, None, &q, "New Tag");
        let tags = &editor.sprite().unwrap().tags;
        assert_eq!(tags.iter().map(|t| (t.from, t.to)).collect::<Vec<_>>(), [(0, 5), (2, 4)]);
        assert_eq!((tags[1].name.as_str(), tags[1].color, tags[1].repeat), ("walk", 0xFF11_2233, 2));
        // Edited in place.
        set_tag(&mut editor, Some(1), &TagProperties { name: "run".into(), ..p }, "Tag Properties");
        assert_eq!(editor.sprite().unwrap().tags[1].name, "run");
    }

    #[test]
    fn layer_properties_round_the_opacity_and_keep_a_name_given_blank() {
        let (mut editor, _tools) = sprite_with_frames(1);
        let layer = editor.sprite().unwrap().active_layer().unwrap();
        let name = editor.sprite().unwrap().find_layer(layer).unwrap().name.clone();
        let p = LayerProperties { name: "  ".into(), opacity: 50, blend: crate::layers::BlendMode::Multiply, visible: false, locked: true };
        set_layer_properties(&mut editor, layer, &p);
        let l = editor.sprite().unwrap().find_layer(layer).unwrap();
        // 127.5 rounds to even.
        assert_eq!((l.name.clone(), l.opacity, l.visible, l.locked), (name, 128, false, true));
    }

    #[test]
    fn dragged_frames_move_to_the_gap_or_copy_there() {
        let (mut editor, _tools) = sprite_with_frames(5);
        let sprite = editor.sprite_mut().unwrap();
        sprite.set_range(1, 2, 1);
        // To the end: the gap after the last frame.
        drop_frames(&mut editor, 5, false);
        assert_eq!(durations(&editor), [100, 103, 104, 101, 102]);
        let s = editor.sprite().unwrap();
        assert_eq!((s.range_from(), s.range_to(), s.active_frame()), (3, 4, 3));
        // Onto themselves: nothing.
        drop_frames(&mut editor, 4, false);
        assert_eq!(durations(&editor), [100, 103, 104, 101, 102]);
        // Copied to the start.
        drop_frames(&mut editor, 0, true);
        assert_eq!(durations(&editor), [101, 102, 100, 103, 104, 101, 102]);
        let s = editor.sprite().unwrap();
        assert_eq!((s.range_from(), s.range_to(), s.active_frame()), (0, 1, 0));
    }

    #[test]
    fn a_tag_press_selects_its_frames() {
        let (mut editor, _tools) = sprite_with_frames(6);
        let sprite = editor.sprite_mut().unwrap();
        sprite.tags.push(crate::layers::Tag { name: "long".into(), from: 0, to: 4, ..Default::default() });
        sprite.tags.push(crate::layers::Tag { name: "short".into(), from: 2, to: 3, ..Default::default() });
        sprite.set_active_frame(5, false);
        // The smallest tag over the frame; the active frame comes into it.
        assert!(select_tag(&mut editor, 3));
        let s = editor.sprite().unwrap();
        assert_eq!((s.range_from(), s.range_to(), s.active_frame()), (2, 3, 3));
        assert!(select_tag(&mut editor, 0));
        let s = editor.sprite().unwrap();
        assert_eq!((s.range_from(), s.range_to(), s.active_frame()), (0, 4, 3));
        assert!(!select_tag(&mut editor, 5));
    }

    #[test]
    fn a_locked_layer_takes_no_dropped_cels() {
        let (mut editor, _tools) = sprite_with_frames(3);
        let sprite = editor.sprite_mut().unwrap();
        let layer = sprite.active_layer().unwrap();
        sprite.set_buffer(layer, 0, Some(crate::buffer::PixelBuffer::new(4, 4)));
        sprite.set_range(0, 0, 0);
        toggle_layer_locked(&mut editor, layer);
        assert!(editor.sprite().unwrap().find_layer(layer).unwrap().locked);
        drop_cels(&mut editor, 0, 1, false);
        assert_eq!(editor.status(), Some(tr(text::Status_LayerLocked)));
        // Unlocked, the cel moves to frame 2 and stays selected there.
        toggle_layer_locked(&mut editor, layer);
        drop_cels(&mut editor, 0, 2, false);
        let s = editor.sprite().unwrap();
        let cels = &s.pixel_layer(layer).unwrap().cels;
        assert!(cels[0].is_none() && cels[2].is_some());
        assert_eq!((s.range_from(), s.range_to(), s.active_frame()), (2, 2, 2));
    }

    #[test]
    fn a_dropped_layer_goes_above_the_row_at_its_slot() {
        let mut editor = Editor::new(crate::settings::EditorSettings::default());
        let mut tools = ToolManager::new();
        tools.open_sprite(&mut editor, Sprite::create(4, 4, "s", "A", 0), None);
        for name in ["B", "C"] {
            let sprite = editor.sprite_mut().unwrap();
            let layer = sprite.create_pixel_layer(name);
            let id = layer.id;
            let active = sprite.active_layer();
            sprite.add_layer(layer, active);
            sprite.set_active_layer(Some(id));
        }
        // Rows top to bottom: C, B, A.
        assert_eq!(names(&editor), ["C", "B", "A"]);
        let a = editor.sprite().unwrap().root().rows(false)[2].id;
        // Slot 0: above C.
        assert!(drop_layer(&mut editor, a, 0));
        assert_eq!(names(&editor), ["A", "C", "B"]);
        // Just below itself: stays.
        assert!(!drop_layer(&mut editor, a, 1));
        // Past the last row: the bottom.
        assert!(drop_layer(&mut editor, a, 3));
        assert_eq!(names(&editor), ["C", "B", "A"]);
    }

    #[test]
    fn a_commit_to_a_full_history_still_moves_its_revision() {
        // The panels' pictures are keyed on the revision: the index stops moving once the oldest states are dropped.
        let mut editor = Editor::new(crate::settings::EditorSettings::default());
        let mut tools = ToolManager::new();
        tools.open_sprite(&mut editor, Sprite::create(4, 4, "s", "A", 0), None);
        let max = editor.sprite().unwrap().history().max_states();
        for _ in 0..max + 5 {
            editor.commit("step");
        }
        let (index, revision) = { let h = editor.sprite().unwrap().history(); (h.index(), h.revision()) };
        editor.commit("step");
        let h = editor.sprite().unwrap().history();
        assert_eq!(h.index(), index);
        assert_ne!(h.revision(), revision);
    }

    #[test]
    fn alt_on_an_eye_shows_only_that_layer_then_all_again() {
        let mut editor = Editor::new(crate::settings::EditorSettings::default());
        let mut tools = ToolManager::new();
        tools.open_sprite(&mut editor, Sprite::create(4, 4, "s", "A", 0), None);
        for name in ["B", "C"] {
            let sprite = editor.sprite_mut().unwrap();
            let layer = sprite.create_pixel_layer(name);
            let id = layer.id;
            let active = sprite.active_layer();
            sprite.add_layer(layer, active);
            sprite.set_active_layer(Some(id));
        }
        let visible = |e: &Editor| e.sprite().unwrap().root().rows(false).iter().map(|l| l.visible).collect::<Vec<_>>();
        let b = editor.sprite().unwrap().root().rows(false)[1].id;
        toggle_layer_visible(&mut editor, b, true);
        assert_eq!(visible(&editor), [false, true, false]);
        toggle_layer_visible(&mut editor, b, true);
        assert_eq!(visible(&editor), [true, true, true]);
        toggle_layer_visible(&mut editor, b, false);
        assert_eq!(visible(&editor), [true, false, true]);
        assert_eq!(editor.sprite().unwrap().history().names().last(), Some(tr(text::History_HideLayer)));
    }

    /// A 4 x 2 sprite: red on the left half, blue on the right.
    fn two_colour_sprite() -> (Editor, ToolManager) {
        let mut buffer = crate::PixelBuffer::new(4, 2);
        for y in 0..2 {
            for x in 0..4 {
                buffer.set(x, y, if x < 2 { 0xFFFF_0000 } else { 0xFF00_00FF });
            }
        }
        let mut editor = Editor::new(crate::settings::EditorSettings::default());
        let mut tools = ToolManager::new();
        tools.open_sprite(&mut editor, Sprite::from_buffer(buffer, "s", "A"), None);
        (editor, tools)
    }

    #[test]
    fn a_new_tilemap_layer_goes_above_the_active_one_with_the_grid_its_size() {
        let (mut editor, _tools) = two_colour_sprite();
        new_tilemap_layer(&mut editor, 8, 6, "New Tilemap Layer");
        let sprite = editor.sprite().unwrap();
        let active = sprite.active_layer().unwrap();
        let layer = sprite.pixel_layer(active).unwrap();
        let set = layer.tileset.as_ref().unwrap();
        assert_eq!((set.tile_width, set.tile_height, set.tiles.len()), (8, 6, 1));
        assert_eq!(names(&editor), [format!("{} 1", tr(text::Layer_TilemapName)), "A".to_owned()]);
        assert_eq!((editor.settings.grid_width, editor.settings.grid_height, editor.selected_tile()), (8, 6, 0));
        assert_eq!(editor.sprite().unwrap().history().names().last(), Some("New Tilemap Layer"));
    }

    #[test]
    fn converting_cuts_the_layer_into_tiles_and_picks_the_first() {
        let (mut editor, _tools) = two_colour_sprite();
        assert_eq!(convert_to_tilemap(&mut editor, 2, 2, "Convert"), Some(2));
        let sprite = editor.sprite().unwrap();
        let layer = sprite.active_layer().unwrap();
        let set = sprite.pixel_layer(layer).unwrap().tileset.as_ref().unwrap();
        assert_eq!(set.tiles.len(), 3);
        assert_eq!((editor.settings.grid_width, editor.settings.grid_height, editor.selected_tile()), (2, 2, 1));
        // The pixels stay as they were, now drawn from the tiles.
        let buffer = sprite.get_buffer(layer, 0).unwrap();
        assert_eq!((buffer.get(0, 0), buffer.get(3, 1)), (0xFFFF_0000, 0xFF00_00FF));
        // A tilemap layer isn't converted again.
        assert_eq!(convert_to_tilemap(&mut editor, 2, 2, "Convert"), None);
    }

    #[test]
    fn an_effect_preview_starts_from_the_recorded_state_each_time_and_cancel_puts_it_back() {
        let (mut editor, _tools) = two_colour_sprite();
        let view = editor.view().unwrap().id();
        let before = editor.sprite().unwrap().history().index();
        let invert = |b: &crate::PixelBuffer, m: Option<&[bool]>| crate::effects::map(b, m, crate::effects::invert);
        assert!(preview_effect(&mut editor, view, CelScope::Cel, invert));
        // A second preview starts again from the recorded pixels, not from the first preview's.
        assert!(preview_effect(&mut editor, view, CelScope::Cel, invert));
        let layer = editor.sprite().unwrap().active_layer().unwrap();
        assert_eq!(editor.sprite().unwrap().get_buffer(layer, 0).unwrap().get(0, 0), crate::effects::invert(0xFFFF_0000));
        // An effect that changes nothing says so.
        assert!(!preview_effect(&mut editor, view, CelScope::Cel, |b, _| b.clone()));
        editor.revert_in(view);
        assert_eq!(editor.sprite().unwrap().get_buffer(layer, 0).unwrap().get(0, 0), 0xFFFF_0000);
        assert_eq!(editor.sprite().unwrap().history().index(), before);
        preview_effect(&mut editor, view, CelScope::Cel, invert);
        editor.commit_in(view, "Invert");
        assert_eq!(editor.sprite().unwrap().history().names().last(), Some("Invert"));
    }

    #[test]
    fn a_ramp_adds_only_the_colours_the_palette_hasnt_got() {
        let (mut editor, _tools) = two_colour_sprite();
        editor.set_foreground(0xFF00_0000);
        editor.set_background(0xFFFF_FFFF);
        editor.sprite_mut().unwrap().palette = vec![0xFFFF_FFFF];
        add_ramp(&mut editor, 3, "Ramp");
        let palette = editor.sprite().unwrap().palette.clone();
        let ramp = palettes::ramp(0xFF00_0000, 0xFFFF_FFFF, 3);
        assert_eq!(palette.len(), 1 + ramp.iter().filter(|&&c| c != 0xFFFF_FFFF).count());
        assert_eq!(palette[0], 0xFFFF_FFFF);
        assert_eq!(editor.sprite().unwrap().history().names().last(), Some("Ramp"));
    }
}

