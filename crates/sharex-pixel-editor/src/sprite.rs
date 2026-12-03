//! The pixel art document (`Core/Sprite.cs`): layers and frames whose intersections are cels, plus tags, slices, a
//! palette and a selection, with its undo history.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::buffer::PixelBuffer;
use crate::dotnet::clamp;
use crate::geometry::RectI;
use crate::history::History;
use crate::layers::{Cel, CelImage, CelImageId, FrameInfo, GroupLayer, Layer, LayerId, LayerKind, PixelLayer, Slice, Tag};
use crate::selection::SelectionMask;

/// Maps the selection for [`Sprite::replace_content`].
pub type SelectionMap = dyn Fn(Option<&SelectionMask>) -> Option<SelectionMask>;

/// Everything the history saves of a sprite. Pixel buffers are shared with the live sprite.
#[derive(Clone, Debug)]
pub struct SpriteState {
    pub width: i32,
    pub height: i32,
    pub root: GroupLayer,
    /// The images the cels of `root` use, and only those.
    pub images: BTreeMap<CelImageId, CelImage>,
    pub frames: Vec<FrameInfo>,
    pub tags: Vec<Tag>,
    pub slices: Vec<Slice>,
    pub palette: Vec<u32>,
    pub selection: Option<Arc<SelectionMask>>,
    pub active_layer_id: LayerId,
    pub active_frame: i32,
    pub range_from: i32,
    pub range_to: i32,
}

impl SpriteState {
    /// The buffer of every cel, in layer drawing order then frame order; a shared buffer comes once per cel.
    pub fn buffers(&self) -> impl Iterator<Item = &Arc<PixelBuffer>> {
        self.root
            .descendants()
            .into_iter()
            .filter_map(|l| l.as_pixel())
            .flat_map(|p| p.cels.iter().flatten())
            .filter_map(|cel| self.images.get(&cel.image).map(|i| &i.buffer))
    }
}

/// A pixel art document.
#[derive(Debug)]
pub struct Sprite {
    next_layer_id: i32,
    next_image_id: u32,
    width: i32,
    height: i32,
    root: GroupLayer,
    images: BTreeMap<CelImageId, CelImage>,
    pub frames: Vec<FrameInfo>,
    pub tags: Vec<Tag>,
    pub slices: Vec<Slice>,
    pub palette: Vec<u32>,
    pub selection: Option<Arc<SelectionMask>>,
    active_layer: Option<LayerId>,
    active_frame: i32,
    range_from: i32,
    range_to: i32,
    pub title: String,
    pub file_path: Option<PathBuf>,
    history: History,
    version: u64,
    slice_list: u64,
}

/// Hands out the identities of slice lists ([`Sprite::slice_list_id`]).
static NEXT_SLICE_LIST: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

fn new_slice_list_id() -> u64 {
    NEXT_SLICE_LIST.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

impl Sprite {
    pub const MAX_SIZE: i32 = 8192;

    /// An empty sprite with one frame and no layers; the size is clamped to 1..[`Sprite::MAX_SIZE`].
    pub fn new(width: i32, height: i32) -> Self {
        Self {
            next_layer_id: 1,
            next_image_id: 0,
            width: width.clamp(1, Self::MAX_SIZE),
            height: height.clamp(1, Self::MAX_SIZE),
            root: GroupLayer::default(),
            images: BTreeMap::new(),
            frames: vec![FrameInfo::default()],
            tags: Vec::new(),
            slices: Vec::new(),
            palette: Vec::new(),
            selection: None,
            active_layer: None,
            active_frame: 0,
            range_from: 0,
            range_to: 0,
            title: String::new(),
            file_path: None,
            history: History::new(),
            version: 0,
            slice_list: new_slice_list_id(),
        }
    }

    /// A new sprite with one transparent layer, filled with `background` when it is not transparent.
    pub fn create(width: i32, height: i32, title: &str, layer_name: &str, background: u32) -> Self {
        let mut sprite = Sprite::new(width, height);
        sprite.title = title.to_owned();
        let layer = sprite.create_pixel_layer(layer_name);
        let id = layer.id;
        sprite.add_layer(layer, None);
        sprite.active_layer = Some(id);
        if background >> 24 != 0 {
            sprite.get_writable(id, 0).fill(background);
        }
        sprite
    }

    /// A single-layer, single-frame sprite from an image.
    pub fn from_buffer(buffer: PixelBuffer, title: &str, layer_name: &str) -> Self {
        let mut sprite = Sprite::new(buffer.width(), buffer.height());
        sprite.title = title.to_owned();
        let layer = sprite.create_pixel_layer(layer_name);
        let id = layer.id;
        sprite.add_layer(layer, None);
        sprite.active_layer = Some(id);
        let image = sprite.add_image(CelImage::new(buffer));
        sprite.pixel_layer_mut(id).expect("just added").cels[0] = Some(Cel::new(image));
        sprite
    }

    pub fn width(&self) -> i32 {
        self.width
    }

    pub fn height(&self) -> i32 {
        self.height
    }

    pub fn bounds(&self) -> RectI {
        RectI::new(0, 0, self.width, self.height)
    }

    pub fn root(&self) -> &GroupLayer {
        &self.root
    }

    pub fn root_mut(&mut self) -> &mut GroupLayer {
        &mut self.root
    }

    pub fn history(&self) -> &History {
        &self.history
    }

    /// For the settings that need no sprite: [`History::max_states`], marking saved or modified.
    pub fn history_mut(&mut self) -> &mut History {
        &mut self.history
    }

    pub fn is_dirty(&self) -> bool {
        self.history.is_modified()
    }

    /// Grows with every change; caches compare it to know when they are stale.
    pub fn version(&self) -> u64 {
        self.version
    }

    pub fn touch(&mut self) {
        self.version += 1;
    }

    /// Stands for the identity of the C# slice objects: it changes whenever the C# code gives the sprite a new list of
    /// new slice objects (restoring a history state, adopting a loaded file, clearing them) or removes one, so
    /// something holding on to a slice by its index can tell that it may no longer be that slice
    /// (`Slices.Contains(slice)`). Call [`Sprite::renew_slice_list`] after removing a slice.
    pub fn slice_list_id(&self) -> u64 {
        self.slice_list
    }

    pub fn renew_slice_list(&mut self) {
        self.slice_list = new_slice_list_id();
    }

    /// The file name when the sprite has a path, else its title.
    pub fn display_name(&self) -> String {
        match &self.file_path {
            Some(path) if !path.as_os_str().is_empty() => {
                Path::new(path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
            }
            _ => self.title.clone(),
        }
    }

    // ------------------------------------------------------------------ frames

    pub fn active_frame(&self) -> i32 {
        self.active_frame
    }

    /// First and last frame of the range selected in the timeline; it always holds the active frame.
    pub fn range_from(&self) -> i32 {
        self.range_from
    }

    pub fn range_to(&self) -> i32 {
        self.range_to
    }

    pub fn frame_count(&self) -> i32 {
        self.frames.len() as i32
    }

    pub fn set_active_frame(&mut self, frame: i32, extend_range: bool) {
        let frame = clamp(frame, 0, self.frame_count() - 1);
        if extend_range {
            let anchor = if self.active_frame == self.range_from { self.range_to } else { self.range_from };
            self.range_from = anchor.min(frame);
            self.range_to = anchor.max(frame);
        } else {
            self.range_from = frame;
            self.range_to = frame;
        }
        self.active_frame = frame;
    }

    pub fn set_range(&mut self, from: i32, to: i32, active: i32) {
        let last = self.frame_count() - 1;
        self.range_from = clamp(from.min(to), 0, last);
        self.range_to = clamp(from.max(to), 0, last);
        self.active_frame = clamp(active, self.range_from, self.range_to);
    }

    // ------------------------------------------------------------------ frame operations

    /// Inserts a frame at `index` (clamped). With `copy_from` (an index before the insertion) its duration and cels are
    /// copied: each cel gets its own image sharing the pixels, or the same image when `linked`. Without it the frame is
    /// empty and takes the duration of the frame before it. Tags at or after the index move along.
    pub fn insert_frame(&mut self, index: i32, copy_from: Option<i32>, linked: bool) {
        let index = clamp(index, 0, self.frame_count()) as usize;
        let info = match copy_from {
            Some(source) => self.frames[source as usize],
            None => FrameInfo { duration: self.frames[clamp(index as i32 - 1, 0, self.frame_count() - 1) as usize].duration },
        };
        self.frames.insert(index, info);
        // The new cel of every pixel layer, in drawing order, worked out before any layer changes.
        let mut new_cels = Vec::new();
        for id in self.pixel_layer_ids() {
            let original = copy_from.and_then(|from| self.pixel_layer(id).and_then(|p| p.cels.get(from as usize).copied().flatten()));
            new_cels.push(original.map(|cel| {
                let image = if linked { cel.image } else { self.share_image(cel.image).expect("cel image") };
                Cel { image, opacity: cel.opacity }
            }));
        }
        let mut new_cels = new_cels.into_iter();
        visit_drawing_order_mut(&mut self.root, &mut |layer| {
            if let Some(pixels) = layer.as_pixel_mut() {
                pixels.cels.insert(index, new_cels.next().flatten());
            }
        });
        let index = index as i32;
        for tag in &mut self.tags {
            if tag.from >= index {
                tag.from += 1;
            }
            if tag.to >= index {
                tag.to += 1;
            }
        }
        self.touch();
    }

    /// Removes frames `from..=to` (clamped). A sprite keeps at least one frame: removing them all keeps the last one,
    /// emptied. Tags shrink, move along or go, and the frame after the removed ones becomes active.
    pub fn remove_frames(&mut self, from: i32, to: i32) {
        let from = clamp(from, 0, self.frame_count() - 1);
        let mut to = clamp(to, from, self.frame_count() - 1);
        let mut count = to - from + 1;
        if count >= self.frame_count() {
            count = self.frame_count() - 1;
            to = from + count - 1;
            visit_drawing_order_mut(&mut self.root, &mut |layer| {
                if let Some(last) = layer.as_pixel_mut().and_then(|p| p.cels.last_mut()) {
                    *last = None;
                }
            });
            if count <= 0 {
                self.touch();
                return;
            }
        }
        let range = from as usize..(from + count) as usize;
        self.frames.drain(range.clone());
        visit_drawing_order_mut(&mut self.root, &mut |layer| {
            if let Some(pixels) = layer.as_pixel_mut() {
                pixels.cels.drain(range.clone());
            }
        });
        self.tags.retain_mut(|tag| {
            let new_from = if tag.from > to { tag.from - count } else { tag.from.min(from) };
            let new_to = if tag.to > to {
                tag.to - count
            } else if tag.to >= from {
                from - 1
            } else {
                tag.to
            };
            if new_to < new_from {
                return false;
            }
            tag.from = new_from;
            tag.to = new_to;
            true
        });
        self.set_active_frame(from.min(self.frame_count() - 1), false);
        self.touch();
    }

    /// Moves frames `from..=to` so they start at `target`, an index in the list without them. The range selects them.
    pub fn move_frames(&mut self, from: i32, to: i32, target: i32) {
        let count = to - from + 1;
        let target = clamp(target, 0, self.frame_count() - count);
        if target == from {
            return;
        }
        let (f, n, t) = (from as usize, count as usize, target as usize);
        let block: Vec<FrameInfo> = self.frames.drain(f..f + n).collect();
        self.frames.splice(t..t, block);
        visit_drawing_order_mut(&mut self.root, &mut |layer| {
            if let Some(pixels) = layer.as_pixel_mut() {
                let cels: Vec<Option<Cel>> = pixels.cels.drain(f..f + n).collect();
                pixels.cels.splice(t..t, cels);
            }
        });
        self.set_range(target, target + count - 1, target);
        self.touch();
    }

    /// Reverses the order of frames `from..=to`.
    pub fn reverse_frames(&mut self, from: i32, to: i32) {
        let range = from as usize..(to + 1) as usize;
        self.frames[range.clone()].reverse();
        visit_drawing_order_mut(&mut self.root, &mut |layer| {
            if let Some(pixels) = layer.as_pixel_mut() {
                pixels.cels[range.clone()].reverse();
            }
        });
        self.touch();
    }

    /// The length of the whole animation in milliseconds.
    pub fn total_duration(&self) -> i32 {
        self.frames.iter().map(|f| f.duration).sum()
    }

    /// The shortest tag holding a frame (the first of equally short ones).
    pub fn tag_at(&self, frame: i32) -> Option<&Tag> {
        let mut best: Option<&Tag> = None;
        for tag in self.tags.iter().filter(|t| frame >= t.from && frame <= t.to) {
            if best.is_none_or(|b| tag.to - tag.from < b.to - b.from) {
                best = Some(tag);
            }
        }
        best
    }

    // ------------------------------------------------------------------ layers

    pub fn active_layer(&self) -> Option<LayerId> {
        self.active_layer
    }

    /// Sets the active layer without checking that it exists, as the C# property does.
    pub fn set_active_layer(&mut self, layer: Option<LayerId>) {
        self.active_layer = layer;
    }

    /// The active layer when it is a pixel layer.
    pub fn active_pixel_layer(&self) -> Option<LayerId> {
        self.active_layer.filter(|&id| self.find_layer(id).is_some_and(|l| l.as_pixel().is_some()))
    }

    /// Every layer in drawing order (bottom to top), a group after its children.
    pub fn all_layers(&self) -> Vec<&Layer> {
        self.root.descendants()
    }

    /// The ids of every pixel layer, in drawing order.
    pub fn pixel_layer_ids(&self) -> Vec<LayerId> {
        self.root.descendants().into_iter().filter(|l| l.as_pixel().is_some()).map(|l| l.id).collect()
    }

    pub fn find_layer(&self, id: LayerId) -> Option<&Layer> {
        self.root.find(id)
    }

    pub fn find_layer_mut(&mut self, id: LayerId) -> Option<&mut Layer> {
        self.root.find_mut(id)
    }

    pub fn pixel_layer(&self, id: LayerId) -> Option<&PixelLayer> {
        self.find_layer(id).and_then(Layer::as_pixel)
    }

    pub fn pixel_layer_mut(&mut self, id: LayerId) -> Option<&mut PixelLayer> {
        self.find_layer_mut(id).and_then(Layer::as_pixel_mut)
    }

    /// The group a layer is in ([`LayerId::ROOT`] at the top), or `None` when the layer is not in the sprite.
    pub fn parent_of(&self, id: LayerId) -> Option<LayerId> {
        let mut path = Vec::new();
        if self.root.path_to(id, LayerId::ROOT, &mut path) { path.last().copied() } else { None }
    }

    /// The groups above a layer, nearest first, without the root.
    fn ancestors(&self, id: LayerId) -> Vec<LayerId> {
        let mut path = Vec::new();
        if !self.root.path_to(id, LayerId::ROOT, &mut path) {
            return Vec::new();
        }
        path.into_iter().skip(1).rev().collect()
    }

    fn group_mut(&mut self, id: LayerId) -> Option<&mut GroupLayer> {
        if id == LayerId::ROOT { Some(&mut self.root) } else { self.find_layer_mut(id).and_then(Layer::as_group_mut) }
    }

    /// Visible itself and inside visible groups.
    pub fn is_effectively_visible(&self, id: LayerId) -> bool {
        self.find_layer(id).is_some_and(|l| l.visible)
            && self.ancestors(id).iter().all(|&g| self.find_layer(g).is_some_and(|l| l.visible))
    }

    /// Locked itself or inside a locked group.
    pub fn is_effectively_locked(&self, id: LayerId) -> bool {
        self.find_layer(id).is_some_and(|l| l.locked) || self.ancestors(id).iter().any(|&g| self.find_layer(g).is_some_and(|l| l.locked))
    }

    /// Nesting level below the root group.
    pub fn depth(&self, id: LayerId) -> i32 {
        self.ancestors(id).len() as i32
    }

    /// Whether `id` is somewhere inside the group `group`.
    pub fn is_descendant_of(&self, id: LayerId, group: LayerId) -> bool {
        let mut path = Vec::new();
        self.root.path_to(id, LayerId::ROOT, &mut path) && path.contains(&group)
    }

    /// A pixel layer with a fresh id and an empty cel slot per frame, not yet in the sprite.
    pub fn create_pixel_layer(&mut self, name: &str) -> Layer {
        let mut layer = Layer::pixel(self.take_layer_id(), name);
        layer.as_pixel_mut().expect("pixel layer").cels = vec![None; self.frames.len()];
        layer
    }

    pub fn create_group(&mut self, name: &str) -> Layer {
        Layer::group(self.take_layer_id(), name)
    }

    fn take_layer_id(&mut self) -> LayerId {
        let id = LayerId(self.next_layer_id);
        self.next_layer_id += 1;
        id
    }

    /// Adds a layer above `above` in its group, or on top of the root when `above` is `None`.
    pub fn add_layer(&mut self, layer: Layer, above: Option<LayerId>) {
        let parent = above.and_then(|a| self.parent_of(a)).unwrap_or(LayerId::ROOT);
        let index = match above {
            Some(a) => self.group_mut(parent).and_then(|g| g.children.iter().position(|c| c.id == a)).map_or(0, |i| i + 1),
            None => self.root.children.len(),
        };
        self.insert_layer(layer, parent, index as i32);
    }

    /// Inserts a layer into a group at an index, clamped to the group's children. Panics when `parent` is not a group of
    /// this sprite.
    pub fn insert_layer(&mut self, layer: Layer, parent: LayerId, index: i32) {
        let group = self.group_mut(parent).expect("the parent is not a group of this sprite");
        let index = clamp(index, 0, group.children.len() as i32) as usize;
        group.children.insert(index, layer);
        self.touch();
    }

    /// Removes a layer (and everything in it) from the sprite, as C# `RemoveLayer` does for deleting, merging and
    /// flattening. When the active layer is the layer or inside it, the top row becomes active. False when the layer is
    /// not in the sprite.
    ///
    /// The removed layer is not handed back: its cels name images by id, and history changes drop or bring back images,
    /// so a layer kept outside the sprite could come back with the wrong pixels. Every C# caller that puts a removed
    /// layer back does it within the same command; [`Sprite::move_layer`] is that.
    pub fn remove_layer(&mut self, id: LayerId) -> bool {
        self.take_layer(id).is_some()
    }

    fn take_layer(&mut self, id: LayerId) -> Option<Layer> {
        let was_active_inside = self.active_layer.is_some_and(|a| a == id || self.is_descendant_of(a, id));
        let removed = self.parent_of(id).and_then(|parent| {
            let group = self.group_mut(parent)?;
            let index = group.children.iter().position(|c| c.id == id)?;
            Some(group.children.remove(index))
        });
        if was_active_inside {
            self.active_layer = self.root.rows(true).first().map(|l| l.id);
        }
        self.touch();
        removed
    }

    /// Moves a layer into a group at an index counted without the layer, as the C# callers do with `RemoveLayer` then
    /// `InsertLayer` (dragging in the Layers panel, New group). The active layer stays as it was. False, with nothing
    /// changed, when the layer or the group is not in the sprite, or the group is the layer or inside it.
    pub fn move_layer(&mut self, id: LayerId, parent: LayerId, index: i32) -> bool {
        let parent_is_group = parent == LayerId::ROOT || self.find_layer(parent).is_some_and(Layer::is_group);
        if id == LayerId::ROOT || id == parent || self.parent_of(id).is_none() || !parent_is_group || self.is_descendant_of(parent, id) {
            return false;
        }
        let active = self.active_layer;
        let layer = self.take_layer(id).expect("the layer is in the sprite");
        self.insert_layer(layer, parent, index);
        self.active_layer = active;
        true
    }

    /// Gives a copied layer tree fresh ids so it can live next to the original.
    pub fn assign_new_ids(&mut self, layer: &mut Layer) {
        layer.id = self.take_layer_id();
        if let LayerKind::Group(group) = &mut layer.kind {
            for child in &mut group.children {
                self.assign_new_ids(child);
            }
        }
    }

    /// `Layer.Clone` with a fresh map: turns a copy of a layer tree (`layer.clone()` of a layer of this sprite) into one
    /// whose cels have their own images, sharing the pixels. Cels linked inside the copy stay linked to each other, not
    /// to the original. The ids are the original's; give it new ones with [`Sprite::assign_new_ids`].
    pub fn clone_layer(&mut self, mut copy: Layer) -> Layer {
        let mut map: HashMap<CelImageId, CelImageId> = HashMap::new();
        let mut cels: Vec<CelImageId> = Vec::new();
        copy.cel_images(&mut cels);
        for image in cels {
            if let std::collections::hash_map::Entry::Vacant(slot) = map.entry(image)
                && let Some(shared) = self.images.get(&image).map(CelImage::share)
            {
                let id = CelImageId(self.next_image_id);
                self.next_image_id += 1;
                self.images.insert(id, shared);
                slot.insert(id);
            }
        }
        copy.visit_mut(&mut |l| {
            if let Some(p) = l.as_pixel_mut() {
                for cel in p.cels.iter_mut().flatten() {
                    if let Some(&id) = map.get(&cel.image) {
                        cel.image = id;
                    }
                }
            }
        });
        copy
    }

    // ------------------------------------------------------------------ cel images

    /// Adds an image to the sprite's table, for a cel to use.
    pub fn add_image(&mut self, image: CelImage) -> CelImageId {
        let id = CelImageId(self.next_image_id);
        self.next_image_id += 1;
        self.images.insert(id, image);
        id
    }

    pub fn image(&self, id: CelImageId) -> Option<&CelImage> {
        self.images.get(&id)
    }

    pub fn image_mut(&mut self, id: CelImageId) -> Option<&mut CelImage> {
        self.images.get_mut(&id)
    }

    /// `CelImage.Share` on an image of this sprite: a new image with the same pixels and tiles.
    pub fn share_image(&mut self, id: CelImageId) -> Option<CelImageId> {
        let shared = self.images.get(&id)?.share();
        Some(self.add_image(shared))
    }

    // ------------------------------------------------------------------ cels

    pub fn get_cel(&self, layer: LayerId, frame: i32) -> Option<Cel> {
        let cels = &self.pixel_layer(layer)?.cels;
        if (frame as u32) < cels.len() as u32 { cels[frame as usize] } else { None }
    }

    pub fn get_buffer(&self, layer: LayerId, frame: i32) -> Option<&Arc<PixelBuffer>> {
        self.get_cel(layer, frame).and_then(|c| self.images.get(&c.image)).map(|i| &i.buffer)
    }

    /// The buffer to paint on: creates the cel when the frame has none and copies a buffer the history or another
    /// image still shares. Panics when `layer` is not a pixel layer or `frame` is out of range, where C# throws.
    ///
    /// A buffer held anywhere else counts as shared too, so code outside the sprite (a window's texture cache) must
    /// not keep clones of cel buffers between frames: each write would then look like a new buffer to a stroke.
    pub fn get_writable(&mut self, layer: LayerId, frame: i32) -> &mut PixelBuffer {
        let (width, height) = (self.width, self.height);
        let existing = self.pixel_layer(layer).expect("not a pixel layer of this sprite").cels[frame as usize];
        let image = match existing {
            Some(cel) => cel.image,
            None => {
                let image = self.add_image(CelImage::new(PixelBuffer::new(width, height)));
                self.pixel_layer_mut(layer).expect("pixel layer").cels[frame as usize] = Some(Cel::new(image));
                image
            }
        };
        self.touch();
        // C# copies a buffer the history froze into a new buffer object: one the current history state holds (even
        // after a stroke copied it on write, which stays the same object) or that something else shares.
        let held = self.history.current_state().and_then(|s| s.images.get(&image)).map(|i| i.buffer_id());
        let image = self.images.get_mut(&image).expect("cel image");
        if Arc::strong_count(&image.buffer) > 1 || held == Some(image.buffer_id()) {
            image.renew_buffer_id();
        }
        Arc::make_mut(&mut image.buffer)
    }

    /// Replaces the pixels of a cel and of the cels linked to it; `None` removes the cel. Panics where
    /// [`Sprite::get_writable`] does.
    pub fn set_buffer(&mut self, layer: LayerId, frame: i32, buffer: Option<PixelBuffer>) {
        let existing = self.pixel_layer(layer).expect("not a pixel layer of this sprite").cels[frame as usize];
        match (buffer, existing) {
            (None, _) => self.pixel_layer_mut(layer).expect("pixel layer").cels[frame as usize] = None,
            (Some(buffer), None) => {
                let image = self.add_image(CelImage::new(buffer));
                self.pixel_layer_mut(layer).expect("pixel layer").cels[frame as usize] = Some(Cel::new(image));
            }
            (Some(buffer), Some(cel)) => self.images.get_mut(&cel.image).expect("cel image").replace_buffer(Arc::new(buffer)),
        }
        self.touch();
    }

    /// Whether another cel of the layer uses the same image.
    pub fn is_linked(&self, layer: LayerId, frame: i32) -> bool {
        let (Some(cel), Some(pixels)) = (self.get_cel(layer, frame), self.pixel_layer(layer)) else {
            return false;
        };
        pixels.cels.iter().flatten().filter(|c| c.image == cel.image).count() > 1
    }

    // ------------------------------------------------------------------ history state

    fn used_images(&self, root: &GroupLayer) -> BTreeMap<CelImageId, CelImage> {
        let mut used = BTreeMap::new();
        for layer in root.descendants() {
            if let Some(pixels) = layer.as_pixel() {
                for cel in pixels.cels.iter().flatten() {
                    if let Some(image) = self.images.get(&cel.image) {
                        used.entry(cel.image).or_insert_with(|| image.clone());
                    }
                }
            }
        }
        used
    }

    /// A snapshot of the sprite that shares its pixel buffers.
    pub fn capture(&self) -> SpriteState {
        SpriteState {
            width: self.width,
            height: self.height,
            root: self.root.clone(),
            images: self.used_images(&self.root),
            frames: self.frames.clone(),
            tags: self.tags.clone(),
            slices: self.slices.clone(),
            palette: self.palette.clone(),
            selection: self.selection.clone(),
            active_layer_id: self.active_layer.unwrap_or(LayerId::ROOT),
            active_frame: self.active_frame,
            range_from: self.range_from,
            range_to: self.range_to,
        }
    }

    /// Puts the sprite back to a snapshot.
    pub fn restore(&mut self, state: &SpriteState) {
        self.width = state.width;
        self.height = state.height;
        self.root = state.root.clone();
        self.images = state.images.clone();
        if let Some(last) = self.images.keys().next_back() {
            self.next_image_id = self.next_image_id.max(last.0 + 1);
        }
        self.frames = state.frames.clone();
        self.tags = state.tags.clone();
        self.slices = state.slices.clone();
        self.renew_slice_list();
        self.palette = state.palette.clone();
        self.selection = state.selection.clone();
        self.active_layer = if self.find_layer(state.active_layer_id).is_some() {
            Some(state.active_layer_id)
        } else {
            self.root.rows(true).first().map(|l| l.id)
        };
        self.active_frame = clamp(state.active_frame, 0, self.frame_count() - 1);
        self.range_from = clamp(state.range_from, 0, self.active_frame);
        self.range_to = clamp(state.range_to, self.active_frame, self.frame_count() - 1);
        let max_id = self.all_layers().iter().map(|l| l.id.0).max().unwrap_or(0);
        self.next_layer_id = self.next_layer_id.max(max_id + 1);
        self.touch();
    }

    /// Replaces the size and every cel's pixels, for operations that rebuild every cel (resize, rotate, crop). Each
    /// image is transformed once, so linked cels stay linked. `selection` maps the selection, or clears it when `None`.
    pub fn replace_content(
        &mut self,
        width: i32,
        height: i32,
        mut transform: impl FnMut(&PixelBuffer) -> PixelBuffer,
        selection: Option<&SelectionMap>,
    ) {
        let mut done: Vec<CelImageId> = Vec::new();
        for layer in self.root.descendants() {
            if let Some(pixels) = layer.as_pixel() {
                for cel in pixels.cels.iter().flatten() {
                    if !done.contains(&cel.image) {
                        done.push(cel.image);
                    }
                }
            }
        }
        for id in done {
            if let Some(image) = self.images.get_mut(&id) {
                let buffer = Arc::new(transform(&image.buffer));
                image.replace_buffer(buffer);
            }
        }
        self.width = width.clamp(1, Self::MAX_SIZE);
        self.height = height.clamp(1, Self::MAX_SIZE);
        self.selection = selection.and_then(|f| f(self.selection.as_deref())).map(Arc::new);
        self.touch();
    }

    /// Adopts layers, frames and tags built by a file loader, giving every layer a fresh id. The images the cels use
    /// must already be in this sprite ([`Sprite::add_image`]).
    pub fn adopt(&mut self, root: GroupLayer, frames: Vec<FrameInfo>, tags: Vec<Tag>, slices: Vec<Slice>) {
        self.root = root;
        self.frames = if frames.is_empty() { vec![FrameInfo::default()] } else { frames };
        self.tags = tags;
        self.slices = slices;
        self.renew_slice_list();
        // Fresh ids in drawing order, as `foreach (Layer layer in AllLayers) layer.Id = _nextLayerId++`.
        let mut next = self.next_layer_id;
        let frame_count = self.frames.len();
        visit_drawing_order_mut(&mut self.root, &mut |layer| {
            layer.id = LayerId(next);
            next += 1;
            if let Some(pixels) = layer.as_pixel_mut() {
                pixels.cels.resize(frame_count, None);
            }
        });
        self.next_layer_id = next;
        let rows = self.root.rows(true);
        self.active_layer = rows.iter().find(|l| l.as_pixel().is_some()).or(rows.first()).map(|l| l.id);
        self.set_active_frame(0, false);
        self.touch();
    }

    // ------------------------------------------------------------------ history

    /// Starts the history over with the current state as its only entry, saved.
    pub fn init_history(&mut self, name: &str) {
        let state = Arc::new(self.capture());
        self.drop_unused_images(&state);
        self.history.initialize(name, state);
    }

    /// Records the current state as a new history entry, dropping the entries that could be redone.
    pub fn push_history(&mut self, name: &str) {
        let state = Arc::new(self.capture());
        self.drop_unused_images(&state);
        self.history.push(name, state);
    }

    /// Images no cel uses any more are dropped from the table when a state is recorded, as the C# garbage collector
    /// drops `CelImage` objects nothing refers to.
    fn drop_unused_images(&mut self, state: &SpriteState) {
        if self.images.len() != state.images.len() {
            self.images.retain(|id, _| state.images.contains_key(id));
        }
    }

    pub fn undo(&mut self) -> bool {
        self.jump_to(self.history.index() - 1)
    }

    pub fn redo(&mut self) -> bool {
        self.jump_to(self.history.index() + 1)
    }

    pub fn jump_to(&mut self, index: i32) -> bool {
        match self.history.move_to(index) {
            Some(state) => {
                self.restore(&state);
                true
            }
            None => false,
        }
    }

    /// Throws away changes made since the last recorded state (a cancelled stroke or preview).
    pub fn revert(&mut self) {
        if let Some(state) = self.history.current_state().cloned() {
            self.restore(&state);
        }
    }
}

/// Visits every layer below a group in drawing order (a group after its children), mutably.
pub(crate) fn visit_drawing_order_mut(group: &mut GroupLayer, f: &mut impl FnMut(&mut Layer)) {
    for child in &mut group.children {
        child.visit_mut(f);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Layers A and B whose frame-0 cels share one image, as after C# `MoveCels` moved one of two linked cels.
    fn linked_across_layers() -> (Sprite, LayerId, LayerId) {
        let mut sprite = Sprite::new(2, 2);
        let image = sprite.add_image(CelImage::new(PixelBuffer::new(2, 2)));
        let mut a = Layer::pixel(LayerId(0), "A");
        a.as_pixel_mut().unwrap().cels = vec![Some(Cel::new(image))];
        let mut b = Layer::pixel(LayerId(0), "B");
        b.as_pixel_mut().unwrap().cels = vec![Some(Cel::new(image))];
        sprite.adopt(GroupLayer { children: vec![a, b], collapsed: false }, vec![FrameInfo::default()], Vec::new(), Vec::new());
        let (a, b) = (sprite.root().children[0].id, sprite.root().children[1].id);
        sprite.get_writable(a, 0).fill(0xFFFF_FFFF);
        sprite.init_history("Open");
        (sprite, a, b)
    }

    #[test]
    fn moving_a_layer_keeps_its_pixels_and_links() {
        let (mut sprite, a, b) = linked_across_layers();
        let group = sprite.create_group("Group");
        let group_id = group.id;
        sprite.add_layer(group, Some(b));
        sprite.set_active_layer(Some(a));
        assert!(sprite.move_layer(a, group_id, 0));
        sprite.push_history("Reorder Layer");
        assert_eq!(sprite.parent_of(a), Some(group_id));
        assert_eq!(sprite.active_layer(), Some(a));
        assert_eq!(sprite.get_cel(a, 0).unwrap().image, sprite.get_cel(b, 0).unwrap().image);
        sprite.get_writable(b, 0).fill(0xFF00_0000);
        assert_eq!(sprite.get_buffer(a, 0).unwrap().get(0, 0), 0xFF00_0000, "linked cels share their pixels");
        sprite.undo();
        assert_eq!(sprite.parent_of(a), Some(LayerId::ROOT));
        assert_eq!(sprite.get_buffer(a, 0).unwrap().get(0, 0), 0xFFFF_FFFF);
    }

    #[test]
    fn a_group_cannot_move_into_itself() {
        let mut sprite = Sprite::new(2, 2);
        let outer = sprite.create_group("Outer");
        let outer_id = outer.id;
        sprite.add_layer(outer, None);
        let inner = sprite.create_group("Inner");
        let inner_id = inner.id;
        sprite.insert_layer(inner, outer_id, 0);
        let version = sprite.version();
        assert!(!sprite.move_layer(outer_id, inner_id, 0));
        assert!(!sprite.move_layer(outer_id, outer_id, 0));
        assert!(!sprite.move_layer(LayerId(99), LayerId::ROOT, 0));
        assert_eq!(sprite.version(), version);
        assert!(sprite.move_layer(inner_id, LayerId::ROOT, 0));
        assert_eq!(sprite.parent_of(inner_id), Some(LayerId::ROOT));
    }
}
