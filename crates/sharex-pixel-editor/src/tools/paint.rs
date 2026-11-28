//! The painting tools (`Tools/PaintTools.cs`): Pencil, Eraser, Spray, Shade, Color replace, Bucket, Gradient and the
//! Eyedropper.

use sharex_l10n::tr;

use crate::compositor;
use crate::dotnet::NetRandom;
use crate::editor::{Editor, Stroke};
use crate::geometry::PointI;
use crate::painter::{BrushPattern, Ink, Painter, SymmetryMode};
use crate::raster;

use super::{Overlay, Tool, ToolId, ToolPointer, constrain_angle};

/// What the tools that paint through a [`Painter`] share (`PaintToolBase`).
#[derive(Default)]
pub(crate) struct PaintCore {
    pub stroke: Option<Stroke>,
}

impl PaintCore {
    /// The brush tip in use: the custom brush when one is defined, else the round or square tip of the size.
    pub fn tip(editor: &Editor, size: i32) -> Vec<PointI> {
        editor.custom_tip.clone().unwrap_or_else(|| raster::brush_tip(size, editor.settings.brush_round))
    }

    /// `PaintToolBase.Configure`: the tip, ink, opacity and pattern from the settings.
    pub fn configure(editor: &Editor, painter: &mut Painter, size: i32) {
        let s = &editor.settings;
        painter.tip = Self::tip(editor, size);
        painter.ink = s.ink;
        painter.opacity = s.opacity.clamp(1, 100) * 255 / 100;
        painter.pattern = s.pattern;
    }

    /// Starts a stroke; `configure` runs on the new painter. False when the cel can't be painted.
    pub fn begin(&mut self, editor: &mut Editor, p: ToolPointer, configure: impl FnOnce(&Editor, &mut Painter)) -> bool {
        self.stroke = editor.create_painter(p.right);
        match &mut self.stroke {
            Some(stroke) => {
                configure(editor, &mut stroke.painter);
                true
            }
            None => false,
        }
    }

    pub fn active(&self) -> bool {
        self.stroke.is_some()
    }

    pub fn painter(&mut self) -> &mut Painter {
        &mut self.stroke.as_mut().expect("a stroke in progress").painter
    }

    /// Runs a painter call on the cel.
    pub fn paint(&mut self, editor: &mut Editor, f: impl FnOnce(&mut Painter, &mut crate::buffer::PixelBuffer)) {
        if let Some(stroke) = &mut self.stroke {
            stroke.paint(editor, f);
        }
    }

    pub fn flush(&mut self, editor: &mut Editor) {
        let Some(stroke) = &mut self.stroke else { return };
        let dirty = stroke.painter.take_dirty();
        if !dirty.is_empty() {
            editor.invalidate_canvas(Some(dirty));
        }
    }

    pub fn end(&mut self, editor: &mut Editor, tool: ToolId) {
        let Some(stroke) = self.stroke.take() else { return };
        let changed = !stroke.painter.total_dirty().is_empty();
        if changed && !matches!(stroke.painter.ink, Ink::Erase | Ink::Lighten | Ink::Darken) {
            editor.add_recent_color(stroke.painter.color);
        }
        if changed {
            editor.commit(tr(tool.title()));
        } else {
            editor.revert_edit();
        }
    }

    pub fn cancel(&mut self, editor: &mut Editor) {
        if self.stroke.take().is_some() {
            editor.revert_edit();
        }
    }
}

macro_rules! paint_common {
    () => {
        fn preview_tip(&self, editor: &Editor) -> Option<Vec<PointI>> {
            Some(PaintCore::tip(editor, Self::size(editor)))
        }

        fn has_pending_edit(&self) -> bool {
            self.core.active()
        }
    };
}

// ------------------------------------------------------------------ pencil

#[derive(Default)]
pub struct PencilTool {
    core: PaintCore,
    points: Vec<PointI>,
    last: Option<PointI>,
}

impl PencilTool {
    fn size(editor: &Editor) -> i32 {
        editor.settings.brush_size
    }

    fn add_point(&mut self, editor: &mut Editor, point: PointI) {
        // Pixel perfect: a point that only forms the corner of an L between its neighbours is removed again.
        if editor.settings.pixel_perfect && Self::size(editor) == 1 && self.points.len() >= 2 {
            let (a, b) = (self.points[self.points.len() - 2], self.points[self.points.len() - 1]);
            if (a.x == b.x || a.y == b.y) && (point.x == b.x || point.y == b.y) && a.x != point.x && a.y != point.y {
                self.core.paint(editor, |p, t| p.restore_stamp(t, b.x, b.y));
                self.points.pop();
            }
        }
        self.core.paint(editor, |p, t| p.stamp(t, point.x, point.y));
        self.points.push(point);
    }
}

impl Tool for PencilTool {
    fn id(&self) -> ToolId {
        ToolId::Pencil
    }

    paint_common!();

    fn down(&mut self, editor: &mut Editor, p: ToolPointer) {
        if !self.core.begin(editor, p, |e, painter| PaintCore::configure(e, painter, Self::size(e))) {
            return;
        }
        self.points.clear();
        match self.last {
            Some(last) if p.shift() => self.core.paint(editor, |pa, t| pa.line(t, last.x, last.y, p.x, p.y)),
            _ => self.core.paint(editor, |pa, t| pa.stamp(t, p.x, p.y)),
        }
        self.points.push(p.pixel());
        self.core.flush(editor);
    }

    fn drag(&mut self, editor: &mut Editor, p: ToolPointer) {
        if !self.core.active() || self.points.is_empty() {
            return;
        }
        let from = self.points[self.points.len() - 1];
        if from == p.pixel() {
            return;
        }
        let points = raster::line_points(from.x, from.y, p.x, p.y);
        for &point in points.iter().skip(1) {
            self.add_point(editor, point);
        }
        self.core.flush(editor);
    }

    fn up(&mut self, editor: &mut Editor, p: ToolPointer) {
        if !self.core.active() {
            return;
        }
        self.last = Some(self.points.last().copied().unwrap_or(p.pixel()));
        self.core.end(editor, ToolId::Pencil);
    }

    fn cancel(&mut self, editor: &mut Editor) {
        self.core.cancel(editor);
    }
}

// ------------------------------------------------------------------ eraser, shade and colour replace

/// The press-and-drag stroke the Eraser, Shade and Color replace tools share: a stamp, then lines between pointer
/// positions.
#[derive(Default)]
struct LineStroke {
    core: PaintCore,
    previous: PointI,
}

impl LineStroke {
    fn down(&mut self, editor: &mut Editor, p: ToolPointer, configure: impl FnOnce(&Editor, &mut Painter)) {
        if !self.core.begin(editor, p, configure) {
            return;
        }
        self.core.paint(editor, |pa, t| pa.stamp(t, p.x, p.y));
        self.previous = p.pixel();
        self.core.flush(editor);
    }

    fn drag(&mut self, editor: &mut Editor, p: ToolPointer) {
        if !self.core.active() || p.pixel() == self.previous {
            return;
        }
        let prev = self.previous;
        self.core.paint(editor, |pa, t| pa.line(t, prev.x, prev.y, p.x, p.y));
        self.previous = p.pixel();
        self.core.flush(editor);
    }
}

macro_rules! line_stroke_tool {
    ($name:ident, $id:expr, $size:expr, $configure:expr) => {
        #[derive(Default)]
        pub struct $name {
            stroke: LineStroke,
        }

        impl $name {
            fn size(editor: &Editor) -> i32 {
                ($size)(editor)
            }
        }

        impl Tool for $name {
            fn id(&self) -> ToolId {
                $id
            }

            fn preview_tip(&self, editor: &Editor) -> Option<Vec<PointI>> {
                Some(PaintCore::tip(editor, Self::size(editor)))
            }

            fn has_pending_edit(&self) -> bool {
                self.stroke.core.active()
            }

            fn down(&mut self, editor: &mut Editor, p: ToolPointer) {
                self.stroke.down(editor, p, |e, painter| {
                    PaintCore::configure(e, painter, Self::size(e));
                    ($configure)(e, painter, p);
                });
            }

            fn drag(&mut self, editor: &mut Editor, p: ToolPointer) {
                self.stroke.drag(editor, p);
            }

            fn up(&mut self, editor: &mut Editor, _p: ToolPointer) {
                self.stroke.core.end(editor, $id);
            }

            fn cancel(&mut self, editor: &mut Editor) {
                self.stroke.core.cancel(editor);
            }
        }
    };
}

line_stroke_tool!(EraserTool, ToolId::Eraser, |e: &Editor| e.settings.eraser_size, |_: &Editor, painter: &mut Painter, _: ToolPointer| {
    painter.ink = Ink::Erase;
    painter.pattern = BrushPattern::Solid;
});

// Lightens (left button) or darkens (right button) pixels along the palette.
line_stroke_tool!(ShadeTool, ToolId::Shade, |e: &Editor| e.settings.brush_size, |e: &Editor, painter: &mut Painter, p: ToolPointer| {
    painter.ink = if p.right { Ink::Darken } else { Ink::Lighten };
    painter.pattern = e.settings.pattern;
});

// Paints the foreground colour only over pixels of the background colour (and the reverse with the right button).
line_stroke_tool!(ColorReplaceTool, ToolId::ColorReplace, |e: &Editor| e.settings.brush_size, |e: &Editor, painter: &mut Painter, p: ToolPointer| {
    painter.ink = Ink::ReplaceColor;
    painter.secondary_color = if p.right { e.foreground() } else { e.background() };
    painter.tolerance = e.settings.fill_tolerance;
});

// ------------------------------------------------------------------ spray

pub struct SprayTool {
    core: PaintCore,
    random: NetRandom,
    position: PointI,
    spraying: bool,
}

impl Default for SprayTool {
    fn default() -> Self {
        Self { core: PaintCore::default(), random: NetRandom::from_time(), position: PointI::default(), spraying: false }
    }
}

impl SprayTool {
    /// The spray's random generator, for tests that need the C# sequence of a seeded `System.Random`.
    pub fn seed(&mut self, seed: i32) {
        self.random = NetRandom::new(seed);
    }

    fn size(editor: &Editor) -> i32 {
        editor.settings.brush_size
    }

    fn emit(&mut self, editor: &mut Editor) {
        if !self.core.active() {
            return;
        }
        let radius = editor.settings.spray_radius.max(1);
        let count = (editor.settings.spray_density * radius / 8).max(1);
        for _ in 0..count {
            let angle = self.random.next_double() * std::f64::consts::PI * 2.0;
            let distance = self.random.next_double().sqrt() * radius as f64;
            let x = self.position.x + (angle.cos() * distance).round_ties_even() as i32;
            let y = self.position.y + (angle.sin() * distance).round_ties_even() as i32;
            self.core.paint(editor, |pa, t| pa.stamp(t, x, y));
        }
        self.core.flush(editor);
    }
}

impl Tool for SprayTool {
    fn id(&self) -> ToolId {
        ToolId::Spray
    }

    fn preview_tip(&self, editor: &Editor) -> Option<Vec<PointI>> {
        Some(raster::brush_tip((editor.settings.spray_radius * 2).max(1), true))
    }

    fn has_pending_edit(&self) -> bool {
        self.core.active()
    }

    fn down(&mut self, editor: &mut Editor, p: ToolPointer) {
        if !self.core.begin(editor, p, |e, painter| PaintCore::configure(e, painter, Self::size(e))) {
            return;
        }
        self.position = p.pixel();
        self.emit(editor);
        self.spraying = true;
    }

    fn drag(&mut self, _editor: &mut Editor, p: ToolPointer) {
        self.position = p.pixel();
    }

    fn up(&mut self, editor: &mut Editor, _p: ToolPointer) {
        self.spraying = false;
        self.core.end(editor, ToolId::Spray);
    }

    fn cancel(&mut self, editor: &mut Editor) {
        self.spraying = false;
        self.core.cancel(editor);
    }

    /// The C# `DispatcherTimer` ticks every 40 ms from the press to the release.
    fn tick_interval(&self) -> Option<u32> {
        self.spraying.then_some(40)
    }

    fn tick(&mut self, editor: &mut Editor) {
        if self.spraying {
            self.emit(editor);
        }
    }
}

// ------------------------------------------------------------------ bucket

#[derive(Default)]
pub struct BucketTool {
    core: PaintCore,
}

impl Tool for BucketTool {
    fn id(&self) -> ToolId {
        ToolId::Bucket
    }

    fn has_pending_edit(&self) -> bool {
        self.core.active()
    }

    fn down(&mut self, editor: &mut Editor, p: ToolPointer) {
        let Some(sprite) = editor.sprite() else { return };
        if !(0..sprite.width()).contains(&p.x) || !(0..sprite.height()).contains(&p.y) {
            return;
        }
        if !self.core.begin(editor, p, |e, painter| PaintCore::configure(e, painter, e.settings.brush_size)) {
            return;
        }
        let painter = self.core.painter();
        painter.tip = vec![PointI::new(0, 0)];
        painter.symmetry = SymmetryMode::None;
        let s = &editor.settings;
        let sprite = editor.sprite().expect("a stroke has a sprite");
        let flat;
        let source = if s.fill_all_layers {
            flat = compositor::flatten(sprite, sprite.active_frame(), true, None);
            &flat
        } else {
            &**self.core.stroke.as_ref().expect("stroke").painter.original()
        };
        let clip = sprite.selection.as_ref().map(|m| m.data());
        let region = raster::flood_region(source, p.x, p.y, s.fill_tolerance, s.fill_contiguous, s.fill_diagonal, clip);
        self.core.paint(editor, |pa, t| pa.fill_region(t, &region));
        self.core.flush(editor);
        self.core.end(editor, ToolId::Bucket);
    }

    fn cancel(&mut self, editor: &mut Editor) {
        self.core.cancel(editor);
    }
}

// ------------------------------------------------------------------ gradient

#[derive(Default)]
pub struct GradientTool {
    core: PaintCore,
    start: (f32, f32),
    end: (f32, f32),
    right: bool,
}

impl Tool for GradientTool {
    fn id(&self) -> ToolId {
        ToolId::Gradient
    }

    fn has_pending_edit(&self) -> bool {
        self.core.active()
    }

    fn down(&mut self, editor: &mut Editor, p: ToolPointer) {
        if !self.core.begin(editor, p, |e, painter| PaintCore::configure(e, painter, e.settings.brush_size)) {
            return;
        }
        let painter = self.core.painter();
        painter.symmetry = SymmetryMode::None;
        painter.pattern = BrushPattern::Solid;
        self.right = p.right;
        self.start = (p.x as f32 + 0.5, p.y as f32 + 0.5);
        self.end = self.start;
    }

    fn drag(&mut self, editor: &mut Editor, p: ToolPointer) {
        if !self.core.active() {
            return;
        }
        let end = if p.shift() { constrain_angle(PointI::new(self.start.0 as i32, self.start.1 as i32), p.pixel()) } else { p.pixel() };
        self.end = (end.x as f32 + 0.5, end.y as f32 + 0.5);
        let (fg, bg) = (editor.foreground(), editor.background());
        let from = if self.right { bg } else { fg };
        let to = if editor.settings.gradient_to_transparent {
            0
        } else if self.right {
            fg
        } else {
            bg
        };
        let (radial, dither) = (editor.settings.gradient_radial, editor.settings.gradient_dither);
        let (start, stop) = (self.start, self.end);
        self.core.paint(editor, |pa, t| {
            pa.restore_all(t);
            pa.gradient(t, start.0, start.1, stop.0, stop.1, from, to, radial, dither, None);
        });
        self.core.flush(editor);
    }

    fn up(&mut self, editor: &mut Editor, _p: ToolPointer) {
        self.core.end(editor, ToolId::Gradient);
    }

    fn cancel(&mut self, editor: &mut Editor) {
        self.core.cancel(editor);
    }

    fn overlay(&self, _editor: &Editor, out: &mut Vec<Overlay>) {
        if self.core.active() {
            out.push(Overlay::Line { x0: self.start.0 as f64, y0: self.start.1 as f64, x1: self.end.0 as f64, y1: self.end.1 as f64 });
        }
    }
}

// ------------------------------------------------------------------ eyedropper

pub struct EyedropperTool;

impl EyedropperTool {
    fn pick(editor: &mut Editor, p: ToolPointer) {
        let Some(c) = editor.sample_color(p.x, p.y, editor.settings.eyedropper_all_layers) else { return };
        if c >> 24 == 0 {
            return;
        }
        if p.right {
            editor.set_background(c);
        } else {
            editor.set_foreground(c);
        }
    }
}

impl Tool for EyedropperTool {
    fn id(&self) -> ToolId {
        ToolId::Eyedropper
    }

    fn down(&mut self, editor: &mut Editor, p: ToolPointer) {
        Self::pick(editor, p);
    }

    fn drag(&mut self, editor: &mut Editor, p: ToolPointer) {
        Self::pick(editor, p);
    }
}
