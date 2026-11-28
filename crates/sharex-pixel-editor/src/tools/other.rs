//! The Hand, Zoom, Text and Slice tools (`Tools/OtherTools.cs`).

use std::cell::RefCell;

use sharex_l10n::{pixel_editor as text, tr};

use crate::editor::{Editor, EditorRequest, format};
use crate::geometry::{PointI, RectI};
use crate::layers::Slice;
use crate::sprite::Sprite;

use super::{CursorKind, Key, Modifiers, Overlay, Tool, ToolId, ToolPointer, box_of, size_status, snap_to_grid};

// ------------------------------------------------------------------ hand and zoom

#[derive(Default)]
pub struct HandTool {
    start_x: f64,
    start_y: f64,
    dragging: bool,
}

impl Tool for HandTool {
    fn id(&self) -> ToolId {
        ToolId::Hand
    }

    fn cursor(&self) -> CursorKind {
        CursorKind::Hand
    }

    fn down(&mut self, _editor: &mut Editor, p: ToolPointer) {
        self.start_x = p.fx;
        self.start_y = p.fy;
        self.dragging = true;
    }

    fn drag(&mut self, editor: &mut Editor, p: ToolPointer) {
        if !self.dragging {
            return;
        }
        let Some(view) = editor.view_mut() else { return };
        // Panning keeps the grabbed sprite position under the pointer.
        let zoom = view.zoom();
        view.pan_by((p.fx - self.start_x) * zoom, (p.fy - self.start_y) * zoom);
        editor.invalidate_overlay();
    }

    fn up(&mut self, _editor: &mut Editor, _p: ToolPointer) {
        self.dragging = false;
    }

    fn cancel(&mut self, _editor: &mut Editor) {
        self.dragging = false;
    }
}

pub struct ZoomTool;

impl Tool for ZoomTool {
    fn id(&self) -> ToolId {
        ToolId::Zoom
    }

    fn down(&mut self, editor: &mut Editor, p: ToolPointer) {
        if let Some(view) = editor.view_mut() {
            view.zoom_at_document(p.fx, p.fy, !(p.right || p.alt()));
        }
        editor.invalidate_overlay();
    }
}

// ------------------------------------------------------------------ text

/// Click to type text, which is then placed as a movable selection. The window answers the
/// [`EditorRequest::TextDialog`] and pastes the result with [`super::ToolManager::paste_floating`].
pub struct TextTool;

impl Tool for TextTool {
    fn id(&self) -> ToolId {
        ToolId::Text
    }

    fn cursor(&self) -> CursorKind {
        CursorKind::IBeam
    }

    fn down(&mut self, editor: &mut Editor, p: ToolPointer) {
        if editor.sprite().is_none() || editor.create_painter(false).is_none() {
            return;
        }
        editor.revert_edit();
        editor.request(EditorRequest::TextDialog { x: p.x, y: p.y });
    }
}

// ------------------------------------------------------------------ slices

/// The slice the tool holds on to: its index, the slice list it belongs to and its name when last seen.
#[derive(Clone, Debug, PartialEq)]
struct Held {
    index: usize,
    list: u64,
    name: String,
}

impl Held {
    fn of(sprite: &Sprite, index: usize) -> Self {
        Self { index, list: sprite.slice_list_id(), name: sprite.slices[index].name.clone() }
    }

    /// `Sprite.Slices.Contains(Selected)`.
    fn belongs_to(&self, sprite: &Sprite) -> bool {
        self.list == sprite.slice_list_id() && self.index < sprite.slices.len()
    }
}

/// Draws and edits slices: named rectangles that are exported with sprite sheets.
#[derive(Default)]
pub struct SliceTool {
    /// The slice last clicked or created. The C# overlay looks a lost slice up again by name while drawing, so this
    /// changes from [`Tool::overlay`] too.
    selected: RefCell<Option<Held>>,
    start: PointI,
    end: PointI,
    creating: bool,
    moving: bool,
    move_offset: PointI,
}

impl SliceTool {
    fn rect(&self) -> RectI {
        box_of(self.start, self.end)
    }

    /// The selected slice's index, when it still belongs to the sprite.
    fn current(&self, sprite: &Sprite) -> Option<usize> {
        self.selected.borrow().as_ref().filter(|h| h.belongs_to(sprite)).map(|h| h.index)
    }
}

/// `SKRectI.Contains(x, y)`.
fn contains(r: RectI, x: i32, y: i32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

/// `SKRectI.Intersect`: the overlap, or empty when there is none.
fn intersect(a: RectI, b: RectI) -> RectI {
    let r = RectI::new(a.left.max(b.left), a.top.max(b.top), a.right.min(b.right), a.bottom.min(b.bottom));
    if r.right >= r.left && r.bottom >= r.top { r } else { RectI::EMPTY }
}

impl Tool for SliceTool {
    fn id(&self) -> ToolId {
        ToolId::Slice
    }

    fn selected_slice(&self, editor: &Editor) -> Option<usize> {
        editor.sprite().and_then(|s| self.current(s))
    }

    fn down(&mut self, editor: &mut Editor, p: ToolPointer) {
        let Some(sprite) = editor.sprite() else { return };
        match sprite.slices.iter().rposition(|s| contains(s.bounds, p.x, p.y)) {
            Some(hit) => {
                let bounds = sprite.slices[hit].bounds;
                *self.selected.get_mut() = Some(Held::of(sprite, hit));
                self.moving = true;
                self.move_offset = PointI::new(p.x - bounds.left, p.y - bounds.top);
                editor.panels_changed();
            }
            None => {
                *self.selected.get_mut() = None;
                self.start = snap_to_grid(editor, p.corner());
                self.end = self.start;
                self.creating = true;
            }
        }
        editor.invalidate_overlay();
    }

    fn drag(&mut self, editor: &mut Editor, p: ToolPointer) {
        if self.creating {
            self.end = snap_to_grid(editor, p.corner());
            let r = self.rect();
            editor.set_status(Some(size_status(r.width(), r.height())));
        } else if self.moving {
            let held = self.selected.get_mut().clone();
            if let Some(held) = held {
                let corner = snap_to_grid(editor, PointI::new(p.x - self.move_offset.x, p.y - self.move_offset.y));
                if let Some(sprite) = editor.sprite_mut().filter(|s| held.belongs_to(s)) {
                    let b = sprite.slices[held.index].bounds;
                    sprite.slices[held.index].bounds = RectI::from_xywh(corner.x, corner.y, b.width(), b.height());
                }
            }
        }
        editor.invalidate_overlay();
    }

    fn up(&mut self, editor: &mut Editor, _p: ToolPointer) {
        let Some(sprite) = editor.sprite_mut() else { return };
        if self.creating {
            self.creating = false;
            let r = intersect(self.rect(), sprite.bounds());
            if r.width() > 0 && r.height() > 0 {
                let name = format(tr(text::Slice_DefaultName), &[&(sprite.slices.len() + 1)]);
                sprite.slices.push(Slice { name, bounds: r, ..Slice::default() });
                let index = sprite.slices.len() - 1;
                *self.selected.get_mut() = Some(Held::of(sprite, index));
                editor.set_status(None);
                editor.commit(tr(text::History_NewSlice));
                editor.panels_changed();
            } else {
                editor.set_status(None);
            }
        } else if self.moving {
            self.moving = false;
            editor.commit(tr(text::History_MoveSlice));
        }
        editor.invalidate_overlay();
    }

    fn double_click(&mut self, editor: &mut Editor, _p: ToolPointer) -> bool {
        let Some(sprite) = editor.sprite() else { return false };
        if self.selected.get_mut().is_none() {
            return false;
        }
        // The C# dialog for a slice that no longer belongs to the sprite drops its edits; it isn't opened here.
        if let Some(index) = self.current(sprite) {
            let list = sprite.slice_list_id();
            editor.request(EditorRequest::SliceProperties { slice: index, list });
        }
        editor.invalidate_overlay();
        true
    }

    fn key_down(&mut self, editor: &mut Editor, key: Key, _modifiers: Modifiers) -> bool {
        if !matches!(key, Key::Delete | Key::Back) || self.selected.get_mut().is_none() {
            return false;
        }
        let Some(sprite) = editor.sprite_mut() else { return false };
        // `Slices.Remove` of a slice no longer in the list removes nothing; the step is recorded all the same.
        if let Some(index) = self.current(sprite) {
            sprite.slices.remove(index);
            // A Slice properties request for a later slice no longer points at its slice.
            sprite.renew_slice_list();
        }
        *self.selected.get_mut() = None;
        editor.commit(tr(text::History_DeleteSlice));
        editor.panels_changed();
        true
    }

    fn cancel(&mut self, _editor: &mut Editor) {
        self.creating = false;
        self.moving = false;
    }

    fn activate(&mut self, editor: &mut Editor) {
        // After undo the selected slice no longer belongs to the sprite.
        let lost = match (self.selected.get_mut().as_ref(), editor.sprite()) {
            (Some(held), Some(sprite)) => !held.belongs_to(sprite),
            (Some(_), None) => true,
            _ => false,
        };
        if lost {
            *self.selected.get_mut() = None;
        }
    }

    fn overlay(&self, editor: &Editor, out: &mut Vec<Overlay>) {
        let Some(sprite) = editor.sprite() else { return };
        {
            let mut selected = self.selected.borrow_mut();
            let refound = match selected.as_ref() {
                Some(held) if held.belongs_to(sprite) => Some(Some(Held::of(sprite, held.index))),
                Some(held) => Some(sprite.slices.iter().position(|s| s.name == held.name).map(|i| Held::of(sprite, i))),
                None => None,
            };
            if let Some(refound) = refound {
                *selected = refound;
            }
        }
        if !editor.settings.show_slices {
            // Slices are always visible while their tool is active.
            for index in 0..sprite.slices.len() {
                out.push(Overlay::Slice { index, selected: false });
            }
        }
        if let Some(index) = self.current(sprite) {
            out.push(Overlay::Slice { index, selected: true });
        }
        if self.creating {
            out.push(Overlay::RectOutline(self.rect()));
        }
    }
}
