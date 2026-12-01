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
//! On top of the core, without a window either (PE-05, #125): the tools (`Tools/`) in [`tools`], and what the
//! editor window holds for them (`PixelEditorWindow.Editing`, `SpriteView`, `EditorSettings`) in [`editor`], [`view`]
//! and [`settings`]. The window itself lives in its own crate and draws from these.

pub mod argb;
pub mod buffer;
pub mod codec;
pub mod commands;
pub mod compositor;
pub mod editor;
pub mod effects;
pub mod export;
mod dotnet;
mod ordinal_casing;
pub mod geometry;
pub mod gif;
pub mod history;
pub mod import;
pub mod layers;
pub mod net_errors;
pub mod painter;
pub mod palette_file;
pub mod palettes;
pub mod pixel_font;
pub mod project;
pub mod raster;
mod resample;
pub mod selection;
pub mod settings;
pub mod sprite;
pub mod sprite_ops;
mod sys;
pub mod tilemap;
pub mod tools;
pub mod view;

pub use buffer::PixelBuffer;
pub use geometry::{PointI, RectI};
pub use history::History;
pub use layers::{BlendMode, Cel, CelImage, CelImageId, FrameInfo, GroupLayer, Layer, LayerId, LayerKind, PixelLayer, Slice, Tag, TagDirection, Tileset};
pub use selection::{SelectionMask, SelectionMode};
pub use sprite::{Sprite, SpriteState};

