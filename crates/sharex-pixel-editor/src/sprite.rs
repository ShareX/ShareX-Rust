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

/// A layer taken out of a sprite by [`Sprite::remove_layer`], holding the images its cels use. Put it back with
/// [`Sprite::reattach_layer`]; its image ids only mean something in the sprite it came from.
#[derive(Clone, Debug)]
pub struct DetachedLayer {
    pub layer: Layer,
    images: BTreeMap<CelImageId, CelImage>,
    /// The sprite's restore count when the layer was taken out.
    restores: u64,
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
    /// How many times a state was restored. Only a restore brings back image ids that were in use before, giving them
    /// new image objects as C# does; between restores an id always means the same image.
    restores: u64,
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
            restores: 0,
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

    /// Takes a layer out of the sprite and gives it back with the images its cels use, so it keeps its pixels while it is
    /// out (history states recorded meanwhile drop images no cel in the sprite uses). When the active layer is the layer
    /// or inside it, the top row becomes active.
    pub fn remove_layer(&mut self, id: LayerId) -> Option<DetachedLayer> {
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
        removed.map(|layer| {
            let mut images = BTreeMap::new();
            let mut ids = Vec::new();
            layer.cel_images(&mut ids);
            for image in ids {
                if let Some(found) = self.images.get(&image) {
                    images.entry(image).or_insert_with(|| found.clone());
                }
            }
            DetachedLayer { layer, images, restores: self.restores }
        })
    }

    /// Puts a layer taken out of this sprite back into a group at an index (clamped). When no state was restored since it
    /// was taken out, its cels keep their images, so links with cels that stayed (C# `MoveCels` can move one of two
    /// linked cels to another layer) hold as they did. After an undo, redo or revert, the restored images are other
    /// objects in C#, so the layer's cels get new image ids, linked to each other as before. Panics where
    /// [`Sprite::insert_layer`] does.
    pub fn reattach_layer(&mut self, detached: DetachedLayer, parent: LayerId, index: i32) {
        let DetachedLayer { mut layer, images, restores } = detached;
        if restores == self.restores {
            for (id, image) in images {
                self.images.entry(id).or_insert(image);
            }
        } else {
            let mut map: HashMap<CelImageId, CelImageId> = HashMap::new();
            for (old, image) in images {
                map.insert(old, self.add_image(image));
            }
            layer.visit_mut(&mut |l| {
                if let Some(p) = l.as_pixel_mut() {
                    for cel in p.cels.iter_mut().flatten() {
                        if let Some(&id) = map.get(&cel.image) {
                            cel.image = id;
                        }
                    }
                }
            });
        }
        self.insert_layer(layer, parent, index);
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
        Arc::make_mut(&mut self.images.get_mut(&image).expect("cel image").buffer)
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
            (Some(buffer), Some(cel)) => self.images.get_mut(&cel.image).expect("cel image").buffer = Arc::new(buffer),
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
        self.restores += 1;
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
                image.buffer = Arc::new(transform(&image.buffer));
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
    use crate::compositor;

    #[test]
    fn a_detached_layer_keeps_its_pixels_across_history() {
        let mut sprite = Sprite::create(4, 3, "Detach", "Layer 1", 0xFF12_3456);
        let id = sprite.active_layer().unwrap();
        let before = compositor::flatten(&sprite, 0, false, None);
        let detached = sprite.remove_layer(id).unwrap();
        sprite.init_history("New");
        sprite.reattach_layer(detached, LayerId::ROOT, 0);
        assert_eq!(compositor::flatten(&sprite, 0, false, None), before);
        sprite.get_writable(id, 0).set(0, 0, 0xFF00_0000);
        sprite.push_history("Pencil");
        sprite.undo();
        assert!(sprite.find_layer(id).is_none(), "the layer was out when the history started");
    }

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
    fn moving_a_layer_keeps_links_to_other_layers() {
        let (mut sprite, a, b) = linked_across_layers();
        let detached = sprite.remove_layer(a).unwrap();
        sprite.push_history("Move Layer");
        sprite.reattach_layer(detached, LayerId::ROOT, 2);
        assert_eq!(sprite.get_cel(a, 0).unwrap().image, sprite.get_cel(b, 0).unwrap().image);
        sprite.get_writable(b, 0).fill(0xFF00_0000);
        assert_eq!(sprite.get_buffer(a, 0).unwrap().get(0, 0), 0xFF00_0000, "linked cels share their pixels");
    }

    #[test]
    fn a_layer_detached_across_an_undo_keeps_its_own_pixels() {
        // Painted black while linked to B, detached, then undo brings back the white image under the same id: in C# B
        // then has a new image object, so A keeps its black pixels and is no longer linked to B.
        let (mut sprite, a, b) = linked_across_layers();
        sprite.get_writable(a, 0).fill(0xFF00_0000);
        sprite.push_history("Fill");
        let detached = sprite.remove_layer(a).unwrap();
        sprite.undo();
        sprite.remove_layer(a);
        sprite.reattach_layer(detached, LayerId::ROOT, 0);
        assert_eq!(sprite.get_buffer(a, 0).unwrap().get(0, 0), 0xFF00_0000);
        assert_eq!(sprite.get_buffer(b, 0).unwrap().get(0, 0), 0xFFFF_FFFF);
        assert_ne!(sprite.get_cel(a, 0).unwrap().image, sprite.get_cel(b, 0).unwrap().image);
    }
}
