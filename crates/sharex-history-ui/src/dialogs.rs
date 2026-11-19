//! The History window's in-window dialogs (`ModalOverlay`): statistics, import folder, settings, edit item and
//! the prompts (edit tag, rename file, delete).

use crate::history_window::HistoryView;
use crate::widgets::{by_value, text_box, text_button};
use crate::{is_image, is_text};
use chrono::{DateTime, Local};
use gpui::component::input::{InputState, Textarea, TextareaState};
use gpui::{div, prelude::FluentBuilder, px, AnyElement, AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window};
use sharex_history::{History, HistoryItem};
use sharex_l10n::{history as s, tr};
use sharex_ui::form::{check_box, toggle_switch};
use sharex_ui::{hsla, Theme};
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

pub(crate) enum PromptAction {
    EditTag(i64),
    Rename(i64),
    Delete { ids: Vec<i64>, files: bool },
}

pub(crate) enum Modal {
    Stats(Entity<TextareaState>),
    Import { folder: Entity<InputState>, images_only: bool, skip_duplicates: bool, status: String, busy: bool },
    Settings { remember_search: bool, remember_window: bool },
    Edit { id: i64, date: String, fields: Vec<Entity<InputState>>, tags: Entity<TextareaState> },
    Prompt { title: String, message: String, confirm: &'static str, input: Option<Entity<InputState>>, action: PromptAction },
}

impl HistoryView {
    pub(crate) fn close_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.modal = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn show_modal(&mut self, modal: Modal, cx: &mut Context<Self>) {
        self.popup = None;
        self.modal = Some(modal);
        cx.notify();
    }

    pub(crate) fn show_stats(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let state = cx.new(|cx| TextareaState::new(window, cx).default_value(tr(s::HistoryWindow_CalculatingStatistics)));
        let items = self.items.clone();
        let task = cx.background_executor().spawn(async move { sharex_history::stats::output_stats(&items) });
        let handle = self.window_handle;
        let target = state.clone();
        cx.spawn(async move |_, cx| {
            let text = task.await;
            let _ = cx.update(|cx| handle.update(cx, |_, window, cx| target.update(cx, |s, cx| s.set_value(text, window, cx))));
        })
        .detach();
        self.show_modal(Modal::Stats(state), cx);
    }

    pub(crate) fn show_import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let folder = cx.new(|cx| InputState::new(window, cx).placeholder(tr(s::HistoryWindows_Folder_path)));
        self.show_modal(Modal::Import { folder, images_only: false, skip_duplicates: true, status: String::new(), busy: false }, cx);
    }

    pub(crate) fn show_settings(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let (remember_search, remember_window) = (self.settings.remember_search_text, self.settings.remember_window_state);
        self.show_modal(Modal::Settings { remember_search, remember_window }, cx);
    }

    fn prompt(&mut self, title: &str, message: &str, confirm: &'static str, input: Option<String>, action: PromptAction, window: &mut Window, cx: &mut Context<Self>) {
        let input = input.map(|text| {
            let state = cx.new(|cx| InputState::new(window, cx).default_value(text));
            state.update(cx, |s, cx| {
                s.focus(window, cx);
                s.select_all(window, cx);
            });
            state
        });
        self.show_modal(Modal::Prompt { title: title.into(), message: message.into(), confirm, input, action }, cx);
    }

    pub(crate) fn edit_tag(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = self.primary_item() else { return };
        let (id, tag) = (item.id, item.tag().unwrap_or_default().to_string());
        self.prompt(tr(s::HistoryWindow_EditTag), tr(s::HistoryWindow_EnterTagForHistoryItem), tr(s::HistoryWindows_Save), Some(tag), PromptAction::EditTag(id), window, cx);
    }

    pub(crate) fn rename_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = self.primary_item() else { return };
        if item.file_path.trim().is_empty() {
            return;
        }
        let (id, name) = (item.id, Path::new(&item.file_path).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default());
        self.prompt(tr(s::HistoryWindow_RenameFile), tr(s::HistoryWindow_EnterNewFileName), tr(s::HistoryWindow_Rename), Some(name), PromptAction::Rename(id), window, cx);
    }

    pub(crate) fn confirm_delete(&mut self, files: bool, window: &mut Window, cx: &mut Context<Self>) {
        let ids: Vec<i64> = self.selected_items().iter().map(|i| i.id).collect();
        if ids.is_empty() {
            return;
        }
        let noun = match (ids.len() == 1, files) {
            (true, true) => tr(s::HistoryWindow_ThisFile).to_string(),
            (true, false) => tr(s::HistoryWindow_ThisItem).to_string(),
            (false, true) => crate::format_count(tr(s::HistoryWindow_TheseFilesFormat), ids.len()),
            (false, false) => crate::format_count(tr(s::HistoryWindow_TheseItemsFormat), ids.len()),
        };
        let title = if files { tr(s::HistoryWindow_DeleteFiles) } else { tr(s::HistoryWindow_DeleteHistoryItems) };
        let message = tr(s::HistoryWindow_ConfirmDeleteFormat).replace("{0}", &noun);
        self.prompt(title, &message, tr(s::HistoryWindow_Delete), None, PromptAction::Delete { ids, files }, window, cx);
    }

    pub(crate) fn edit_item(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = self.primary_item().cloned() else { return };
        let values = [&item.file_name, &item.file_path, &item.kind, &item.host, &item.url, &item.thumbnail_url, &item.deletion_url, &item.shortened_url];
        let fields = values.iter().map(|v| {
            let v = v.to_string();
            cx.new(|cx| InputState::new(window, cx).default_value(v))
        });
        let fields: Vec<_> = fields.collect();
        let tags_text = item.tags.iter().map(|(k, v)| format!("{k}={}", v.as_deref().unwrap_or_default())).collect::<Vec<_>>().join("\n");
        let tags = cx.new(|cx| TextareaState::new(window, cx).placeholder(tr(s::HistoryWindows_One_key_value_pair_per_line)).default_value(tags_text));
        let date = item.date_time.map(|d| sharex_core::locale::date_time(&d.with_timezone(&Local).naive_local())).unwrap_or_default();
        self.show_modal(Modal::Edit { id: item.id, date, fields, tags }, cx);
    }

    fn confirm_prompt(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Modal::Prompt { input, action, .. }) = self.modal.take() else { return };
        let text = input.map(|i| i.read(cx).value().to_string()).unwrap_or_default();
        match action {
            PromptAction::EditTag(id) => {
                if let Some(mut item) = self.item_by_id(id).cloned() {
                    item.set_tag(&text);
                    self.save_item(item, cx);
                }
            }
            PromptAction::Rename(id) => {
                if let Some(mut item) = self.item_by_id(id).cloned() {
                    let old = Path::new(&item.file_path).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                    let mut name = text.trim().to_string();
                    if !name.is_empty() && !name.eq_ignore_ascii_case(&old) {
                        if let Some(ext) = Path::new(&item.file_path).extension() {
                            name = format!("{name}.{}", ext.to_string_lossy());
                        }
                        let new_path = Path::new(&item.file_path).with_file_name(&name);
                        match std::fs::rename(&item.file_path, &new_path) {
                            Ok(()) => {
                                item.file_name = name;
                                item.file_path = new_path.to_string_lossy().into_owned();
                                self.save_item(item, cx);
                            }
                            Err(e) => log::error!("cannot rename {}: {e}", item.file_path),
                        }
                    }
                }
            }
            PromptAction::Delete { ids, files } => self.delete_items(ids, files, cx),
        }
        self.close_modal(window, cx);
    }

    fn save_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Modal::Edit { id, fields, tags, .. }) = self.modal.take() else { return };
        let Some(mut item) = self.item_by_id(id).cloned() else { return };
        let v: Vec<String> = fields.iter().map(|f| f.read(cx).value().to_string()).collect();
        item.file_name = v[0].clone();
        item.file_path = v[1].clone();
        item.kind = v[2].clone();
        item.host = v[3].clone();
        item.url = v[4].clone();
        item.thumbnail_url = v[5].clone();
        item.deletion_url = v[6].clone();
        item.shortened_url = v[7].clone();
        item.tags = parse_tags(&tags.read(cx).value());
        self.save_item(item, cx);
        self.close_modal(window, cx);
    }

    fn start_import(&mut self, cx: &mut Context<Self>) {
        let Some(Modal::Import { folder, images_only, skip_duplicates, status, busy }) = &mut self.modal else { return };
        let path = PathBuf::from(folder.read(cx).value().trim());
        if !path.is_dir() {
            *status = tr(s::HistoryWindow_SelectedFolderDoesNotExist).into();
            cx.notify();
            return;
        }
        *busy = true;
        *status = tr(s::HistoryWindow_ImportingFiles).into();
        let existing: HashSet<String> =
            if *skip_duplicates { self.items.iter().filter(|i| !i.file_path.trim().is_empty()).map(|i| i.file_path.to_lowercase()).collect() } else { HashSet::new() };
        let images_only = *images_only;
        let db = self.db_path.clone();
        let task = cx.background_executor().spawn(async move { import_folder(&db, &path, images_only, &existing) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                let imported = result.as_ref().map(|n| *n).unwrap_or(0);
                if let Some(Modal::Import { status, busy, .. }) = &mut this.modal {
                    *busy = false;
                    *status = match &result {
                        Ok(n) => crate::format_count(tr(s::HistoryWindow_SuccessfullyImportedFilesFormat), *n),
                        Err(e) => e.to_string(),
                    };
                }
                if imported > 0 {
                    this.refresh(cx);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn browse_import_folder(&mut self, cx: &mut Context<Self>) {
        let receiver = cx.prompt_for_paths(gpui::PathPromptOptions { files: false, directories: true, multiple: false, prompt: Some(tr(s::HistoryWindow_SelectFolderToImport).into()) });
        let handle = self.window_handle;
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = receiver.await {
                if let Some(path) = paths.into_iter().next() {
                    let _ = cx.update(|cx| {
                        handle.update(cx, |_, window, cx| {
                            let _ = this.update(cx, |this, cx| {
                                if let Some(Modal::Import { folder, .. }) = &this.modal {
                                    let folder = folder.clone();
                                    this.set_input(&folder, &path.to_string_lossy(), window, cx);
                                }
                            });
                        })
                    });
                }
            }
        })
        .detach();
    }

    pub(crate) fn render_modal(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let p = Theme::get(cx).palette.clone();
        let heading = |text: &str| div().text_size(px(15.0)).text_color(hsla(p.text)).child(SharedString::from(text.to_string()));
        let buttons = || div().flex().justify_end().gap(px(8.0));
        let (width, body): (f32, AnyElement) = match self.modal.as_ref() {
            None => return div().into_any_element(),
            Some(Modal::Stats(state)) => (
                640.0,
                div()
                    .h(px(504.0))
                    .flex()
                    .flex_col()
                    .gap(px(12.0))
                    .child(heading(tr(s::HistoryWindows_History_statistics)))
                    .child(text_box(&p).flex_1().min_h_0().items_start().py(px(6.0)).child(Textarea::new(state).appearance(false).readonly(true).h_full()))
                    .child(buttons().child(text_button("stats-close", tr(s::HistoryWindows_Close), true, &p).on_click(cx.listener(|this, _, w, cx| this.close_modal(w, cx)))))
                    .into_any_element(),
            ),
            Some(Modal::Import { folder, images_only, skip_duplicates, status, busy }) => {
                let can_import = !*busy && !folder.read(cx).value().trim().is_empty();
                (
                    540.0,
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(12.0))
                        .child(heading(tr(s::HistoryWindows_Import_folder)))
                        .child(
                            div()
                                .flex()
                                .gap(px(8.0))
                                .child(text_box(&p).flex_1().child(div().flex_1().child(crate::widgets::input(folder))))
                                .child(text_button("browse", tr(s::HistoryWindows_Browse), true, &p).on_click(cx.listener(|this, _, _, cx| this.browse_import_folder(cx)))),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(8.0))
                                .child(check_box("images-only", tr(s::HistoryWindows_Only_import_image_files), *images_only, true, &p, by_value(cx, |this, v: bool, _, cx| {
                                    if let Some(Modal::Import { images_only, .. }) = &mut this.modal {
                                        *images_only = v;
                                    }
                                    cx.notify();
                                })))
                                .child(check_box("skip-duplicates", tr(s::HistoryWindows_Skip_duplicate_files), *skip_duplicates, true, &p, by_value(cx, |this, v: bool, _, cx| {
                                    if let Some(Modal::Import { skip_duplicates, .. }) = &mut this.modal {
                                        *skip_duplicates = v;
                                    }
                                    cx.notify();
                                }))),
                        )
                        .child(div().font_weight(FontWeight::NORMAL).text_color(hsla(p.text_secondary)).child(status.clone()))
                        .child(
                            buttons()
                                .child(text_button("import-confirm", tr(s::HistoryWindows_Import), can_import, &p).when(can_import, |b| b.on_click(cx.listener(|this, _, _, cx| this.start_import(cx)))))
                                .child(text_button("import-cancel", tr(s::HistoryWindows_Cancel), true, &p).on_click(cx.listener(|this, _, w, cx| this.close_modal(w, cx)))),
                        )
                        .into_any_element(),
                )
            }
            Some(Modal::Settings { remember_search, remember_window }) => (
                440.0,
                div()
                    .flex()
                    .flex_col()
                    .gap(px(14.0))
                    .child(heading(tr(s::HistoryWindows_History_settings)))
                    .child(toggle_switch("remember-search", tr(s::HistoryWindows_Remember_search_text), *remember_search, &p, by_value(cx, |this, v: bool, _, cx| {
                        if let Some(Modal::Settings { remember_search, .. }) = &mut this.modal {
                            *remember_search = v;
                        }
                        cx.notify();
                    })))
                    .child(toggle_switch("remember-window", tr(s::HistoryWindows_Remember_window_size_and_position), *remember_window, &p, by_value(cx, |this, v: bool, _, cx| {
                        if let Some(Modal::Settings { remember_window, .. }) = &mut this.modal {
                            *remember_window = v;
                        }
                        cx.notify();
                    })))
                    .child(buttons().child(text_button("settings-done", tr(s::HistoryWindows_Done), true, &p).on_click(cx.listener(|this, _, w, cx| {
                        if let Some(Modal::Settings { remember_search, remember_window }) = this.modal {
                            this.settings.remember_search_text = remember_search;
                            this.settings.remember_window_state = remember_window;
                            this.settings.search_text = if remember_search { this.search_text(cx) } else { String::new() };
                        }
                        this.save_settings(w, cx);
                        this.close_modal(w, cx);
                    }))))
                    .into_any_element(),
            ),
            Some(Modal::Edit { date, fields, tags, .. }) => {
                let labels = [
                    tr(s::HistoryWindows_File_name),
                    tr(s::HistoryWindows_File_path),
                    tr(s::HistoryWindows_Type),
                    tr(s::HistoryWindows_Host),
                    tr(s::HistoryWindows_URL),
                    tr(s::HistoryWindows_Thumbnail_URL),
                    tr(s::HistoryWindows_Deletion_URL),
                    tr(s::HistoryWindows_Shortened_URL),
                ];
                let row = |label: &str, control: AnyElement| {
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .child(div().w(px(120.0)).flex_none().font_weight(FontWeight::NORMAL).text_color(hsla(p.text_secondary)).child(SharedString::from(label.to_string())))
                        .child(div().flex_1().child(control))
                };
                let mut grid = div().flex().flex_col().gap(px(8.0));
                for (i, field) in fields.iter().enumerate() {
                    grid = grid.child(row(labels[i], text_box(&p).child(div().flex_1().child(crate::widgets::input(field))).into_any_element()));
                    if i == 1 {
                        // The date is read-only.
                        grid = grid.child(row(tr(s::HistoryWindows_Date), text_box(&p).text_color(hsla(p.text_secondary)).child(date.clone()).into_any_element()));
                    }
                }
                grid = grid.child(
                    div()
                        .flex()
                        .gap(px(10.0))
                        .child(div().w(px(120.0)).flex_none().pt(px(8.0)).font_weight(FontWeight::NORMAL).text_color(hsla(p.text_secondary)).child(tr(s::HistoryWindows_Tags)))
                        .child(text_box(&p).flex_1().h(px(110.0)).items_start().py(px(6.0)).child(Textarea::new(tags).appearance(false).h_full())),
                );
                (
                    700.0,
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(12.0))
                        .child(heading(tr(s::HistoryWindows_Edit_history_item)))
                        .child(div().id("edit-scroll").max_h(px(520.0)).overflow_y_scroll().pr(px(8.0)).child(grid))
                        .child(
                            buttons()
                                .child(text_button("edit-save", tr(s::HistoryWindows_Save), true, &p).on_click(cx.listener(|this, _, w, cx| this.save_edit(w, cx))))
                                .child(text_button("edit-cancel", tr(s::HistoryWindows_Cancel), true, &p).on_click(cx.listener(|this, _, w, cx| this.close_modal(w, cx)))),
                        )
                        .into_any_element(),
                )
            }
            Some(Modal::Prompt { title, message, confirm, input, .. }) => (
                480.0,
                div()
                    .flex()
                    .flex_col()
                    .gap(px(12.0))
                    .child(heading(title))
                    .child(div().font_weight(FontWeight::NORMAL).child(message.clone()))
                    .children(input.as_ref().map(|i| text_box(&p).child(div().flex_1().child(crate::widgets::input(i)))))
                    .child(
                        buttons()
                            .child(text_button("prompt-confirm", *confirm, true, &p).on_click(cx.listener(|this, _, w, cx| this.confirm_prompt(w, cx))))
                            .child(text_button("prompt-cancel", tr(s::HistoryWindows_Cancel), true, &p).on_click(cx.listener(|this, _, w, cx| this.close_modal(w, cx)))),
                    )
                    .into_any_element(),
            ),
        };
        // `Border.tool-panel` (padding 18) on the `Overlay.Modal` scrim; clicking the scrim does nothing.
        let panel = div()
            .w(px(width))
            .p(px(18.0))
            .bg(hsla(p.background_panel))
            .border_1()
            .border_color(hsla(p.border))
            .rounded(px(4.0))
            .child(body);
        sharex_ui::dialog::modal(panel, &p, |_, _| {}).into_any_element()
    }

    fn search_text(&self, cx: &gpui::App) -> String {
        self.search.read(cx).value().to_string()
    }
}

/// `ParseTags`: one `key=value` per line; a line without `=` is a key without a value.
fn parse_tags(text: &str) -> BTreeMap<String, Option<String>> {
    let mut tags = BTreeMap::new();
    for line in text.lines().filter(|l| !l.is_empty()) {
        let (key, value) = match line.split_once('=') {
            Some((k, v)) => (k.trim(), Some(v.to_string())),
            None => (line.trim(), None),
        };
        if !key.is_empty() {
            tags.insert(key.to_string(), value);
        }
    }
    tags
}

/// Adds the files of a folder and its subfolders to the history, oldest first (`ImportFolder`).
fn import_folder(db: &Path, folder: &Path, images_only: bool, existing: &HashSet<String>) -> anyhow::Result<usize> {
    let mut files = Vec::new();
    let mut stack = vec![folder.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir)?.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if !images_only || is_image(&path.to_string_lossy()) {
                files.push(path);
            }
        }
    }
    let mut items: Vec<(std::time::SystemTime, HistoryItem)> = Vec::new();
    for file in files {
        let path = file.to_string_lossy().into_owned();
        if existing.contains(&path.to_lowercase()) {
            continue;
        }
        let modified = std::fs::metadata(&file).and_then(|m| m.modified()).unwrap_or(std::time::SystemTime::UNIX_EPOCH);
        let date: DateTime<Local> = modified.into();
        let kind = if is_image(&path) { "Image" } else if is_text(&path) { "Text" } else { "File" };
        items.push((
            modified,
            HistoryItem {
                file_name: file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
                file_path: path,
                date_time: Some(date.fixed_offset()),
                kind: kind.into(),
                ..Default::default()
            },
        ));
    }
    items.sort_by_key(|(t, _)| *t);
    let mut items: Vec<HistoryItem> = items.into_iter().map(|(_, i)| i).collect();
    if !items.is_empty() {
        History::open(db)?.append(&mut items)?;
    }
    Ok(items.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags() {
        let t = parse_tags("WindowTitle=Notepad\nFavorite\n=x\n\nTag= a=b");
        assert_eq!(t.get("WindowTitle"), Some(&Some("Notepad".into())));
        assert_eq!(t.get("Favorite"), Some(&None));
        assert_eq!(t.get("Tag"), Some(&Some(" a=b".into())));
        assert_eq!(t.len(), 3);
    }
}
