//! The commands that start with the system's open or save dialog (`PickOpenFilesAsync`, `PickSaveFileAsync`): Open,
//! Import Frames, Import Image, and loading and saving a palette. GPUI's open dialog has no file types and both have
//! the system's own titles (`DIFFERENCES.md`).

use std::path::PathBuf;

use gpui::{Context, Window};
use sharex_l10n::{pixel_editor as s, tr};
use sharex_pixel_editor::export::split_name;
use sharex_pixel_editor::{PixelBuffer, import, palette_file, palettes};
use sharex_ui::save_dialog::FileType;

use crate::window::PixelEditorWindow;

/// `files.OrderBy(f => f, StringComparer.OrdinalIgnoreCase)`.
pub(crate) fn sort_ignoring_case(paths: &mut [PathBuf]) {
    let key = |p: &PathBuf| p.to_string_lossy().chars().flat_map(char::to_uppercase).collect::<String>();
    paths.sort_by_cached_key(key);
}

impl PixelEditorWindow {
    /// `PickOpenFilesAsync`: the system's open dialog for one file or several, titled with the command's name without
    /// its "..."; `then` gets the paths chosen (none when it was cancelled).
    pub(crate) fn pick_open_paths(
        &mut self,
        title: sharex_l10n::Key,
        multiple: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, Vec<PathBuf>, &mut Window, &mut Context<Self>) + 'static,
    ) {
        // The picker takes the pointer (`LostFocus`): a pending opacity change is a step of its own.
        self.record_opacity();
        sharex_photo_editor_ui::dialogs::system_dialog_opened();
        let receiver = sharex_ui::open_dialog::prompt_for_paths(sharex_ui::open_dialog::OpenOptions::file().multiple(multiple).title(tr(title).replace("...", "")), cx);
        cx.spawn_in(window, async move |this, cx| {
            let paths = receiver.await.ok().and_then(|r| r.ok()).flatten().unwrap_or_default();
            if paths.is_empty() {
                return;
            }
            let _ = this.update_in(cx, |v, window, cx| {
                then(v, paths, window, cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// `file.open`: every file chosen opens (`OpenFile`).
    pub(crate) fn open_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.pick_open_paths(s::Command_Open, true, window, cx, |v, paths, window, cx| {
            for path in paths {
                v.open_file(&path, window, cx);
            }
        });
    }

    /// `file.importFrames`: the images chosen, in name order, become the frames of a new sprite the size of the first,
    /// with their colours as its palette when they have 256 or fewer.
    pub(crate) fn import_frames(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.pick_open_paths(s::Command_ImportFrames, true, window, cx, |v, files, window, cx| {
            let title = split_name(&files[0]).0;
            let mut sorted = files;
            sort_ignoring_case(&mut sorted);
            let loaded: anyhow::Result<Vec<PixelBuffer>> = sorted
                .iter()
                .map(|f| import::load_image(f).map_err(|_| anyhow::anyhow!("{}", f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())))
                .collect();
            let layer = format!("{} 1", tr(s::Layer_DefaultName));
            match loaded.and_then(|images| import::from_frames(&images, &title, &layer).map(|sprite| (sprite, images))) {
                Ok((mut sprite, images)) => {
                    let colors = palettes::from_images(images.iter(), 257);
                    if (1..=256).contains(&colors.len()) {
                        sprite.palette = colors;
                    }
                    v.open_new_sprite(sprite, cx);
                }
                Err(e) => v.show_message(tr(s::Message_OperationFailed).replace("{0}", &format!("{e:#}")), window, cx),
            }
        });
    }

    /// `layer.importImage`: the image chosen arrives on a layer of its own (named after the file) above the active one,
    /// centred, as floating pixels to place and scale.
    pub(crate) fn import_image(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.pick_open_paths(s::Command_ImportImage, false, window, cx, |v, files, window, cx| {
            if v.editor.sprite().is_none() {
                return;
            }
            let path = &files[0];
            let image = match import::load_image(path) {
                Ok(image) => image,
                Err(e) => {
                    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    v.show_message(tr(s::Message_CouldNotOpen).replace("{0}", &name).replace("{1}", &format!("{e:#}")), window, cx);
                    return;
                }
            };
            let Some(sprite) = v.editor.sprite_mut() else { return };
            let layer = sprite.create_pixel_layer(&split_name(path).0);
            let id = layer.id;
            let active = sprite.active_layer();
            sprite.add_layer(layer, active);
            sprite.set_active_layer(Some(id));
            let (x, y) = ((sprite.width() - image.width()) / 2, (sprite.height() - image.height()) / 2);
            v.tools.paste_floating(&mut v.editor, image, x, y, &tr(s::Command_ImportImage).replace("...", ""));
            v.after_tool(cx);
        });
    }

    /// `palette.load`: the palette file chosen becomes the sprite's palette.
    pub(crate) fn load_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.pick_open_paths(s::Palette_Load, false, window, cx, |v, files, window, cx| {
            let path = &files[0];
            match palette_file::load(path) {
                Ok(colors) => {
                    sharex_pixel_editor::commands::set_palette(&mut v.editor, colors, tr(s::History_LoadPalette));
                    v.after_tool(cx);
                }
                Err(e) => {
                    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    v.show_message(tr(s::Message_CouldNotOpen).replace("{0}", &name).replace("{1}", &format!("{e:#}")), window, cx);
                }
            }
        });
    }

    /// `palette.save`: asks where, then writes the sprite's palette as GIMP, HEX, JASC or PNG by the extension.
    pub(crate) fn save_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(sprite) = self.editor.sprite() else { return };
        let Some(view_id) = self.editor.view().map(|v| v.id()) else { return };
        let name = format!("{}.gpl", split_name(std::path::Path::new(&sprite.display_name())).0);
        let types = vec![FileType::new("GIMP Palette", &["gpl"]), FileType::new("HEX", &["hex"]), FileType::new("JASC Palette", &["pal"]), FileType::new("PNG", &["png"])];
        self.pick_save_path(&name, types, window, cx, move |v, path, window, cx| {
            let Some(path) = path else { return };
            let Some(sprite) = v.editor.views().iter().find(|view| view.id() == view_id).map(|view| &view.sprite) else { return };
            if let Err(e) = palette_file::save(&path, &sprite.palette, &split_name(&path).0) {
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                v.show_message(tr(s::Message_CouldNotSave).replace("{0}", &name).replace("{1}", &format!("{e:#}")), window, cx);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_import_in_name_order_without_case() {
        let mut paths: Vec<PathBuf> = ["b.png", "A10.png", "a2.png", "C.png"].iter().map(PathBuf::from).collect();
        sort_ignoring_case(&mut paths);
        let names: Vec<String> = paths.iter().map(|p| p.to_string_lossy().into_owned()).collect();
        assert_eq!(names, ["A10.png", "a2.png", "b.png", "C.png"]);
    }
}
