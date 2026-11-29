//! `PixelEditorWindow.Execute` and what the commands do (`EditorCommands`). The commands that need a dialog, the
//! clipboard, the panels or the timeline come with those parts of #125; until then they log that they aren't ported.

use gpui::{Context, Window};
use sharex_l10n::{pixel_editor as s, tr};
use sharex_pixel_editor::painter::SymmetryMode;
use sharex_pixel_editor::settings::TiledMode;
use sharex_pixel_editor::sprite_ops::{self, CelScope};
use sharex_pixel_editor::tools::ToolId;
use sharex_pixel_editor::{PixelBuffer, SelectionMask, argb, compositor, raster};
use std::sync::Arc;

use crate::commands::{self, Host};
use crate::window::PixelEditorWindow;

impl PixelEditorWindow {
    /// What the commands' conditions read beyond the editor.
    pub(crate) fn command_host(&self) -> Host {
        Host { frames_copied: false, can_upload: self.services.upload_image.is_some() }
    }

    /// `Execute`: runs a command when it can run now. A command that doesn't work on moved pixels drops them first
    /// (and abandons a tool edit still waiting, such as a curve's bend); one that changes the sprite stops playback.
    pub(crate) fn execute(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(command) = commands::get(id) else {
            log::warn!("Pixel editor: no command {id}");
            return;
        };
        if !commands::can_execute(id, &self.editor, self.command_host()) {
            return;
        }
        if !command.keeps_floating {
            if self.tools.active().has_pending_edit() {
                self.tools.active_mut().cancel(&mut self.editor);
            }
            self.editor.commit_floating();
        }
        if command.stops_playback {
            self.editor.stop_playback();
        }
        self.run(id, window, cx);
        cx.notify();
    }

    /// The command's `Execute`.
    fn run(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if crate::options_bar::run_view_toggle(&mut self.editor.settings, id) {
            // `View` commands redraw the overlay; the onion skin composites again (`InvalidateCanvas`).
            if id == "frame.onionSkin" {
                self.editor.invalidate_canvas(None);
            } else {
                self.editor.invalidate_overlay();
            }
            return;
        }
        let set = &mut self.editor.settings;
        match id {
            // ---------------------------------------------------------------- file
            "file.close" => {
                if let Some(view) = self.editor.view().map(|v| v.id()) {
                    self.close_view_asking(view, window, cx, Box::new(|_, _, _, _| {}));
                }
            }
            "file.closeAll" => {
                let ids: Vec<u64> = self.editor.views().iter().map(|v| v.id()).collect();
                self.close_all_asking(ids, window, cx);
            }
            "file.save" => self.save_active(false, window, cx, Box::new(|_, _, _, _| {})),
            "file.saveAs" => self.save_active(true, window, cx, Box::new(|_, _, _, _| {})),
            "file.exit" => self.close(window, cx),
            // ---------------------------------------------------------------- edit
            "edit.undo" | "edit.redo" => {
                let moved = self.editor.sprite_mut().is_some_and(|sprite| if id == "edit.undo" { sprite.undo() } else { sprite.redo() });
                if moved {
                    self.after_history_change(cx);
                }
            }
            "edit.clear" => self.clear(tr(s::Command_Clear)),
            "edit.fill" => self.fill_selection(false),
            "edit.stroke" => self.fill_selection(true),
            "edit.defineBrush" => self.define_brush(cx),
            "edit.transform" => {
                if self.editor.floating().is_none() && !self.editor.begin_floating(false) {
                    return;
                }
                self.tools.select(&mut self.editor, ToolId::Move);
            }
            "edit.flipHorizontal" => self.transform_cel(|f| f.flip_x = !f.flip_x, Some(PixelBuffer::flip_horizontal), tr(s::Command_FlipHorizontal)),
            "edit.flipVertical" => self.transform_cel(|f| f.flip_y = !f.flip_y, Some(PixelBuffer::flip_vertical), tr(s::Command_FlipVertical)),
            "edit.rotateCW" => self.transform_cel(|f| f.angle = (f.angle + 90.0) % 360.0, None, tr(s::Command_Rotate90CW)),
            "edit.rotateCCW" => self.transform_cel(|f| f.angle = (f.angle + 270.0) % 360.0, None, tr(s::Command_Rotate90CCW)),
            "edit.rotate180" => self.transform_cel(|f| f.angle = (f.angle + 180.0) % 360.0, Some(|b: &PixelBuffer| b.rotate90(2)), tr(s::Command_Rotate180)),
            "edit.shiftLeft" => self.shift_pixels(-1, 0, tr(s::Command_ShiftLeft)),
            "edit.shiftRight" => self.shift_pixels(1, 0, tr(s::Command_ShiftRight)),
            "edit.shiftUp" => self.shift_pixels(0, -1, tr(s::Command_ShiftUp)),
            "edit.shiftDown" => self.shift_pixels(0, 1, tr(s::Command_ShiftDown)),
            "color.swap" => self.editor.swap_colors(),
            "color.default" => {
                self.editor.set_foreground(argb::BLACK);
                self.editor.set_background(argb::WHITE);
            }
            "tool.brushSmaller" | "tool.brushLarger" => {
                // `ChangeBrushSize`: the Eraser has its own size.
                let delta = if id == "tool.brushLarger" { 1 } else { -1 };
                if self.tools.active_id() == ToolId::Eraser {
                    set.eraser_size = (set.eraser_size + delta).clamp(1, 64);
                } else {
                    set.brush_size = (set.brush_size + delta).clamp(1, 64);
                }
                self.editor.invalidate_overlay();
            }
            // ---------------------------------------------------------------- view
            "view.zoomIn" | "view.zoomOut" => {
                if let Some(view) = self.editor.view_mut() {
                    let center = view.viewport_center();
                    view.zoom_step(id == "view.zoomIn", center);
                }
                self.editor.invalidate_overlay();
            }
            "view.fit" => {
                if let Some(view) = self.editor.view_mut() {
                    view.fit();
                }
                self.editor.invalidate_overlay();
            }
            "view.zoomSelection" => {
                if let Some(view) = self.editor.view_mut() {
                    let area = view.sprite.selection.as_ref().map(|s| s.bounds()).or_else(|| sprite_ops::content_bounds(&view.sprite)).unwrap_or(view.sprite.bounds());
                    view.fit_area(area);
                }
                self.editor.invalidate_overlay();
            }
            "view.actualSize" => {
                if let Some(view) = self.editor.view_mut() {
                    let center = view.viewport_center();
                    view.zoom_to(1.0, center);
                    view.center();
                }
                self.editor.invalidate_overlay();
            }
            "view.rulers" => {
                set.show_rulers = !set.show_rulers;
                self.editor.invalidate_overlay();
            }
            "view.clearGuides" => {
                if let Some(view) = self.editor.view_mut() {
                    view.guides.clear();
                }
                self.editor.invalidate_overlay();
            }
            "view.slices" => {
                set.show_slices = !set.show_slices;
                self.editor.invalidate_overlay();
            }
            "view.brushPreview" => {
                set.show_brush_preview = !set.show_brush_preview;
                self.editor.invalidate_overlay();
            }
            "view.symmetryReset" => {
                if let Some(view) = self.editor.view_mut() {
                    view.axis_x2 = view.sprite.width();
                    view.axis_y2 = view.sprite.height();
                }
                self.editor.invalidate_overlay();
            }
            "view.tiledX" | "view.tiledY" => {
                let mode = if id == "view.tiledX" { TiledMode::Horizontal } else { TiledMode::Vertical };
                set.tiled = if set.tiled == mode { TiledMode::None } else { mode };
                self.editor.invalidate_overlay();
            }
            "view.timeline" => set.timeline_visible = !set.timeline_visible,
            "view.toolbar" => set.toolbar_visible = !set.toolbar_visible,
            "view.options" => set.options_visible = !set.options_visible,
            "view.timelineThumbnails" => set.timeline_thumbnails = !set.timeline_thumbnails,
            "view.toolbarColumns" => self.toggle_columns(cx),
            "view.resetPanels" => {
                set.right_dock_visible = true;
                set.timeline_visible = true;
                set.toolbar_visible = true;
                set.options_visible = true;
            }
            "view.fullScreen" => window.toggle_fullscreen(),
            // ---------------------------------------------------------------- frames and layers
            "frame.first" => self.editor.go_to_frame(0, false),
            "frame.previous" | "frame.next" | "frame.last" => {
                let Some(sprite) = self.editor.sprite() else { return };
                let (active, frames) = (sprite.active_frame(), sprite.frame_count());
                let frame = match id {
                    "frame.previous" => (active - 1 + frames) % frames,
                    "frame.next" => (active + 1) % frames,
                    _ => frames - 1,
                };
                self.editor.go_to_frame(frame, false);
            }
            "frame.loop" => set.loop_playback = !set.loop_playback,
            "frame.playTagOnly" => set.play_tag_only = !set.play_tag_only,
            "layer.above" | "layer.below" => {
                // `SelectNeighbor`: the next row up or down the layer list, at its ends staying put.
                let Some(sprite) = self.editor.sprite() else { return };
                let rows: Vec<_> = sprite.root().rows(false).iter().map(|l| l.id).collect();
                if rows.is_empty() {
                    return;
                }
                let index = sprite.active_layer().and_then(|a| rows.iter().position(|&l| l == a)).map_or(-1, |i| i as i32);
                let step = if id == "layer.above" { -1 } else { 1 };
                let target = rows[(index + step).clamp(0, rows.len() as i32 - 1) as usize];
                self.editor.set_active_layer(target);
            }
            "palette.lock" => {
                set.lock_to_palette = !set.lock_to_palette;
                let status = set.lock_to_palette.then(|| tr(s::Status_LockToPaletteOn).to_owned());
                self.editor.set_status(status);
            }
            // ---------------------------------------------------------------- select
            "select.all" => {
                let Some(sprite) = self.editor.sprite() else { return };
                let all = SelectionMask::all(sprite.width(), sprite.height());
                self.editor.set_selection(Some(Arc::new(all)));
            }
            "select.none" => self.editor.set_selection(None),
            "select.inverse" => {
                let Some(sprite) = self.editor.sprite() else { return };
                // `Selection?.Invert() ?? SelectionMask.All(...)`.
                let mask = sprite.selection.as_ref().and_then(|m| m.invert()).unwrap_or_else(|| SelectionMask::all(sprite.width(), sprite.height()));
                self.editor.set_selection(Some(Arc::new(mask)));
            }
            "select.byColor" => self.select_by_color(self.editor.foreground()),
            "select.celContent" => {
                let Some(sprite) = self.editor.sprite() else { return };
                let buffer = sprite.active_pixel_layer().and_then(|l| sprite.get_buffer(l, sprite.active_frame()));
                let mask = buffer.map(|b| SelectionMask::new(sprite.width(), sprite.height(), b.pixels().iter().map(|p| p >> 24 != 0).collect()));
                self.editor.set_selection(mask.filter(|m| !m.is_empty()).map(Arc::new));
            }
            _ => log::warn!("Pixel editor: the {id} command is not ported yet"),
        }
    }

    /// `AfterHistoryChange`: the canvas drops its stroke and the tools start again on the restored sprite.
    pub(crate) fn after_history_change(&mut self, cx: &mut Context<Self>) {
        self.abort_tool(cx);
        self.tools.after_history_change(&mut self.editor);
    }

    /// `edit.defineBrush`: the selection becomes the brush in use and goes first in the library; the selection is
    /// dropped and a tool that doesn't paint gives way to the Pencil.
    pub(crate) fn define_brush(&mut self, cx: &mut Context<Self>) {
        let Some(tip) = self.editor.sprite().and_then(sprite_ops::selection_brush) else { return };
        crate::brush_library::add(&mut self.editor.settings.brushes, &tip);
        self.pick_brush(Some(tip));
        self.editor.set_selection(None);
        self.after_tool(cx);
    }

    /// `Clear`: erases the selected pixels of the active cel, or the whole cel without a selection.
    fn clear(&mut self, name: &str) {
        let Some(layer) = self.editor.editable_layer(false) else { return };
        let Some(sprite) = self.editor.sprite_mut() else { return };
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
        self.editor.commit(name);
    }

    /// `FillSelection`: the selection (or the whole cel) filled with the foreground colour, or its one pixel edge.
    fn fill_selection(&mut self, stroke: bool) {
        let Some((width, height, selection)) = self.editor.sprite().map(|s| (s.width(), s.height(), s.selection.clone())) else { return };
        let Some(mut edit) = self.editor.create_painter(false) else { return };
        edit.painter.symmetry = SymmetryMode::None;
        edit.painter.tiled_x = false;
        edit.painter.tiled_y = false;
        if stroke {
            edit.painter.clip = selection.and_then(|s| s.border(1));
        }
        edit.paint(&mut self.editor, |painter, buffer| raster::rect(0, 0, width - 1, height - 1, true, &mut |x, y| painter.pixel(buffer, x, y)));
        if edit.painter.total_dirty().is_empty() {
            self.editor.revert_edit();
        } else {
            self.editor.commit(tr(if stroke { s::Command_Stroke } else { s::Command_Fill }));
        }
    }

    /// `TransformCel`: flips or turns the moved pixels, the selection, or (without a selection) the whole cel.
    fn transform_cel(&mut self, change: impl Fn(&mut sharex_pixel_editor::editor::Floating), whole: Option<fn(&PixelBuffer) -> PixelBuffer>, name: &str) {
        if let Some(floating) = self.editor.floating_mut() {
            change(floating);
            self.editor.render_floating();
            return;
        }
        let has_selection = self.editor.sprite().is_some_and(|s| s.selection.is_some());
        if let (false, Some(whole)) = (has_selection, whole) {
            if self.editor.editable_layer(false).is_none() {
                return;
            }
            let changed = self.editor.sprite_mut().is_some_and(|s| sprite_ops::apply(s, CelScope::Cel, |b, _| whole(b)));
            if changed {
                self.editor.commit(name);
            }
            return;
        }
        if !self.editor.begin_floating(false) {
            return;
        }
        if let Some(floating) = self.editor.floating_mut() {
            change(floating);
        }
        self.editor.render_floating();
        self.editor.commit_floating();
    }

    /// `Shift`: the pixels move one step, those leaving one side coming back on the other, inside the selection's
    /// bounds or the whole cel; in the selected frames when there are several.
    fn shift_pixels(&mut self, dx: i32, dy: i32, name: &str) {
        if self.editor.editable_layer(false).is_none() {
            return;
        }
        let Some(sprite) = self.editor.sprite_mut() else { return };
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
            self.editor.commit(name);
        }
    }

    /// `SelectByColor`: every pixel of the colour in the active cel, or in the whole image when the active layer has
    /// no pixels there.
    fn select_by_color(&mut self, color: u32) {
        self.editor.commit_floating();
        let Some(sprite) = self.editor.sprite() else { return };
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
        self.editor.set_selection((!empty).then(|| Arc::new(mask)));
        if empty {
            self.editor.set_status(Some(tr(s::Status_ColorNotFound).to_owned()));
        }
    }
}
