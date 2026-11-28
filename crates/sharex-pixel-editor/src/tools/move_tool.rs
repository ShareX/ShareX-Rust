//! The Move tool (`Tools/MoveTool.cs`): lifts the selection (or the whole cel) as floating pixels and moves, scales,
//! rotates and nudges them.

use sharex_l10n::{pixel_editor as text, tr};

use crate::editor::{Editor, Floating, format};

use super::{CursorKind, Key, Modifiers, Overlay, Tool, ToolId, ToolPointer};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Drag {
    #[default]
    None,
    Move,
    Scale,
    Rotate,
}

/// The eight scale handles, clockwise from the top-left corner, as offsets in half sizes.
const HANDLES: [(i32, i32); 8] = [(-1, -1), (0, -1), (1, -1), (1, 0), (1, 1), (0, 1), (-1, 1), (-1, 0)];

#[derive(Default)]
pub struct MoveTool {
    drag: Drag,
    handle: usize,
    start_x: f64,
    start_y: f64,
    start_w: f64,
    start_h: f64,
    start_angle: f64,
    pointer_x: f64,
    pointer_y: f64,
}

fn to_local(f: &Floating, x: f64, y: f64) -> (f64, f64) {
    let radians = f.angle * std::f64::consts::PI / 180.0;
    let (cos, sin) = (radians.cos(), radians.sin());
    let (dx, dy) = (x - f.center_x(), y - f.center_y());
    (dx * cos + dy * sin, -dx * sin + dy * cos)
}

fn to_document(f: &Floating, lx: f64, ly: f64) -> (f64, f64) {
    let radians = f.angle * std::f64::consts::PI / 180.0;
    let (cos, sin) = (radians.cos(), radians.sin());
    (f.center_x() + lx * cos - ly * sin, f.center_y() + lx * sin + ly * cos)
}

fn round(v: f64) -> f64 {
    v.round_ties_even()
}

impl MoveTool {
    fn hit_test(editor: &Editor, f: &Floating, p: ToolPointer) -> (Drag, usize) {
        let zoom = editor.view().map_or(1.0, |v| v.zoom());
        let tolerance = 7.0 / zoom;
        let (lx, ly) = to_local(f, p.fx, p.fy);
        let (hw, hh) = (f.width / 2.0, f.height / 2.0);
        if lx.abs() <= tolerance && (ly - (-hh - 22.0 / zoom)).abs() <= tolerance {
            return (Drag::Rotate, 0);
        }
        for (i, &(hx, hy)) in HANDLES.iter().enumerate() {
            if (lx - hx as f64 * hw).abs() <= tolerance && (ly - hy as f64 * hh).abs() <= tolerance {
                return (Drag::Scale, i);
            }
        }
        if lx.abs() <= hw && ly.abs() <= hh { (Drag::Move, 0) } else { (Drag::None, 0) }
    }

    fn scale(&self, f: &mut Floating, p: ToolPointer) {
        // Work in the frame of the rectangle as it was when the drag began.
        f.x = self.start_x;
        f.y = self.start_y;
        f.width = self.start_w;
        f.height = self.start_h;
        let (lx, ly) = to_local(f, p.fx, p.fy);
        let (mut left, mut right, mut top, mut bottom) = (-self.start_w / 2.0, self.start_w / 2.0, -self.start_h / 2.0, self.start_h / 2.0);
        let (hx, hy) = HANDLES[self.handle];
        if hx > 0 {
            right = (left + 1.0).max(round(lx - left) + left);
        }
        if hx < 0 {
            left = (right - 1.0).min(right - round(right - lx));
        }
        if hy > 0 {
            bottom = (top + 1.0).max(round(ly - top) + top);
        }
        if hy < 0 {
            top = (bottom - 1.0).min(bottom - round(bottom - ly));
        }
        if p.shift() && hx != 0 && hy != 0 {
            // Shift keeps the proportions when dragging a corner.
            let scale = ((right - left) / self.start_w).max((bottom - top) / self.start_h);
            let w = round(self.start_w * scale).max(1.0);
            let h = round(self.start_h * scale).max(1.0);
            if hx > 0 {
                right = left + w;
            } else {
                left = right - w;
            }
            if hy > 0 {
                bottom = top + h;
            } else {
                top = bottom - h;
            }
        }
        let (cx, cy) = to_document(f, (left + right) / 2.0, (top + bottom) / 2.0);
        f.width = right - left;
        f.height = bottom - top;
        f.x = cx - f.width / 2.0;
        f.y = cy - f.height / 2.0;
        if f.angle == 0.0 {
            f.x = round(f.x);
            f.y = round(f.y);
        }
    }
}

impl Tool for MoveTool {
    fn id(&self) -> ToolId {
        ToolId::Move
    }

    fn cursor(&self) -> CursorKind {
        CursorKind::SizeAll
    }

    fn down(&mut self, editor: &mut Editor, p: ToolPointer) {
        if editor.floating().is_none() {
            // Alt lifts a copy and leaves the original pixels in place.
            if !editor.begin_floating(p.alt()) {
                return;
            }
            self.drag = Drag::Move;
        } else {
            let f = editor.floating().expect("checked");
            (self.drag, self.handle) = Self::hit_test(editor, f, p);
            if self.drag == Drag::None {
                editor.commit_floating();
                return;
            }
        }
        let f = editor.floating().expect("floating");
        self.start_x = f.x;
        self.start_y = f.y;
        self.start_w = f.width;
        self.start_h = f.height;
        self.start_angle = f.angle;
        self.pointer_x = p.fx;
        self.pointer_y = p.fy;
    }

    fn drag(&mut self, editor: &mut Editor, p: ToolPointer) {
        if self.drag == Drag::None {
            return;
        }
        let (snap, gw, gh) = (editor.settings.snap_to_grid, editor.settings.grid_width.max(1) as f64, editor.settings.grid_height.max(1) as f64);
        let Some(f) = editor.floating_mut() else { return };
        match self.drag {
            Drag::Move => {
                let (mut dx, mut dy) = (round(p.fx - self.pointer_x), round(p.fy - self.pointer_y));
                if p.shift() {
                    // Shift keeps the move on one axis.
                    if dx.abs() >= dy.abs() {
                        dy = 0.0;
                    } else {
                        dx = 0.0;
                    }
                }
                f.x = self.start_x + dx;
                f.y = self.start_y + dy;
                if snap && f.angle == 0.0 {
                    f.x = round(f.x / gw) * gw;
                    f.y = round(f.y / gh) * gh;
                }
            }
            Drag::Rotate => {
                let (cx, cy) = (self.start_x + self.start_w / 2.0, self.start_y + self.start_h / 2.0);
                let start = (self.pointer_y - cy).atan2(self.pointer_x - cx);
                let now = (p.fy - cy).atan2(p.fx - cx);
                let mut angle = self.start_angle + (now - start) * 180.0 / std::f64::consts::PI;
                if p.shift() {
                    angle = round(angle / 15.0) * 15.0;
                }
                f.angle = ((round(angle) % 360.0) + 360.0) % 360.0;
            }
            Drag::Scale => self.scale(f, p),
            Drag::None => {}
        }
        let status = format(
            tr(text::Status_Transform),
            &[&round(f.x), &round(f.y), &round(f.width), &round(f.height), &round(f.angle)],
        );
        editor.render_floating();
        editor.set_status(Some(status));
    }

    fn up(&mut self, editor: &mut Editor, _p: ToolPointer) {
        if self.drag == Drag::None {
            return;
        }
        self.drag = Drag::None;
        editor.set_status(None);
        editor.panels_changed();
    }

    fn key_down(&mut self, editor: &mut Editor, key: Key, modifiers: Modifiers) -> bool {
        let step = if modifiers.shift { 8.0 } else { 1.0 };
        let (dx, dy) = match key {
            Key::Left => (-step, 0.0),
            Key::Right => (step, 0.0),
            Key::Up => (0.0, -step),
            Key::Down => (0.0, step),
            _ => (0.0, 0.0),
        };
        if (dx != 0.0 || dy != 0.0) && !modifiers.control && !modifiers.alt {
            if editor.floating().is_none() && !editor.begin_floating(false) {
                return true;
            }
            let f = editor.floating_mut().expect("floating");
            f.x += dx;
            f.y += dy;
            editor.render_floating();
            return true;
        }
        if editor.floating().is_none() {
            return false;
        }
        match key {
            Key::Enter => {
                editor.commit_floating();
                true
            }
            Key::Escape => {
                editor.cancel_floating();
                true
            }
            _ => false,
        }
    }

    fn cancel(&mut self, _editor: &mut Editor) {
        self.drag = Drag::None;
    }

    fn overlay(&self, editor: &Editor, out: &mut Vec<Overlay>) {
        let Some(f) = editor.floating() else { return };
        let zoom = editor.view().map_or(1.0, |v| v.zoom());
        let (hw, hh) = (f.width / 2.0, f.height / 2.0);
        let corners = [to_document(f, -hw, -hh), to_document(f, hw, -hh), to_document(f, hw, hh), to_document(f, -hw, hh)];
        for i in 0..4 {
            let (a, b) = (corners[i], corners[(i + 1) % 4]);
            out.push(Overlay::Line { x0: a.0, y0: a.1, x1: b.0, y1: b.1 });
        }
        let (tx, ty) = to_document(f, 0.0, -hh);
        let (rx, ry) = to_document(f, 0.0, -hh - 22.0 / zoom);
        out.push(Overlay::Line { x0: tx, y0: ty, x1: rx, y1: ry });
        out.push(Overlay::Handle { x: rx, y: ry, round: true });
        for (hx, hy) in HANDLES {
            let (x, y) = to_document(f, hx as f64 * hw, hy as f64 * hh);
            out.push(Overlay::Handle { x, y, round: false });
        }
    }
}
