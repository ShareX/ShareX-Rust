//! Saving a sprite (`EditorCommands.SaveAsync`) and closing one with unsaved changes (`CloseViewAsync`), which the
//! window's close asks for each sprite in turn (`OnClosing`). The question is the Photo editor's dialog
//! (`DialogBuilder.ConfirmAsync`: Save, Don't Save and Cancel), as in C#.

use std::path::{Path, PathBuf};

use gpui::{Context, Window};
use sharex_l10n::{pixel_editor as s, tr};
use sharex_pixel_editor::export::{self, ExportOptions};
use sharex_pixel_editor::layers::{BlendMode, LayerKind};
use sharex_pixel_editor::project::{self, PROJECT_EXTENSION};
use sharex_pixel_editor::Sprite;
use sharex_ui::save_dialog::{self, FileType};

use crate::window::PixelEditorWindow;

/// What to do once a save or a close question is answered: whether it went through.
pub(crate) type Then = Box<dyn FnOnce(&mut PixelEditorWindow, bool, &mut Window, &mut Context<PixelEditorWindow>)>;

/// `SaveAsync`'s `canOverwrite`: the file can be saved over when it is a project, a one-frame sprite of one plain layer
/// in PNG, WebP or JPEG, or a sprite of one plain layer in GIF.
pub(crate) fn can_overwrite(sprite: &Sprite) -> bool {
    let Some(path) = sprite.file_path.as_deref() else { return false };
    let children = &sprite.root().children;
    let plain_layer = children.len() == 1 && matches!(children[0].kind, LayerKind::Pixel(_)) && children[0].opacity == 255 && children[0].blend == BlendMode::Normal;
    let simple = sprite.frame_count() == 1 && plain_layer;
    let extension = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    project::is_project(path) || simple && matches!(extension.as_str(), "png" | "webp" | "jpg" | "jpeg") || plain_layer && extension == "gif"
}

/// The name the save picker suggests: the file's name with its own extension when it can be saved over, else as a
/// project.
pub(crate) fn suggested_name(sprite: &Sprite, overwrite: bool) -> String {
    // `Path.GetFileNameWithoutExtension(path ?? sprite.Title)`.
    let stem = match sprite.file_path.as_deref() {
        Some(p) => p.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
        None => Path::new(&sprite.title).file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
    };
    let extension = match sprite.file_path.as_deref().and_then(Path::extension) {
        Some(e) if overwrite => format!(".{}", e.to_string_lossy()),
        _ => PROJECT_EXTENSION.to_owned(),
    };
    format!("{stem}{extension}")
}

/// Writes the sprite where `path` says: a project, an animated GIF of every frame, or the active frame as an image.
pub(crate) fn write(sprite: &Sprite, path: &Path) -> anyhow::Result<()> {
    if project::is_project(path) {
        return project::save_project(sprite, path);
    }
    let gif = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("gif"));
    if gif && sprite.frame_count() > 1 {
        let frames: Vec<i32> = (0..sprite.frame_count()).collect();
        return export::export_gif(sprite, path, &ExportOptions { frames: &frames, ..Default::default() }, None);
    }
    export::export_image(sprite, path, sprite.active_frame(), &ExportOptions::default(), 95)
}

impl PixelEditorWindow {
    /// `SaveAsync`: saves the active sprite over its file when it can, else asks where (`saveAs` always asks). The
    /// sprite is the one active when it starts, whatever is shown when the picker returns.
    pub(crate) fn save_active(&mut self, save_as: bool, window: &mut Window, cx: &mut Context<Self>, then: Then) {
        self.editor.commit_floating();
        let Some(view_id) = self.editor.view().map(|v| v.id()) else {
            then(self, false, window, cx);
            return;
        };
        let Some(sprite) = self.editor.sprite() else {
            then(self, false, window, cx);
            return;
        };
        let overwrite = can_overwrite(sprite);
        if !save_as && overwrite
            && let Some(path) = sprite.file_path.clone()
        {
            let saved = self.save_to(view_id, path, window, cx);
            then(self, saved, window, cx);
            return;
        }
        let name = suggested_name(sprite, overwrite);
        self.pick_save_path(tr(s::Command_SaveAs), &name, Vec::new(), window, cx, move |v, chosen, window, cx| {
            let saved = match chosen {
                Some(path) => v.save_to(view_id, path, window, cx),
                None => false,
            };
            then(v, saved, window, cx);
        });
    }

    /// `PickSaveFileAsync`: the system's save dialog in the active sprite's folder (else the default folder),
    /// suggesting `name` and listing `types` under Save as type (none: GPUI's own dialog, All files); `then` gets the
    /// path chosen, or `None` when the dialog was cancelled. The dialog is titled `title`, the command's name without its
    /// ellipsis, as the reference titles it (GPUI's own dialog has no title). It opens once the editor is the active
    /// window again, as the system gives it to the active window: after an export dialog's answer, X11 gives the editor
    /// the keyboard back only a moment later, and the dialog opened with no owner.
    pub(crate) fn pick_save_path(
        &mut self,
        title: &str,
        name: &str,
        types: Vec<FileType>,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, Option<PathBuf>, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let default_extension = Path::new(name).extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_default();
        let dir = self.start_folder();
        let name = name.to_string();
        // The picker takes the pointer (`LostFocus`): a pending opacity change is a step of its own.
        self.record_opacity();
        let title = title.replace("...", "");
        cx.spawn_in(window, async move |this, cx| {
            for _ in 0..40 {
                if this.update_in(cx, |_, window, _| window.is_window_active()).unwrap_or(true) {
                    break;
                }
                cx.background_executor().timer(std::time::Duration::from_millis(25)).await;
            }
            let Ok(receiver) = this.update(cx, |_, cx| {
                sharex_photo_editor_ui::dialogs::system_dialog_opened();
                save_dialog::prompt_for_new_path_titled(&dir, Some(&name), &types, Some(&title), cx)
            }) else {
                return;
            };
            let mut chosen = receiver.await.ok().and_then(|r| r.ok()).flatten();
            // A name typed without an extension gets the suggested one (`DefaultExtension`); when that file exists, the
            // picker opens again on it so the system asks before replacing it.
            if let Some(path) = chosen.clone().filter(|p| p.extension().is_none() && !default_extension.is_empty()) {
                let with = path.with_extension(&default_extension);
                if with.exists() {
                    let dir = with.parent().map(Path::to_path_buf).unwrap_or_default();
                    let name = with.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    chosen = match this.update(cx, |v, cx| {
                        v.record_opacity();
                        sharex_photo_editor_ui::dialogs::system_dialog_opened();
                        save_dialog::prompt_for_new_path_titled(&dir, Some(&name), &types, Some(&title), cx)
                    }) {
                        Ok(receiver) => receiver.await.ok().and_then(|r| r.ok()).flatten(),
                        Err(_) => None,
                    };
                } else {
                    chosen = Some(with);
                }
            }
            let _ = this.update_in(cx, |v, window, cx| then(v, chosen, window, cx));
        })
        .detach();
    }

    /// `StartFolderAsync`: the active sprite's folder, else the default folder (else the temporary folder).
    pub(crate) fn start_folder(&self) -> PathBuf {
        self.editor
            .sprite()
            .and_then(|s| s.file_path.as_deref())
            .and_then(Path::parent)
            .map(Path::to_path_buf)
            .or_else(|| self.services.default_folder.clone())
            .unwrap_or_else(std::env::temp_dir)
    }

    /// The rest of `SaveAsync`: writes the view's sprite, then marks it saved under that path and remembers it.
    fn save_to(&mut self, view_id: u64, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(index) = self.editor.views().iter().position(|v| v.id() == view_id) else { return false };
        if let Err(e) = write(&self.editor.views()[index].sprite, &path) {
            let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            self.show_message(tr(s::Message_CouldNotSave).replace("{0}", &name).replace("{1}", &format!("{e:#}")), window, cx);
            return false;
        }
        if let Some(view) = self.editor.view_by_id_mut(view_id) {
            view.sprite.file_path = Some(path.clone());
            view.sprite.history_mut().mark_saved();
        }
        self.editor.settings.add_recent_file(&path.to_string_lossy());
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        self.set_status(Some(tr(s::Status_Saved).replace("{0}", &name)));
        cx.notify();
        true
    }

    /// `CloseViewAsync`: a sprite with unsaved changes is shown and asked about first (save, don't save, or keep it
    /// open). `then` hears whether it closed.
    pub(crate) fn close_view_asking(&mut self, view_id: u64, window: &mut Window, cx: &mut Context<Self>, then: Then) {
        // An opacity drag still waiting for its release ends first, so the sprite it changed counts as changed.
        self.commit_opacity();
        let Some(index) = self.editor.views().iter().position(|v| v.id() == view_id) else {
            then(self, true, window, cx);
            return;
        };
        if !self.editor.views()[index].sprite.is_dirty() {
            self.close_view(index, cx);
            then(self, true, window, cx);
            return;
        }
        self.activate_view(index, cx);
        let name = self.editor.views()[index].sprite.display_name();
        let Some(handle) = window.window_handle().downcast::<PixelEditorWindow>() else { return };
        sharex_photo_editor_ui::dialogs::confirm(
            window.window_handle(),
            tr(s::Window_Name).to_string(),
            tr(s::Message_SaveChanges).replace("{0}", &name),
            Some(tr(s::Command_Save).to_string()),
            Some(tr(s::Message_DontSave).to_string()),
            true,
            move |result, cx| {
                let _ = handle.update(cx, |v, window, cx| match result {
                    // The sprite asked about, whichever was shown meanwhile.
                    Some(true) => v.save_view(
                        view_id,
                        false,
                        window,
                        cx,
                        Box::new(move |v, saved, window, cx| {
                            if saved {
                                v.close_view_now(view_id, cx);
                            }
                            then(v, saved, window, cx);
                        }),
                    ),
                    Some(false) => {
                        v.close_view_now(view_id, cx);
                        then(v, true, window, cx);
                    }
                    None => then(v, false, window, cx),
                });
            },
            cx,
        );
    }

    /// Saves a view's sprite: shows it, then `SaveAsync`.
    fn save_view(&mut self, view_id: u64, save_as: bool, window: &mut Window, cx: &mut Context<Self>, then: Then) {
        match self.editor.views().iter().position(|v| v.id() == view_id) {
            Some(index) => {
                self.activate_view(index, cx);
                self.save_active(save_as, window, cx, then);
            }
            None => then(self, false, window, cx),
        }
    }

    /// Closes a view without asking.
    fn close_view_now(&mut self, view_id: u64, cx: &mut Context<Self>) {
        if let Some(index) = self.editor.views().iter().position(|v| v.id() == view_id) {
            self.recovery.remove(view_id);
            self.commit_opacity();
            self.tools.close_view(&mut self.editor, index);
            cx.notify();
        }
    }

    /// `OnClosing` with sprites left unsaved: each is asked about in turn; when every one closed, the window closes.
    pub(crate) fn close_window_asking(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let dirty: Vec<u64> = self.editor.views().iter().filter(|v| v.sprite.is_dirty()).map(|v| v.id()).collect();
        self.close_each(dirty, window, cx);
    }

    /// `file.closeAll`: closes each sprite in turn, asking about unsaved ones, and stops at the first one kept open.
    pub(crate) fn close_all_asking(&mut self, mut ids: Vec<u64>, window: &mut Window, cx: &mut Context<Self>) {
        if ids.is_empty() {
            return;
        }
        let id = ids.remove(0);
        self.close_view_asking(
            id,
            window,
            cx,
            Box::new(move |v, closed, window, cx| {
                if closed {
                    v.close_all_asking(ids, window, cx);
                }
            }),
        );
    }

    fn close_each(&mut self, mut ids: Vec<u64>, window: &mut Window, cx: &mut Context<Self>) {
        if ids.is_empty() {
            self.closing_confirmed = true;
            if let Some(handle) = window.window_handle().downcast::<PixelEditorWindow>() {
                // Closing again from the handler would re-enter it; the window closes on the next turn.
                cx.defer(move |cx| {
                    let _ = handle.update(cx, |v, window, cx| v.close(window, cx));
                });
            }
            return;
        }
        let id = ids.remove(0);
        self.close_view_asking(
            id,
            window,
            cx,
            Box::new(move |v, closed, window, cx| {
                if closed {
                    v.close_each(ids, window, cx);
                }
            }),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sprite(path: Option<&str>) -> Sprite {
        let mut s = Sprite::create(4, 4, "t", "Layer", 0);
        s.file_path = path.map(PathBuf::from);
        s
    }

    #[test]
    fn a_plain_one_layer_sprite_saves_over_its_image_and_anything_else_as_a_project() {
        assert!(can_overwrite(&sprite(Some("a.png"))));
        assert!(can_overwrite(&sprite(Some("a.SXPIXEL"))));
        assert!(can_overwrite(&sprite(Some("a.gif"))));
        assert!(!can_overwrite(&sprite(Some("a.bmp"))));
        assert!(!can_overwrite(&sprite(None)));
        let mut two = sprite(Some("a.png"));
        two.insert_frame(1, None, false);
        assert!(!can_overwrite(&two));
        assert!(can_overwrite(&{
            let mut g = sprite(Some("a.gif"));
            g.insert_frame(1, None, false);
            g
        }));
        assert_eq!(suggested_name(&sprite(Some("dir/a.png")), true), "a.png");
        assert_eq!(suggested_name(&sprite(Some("dir/a.bmp")), false), "a.sxpixel");
        assert_eq!(suggested_name(&sprite(None), false), "t.sxpixel");
        let mut titled = sprite(None);
        titled.title = "frame.png".into();
        assert_eq!(suggested_name(&titled, false), "frame.sxpixel");
    }
}
