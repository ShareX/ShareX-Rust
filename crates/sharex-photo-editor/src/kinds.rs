//! Fill, frame, smart object and adjustment layers (`Core/FillLayer.cs`, `FrameLayer.cs`, `SmartObjectLayer.cs`,
//! `AdjustmentLayer.cs`).

use tiny_skia::{FilterQuality, Paint, Pattern, Pixmap, PathBuilder, SpreadMode, Stroke, Transform};

use crate::adjustment::AdjustmentSettings;
use crate::color::Color;
use crate::geometry::{Matrix, Point, Rect};
use crate::resources::{FOREGROUND_TO_BACKGROUND, GradientDefinition, PatternDefinition};
use crate::shape::paint;
use crate::surface::Surface;

/// What a fill layer fills with (`FillKind`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum FillKind {
    #[default]
    SolidColor,
    Gradient,
    Pattern,
}

impl FillKind {
    pub fn id(self) -> &'static str {
        match self {
            FillKind::SolidColor => "SolidColor",
            FillKind::Gradient => "Gradient",
            FillKind::Pattern => "Pattern",
        }
    }

    pub fn from_id(id: &str) -> Option<FillKind> {
        [FillKind::SolidColor, FillKind::Gradient, FillKind::Pattern].into_iter().find(|k| k.id() == id)
    }
}

/// A fill layer's content (`FillLayer`): a color, gradient or pattern over the whole document.
#[derive(Clone, Debug)]
pub struct FillContent {
    pub fill_kind: FillKind,
    pub color: Color,
    pub gradient: GradientDefinition,
    pub pattern: Option<PatternDefinition>,
    pub pattern_scale: f32,
}

impl Default for FillContent {
    fn default() -> Self {
        Self {
            fill_kind: FillKind::SolidColor,
            color: Color::rgb(0x80, 0x80, 0x80),
            gradient: GradientDefinition::two_color(Color::BLACK, Color::WHITE, FOREGROUND_TO_BACKGROUND),
            pattern: None,
            pattern_scale: 1.0,
        }
    }
}

impl FillContent {
    /// Fills the document rectangle, moved by `offset` (`RenderContent`). A pattern fill without a pattern draws
    /// with the paint's default color, opaque black, as C#'s does.
    pub fn render(&self, target: &mut Pixmap, document_width: i32, document_height: i32, offset: Transform) {
        let area = Rect::new(0.0, 0.0, document_width as f32, document_height as f32);
        let Some(rect) = tiny_skia::Rect::from_ltrb(area.left, area.top, area.right, area.bottom) else { return };
        match (self.fill_kind, &self.pattern) {
            (FillKind::Gradient, _) => {
                let (start, end) = self.gradient.endpoints(area);
                self.gradient.fill(target, area, start, end, offset);
            }
            (FillKind::Pattern, Some(pattern)) => {
                let shader = Pattern::new(
                    pattern.tile.as_ref(),
                    SpreadMode::Repeat,
                    FilterQuality::Nearest,
                    1.0,
                    Transform::from_scale(self.pattern_scale, self.pattern_scale),
                );
                let paint = Paint { shader, anti_alias: false, ..Paint::default() };
                target.fill_rect(rect, &paint, offset, None);
            }
            (FillKind::Pattern, None) => {
                let mut black = paint(Color::BLACK);
                black.anti_alias = false;
                target.fill_rect(rect, &black, offset, None);
            }
            (FillKind::SolidColor, _) => {
                // Skia fills the rectangle with the color premultiplied as `SkAlphaMul(c, a + 1)`, `(c * (a + 1)) >> 8`
                // (measured: 90 at alpha 180 is 63, 200 at alpha 200 is 157); the content starts transparent, so
                // Source Over leaves exactly that.
                let _ = rect;
                let c = self.color;
                let t = |v: u8| (v as u32 * (c.a as u32 + 1)) >> 8;
                let p = ((c.a as u32) << 24) | (t(c.r) << 16) | (t(c.g) << 8) | t(c.b);
                let (w, h) = (target.width() as i32, target.height() as i32);
                let (x0, y0) = ((offset.tx as i32).max(0), (offset.ty as i32).max(0));
                let (x1, y1) = ((document_width + offset.tx as i32).min(w), (document_height + offset.ty as i32).min(h));
                let data = target.data_mut();
                for y in y0..y1 {
                    for x in x0..x1 {
                        let i = ((y * w + x) * 4) as usize;
                        crate::color::store(&mut data[i..i + 4], p);
                    }
                }
            }
        }
    }
}

/// A frame layer's content (`FrameLayer`): placed pixels cropped to a rectangle or ellipse, with an outline.
#[derive(Clone, Debug)]
pub struct FrameContent {
    pub frame: Rect,
    pub ellipse: bool,
    pub content: Option<Surface>,
    /// Where the content is placed, in document coordinates.
    pub content_rect: Rect,
    pub stroke_color: Color,
    pub stroke_width: f32,
}

impl FrameContent {
    pub fn new(frame: Rect, ellipse: bool) -> Self {
        Self { frame, ellipse, content: None, content_rect: Rect::EMPTY, stroke_color: Color::TRANSPARENT, stroke_width: 0.0 }
    }

    /// Places pixels so they cover the frame, centered (`PlaceContent`).
    pub fn place_content(&mut self, content: Surface) {
        let scale = (self.frame.width() / content.width() as f32).max(self.frame.height() / content.height() as f32);
        let (w, h) = (content.width() as f32 * scale, content.height() as f32 * scale);
        self.content_rect = Rect::from_xywh(self.frame.mid_x() - w / 2.0, self.frame.mid_y() - h / 2.0, w, h);
        self.content = Some(content);
    }

    /// The frame's outline (`GetFramePath`).
    pub fn frame_path(&self) -> Option<tiny_skia::Path> {
        let r = tiny_skia::Rect::from_ltrb(self.frame.left, self.frame.top, self.frame.right, self.frame.bottom)?;
        if self.ellipse { PathBuilder::from_oval(r) } else { Some(PathBuilder::from_rect(r)) }
    }

    pub fn translate(&mut self, dx: f32, dy: f32) {
        self.frame.offset(dx, dy);
        self.content_rect.offset(dx, dy);
    }

    /// Draws the content clipped to the frame with antialiasing, then the outline (`RenderContent`). The content is
    /// resampled with tiny-skia's bicubic filter where C# uses Skia's Mitchell cubic.
    pub fn render(&self, target: &mut Pixmap, offset: Transform) {
        let Some(path) = self.frame_path() else { return };
        if let Some(content) = &self.content {
            let mut clip = tiny_skia::Mask::new(target.width(), target.height()).expect("mask size");
            clip.fill_path(&path, tiny_skia::FillRule::Winding, true, offset);
            let (sx, sy) = (self.content_rect.width() / content.width() as f32, self.content_rect.height() / content.height() as f32);
            let place = Transform::from_row(sx, 0.0, 0.0, sy, self.content_rect.left, self.content_rect.top);
            let shader = Pattern::new(content.pixmap().as_ref(), SpreadMode::Pad, FilterQuality::Bicubic, 1.0, place);
            let paint = Paint { shader, anti_alias: false, ..Paint::default() };
            if let Some(r) = tiny_skia::Rect::from_ltrb(self.content_rect.left, self.content_rect.top, self.content_rect.right, self.content_rect.bottom) {
                target.fill_rect(r, &paint, offset, Some(&clip));
            }
        }
        if self.stroke_width > 0.0 && self.stroke_color.a > 0 {
            let stroke = Stroke { width: self.stroke_width, ..Stroke::default() };
            target.stroke_path(&path, &paint(self.stroke_color), &stroke, offset, None);
        }
    }
}

/// The parameters a smart filter is rebuilt from when a project is opened (`SmartFilterRecipe`).
#[derive(Clone, Debug, PartialEq)]
pub struct SmartFilterRecipe {
    pub kind: String,
    pub id: String,
    pub values: Option<Vec<(String, f32)>>,
    pub seed: i32,
    pub foreground: Color,
    pub background: Color,
    pub adjustment: Option<AdjustmentSettings>,
    pub library: Option<Vec<(String, String)>>,
}

impl Default for SmartFilterRecipe {
    fn default() -> Self {
        Self {
            kind: String::new(),
            id: String::new(),
            values: None,
            seed: 0,
            foreground: Color::BLACK,
            background: Color::WHITE,
            adjustment: None,
            library: None,
        }
    }
}

/// A filter stored on a smart object (`SmartFilter`). Applying it is part of the imaging port (PE-03,
/// `SmartFilterFactory`); until then a smart object draws its unfiltered source.
#[derive(Clone, Debug, PartialEq)]
pub struct SmartFilter {
    pub name: String,
    pub key: String,
    pub enabled: bool,
    pub recipe: Option<SmartFilterRecipe>,
}

/// A smart object's content (`SmartObjectLayer`): source pixels drawn through a transform.
#[derive(Clone, Debug)]
pub struct SmartObjectContent {
    pub source: Surface,
    pub transform: Matrix,
    pub filters: Vec<SmartFilter>,
}

impl SmartObjectContent {
    pub fn new(source: Surface) -> Self {
        Self { source, transform: Matrix::IDENTITY, filters: Vec::new() }
    }

    /// The source's corners through the transform (`GetCorners`).
    pub fn corners(&self) -> [Point; 4] {
        let (w, h) = (self.source.width() as f32, self.source.height() as f32);
        [Point::new(0.0, 0.0), Point::new(w, 0.0), Point::new(w, h), Point::new(0.0, h)].map(|p| self.transform.map_point(p))
    }

    pub fn content_bounds(&self) -> Rect {
        self.transform.map_rect(Rect::from_xywh(0.0, 0.0, self.source.width() as f32, self.source.height() as f32))
    }

    pub fn translate(&mut self, dx: f32, dy: f32) {
        self.transform = self.transform.post_concat(&Matrix::translation(dx, dy));
    }

    /// Draws the source through the transform with antialiased edges (`RenderContent`), resampled with the Mitchell
    /// cubic as C# does. Affine transforms only.
    pub fn render(&self, target: &mut Pixmap, offset: Transform) {
        let Some(t) = self.transform.to_transform() else { return };
        let full = offset.pre_concat(t);
        if is_whole_pixel_move(&full) {
            mitchell_at(target, self.source.pixmap(), full.tx as i32, full.ty as i32);
            return;
        }
        let (w, h) = (self.source.width() as f32, self.source.height() as f32);
        let shader = Pattern::new(self.source.pixmap().as_ref(), SpreadMode::Pad, FilterQuality::Bicubic, 1.0, Transform::identity());
        let paint = Paint { shader, anti_alias: true, ..Paint::default() };
        if let Some(r) = tiny_skia::Rect::from_xywh(0.0, 0.0, w, h) {
            target.fill_rect(r, &paint, full, None);
        }
    }
}

fn is_whole_pixel_move(t: &Transform) -> bool {
    let integer = |v: f32| v == v.round();
    t.sx == 1.0 && t.sy == 1.0 && t.kx == 0.0 && t.ky == 0.0 && integer(t.tx) && integer(t.ty)
}

/// The Mitchell cubic (B = C = 1/3) of an image moved by whole pixels: every pixel is 16/18 of itself and 1/18 of each
/// neighbour along each axis, edges clamped. Skia resamples even then, where tiny-skia's bicubic switches to nearest
/// neighbour for a pure move.
fn mitchell_at(target: &mut Pixmap, source: &Pixmap, dx: i32, dy: i32) {
    const W: [f32; 3] = [1.0 / 18.0, 16.0 / 18.0, 1.0 / 18.0];
    let (sw, sh) = (source.width() as i32, source.height() as i32);
    let (tw, th) = (target.width() as i32, target.height() as i32);
    let src = source.data();
    let at = |x: i32, y: i32, c: usize| src[((y.clamp(0, sh - 1) * sw + x.clamp(0, sw - 1)) * 4) as usize + c] as f32;
    let dst = target.data_mut();
    for y in 0..sh {
        let ty = y + dy;
        if ty < 0 || ty >= th {
            continue;
        }
        for x in 0..sw {
            let tx = x + dx;
            if tx < 0 || tx >= tw {
                continue;
            }
            let mut px = [0f32; 4];
            for (j, wy) in W.iter().enumerate() {
                for (i, wx) in W.iter().enumerate() {
                    for (c, v) in px.iter_mut().enumerate() {
                        *v += wy * wx * at(x + i as i32 - 1, y + j as i32 - 1, c);
                    }
                }
            }
            let a = px[3].round().clamp(0.0, 255.0);
            let i = ((ty * tw + tx) * 4) as usize;
            for c in 0..3 {
                dst[i + c] = px[c].round().clamp(0.0, a) as u8;
            }
            dst[i + 3] = a as u8;
        }
    }
}

/// An adjustment layer's content (`AdjustmentLayer`).
#[derive(Clone, Debug, PartialEq)]
pub struct AdjustmentContent {
    pub settings: AdjustmentSettings,
}
