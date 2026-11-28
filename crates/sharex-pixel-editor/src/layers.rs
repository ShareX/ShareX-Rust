//! Layers, cels, frames, tags and slices (`Core/Layers.cs`).
//!
//! The C# layers are objects with parent pointers, and linked cels share one `CelImage` object. Here the layer tree is
//! plain data: each layer has a [`LayerId`] (the root group is [`LayerId::ROOT`]), parents are found by searching the
//! tree, and a cel names its image by [`CelImageId`] in the sprite's image table, so cels with the same id are linked.

use std::sync::Arc;

use crate::buffer::PixelBuffer;
use crate::geometry::{PointI, RectI};

/// The blend modes, in the C# enum's order (the project file stores their names).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum BlendMode {
    #[default]
    Normal,
    Darken,
    Multiply,
    ColorBurn,
    Lighten,
    Screen,
    ColorDodge,
    Addition,
    Overlay,
    SoftLight,
    HardLight,
    Difference,
    Exclusion,
    Subtract,
    Divide,
    Hue,
    Saturation,
    Color,
    Luminosity,
}

impl BlendMode {
    pub const ALL: [BlendMode; 19] = [
        BlendMode::Normal,
        BlendMode::Darken,
        BlendMode::Multiply,
        BlendMode::ColorBurn,
        BlendMode::Lighten,
        BlendMode::Screen,
        BlendMode::ColorDodge,
        BlendMode::Addition,
        BlendMode::Overlay,
        BlendMode::SoftLight,
        BlendMode::HardLight,
        BlendMode::Difference,
        BlendMode::Exclusion,
        BlendMode::Subtract,
        BlendMode::Divide,
        BlendMode::Hue,
        BlendMode::Saturation,
        BlendMode::Color,
        BlendMode::Luminosity,
    ];

    /// The C# enum member's name.
    pub fn name(self) -> &'static str {
        match self {
            BlendMode::Normal => "Normal",
            BlendMode::Darken => "Darken",
            BlendMode::Multiply => "Multiply",
            BlendMode::ColorBurn => "ColorBurn",
            BlendMode::Lighten => "Lighten",
            BlendMode::Screen => "Screen",
            BlendMode::ColorDodge => "ColorDodge",
            BlendMode::Addition => "Addition",
            BlendMode::Overlay => "Overlay",
            BlendMode::SoftLight => "SoftLight",
            BlendMode::HardLight => "HardLight",
            BlendMode::Difference => "Difference",
            BlendMode::Exclusion => "Exclusion",
            BlendMode::Subtract => "Subtract",
            BlendMode::Divide => "Divide",
            BlendMode::Hue => "Hue",
            BlendMode::Saturation => "Saturation",
            BlendMode::Color => "Color",
            BlendMode::Luminosity => "Luminosity",
        }
    }
}

/// A layer's id, unique in its sprite. The root group is 0.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct LayerId(pub i32);

impl LayerId {
    pub const ROOT: LayerId = LayerId(0);
}

/// A cel image's key in its sprite's image table.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CelImageId(pub u32);

/// The pixels of a cel (`CelImage`). Linked cels share one image, so painting on one changes them all.
#[derive(Clone, Debug)]
pub struct CelImage {
    /// The pixels. Painting goes through `Arc::make_mut`; putting a different buffer in place goes through
    /// [`CelImage::replace_buffer`], so [`CelImage::buffer_id`] follows.
    pub buffer: Arc<PixelBuffer>,
    /// On a tilemap layer, the tile in each cell, row by row; `None` until the cel is split into tiles.
    pub map: Option<Vec<i32>>,
    /// On a tilemap layer, the buffer last drawn from the tiles; a different buffer means the pixels were painted since.
    pub rendered: Option<Arc<PixelBuffer>>,
    buffer_id: u64,
}

/// Hands out [`CelImage::buffer_id`]s.
static NEXT_BUFFER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

fn new_buffer_id() -> u64 {
    NEXT_BUFFER.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

impl CelImage {
    pub fn new(buffer: PixelBuffer) -> Self {
        Self::from_arc(Arc::new(buffer))
    }

    pub fn from_arc(buffer: Arc<PixelBuffer>) -> Self {
        Self { buffer, map: None, rendered: None, buffer_id: new_buffer_id() }
    }

    /// Stands for the identity of the C# `PixelBuffer` object the image holds: it stays the same while the pixels are
    /// painted, copied on write or saved in the history, and changes when another buffer is put in its place, so an
    /// edit holding on to the buffer (a curve waiting for its bend) can tell it no longer has it.
    pub fn buffer_id(&self) -> u64 {
        self.buffer_id
    }

    /// Puts another buffer in place of the image's (`Image.Buffer = ...`).
    pub fn replace_buffer(&mut self, buffer: Arc<PixelBuffer>) {
        self.buffer = buffer;
        self.buffer_id = new_buffer_id();
    }

    /// The C# `GetWritable` of a frozen buffer: the image gets a copy, which is another buffer object.
    pub(crate) fn renew_buffer_id(&mut self) {
        self.buffer_id = new_buffer_id();
    }

    /// `CelImage.Share`: a separate image with the same pixels and tiles; either side copies the pixels before painting.
    pub fn share(&self) -> CelImage {
        self.clone()
    }
}

/// The content of one layer in one frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cel {
    pub image: CelImageId,
    pub opacity: i32,
}

impl Cel {
    pub fn new(image: CelImageId) -> Self {
        Self { image, opacity: 255 }
    }
}

/// The tiles of a tilemap layer. Index 0 is always the empty tile. Tiles are shared with the history, so they are
/// replaced, never changed in place.
#[derive(Clone, Debug)]
pub struct Tileset {
    pub tile_width: i32,
    pub tile_height: i32,
    pub tiles: Vec<Arc<PixelBuffer>>,
}

impl Tileset {
    pub fn new(tile_width: i32, tile_height: i32) -> Self {
        let tile_width = tile_width.clamp(1, 512);
        let tile_height = tile_height.clamp(1, 512);
        Self { tile_width, tile_height, tiles: vec![Arc::new(PixelBuffer::new(tile_width, tile_height))] }
    }

    pub fn columns(&self, sprite_width: i32) -> i32 {
        (sprite_width + self.tile_width - 1) / self.tile_width
    }

    pub fn rows(&self, sprite_height: i32) -> i32 {
        (sprite_height + self.tile_height - 1) / self.tile_height
    }
}

/// A layer of pixels with one optional cel per frame.
#[derive(Clone, Debug, Default)]
pub struct PixelLayer {
    pub cels: Vec<Option<Cel>>,
    /// Reference layers are shown while editing but left out of exports.
    pub is_reference: bool,
    /// The tiles of a tilemap layer; `None` for a plain pixel layer.
    pub tileset: Option<Tileset>,
}

/// A folder of layers; children are stored bottom to top.
#[derive(Clone, Debug, Default)]
pub struct GroupLayer {
    pub children: Vec<Layer>,
    pub collapsed: bool,
}

#[derive(Clone, Debug)]
pub enum LayerKind {
    Pixel(PixelLayer),
    Group(GroupLayer),
}

#[derive(Clone, Debug)]
pub struct Layer {
    pub id: LayerId,
    pub name: String,
    pub visible: bool,
    pub locked: bool,
    pub opacity: i32,
    pub blend: BlendMode,
    pub kind: LayerKind,
}

impl Layer {
    fn with_kind(id: LayerId, name: &str, kind: LayerKind) -> Self {
        Self { id, name: name.to_owned(), visible: true, locked: false, opacity: 255, blend: BlendMode::Normal, kind }
    }

    /// A pixel layer with no cels; [`crate::Sprite::create_pixel_layer`] gives one with a cel slot per frame.
    pub fn pixel(id: LayerId, name: &str) -> Self {
        Self::with_kind(id, name, LayerKind::Pixel(PixelLayer::default()))
    }

    pub fn group(id: LayerId, name: &str) -> Self {
        Self::with_kind(id, name, LayerKind::Group(GroupLayer::default()))
    }

    pub fn as_pixel(&self) -> Option<&PixelLayer> {
        match &self.kind {
            LayerKind::Pixel(p) => Some(p),
            LayerKind::Group(_) => None,
        }
    }

    pub fn as_pixel_mut(&mut self) -> Option<&mut PixelLayer> {
        match &mut self.kind {
            LayerKind::Pixel(p) => Some(p),
            LayerKind::Group(_) => None,
        }
    }

    pub fn as_group(&self) -> Option<&GroupLayer> {
        match &self.kind {
            LayerKind::Group(g) => Some(g),
            LayerKind::Pixel(_) => None,
        }
    }

    pub fn as_group_mut(&mut self) -> Option<&mut GroupLayer> {
        match &mut self.kind {
            LayerKind::Group(g) => Some(g),
            LayerKind::Pixel(_) => None,
        }
    }

    pub fn is_group(&self) -> bool {
        matches!(self.kind, LayerKind::Group(_))
    }

    /// This layer and every layer below it, in drawing order with a group after its children.
    pub(crate) fn visit<'a>(&'a self, out: &mut Vec<&'a Layer>) {
        if let LayerKind::Group(group) = &self.kind {
            group.descendants_into(out);
        }
        out.push(self);
    }

    /// The image of every cel in this layer and below it, in drawing order, repeats included.
    pub(crate) fn cel_images(&self, out: &mut Vec<CelImageId>) {
        let mut layers = Vec::new();
        self.visit(&mut layers);
        for layer in layers {
            if let Some(pixels) = layer.as_pixel() {
                out.extend(pixels.cels.iter().flatten().map(|c| c.image));
            }
        }
    }

    pub(crate) fn visit_mut(&mut self, f: &mut impl FnMut(&mut Layer)) {
        if let LayerKind::Group(group) = &mut self.kind {
            for child in &mut group.children {
                child.visit_mut(f);
            }
        }
        f(self);
    }
}

impl GroupLayer {
    fn descendants_into<'a>(&'a self, out: &mut Vec<&'a Layer>) {
        for child in &self.children {
            child.visit(out);
        }
    }

    /// Every layer below this group in drawing order (bottom to top); a group comes after its children.
    pub fn descendants(&self) -> Vec<&Layer> {
        let mut out = Vec::new();
        self.descendants_into(&mut out);
        out
    }

    /// The layers as listed in the interface: top to bottom, a group before its children, skipping the children of
    /// collapsed groups unless `include_collapsed`.
    pub fn rows(&self, include_collapsed: bool) -> Vec<&Layer> {
        let mut out = Vec::new();
        self.rows_into(include_collapsed, &mut out);
        out
    }

    fn rows_into<'a>(&'a self, include_collapsed: bool, out: &mut Vec<&'a Layer>) {
        for child in self.children.iter().rev() {
            out.push(child);
            if let LayerKind::Group(group) = &child.kind
                && (include_collapsed || !group.collapsed)
            {
                group.rows_into(include_collapsed, out);
            }
        }
    }

    pub fn find(&self, id: LayerId) -> Option<&Layer> {
        for child in &self.children {
            if child.id == id {
                return Some(child);
            }
            if let LayerKind::Group(group) = &child.kind
                && let Some(found) = group.find(id)
            {
                return Some(found);
            }
        }
        None
    }

    pub fn find_mut(&mut self, id: LayerId) -> Option<&mut Layer> {
        for child in &mut self.children {
            if child.id == id {
                return Some(child);
            }
            if let LayerKind::Group(group) = &mut child.kind
                && let Some(found) = group.find_mut(id)
            {
                return Some(found);
            }
        }
        None
    }

    /// The chain of group ids from this group down to the group holding `id`, or `None` when `id` is not below it.
    pub(crate) fn path_to(&self, id: LayerId, own: LayerId, path: &mut Vec<LayerId>) -> bool {
        path.push(own);
        for child in &self.children {
            if child.id == id {
                return true;
            }
            if let LayerKind::Group(group) = &child.kind
                && group.path_to(id, child.id, path)
            {
                return true;
            }
        }
        path.pop();
        false
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameInfo {
    /// How long the frame is shown, in milliseconds.
    pub duration: i32,
}

impl Default for FrameInfo {
    fn default() -> Self {
        Self { duration: 100 }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TagDirection {
    #[default]
    Forward,
    Reverse,
    PingPong,
    PingPongReverse,
}

impl TagDirection {
    /// The C# enum member's name.
    pub fn name(self) -> &'static str {
        match self {
            TagDirection::Forward => "Forward",
            TagDirection::Reverse => "Reverse",
            TagDirection::PingPong => "PingPong",
            TagDirection::PingPongReverse => "PingPongReverse",
        }
    }
}

/// A named range of frames: one animation of the sprite.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tag {
    pub name: String,
    pub from: i32,
    pub to: i32,
    pub color: u32,
    pub direction: TagDirection,
    /// How many times the tag plays before the animation continues; 0 repeats forever.
    pub repeat: i32,
}

impl Default for Tag {
    fn default() -> Self {
        Self { name: String::new(), from: 0, to: 0, color: 0xFF4A_90D9, direction: TagDirection::Forward, repeat: 0 }
    }
}

/// A named rectangle of the sprite, exported with sprite sheets (hit boxes, UI parts, 9-slices).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Slice {
    pub name: String,
    pub bounds: RectI,
    pub color: u32,
    /// The stretchable middle of a 9-slice, relative to the slice; `None` when the slice is not a 9-slice.
    pub center: Option<RectI>,
    /// The origin point of the slice, relative to it; `None` when it has none.
    pub pivot: Option<PointI>,
}

impl Default for Slice {
    fn default() -> Self {
        Self { name: String::new(), bounds: RectI::EMPTY, color: 0xFF3F_B950, center: None, pivot: None }
    }
}
