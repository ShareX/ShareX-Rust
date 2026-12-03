//! The commands of `EditorCommands` that only change the document and the tools, with no dialog, file or window
//! (the sprite, layer, frame and palette ones in [`document`]):
//! the window's `Execute` runs them here (`run`), after its own steps (`prepare`). The window keeps the rest.

mod document;

use std::sync::Arc;

use sharex_l10n::{pixel_editor as text, tr};

use crate::editor::{Editor, Floating};
use crate::painter::SymmetryMode;
use crate::sprite_ops::{self, CelScope};
use crate::tools::{ToolId, ToolManager};
use crate::{PixelBuffer, SelectionMask, argb, compositor, raster};

/// `Execute`'s steps before a command: one that doesn't work on moved pixels drops them (abandoning a tool edit still
/// waiting, such as a curve's bend, so it can't end up in the history); one that changes the sprite stops playback.
pub fn prepare(editor: &mut Editor, tools: &mut ToolManager, keeps_floating: bool, stops_playback: bool) {
    if !keeps_floating {
        if tools.active().has_pending_edit() {
            tools.active_mut().cancel(editor);
        }
        editor.commit_floating();
    }
    if stops_playback {
        editor.stop_playback();
    }
}

/// Runs command `id` when it is one of these; returns whether it was. The caller checks that the command can run
/// now (`CanExecute`, the window's `commands::can_execute`) first, as `Execute` does: these don't check it again. The window's canvas drops its own stroke before
/// undo and redo (`AfterHistoryChange`).
pub fn run(editor: &mut Editor, tools: &mut ToolManager, id: &str) -> bool {
    match id {
        "edit.undo" | "edit.redo" => {
            let moved = editor.sprite_mut().is_some_and(|sprite| if id == "edit.undo" { sprite.undo() } else { sprite.redo() });
            if moved {
                tools.after_history_change(editor);
            }
        }
        "edit.clear" => clear(editor, tr(text::Command_Clear)),
        "edit.fill" => fill_selection(editor, false),
        "edit.stroke" => fill_selection(editor, true),
        "edit.transform" => {
            if editor.floating().is_none() && !editor.begin_floating(false) {
                return true;
            }
            tools.select(editor, ToolId::Move);
        }
        "edit.flipHorizontal" => transform_cel(editor, |f| f.flip_x = !f.flip_x, Some(PixelBuffer::flip_horizontal), tr(text::Command_FlipHorizontal)),
        "edit.flipVertical" => transform_cel(editor, |f| f.flip_y = !f.flip_y, Some(PixelBuffer::flip_vertical), tr(text::Command_FlipVertical)),
        "edit.rotateCW" => transform_cel(editor, |f| f.angle = (f.angle + 90.0) % 360.0, None, tr(text::Command_Rotate90CW)),
        "edit.rotateCCW" => transform_cel(editor, |f| f.angle = (f.angle + 270.0) % 360.0, None, tr(text::Command_Rotate90CCW)),
        "edit.rotate180" => transform_cel(editor, |f| f.angle = (f.angle + 180.0) % 360.0, Some(|b: &PixelBuffer| b.rotate90(2)), tr(text::Command_Rotate180)),
        "edit.shiftLeft" => shift_pixels(editor, -1, 0, tr(text::Command_ShiftLeft)),
        "edit.shiftRight" => shift_pixels(editor, 1, 0, tr(text::Command_ShiftRight)),
        "edit.shiftUp" => shift_pixels(editor, 0, -1, tr(text::Command_ShiftUp)),
        "edit.shiftDown" => shift_pixels(editor, 0, 1, tr(text::Command_ShiftDown)),
        "color.swap" => editor.swap_colors(),
        "color.default" => {
            editor.set_foreground(argb::BLACK);
            editor.set_background(argb::WHITE);
        }
        "tool.brushSmaller" | "tool.brushLarger" => {
            // `ChangeBrushSize`: the Eraser has its own size.
            let delta = if id == "tool.brushLarger" { 1 } else { -1 };
            let set = &mut editor.settings;
            if tools.active_id() == ToolId::Eraser {
                set.eraser_size = (set.eraser_size + delta).clamp(1, 64);
            } else {
                set.brush_size = (set.brush_size + delta).clamp(1, 64);
            }
            editor.invalidate_overlay();
        }
        "frame.first" => editor.go_to_frame(0, false),
        "frame.previous" | "frame.next" | "frame.last" => {
            let Some(sprite) = editor.sprite() else { return true };
            let (active, frames) = (sprite.active_frame(), sprite.frame_count());
            let frame = match id {
                "frame.previous" => (active - 1 + frames) % frames,
                "frame.next" => (active + 1) % frames,
                _ => frames - 1,
            };
            editor.go_to_frame(frame, false);
        }
        "layer.above" | "layer.below" => {
            // `SelectNeighbor`: the next row up or down the layer list, staying put at its ends.
            let Some(sprite) = editor.sprite() else { return true };
            let rows: Vec<_> = sprite.root().rows(false).iter().map(|l| l.id).collect();
            if rows.is_empty() {
                return true;
            }
            let index = sprite.active_layer().and_then(|a| rows.iter().position(|&l| l == a)).map_or(-1, |i| i as i32);
            let step = if id == "layer.above" { -1 } else { 1 };
            editor.set_active_layer(rows[(index + step).clamp(0, rows.len() as i32 - 1) as usize]);
        }
        "select.all" => {
            let Some(sprite) = editor.sprite() else { return true };
            let all = SelectionMask::all(sprite.width(), sprite.height());
            editor.set_selection(Some(Arc::new(all)));
        }
        "select.none" => editor.set_selection(None),
        "select.inverse" => {
            let Some(sprite) = editor.sprite() else { return true };
            // `Selection?.Invert() ?? SelectionMask.All(...)`.
            let mask = sprite.selection.as_ref().and_then(|m| m.invert()).unwrap_or_else(|| SelectionMask::all(sprite.width(), sprite.height()));
            editor.set_selection(Some(Arc::new(mask)));
        }
        "select.byColor" => {
            let color = editor.foreground();
            select_by_color(editor, color);
        }
        "select.celContent" => {
            let Some(sprite) = editor.sprite() else { return true };
            let buffer = sprite.active_pixel_layer().and_then(|l| sprite.get_buffer(l, sprite.active_frame()));
            let mask = buffer.map(|b| SelectionMask::new(sprite.width(), sprite.height(), b.pixels().iter().map(|p| p >> 24 != 0).collect()));
            editor.set_selection(mask.filter(|m| !m.is_empty()).map(Arc::new));
        }
        _ => return document::run(editor, id),
    }
    true
}

pub use document::{CopiedFrames, LayerProperties, SliceProperties, TAG_COLORS, TagProperties, drop_cels, preview_cel_opacity, set_layer_properties, set_slice_properties, set_tag, drop_frames, drop_layer, new_sprite, reduce_colors, remap_to_palette, resize_canvas, resize_sprite, select_tag, set_frame_duration, toggle_layer_locked, toggle_layer_visible, paste_floating, remove_palette_color, replace_palette_color, set_palette, new_tilemap_layer, convert_to_tilemap, preview_effect, add_ramp};

/// `Clear`: erases the selected pixels of the active cel, or the whole cel without a selection.
pub fn clear(editor: &mut Editor, name: &str) {
    let Some(layer) = editor.editable_layer(false) else { return };
    let Some(sprite) = editor.sprite_mut() else { return };
    let frame = sprite.active_frame();
    if sprite.get_buffer(layer, frame).is_none() {
        return;
    }
    match sprite.selection.clone() {
        Some(selection) => {
            let target = sprite.get_writable(layer, frame);
            for (i, &selected) in selection.data().iter().enumerate() {
                if selected {
                    target.pixels_mut()[i] = 0;
                }
            }
        }
        None => sprite.set_buffer(layer, frame, None),
    }
    editor.commit(name);
}

/// `FillSelection`: the selection (or the whole cel) filled with the foreground colour, or the selection's one pixel
/// edge.
fn fill_selection(editor: &mut Editor, stroke: bool) {
    let Some((width, height, selection)) = editor.sprite().map(|s| (s.width(), s.height(), s.selection.clone())) else { return };
    let Some(mut edit) = editor.create_painter(false) else { return };
    edit.painter.symmetry = SymmetryMode::None;
    edit.painter.tiled_x = false;
    edit.painter.tiled_y = false;
    if stroke {
        edit.painter.clip = selection.and_then(|s| s.border(1));
    }
    edit.paint(editor, |painter, buffer| raster::rect(0, 0, width - 1, height - 1, true, &mut |x, y| painter.pixel(buffer, x, y)));
    if edit.painter.total_dirty().is_empty() {
        editor.revert_edit();
    } else {
        editor.commit(tr(if stroke { text::Command_Stroke } else { text::Command_Fill }));
    }
}

/// `TransformCel`: flips or turns the moved pixels, the selection, or (without a selection) the whole cel.
fn transform_cel(editor: &mut Editor, change: impl Fn(&mut Floating), whole: Option<fn(&PixelBuffer) -> PixelBuffer>, name: &str) {
    if let Some(floating) = editor.floating_mut() {
        change(floating);
        editor.render_floating();
        return;
    }
    let has_selection = editor.sprite().is_some_and(|s| s.selection.is_some());
    if let (false, Some(whole)) = (has_selection, whole) {
        if editor.editable_layer(false).is_none() {
            return;
        }
        if editor.sprite_mut().is_some_and(|s| sprite_ops::apply(s, CelScope::Cel, |b, _| whole(b))) {
            editor.commit(name);
        }
        return;
    }
    if !editor.begin_floating(false) {
        return;
    }
    if let Some(floating) = editor.floating_mut() {
        change(floating);
    }
    editor.render_floating();
    editor.commit_floating();
}

/// `Shift`: the pixels move one step, those leaving one side coming back on the other, inside the selection's bounds
/// or the whole cel; in the selected frames when there are several.
fn shift_pixels(editor: &mut Editor, dx: i32, dy: i32, name: &str) {
    if editor.editable_layer(false).is_none() {
        return;
    }
    let Some(sprite) = editor.sprite_mut() else { return };
    let area = sprite.selection.as_ref().map(|s| s.bounds()).unwrap_or(sprite.bounds());
    let scope = if sprite.range_to() > sprite.range_from() { CelScope::SelectedFrames } else { CelScope::Cel };
    let (w, h) = (area.width(), area.height());
    let changed = sprite_ops::apply(sprite, scope, |b, _| {
        let mut result = b.clone();
        for y in area.top..area.bottom {
            for x in area.left..area.right {
                let sx = area.left + ((x - area.left - dx) % w + w) % w;
                let sy = area.top + ((y - area.top - dy) % h + h) % h;
                result.set(x, y, b.get(sx, sy));
            }
        }
        result
    });
    if changed {
        editor.commit(name);
    }
}

/// `SelectByColor`: every pixel of the colour in the active cel, or in the whole image when the active layer has no
/// pixels there.
pub fn select_by_color(editor: &mut Editor, color: u32) {
    editor.commit_floating();
    let Some(sprite) = editor.sprite() else { return };
    let flat;
    let source = match sprite.active_pixel_layer().and_then(|l| sprite.get_buffer(l, sprite.active_frame())) {
        Some(buffer) => buffer.as_ref(),
        None => {
            flat = compositor::flatten(sprite, sprite.active_frame(), true, None);
            &flat
        }
    };
    let data = source.pixels().iter().map(|&p| p >> 24 != 0 && (p & 0xFF_FFFF) == (color & 0xFF_FFFF)).collect();
    let mask = SelectionMask::new(sprite.width(), sprite.height(), data);
    let empty = mask.is_empty();
    editor.set_selection((!empty).then(|| Arc::new(mask)));
    if empty {
        editor.set_status(Some(tr(text::Status_ColorNotFound).to_owned()));
    }
}
