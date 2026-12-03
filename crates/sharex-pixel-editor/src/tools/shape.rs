//! The shape tools (`Tools/ShapeTools.cs`): Line, Curve, Rectangle, Ellipse and Contour.

use sharex_l10n::{pixel_editor as text, tr};

use crate::editor::Editor;
use crate::geometry::PointI;
use crate::painter::Painter;

use super::paint::PaintCore;
use super::{Key, Modifiers, Tool, ToolId, ToolPointer, constrain_angle, constrain_square, size_status, snap_to_grid};

/// The drag a box or line tool shares (`ShapeToolBase`); the shape is redrawn from the untouched cel on every move.
#[derive(Default)]
struct ShapeDrag {
    core: PaintCore,
    start: PointI,
    end: PointI,
    dragging: bool,
}

/// How a shape tool constrains its points and draws.
trait Shape {
    const ID: ToolId;

    /// Applies the Shift and Ctrl constraints to the dragged end point.
    fn constrain(from: PointI, to: PointI, _p: ToolPointer) -> (PointI, PointI) {
        (from, to)
    }

    fn draw(filled: bool, painter: &mut Painter, target: &mut crate::buffer::PixelBuffer, from: PointI, to: PointI);
}

impl ShapeDrag {
    fn down<S: Shape>(&mut self, editor: &mut Editor, p: ToolPointer) {
        if !self.core.begin(editor, p, |e, painter| PaintCore::configure(e, painter, e.settings.brush_size)) {
            return;
        }
        self.start = snap_to_grid(editor, p.pixel());
        self.end = self.start;
        self.dragging = true;
        self.redraw::<S>(editor, p);
    }

    fn drag<S: Shape>(&mut self, editor: &mut Editor, p: ToolPointer) {
        if !self.core.active() || !self.dragging {
            return;
        }
        self.end = snap_to_grid(editor, p.pixel());
        self.redraw::<S>(editor, p);
    }

    fn redraw<S: Shape>(&mut self, editor: &mut Editor, p: ToolPointer) {
        let (from, to) = S::constrain(self.start, self.end, p);
        let filled = editor.settings.shape_filled;
        self.core.paint(editor, |pa, t| {
            pa.restore_all(t);
            S::draw(filled, pa, t, from, to);
        });
        self.core.flush(editor);
        editor.set_status(Some(size_status((to.x - from.x).abs() + 1, (to.y - from.y).abs() + 1)));
    }

    fn up(&mut self, editor: &mut Editor, id: ToolId) {
        self.dragging = false;
        editor.set_status(None);
        self.core.end(editor, id);
    }

    fn cancel(&mut self, editor: &mut Editor) {
        self.dragging = false;
        self.core.cancel(editor);
    }
}

macro_rules! shape_tool {
    ($name:ident, $shape:ident) => {
        #[derive(Default)]
        pub struct $name {
            drag: ShapeDrag,
        }

        impl Tool for $name {
            fn id(&self) -> ToolId {
                <$shape as Shape>::ID
            }

            fn preview_tip(&self, editor: &Editor) -> Option<Vec<PointI>> {
                Some(PaintCore::tip(editor, editor.settings.brush_size))
            }

            fn has_pending_edit(&self) -> bool {
                self.drag.core.active()
            }

            fn down(&mut self, editor: &mut Editor, p: ToolPointer) {
                self.drag.down::<$shape>(editor, p);
            }

            fn drag(&mut self, editor: &mut Editor, p: ToolPointer) {
                self.drag.drag::<$shape>(editor, p);
            }

            fn up(&mut self, editor: &mut Editor, _p: ToolPointer) {
                self.drag.up(editor, <$shape as Shape>::ID);
            }

            fn cancel(&mut self, editor: &mut Editor) {
                self.drag.cancel(editor);
            }
        }
    };
}

struct LineShape;

impl Shape for LineShape {
    const ID: ToolId = ToolId::Line;

    fn constrain(from: PointI, to: PointI, p: ToolPointer) -> (PointI, PointI) {
        (from, if p.shift() { constrain_angle(from, to) } else { to })
    }

    fn draw(_filled: bool, painter: &mut Painter, target: &mut crate::buffer::PixelBuffer, from: PointI, to: PointI) {
        painter.line(target, from.x, from.y, to.x, to.y);
    }
}

/// Shift makes the box square; Ctrl grows it from its centre (`RectangleTool.BoxConstrain`).
fn box_constrain(mut from: PointI, mut to: PointI, p: ToolPointer) -> (PointI, PointI) {
    if p.shift() {
        to = constrain_square(from, to);
    }
    if p.control() {
        from = PointI::new(2 * from.x - to.x, 2 * from.y - to.y);
    }
    (from, to)
}

struct RectangleShape;

impl Shape for RectangleShape {
    const ID: ToolId = ToolId::Rectangle;

    fn constrain(from: PointI, to: PointI, p: ToolPointer) -> (PointI, PointI) {
        box_constrain(from, to, p)
    }

    fn draw(filled: bool, painter: &mut Painter, target: &mut crate::buffer::PixelBuffer, from: PointI, to: PointI) {
        painter.rect(target, from.x, from.y, to.x, to.y, filled);
    }
}

struct EllipseShape;

impl Shape for EllipseShape {
    const ID: ToolId = ToolId::Ellipse;

    fn constrain(from: PointI, to: PointI, p: ToolPointer) -> (PointI, PointI) {
        box_constrain(from, to, p)
    }

    fn draw(filled: bool, painter: &mut Painter, target: &mut crate::buffer::PixelBuffer, from: PointI, to: PointI) {
        painter.ellipse(target, from.x, from.y, to.x, to.y, filled);
    }
}

shape_tool!(LineTool, LineShape);
shape_tool!(RectangleTool, RectangleShape);
shape_tool!(EllipseTool, EllipseShape);

// ------------------------------------------------------------------ curve

/// Drag a line, then move the pointer to bend it and click to finish.
#[derive(Default)]
pub struct CurveTool {
    core: PaintCore,
    start: PointI,
    end: PointI,
    control: PointI,
    phase: i32,
}

impl CurveTool {
    fn redraw(&mut self, editor: &mut Editor) {
        let (start, end, control) = (self.start, self.end, self.control);
        self.core.paint(editor, |pa, t| {
            pa.restore_all(t);
            // The curve passes through the control point: convert it to the matching quadratic Bezier handle.
            let hx = 2.0 * control.x as f64 - (start.x + end.x) as f64 / 2.0;
            let hy = 2.0 * control.y as f64 - (start.y + end.y) as f64 / 2.0;
            let steps = 8.max(((end.x - start.x).abs() + (end.y - start.y).abs() + (control.x - start.x).abs() + (control.y - start.y).abs()) / 2);
            let mut previous = start;
            for i in 1..=steps {
                let t_ = i as f64 / steps as f64;
                let u = 1.0 - t_;
                let point = PointI::new(
                    (u * u * start.x as f64 + 2.0 * u * t_ * hx + t_ * t_ * end.x as f64).round_ties_even() as i32,
                    (u * u * start.y as f64 + 2.0 * u * t_ * hy + t_ * t_ * end.y as f64).round_ties_even() as i32,
                );
                if point == previous {
                    continue;
                }
                pa.line(t, previous.x, previous.y, point.x, point.y);
                previous = point;
            }
            if previous == start {
                pa.stamp(t, start.x, start.y);
            }
        });
        self.core.flush(editor);
    }
}

impl Tool for CurveTool {
    fn id(&self) -> ToolId {
        ToolId::Curve
    }

    fn preview_tip(&self, editor: &Editor) -> Option<Vec<PointI>> {
        Some(PaintCore::tip(editor, editor.settings.brush_size))
    }

    fn has_pending_edit(&self) -> bool {
        self.core.active()
    }

    fn down(&mut self, editor: &mut Editor, p: ToolPointer) {
        if self.phase == 2 && self.core.active() {
            self.control = p.pixel();
            self.redraw(editor);
            self.phase = 0;
            self.core.end(editor, ToolId::Curve);
            return;
        }
        if !self.core.begin(editor, p, |e, painter| PaintCore::configure(e, painter, e.settings.brush_size)) {
            return;
        }
        self.start = p.pixel();
        self.end = self.start;
        self.control = self.start;
        self.phase = 1;
        self.redraw(editor);
    }

    fn drag(&mut self, editor: &mut Editor, p: ToolPointer) {
        if !self.core.active() || self.phase != 1 {
            return;
        }
        self.end = if p.shift() { constrain_angle(self.start, p.pixel()) } else { p.pixel() };
        self.control = PointI::new((self.start.x + self.end.x) / 2, (self.start.y + self.end.y) / 2);
        self.redraw(editor);
    }

    fn up(&mut self, editor: &mut Editor, _p: ToolPointer) {
        if !self.core.active() || self.phase != 1 {
            return;
        }
        if self.start == self.end {
            self.phase = 0;
            self.core.end(editor, ToolId::Curve);
            return;
        }
        self.phase = 2;
        editor.set_status(Some(tr(text::Tool_Curve_Bend).to_owned()));
    }

    fn hover(&mut self, editor: &mut Editor, p: ToolPointer) {
        if !self.core.active() || self.phase != 2 {
            return;
        }
        self.control = p.pixel();
        self.redraw(editor);
    }

    fn cancel(&mut self, editor: &mut Editor) {
        self.phase = 0;
        editor.set_status(None);
        self.core.cancel(editor);
    }

    fn key_down(&mut self, editor: &mut Editor, key: Key, _modifiers: Modifiers) -> bool {
        if key == Key::Escape && self.core.active() {
            self.cancel(editor);
            return true;
        }
        false
    }
}

// ------------------------------------------------------------------ contour

/// Draws a freehand outline that is closed and filled on release.
#[derive(Default)]
pub struct ContourTool {
    core: PaintCore,
    points: Vec<PointI>,
}

impl Tool for ContourTool {
    fn id(&self) -> ToolId {
        ToolId::Contour
    }

    fn preview_tip(&self, editor: &Editor) -> Option<Vec<PointI>> {
        Some(PaintCore::tip(editor, editor.settings.brush_size))
    }

    fn has_pending_edit(&self) -> bool {
        self.core.active()
    }

    fn down(&mut self, editor: &mut Editor, p: ToolPointer) {
        if !self.core.begin(editor, p, |e, painter| PaintCore::configure(e, painter, e.settings.brush_size)) {
            return;
        }
        self.points.clear();
        self.points.push(p.pixel());
        self.core.paint(editor, |pa, t| pa.stamp(t, p.x, p.y));
        self.core.flush(editor);
    }

    fn drag(&mut self, editor: &mut Editor, p: ToolPointer) {
        if !self.core.active() || self.points.last().is_none_or(|&l| l == p.pixel()) {
            return;
        }
        let from = *self.points.last().expect("checked");
        self.core.paint(editor, |pa, t| pa.line(t, from.x, from.y, p.x, p.y));
        self.points.push(p.pixel());
        self.core.flush(editor);
    }

    fn up(&mut self, editor: &mut Editor, _p: ToolPointer) {
        if !self.core.active() {
            return;
        }
        if self.points.len() > 1 {
            let (first, last) = (self.points[0], self.points[self.points.len() - 1]);
            let filled = editor.settings.shape_filled;
            let points = self.points.clone();
            self.core.paint(editor, |pa, t| {
                pa.line(t, last.x, last.y, first.x, first.y);
                if filled {
                    pa.polygon(t, &points, true);
                }
            });
            self.core.flush(editor);
        }
        self.core.end(editor, ToolId::Contour);
    }

    fn cancel(&mut self, editor: &mut Editor) {
        self.core.cancel(editor);
    }
}
