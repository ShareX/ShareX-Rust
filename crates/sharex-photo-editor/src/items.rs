//! The document's overlay items (`Core/DocumentItems.cs`): guides, notes, count markers, color samplers, slices and
//! saved alpha channels.

use sharex_l10n::photo_editor as s;

use crate::color::Color;
use crate::geometry::RectI;
use crate::surface::Mask;

/// A float point (`SKPoint`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

impl Point {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
}

/// A ruler guide (`Guide`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Guide {
    pub horizontal: bool,
    pub position: f32,
}

/// A sticky note (`NoteItem`).
#[derive(Clone, Debug, PartialEq)]
pub struct NoteItem {
    pub position: Point,
    pub author: String,
    pub text: String,
    pub color: Color,
}

impl Default for NoteItem {
    /// The C# default author is `Environment.UserName`.
    fn default() -> Self {
        let author = std::env::var("USERNAME").or_else(|_| std::env::var("USER")).unwrap_or_default();
        Self { position: Point::default(), author, text: String::new(), color: Color::rgb(0xFF, 0xD7, 0x40) }
    }
}

/// A count marker (`CountItem`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CountItem {
    pub position: Point,
    pub group: i32,
}

/// A group of count markers (`CountGroup`).
#[derive(Clone, Debug, PartialEq)]
pub struct CountGroup {
    pub name: String,
    pub color: Color,
    pub marker_size: f32,
    pub label_size: f32,
    pub visible: bool,
}

impl Default for CountGroup {
    fn default() -> Self {
        Self {
            name: sharex_l10n::tr(s::DocumentItems_CountGroup1).to_string(),
            color: Color::rgb(0x2E, 0x9B, 0xFF),
            marker_size: 6.0,
            label_size: 12.0,
            visible: true,
        }
    }
}

/// A color sampler point (`ColorSamplerPoint`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ColorSamplerPoint {
    pub position: Point,
}

/// A slice (`SliceItem`).
#[derive(Clone, Debug, PartialEq)]
pub struct SliceItem {
    pub bounds: RectI,
    pub name: String,
    pub user_slice: bool,
    pub url: String,
}

impl Default for SliceItem {
    fn default() -> Self {
        Self { bounds: RectI::EMPTY, name: String::new(), user_slice: true, url: String::new() }
    }
}

/// An alpha channel stored with the document, a saved selection (`AlphaChannel`).
#[derive(Clone, Debug)]
pub struct AlphaChannel {
    pub name: String,
    pub mask: Mask,
    pub visible: bool,
}

/// Which channels the canvas shows (`ChannelView`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ChannelView {
    #[default]
    Composite,
    Red,
    Green,
    Blue,
}
