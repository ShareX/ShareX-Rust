//! The selection tools (`Tools/SelectTools.cs`): Rectangle and Ellipse select, Lasso, Polygon lasso and Magic wand.

use std::sync::Arc;

use crate::compositor;
use crate::editor::Editor;
use crate::geometry::{PointI, RectI};
use crate::raster;
use crate::selection::{SelectionMask, SelectionMode};

use super::{Key, Modifiers, Overlay, Tool, ToolId, ToolPointer, box_of, constrain_angle, constrain_square, size_status, snap_to_grid};

/// Shift adds, Alt subtracts, both intersect; otherwise the mode chosen in the options bar.
fn mode_for(editor: &Editor, p: ToolPointer) -> SelectionMode {
    match (p.shift(), p.alt()) {
        (true, true) => SelectionMode::Intersect,
        (true, false) => SelectionMode::Add,
        (false, true) => SelectionMode::Subtract,
        _ => editor.settings.selection_mode,
    }
}

fn apply(editor: &mut Editor, mask: SelectionMask, mode: SelectionMode) {
    let Some(sprite) = editor.sprite() else { return };
    let combined = SelectionMask::combine(sprite.selection.as_deref(), &mask, mode);
    editor.set_selection(combined.map(Arc::new));
}

/// Dragging the selection outline (not its pixels) from a plain press inside it (`SelectToolBase`'s move).
#[derive(Default)]
struct OutlineMove {
    original: Option<Option<Arc<SelectionMask>>>,
    start: PointI,
    moved: bool,
}

impl OutlineMove {
    fn try_begin(&mut self, editor: &mut Editor, p: ToolPointer) -> bool {
        let Some(selection) = editor.sprite().and_then(|s| s.selection.clone()) else { return false };
        if mode_for(editor, p) != SelectionMode::Replace || !selection.get(p.x, p.y) {
            return false;
        }
        editor.commit_floating();
        self.original = Some(editor.sprite().and_then(|s| s.selection.clone()));
        self.start = p.pixel();
        self.moved = false;
        true
    }

    fn is_moving(&self) -> bool {
        self.original.is_some()
    }

    fn drag(&mut self, editor: &mut Editor, p: ToolPointer) {
        let Some(original) = &self.original else { return };
        let (dx, dy) = (p.x - self.start.x, p.y - self.start.y);
        self.moved |= dx != 0 || dy != 0;
        let offset = original.as_ref().and_then(|m| m.offset(dx, dy)).map(Arc::new);
        let Some(sprite) = editor.sprite_mut() else { return };
        sprite.selection = offset;
        editor.invalidate_overlay();
    }

    fn end(&mut self, editor: &mut Editor) {
        let Some(original) = self.original.take() else { return };
        let Some(sprite) = editor.sprite_mut() else { return };
        let moved = std::mem::replace(&mut sprite.selection, original);
        // A click without a drag clears the selection.
        editor.set_selection(if self.moved { moved } else { None });
    }

    fn abandon(&mut self, editor: &mut Editor) {
        if let Some(original) = self.original.take()
            && let Some(sprite) = editor.sprite_mut()
        {
            sprite.selection = original;
        }
    }
}

// ------------------------------------------------------------------ box selections

#[derive(Default)]
struct BoxSelect {
    outline: OutlineMove,
    start: PointI,
    end: PointI,
    dragging: bool,
    shift_at_down: bool,
    mode: SelectionMode,
}

impl BoxSelect {
    fn rect(&self) -> RectI {
        box_of(self.start, self.end)
    }

    fn down(&mut self, editor: &mut Editor, p: ToolPointer) {
        if editor.sprite().is_none() || self.outline.try_begin(editor, p) {
            return;
        }
        editor.commit_floating();
        self.start = snap_to_grid(editor, p.corner());
        self.end = self.start;
        self.mode = mode_for(editor, p);
        self.shift_at_down = p.shift();
        self.dragging = true;
    }

    fn drag(&mut self, editor: &mut Editor, p: ToolPointer) {
        if self.outline.is_moving() {
            self.outline.drag(editor, p);
            return;
        }
        if !self.dragging {
            return;
        }
        let mut end = snap_to_grid(editor, p.corner());
        if p.shift() && !self.shift_at_down {
            end = constrain_square(self.start, end);
        }
        self.end = end;
        let r = self.rect();
        editor.set_status(Some(size_status(r.width(), r.height())));
        editor.invalidate_overlay();
    }

    fn up(&mut self, editor: &mut Editor, create: fn(i32, i32, RectI) -> SelectionMask) {
        if self.outline.is_moving() {
            self.outline.end(editor);
            return;
        }
        let Some(sprite) = editor.sprite() else { return };
        if !self.dragging {
            return;
        }
        let (w, h) = (sprite.width(), sprite.height());
        self.dragging = false;
        editor.set_status(None);
        let r = self.rect();
        if r.width() <= 0 || r.height() <= 0 {
            // A click without a drag clears the selection.
            if self.mode == SelectionMode::Replace {
                editor.set_selection(None);
            }
        } else {
            apply(editor, create(w, h, r), self.mode);
        }
        editor.invalidate_overlay();
    }

    fn cancel(&mut self, editor: &mut Editor) {
        self.outline.abandon(editor);
        self.dragging = false;
        editor.invalidate_overlay();
    }
}

macro_rules! box_select_tool {
    ($name:ident, $id:expr, $create:expr, $overlay:ident) => {
        #[derive(Default)]
        pub struct $name {
            inner: BoxSelect,
        }

        impl Tool for $name {
            fn id(&self) -> ToolId {
                $id
            }

            fn down(&mut self, editor: &mut Editor, p: ToolPointer) {
                self.inner.down(editor, p);
            }

            fn drag(&mut self, editor: &mut Editor, p: ToolPointer) {
                self.inner.drag(editor, p);
            }

            fn up(&mut self, editor: &mut Editor, _p: ToolPointer) {
                self.inner.up(editor, $create);
            }

            fn cancel(&mut self, editor: &mut Editor) {
                self.inner.cancel(editor);
            }

            fn overlay(&self, _editor: &Editor, out: &mut Vec<Overlay>) {
                if self.inner.dragging {
                    out.push(Overlay::$overlay(self.inner.rect()));
                }
            }
        }
    };
}

box_select_tool!(RectSelectTool, ToolId::RectSelect, SelectionMask::from_rect, RectOutline);
box_select_tool!(EllipseSelectTool, ToolId::EllipseSelect, SelectionMask::from_ellipse, EllipseOutline);

// ------------------------------------------------------------------ lasso

#[derive(Default)]
pub struct LassoTool {
    outline: OutlineMove,
    points: Vec<PointI>,
    mode: SelectionMode,
    dragging: bool,
}

impl Tool for LassoTool {
    fn id(&self) -> ToolId {
        ToolId::Lasso
    }

    fn down(&mut self, editor: &mut Editor, p: ToolPointer) {
        if editor.sprite().is_none() || self.outline.try_begin(editor, p) {
            return;
        }
        editor.commit_floating();
        self.points.clear();
        self.points.push(p.pixel());
        self.mode = mode_for(editor, p);
        self.dragging = true;
    }

    fn drag(&mut self, editor: &mut Editor, p: ToolPointer) {
        if self.outline.is_moving() {
            self.outline.drag(editor, p);
            return;
        }
        if !self.dragging || self.points.last() == Some(&p.pixel()) {
            return;
        }
        self.points.push(p.pixel());
        editor.invalidate_overlay();
    }

    fn up(&mut self, editor: &mut Editor, _p: ToolPointer) {
        if self.outline.is_moving() {
            self.outline.end(editor);
            return;
        }
        let Some(sprite) = editor.sprite() else { return };
        if !self.dragging {
            return;
        }
        let (w, h) = (sprite.width(), sprite.height());
        self.dragging = false;
        if self.points.len() < 3 {
            if self.mode == SelectionMode::Replace {
                editor.set_selection(None);
            }
        } else {
            apply(editor, SelectionMask::from_polygon(w, h, &self.points), self.mode);
        }
        self.points.clear();
        editor.invalidate_overlay();
    }

    fn cancel(&mut self, editor: &mut Editor) {
        self.outline.abandon(editor);
        self.dragging = false;
        self.points.clear();
        editor.invalidate_overlay();
    }

    fn overlay(&self, _editor: &Editor, out: &mut Vec<Overlay>) {
        if self.dragging {
            out.push(Overlay::PixelPath { points: self.points.clone(), closed: true });
        }
    }
}

// ------------------------------------------------------------------ polygon lasso

#[derive(Default)]
pub struct PolygonLassoTool {
    points: Vec<PointI>,
    cursor: PointI,
    mode: SelectionMode,
}

impl PolygonLassoTool {
    fn finish(&mut self, editor: &mut Editor) {
        if let Some(sprite) = editor.sprite()
            && self.points.len() >= 3
        {
            let mask = SelectionMask::from_polygon(sprite.width(), sprite.height(), &self.points);
            apply(editor, mask, self.mode);
        }
        self.points.clear();
        editor.invalidate_overlay();
    }
}

impl Tool for PolygonLassoTool {
    fn id(&self) -> ToolId {
        ToolId::PolygonLasso
    }

    fn down(&mut self, editor: &mut Editor, p: ToolPointer) {
        if editor.sprite().is_none() {
            return;
        }
        if self.points.is_empty() {
            editor.commit_floating();
            self.mode = mode_for(editor, p);
        }
        let point = match self.points.last() {
            Some(&last) if p.shift() => constrain_angle(last, p.pixel()),
            _ => p.pixel(),
        };
        // Clicking the first point again closes the polygon.
        if self.points.len() >= 3 && (point.x - self.points[0].x).abs() <= 1 && (point.y - self.points[0].y).abs() <= 1 {
            self.finish(editor);
            return;
        }
        self.points.push(point);
        self.cursor = point;
        editor.invalidate_overlay();
    }

    fn hover(&mut self, editor: &mut Editor, p: ToolPointer) {
        let Some(&last) = self.points.last() else { return };
        self.cursor = if p.shift() { constrain_angle(last, p.pixel()) } else { p.pixel() };
        editor.invalidate_overlay();
    }

    fn drag(&mut self, editor: &mut Editor, p: ToolPointer) {
        self.hover(editor, p);
    }

    fn double_click(&mut self, editor: &mut Editor, _p: ToolPointer) -> bool {
        if self.points.is_empty() {
            return false;
        }
        self.finish(editor);
        true
    }

    fn key_down(&mut self, editor: &mut Editor, key: Key, _modifiers: Modifiers) -> bool {
        if self.points.is_empty() {
            return false;
        }
        match key {
            Key::Enter => self.finish(editor),
            Key::Escape => self.cancel(editor),
            Key::Back | Key::Delete => {
                self.points.pop();
                editor.invalidate_overlay();
            }
            _ => return false,
        }
        true
    }

    fn cancel(&mut self, editor: &mut Editor) {
        self.points.clear();
        editor.invalidate_overlay();
    }

    fn overlay(&self, _editor: &Editor, out: &mut Vec<Overlay>) {
        if self.points.is_empty() {
            return;
        }
        let mut preview = self.points.clone();
        preview.push(self.cursor);
        out.push(Overlay::PixelPath { points: preview, closed: false });
    }
}

// ------------------------------------------------------------------ magic wand

pub struct MagicWandTool;

impl Tool for MagicWandTool {
    fn id(&self) -> ToolId {
        ToolId::MagicWand
    }

    fn down(&mut self, editor: &mut Editor, p: ToolPointer) {
        let Some(sprite) = editor.sprite() else { return };
        if !(0..sprite.width()).contains(&p.x) || !(0..sprite.height()).contains(&p.y) {
            return;
        }
        editor.commit_floating();
        let sprite = editor.sprite().expect("checked");
        let s = &editor.settings;
        let (w, h, frame) = (sprite.width(), sprite.height(), sprite.active_frame());
        let layer = sprite.active_layer().filter(|&l| sprite.pixel_layer(l).is_some());
        let source = match layer {
            Some(layer) if !s.wand_all_layers => {
                sprite.get_buffer(layer, frame).map_or_else(|| crate::buffer::PixelBuffer::new(w, h), |b| (**b).clone())
            }
            _ => compositor::flatten(sprite, frame, true, None),
        };
        let region = raster::flood_region(&source, p.x, p.y, s.wand_tolerance, s.wand_contiguous, false, None);
        let mode = mode_for(editor, p);
        apply(editor, SelectionMask::new(w, h, region), mode);
    }
}
