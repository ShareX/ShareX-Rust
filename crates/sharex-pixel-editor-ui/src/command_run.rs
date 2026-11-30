//! `PixelEditorWindow.Execute` and what the commands do (`EditorCommands`). Those that only change the document run
//! in the core (`sharex_pixel_editor::commands`); this keeps the ones that need the window, its files or its layout.
//! The commands that need a dialog, the clipboard, the panels or the timeline come with those parts of #125; until
//! then they log that they aren't ported.

use gpui::{Context, Window};
use sharex_l10n::{pixel_editor as s, tr};
use sharex_pixel_editor::settings::TiledMode;
use sharex_pixel_editor::sprite_ops;

use crate::commands::{self, Host};
use crate::window::PixelEditorWindow;

impl PixelEditorWindow {
    /// What the commands' conditions read beyond the editor.
    pub(crate) fn command_host(&self) -> Host {
        Host { frames_copied: self.editor.copied_frames.is_some(), can_upload: self.services.upload_image.is_some() }
    }

    /// `Execute`: runs a command when it can run now, after dropping moved pixels and stopping playback as the
    /// command needs.
    pub(crate) fn execute(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(command) = commands::get(id) else {
            log::warn!("Pixel editor: no command {id}");
            return;
        };
        if self.is_busy() || !commands::can_execute(id, &self.editor, self.command_host()) {
            return;
        }
        // An opacity change still waiting for its release is recorded on the sprite it changed first: the command may
        // open a dialog that takes the release (which ends the drag, `dialogs::opened`); one that changes the sprite
        // ends it there.
        self.record_opacity();
        sharex_pixel_editor::commands::prepare(&mut self.editor, &mut self.tools, command.keeps_floating, command.stops_playback);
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
        if matches!(id, "edit.undo" | "edit.redo") {
            // `AfterHistoryChange`: the canvas drops its stroke first.
            self.abort_tool(cx);
        }
        if sharex_pixel_editor::commands::run(&mut self.editor, &mut self.tools, id) {
            self.after_tool(cx);
            return;
        }
        let set = &mut self.editor.settings;
        match id {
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
            "edit.defineBrush" => self.define_brush(cx),
            "help.commandPalette" => self.open_palette(window, cx),
            "edit.cut" => self.copy_pixels(false, true, cx),
            "edit.copy" => self.copy_pixels(false, false, cx),
            "edit.copyMerged" => self.copy_pixels(true, false, cx),
            "edit.paste" => self.paste(false, window, cx),
            "edit.pasteNewLayer" => self.paste(true, window, cx),
            "edit.pasteNewSprite" | "file.newFromClipboard" => self.new_from_clipboard(window, cx),
            "file.copyImage" => self.copy_image(),
            "file.upload" => self.upload_image(cx),
            "file.duplicate" => self.duplicate_sprite(cx),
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
            "view.rulers" => set.show_rulers = !set.show_rulers,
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
                self.reset_panels();
            }
            "view.fullScreen" => window.toggle_fullscreen(),
            "frame.play" => self.toggle_playback(cx),
            "file.new" => self.new_sprite_dialog(window, cx),
            "file.open" => self.open_dialog(window, cx),
            "file.export" => self.export_dialog(window, cx),
            "file.exportSheet" => self.export_sheet_dialog(window, cx),
            "file.importSheet" => self.import_sheet(window, cx),
            "file.importFrames" => self.import_frames(window, cx),
            "file.exportTilemap" => self.export_tilemap(window, cx),
            "layer.newTilemap" => self.new_tilemap_dialog(window, cx),
            "layer.convertToTilemap" => self.convert_to_tilemap_dialog(window, cx),
            "layer.importImage" => self.import_image(window, cx),
            "palette.load" => self.load_palette(window, cx),
            "palette.save" => self.save_palette(window, cx),
            "palette.ramp" => self.palette_ramp_dialog(window, cx),
            "select.grow" | "select.shrink" | "select.border" => self.modify_selection_dialog(id, window, cx),
            _ if id.starts_with("fx.") => self.effect_dialog(id, window, cx),
            "sprite.size" => self.sprite_size_dialog(window, cx),
            "sprite.canvas" => self.canvas_size_dialog(window, cx),
            "sprite.reduceColors" => self.reduce_colors_dialog(window, cx),
            "palette.remapSprite" => self.remap_dialog(window, cx),
            "layer.properties" => self.layer_properties_dialog(window, cx),
            "frame.properties" => self.frame_properties_dialog(window, cx),
            "cel.properties" => self.cel_properties_dialog(window, cx),
            "frame.newTag" => self.tag_dialog(false, window, cx),
            "frame.tagProperties" => self.tag_dialog(true, window, cx),
            "frame.onionSettings" => self.onion_settings_dialog(window, cx),
            "view.gridSettings" => self.grid_settings_dialog(window, cx),
            "view.symmetryAxis" => self.symmetry_axis_dialog(window, cx),
            "edit.preferences" => self.preferences_dialog(window, cx),
            "edit.shortcuts" => self.shortcuts_dialog(window, cx),
            "frame.loop" => set.loop_playback = !set.loop_playback,
            "frame.playTagOnly" => set.play_tag_only = !set.play_tag_only,
            "palette.lock" => {
                set.lock_to_palette = !set.lock_to_palette;
                let status = set.lock_to_palette.then(|| tr(s::Status_LockToPaletteOn).to_owned());
                self.editor.set_status(status);
            }
            _ => log::warn!("Pixel editor: the {id} command is not ported yet"),
        }
        // `ApplyVisibility`: the dock column goes back to the saved width.
        if matches!(id, "view.rulers" | "view.timeline" | "view.toolbar" | "view.options" | "view.resetPanels" | "view.fullScreen") {
            self.apply_visibility();
        }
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
}
