//! The Pixel editor's core, ported from `legacy/ShareX.PixelEditor/Core` (PE-04, #124): the sprite document (layers,
//! cels, frames, tags and slices), pixel buffers, the palette, history (undo and redo), animation frames, drawing, and
//! the project, palette, image, sprite sheet and animation files. It has no window, no UI framework and no async
//! runtime, so it builds and tests the same on Windows, Linux and macOS. The window and tools (PE-05) build on it.
//!
//! The port follows the C# code call for call, so results match it to the pixel; `scripts/pixel-editor-parity` runs
//! the C# core and writes the golden files the tests in `tests/` compare against. Where the C# model relies on object
//! identity it is plain data here: layers have ids ([`LayerId`]), linked cels share a [`CelImageId`] in the sprite's
//! image table, and pixel buffers are shared copy-on-write (`Arc`) between the sprite and its history.
//!
//! Landed so far: the document, colours, pixel buffers, the selection mask, the compositor, the palette, the frame
//! operations, the rasterizers, the painter, the image effects, the whole-sprite operations, tilemaps and the pixel
//! font, palette files and the `.sxpixel` project file. Image import, sprite sheets and animation export follow.

pub mod argb;
pub mod buffer;
pub mod codec;
pub mod compositor;
pub mod effects;
pub mod export;
mod dotnet;
pub mod geometry;
pub mod gif;
pub mod history;
pub mod import;
pub mod layers;
pub mod painter;
pub mod palette_file;
pub mod palettes;
pub mod pixel_font;
pub mod project;
pub mod raster;
mod resample;
pub mod selection;
pub mod sprite;
pub mod sprite_ops;
pub mod tilemap;

pub use buffer::PixelBuffer;
pub use geometry::{PointI, RectI};
pub use history::History;
pub use layers::{BlendMode, Cel, CelImage, CelImageId, FrameInfo, GroupLayer, Layer, LayerId, LayerKind, PixelLayer, Slice, Tag, TagDirection, Tileset};
pub use selection::{SelectionMask, SelectionMode};
pub use sprite::{Sprite, SpriteState};

