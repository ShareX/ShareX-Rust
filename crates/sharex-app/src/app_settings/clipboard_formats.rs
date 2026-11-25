//! The Application settings window's Clipboard formats page (`clipboard-formats` in
//! `ApplicationSettingsWindow.axaml`) and its editor (`ClipboardFormatEditorOverlay`), and what a custom format
//! copies (`UploadInfoManager.CopyCustomFormat`).

use crate::state::AppState;
use crate::tasks::TaskItem;
use gpui::component::input::{Input, InputState, Textarea, TextareaState};
use gpui::component::Sizable as _;
use gpui::{
    div, point, prelude::FluentBuilder, px, AnyElement, App, AppContext, Context, Entity, FocusHandle, FontWeight,
    InteractiveElement, IntoElement, KeyDownEvent, ParentElement, Pixels, Point, Render,
    StatefulInteractiveElement, Styled, Window,
};
use sharex_core::settings::ClipboardFormat;
use sharex_icons::app as i;
use sharex_l10n::{helpers as h, main as m, tr};
use sharex_ui::flyout::{FlyoutEntry, FlyoutMenu};
use sharex_ui::form::{compact_button, hint, text_box_frame};
use sharex_ui::settings::{Card, Page, Row};
use sharex_ui::{hsla, icon, Theme};
use sharex_uploaders::UploadResult;
use std::rc::Rc;

/// The upload variables (`ApplicationSettingsWindow.ClipboardResultTokens`), in the editor's hint and the
/// "Upload result" submenu.
pub const RESULT_TOKENS: [&str; 13] = [
    "$result",
    "$url",
    "$shorturl",
    "$thumbnailurl",
    "$deletionurl",
    "$filepath",
    "$filename",
    "$filenamenoext",
    "$thumbnailfilename",
    "$thumbnailfilenamenoext",
    "$folderpath",
    "$foldername",
    "$uploadtime",
];

/// `CodeMenuEntryFilename`, grouped by category in declaration order (`GroupBy` keeps the first appearance);
/// `%n` has no category and sits at the root of the menu.
pub fn filename_token_groups() -> Vec<(Option<sharex_l10n::Key>, Vec<&'static str>)> {
    vec![
        (Some(h::ReplCodeMenuCategory_Window), vec!["%t", "%pn"]),
        (
            Some(h::ReplCodeMenuCategory_Date_and_Time),
            vec!["%y", "%yy", "%mo", "%mon", "%mon2", "%w", "%w2", "%wy", "%d", "%h", "%mi", "%s", "%ms", "%pm", "%unix"],
        ),
        (Some(h::ReplCodeMenuCategory_Incremental), vec!["%i", "%ia", "%iAa", "%ib", "%ix"]),
        (Some(h::ReplCodeMenuCategory_Random), vec!["%rn", "%ra", "%rna", "%rx", "%guid", "%radjective", "%ranimal", "%remoji", "%rf"]),
        (Some(h::ReplCodeMenuCategory_Image), vec!["%width", "%height"]),
        (Some(h::ReplCodeMenuCategory_Computer), vec!["%un", "%uln", "%cn"]),
        (None, vec!["%n"]),
    ]
}

/// The editor's "Supported variables: ..." line.
pub fn supported_variables_text() -> String {
    tr(m::ClipboardFormatForm_ClipboardFormatForm_Supported_variables___0__and_other_variables_such_as__1__etc_)
        .replace("{0}", &RESULT_TOKENS.join(", "))
        .replace("{1}", "%y, %mo, %d")
}

/// Why the editor refuses to save (`OnSaveClipboardFormatClick`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditorError {
    DescriptionEmpty,
    FormatEmpty,
}

impl EditorError {
    fn message(self) -> &'static str {
        match self {
            EditorError::DescriptionEmpty => tr(m::ApplicationSettingsWindow_DescriptionCantBeEmpty),
            EditorError::FormatEmpty => tr(m::ApplicationSettingsWindow_FormatCantBeEmpty),
        }
    }
}

/// `string.IsNullOrWhiteSpace` on both fields, the description first. The values are saved as typed.
pub fn validate(description: &str, format: &str) -> Result<(), EditorError> {
    if description.trim().is_empty() {
        Err(EditorError::DescriptionEmpty)
    } else if format.trim().is_empty() {
        Err(EditorError::FormatEmpty)
    } else {
        Ok(())
    }
}

/// Saves the editor's values: a new format goes to the end and is selected (`AddClipboardFormat`), an edited one
/// is changed in place. Returns the selection.
pub fn save(formats: &mut Vec<ClipboardFormat>, editing: Option<usize>, format: ClipboardFormat) -> usize {
    match editing {
        Some(index) if index < formats.len() => {
            formats[index] = format;
            index
        }
        _ => {
            formats.push(format);
            formats.len() - 1
        }
    }
}

/// Removes the selected format and selects the one now at its place, or the last (`RemoveSelectedClipboardFormat`).
pub fn remove(formats: &mut Vec<ClipboardFormat>, selected: Option<usize>) -> Option<usize> {
    let index = selected.filter(|&i| i < formats.len())?;
    formats.remove(index);
    (!formats.is_empty()).then(|| index.min(formats.len() - 1))
}

/// What a custom format copies for the selected tasks (`CopyCustomFormat` and `CopyTexts`): the format parsed for
/// each task that has a URL, joined by `\r\n`. `None` when there is nothing to copy. Each task comes with its
/// upload result and upload time in milliseconds (`$uploadtime`).
pub fn copy_text<'a>(format: &str, tasks: impl IntoIterator<Item = (&'a TaskItem, &'a UploadResult, u128)>) -> Option<String> {
    if format.is_empty() {
        return None;
    }
    let texts: Vec<String> =
        tasks.into_iter().filter(|(_, result, _)| !result.url.is_empty()).map(|(item, result, ms)| crate::upload::parse_upload_info(format, item, result, ms)).collect();
    let text = texts.join("\r\n");
    (!text.is_empty()).then_some(text)
}

/// The page, placed after Main window.
pub fn page() -> Page {
    Page {
        id: "clipboard-formats",
        level: 0,
        icon: i::CLIPBOARD_LIST,
        title: tr(m::ApplicationSettingsWindow_ClipboardFormats).into(),
        cards: vec![
            Card::bare(vec![Row::hint(tr(m::ApplicationSettingsWindow_TheseFormatsAppearUnderTheCopySubmenuInTheMainWindowContextMenu))]),
            Card::untitled(vec![Row::Custom(Rc::new(|window, cx| {
                window.use_keyed_state("clipboard-formats-page", cx, |_, cx| ClipboardFormatsPage::new(cx)).into_any_element()
            }))]),
        ],
    }
}

/// The open editor.
struct Editor {
    /// The format being edited, or `None` when adding one.
    editing: Option<usize>,
    description: Entity<InputState>,
    format: Entity<TextareaState>,
    error: Option<EditorError>,
    /// The variable menu, at its window position.
    menu: Option<(Point<Pixels>, Entity<FlyoutMenu>)>,
}

/// The list of formats with Add, Edit and Remove, and the editor over the window.
pub struct ClipboardFormatsPage {
    selected: Option<usize>,
    list_focus: FocusHandle,
    editor: Option<Editor>,
}

impl ClipboardFormatsPage {
    fn new(cx: &mut Context<Self>) -> Self {
        // `SelectedClipboardFormat = ClipboardFormats.FirstOrDefault()`.
        let selected = (!AppState::get(cx).config.clipboard_content_formats.is_empty()).then_some(0);
        Self { selected, list_focus: cx.focus_handle().tab_stop(true), editor: None }
    }

    fn formats(cx: &App) -> &Vec<ClipboardFormat> {
        &AppState::get(cx).config.clipboard_content_formats
    }

    /// The selection, if it still points at a format.
    fn selection(&self, cx: &App) -> Option<usize> {
        self.selected.filter(|&i| i < Self::formats(cx).len())
    }

    fn open_editor(&mut self, editing: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let current = editing.and_then(|i| Self::formats(cx).get(i).cloned()).unwrap_or_default();
        let description = cx.new(|cx| InputState::new(window, cx).default_value(current.description));
        let format = cx.new(|cx| TextareaState::new(window, cx).soft_wrap(true).default_value(current.format));
        // `ClipboardFormatDescriptionBox.Focus()` and `SelectAll()`.
        description.update(cx, |state, cx| {
            state.focus(window, cx);
            state.select_all(window, cx);
        });
        self.editor = Some(Editor { editing, description, format, error: None, menu: None });
        cx.notify();
    }

    fn close_editor(&mut self, cx: &mut Context<Self>) {
        self.editor = None;
        cx.notify();
    }

    fn save_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = &mut self.editor else { return };
        let description = editor.description.read(cx).value().to_string();
        let format = editor.format.read(cx).value().to_string();
        if let Err(error) = validate(&description, &format) {
            editor.error = Some(error);
            // `ShowClipboardFormatEditorError`: focus the field and select its text.
            match error {
                EditorError::DescriptionEmpty => editor.description.update(cx, |s, cx| {
                    s.focus(window, cx);
                    s.select_all(window, cx);
                }),
                EditorError::FormatEmpty => editor.format.update(cx, |s, cx| {
                    s.focus(window, cx);
                    s.select_all(window, cx);
                }),
            }
            cx.notify();
            return;
        }
        let editing = editor.editing;
        let selected = save(&mut AppState::get_mut(cx).config.clipboard_content_formats, editing, ClipboardFormat::new(description, format));
        self.selected = Some(selected);
        self.close_editor(cx);
    }

    fn remove_selected(&mut self, cx: &mut Context<Self>) {
        let selected = self.selection(cx);
        self.selected = remove(&mut AppState::get_mut(cx).config.clipboard_content_formats, selected);
        cx.notify();
    }

    /// The format box's context menu (`AttachClipboardFormatMenu`): the upload variables, then the name parser
    /// variables by category. A variable replaces the selection (`InsertClipboardToken`).
    fn open_variable_menu(&mut self, position: Point<Pixels>, handle: gpui::AnyWindowHandle, input: gpui::WeakEntity<TextareaState>, cx: &mut Context<Self>) {
        let Some(editor) = &mut self.editor else { return };
        let insert = Rc::new(move |token: &'static str, cx: &mut App| {
            let input = input.clone();
            // Menu actions get no window; insert once the click is handled.
            cx.defer(move |cx| {
                let _ = handle.update(cx, |_, window, cx| {
                    let _ = input.update(cx, |state, cx| {
                        state.replace(token, window, cx);
                        state.focus(window, cx);
                    });
                });
            });
        });
        let item = |token: &'static str, insert: &Rc<dyn Fn(&'static str, &mut App)>| {
            let insert = insert.clone();
            FlyoutEntry::item(token, "", move |cx| insert(token, cx))
        };
        let insert: Rc<dyn Fn(&'static str, &mut App)> = insert;
        let mut entries = Vec::new();
        let ins = insert.clone();
        entries.push(FlyoutEntry::parent(tr(m::ApplicationSettingsWindow_UploadResult), "", move |_| RESULT_TOKENS.iter().map(|t| item(t, &ins)).collect()));
        for (category, tokens) in filename_token_groups() {
            match category {
                Some(key) => {
                    let ins = insert.clone();
                    entries.push(FlyoutEntry::parent(tr(key), "", move |_| tokens.iter().map(|t| item(t, &ins)).collect()));
                }
                None => entries.extend(tokens.iter().map(|t| item(t, &insert))),
            }
        }
        let view = cx.entity().downgrade();
        let menu = cx.new(|_| {
            FlyoutMenu::context("clipboard-format-variables", move |_| entries.clone(), move |_, cx| {
                let _ = view.update(cx, |this, cx| this.close_menu(cx));
            })
        });
        editor.menu = Some((position, menu));
        cx.notify();
    }

    fn close_menu(&mut self, cx: &mut Context<Self>) {
        if let Some(editor) = &mut self.editor {
            editor.menu = None;
        }
        cx.notify();
    }

    fn on_list_key(&mut self, e: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let count = Self::formats(cx).len();
        if count == 0 {
            return;
        }
        let current = self.selection(cx);
        let next = match e.keystroke.key.as_str() {
            "up" => current.map_or(0, |i| i.saturating_sub(1)),
            "down" => current.map_or(0, |i| (i + 1).min(count - 1)),
            "home" => 0,
            "end" => count - 1,
            _ => return,
        };
        self.selected = Some(next);
        cx.stop_propagation();
        cx.notify();
    }

    fn on_editor_key(&mut self, e: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if e.keystroke.key != "escape" {
            return;
        }
        // Escape closes the variable menu, then the editor (`OnWindowKeyDown`).
        if self.editor.as_ref().is_some_and(|ed| ed.menu.is_some()) {
            self.close_menu(cx);
        } else {
            self.close_editor(cx);
        }
        cx.stop_propagation();
    }

    fn list(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let p = Theme::get(cx).palette.clone();
        let selected = self.selection(cx);
        let hover = hsla(p.control_background_hover);
        let mut rows = div().flex().flex_col();
        for (index, format) in Self::formats(cx).iter().enumerate() {
            let is_selected = selected == Some(index);
            let (fg, secondary) = if is_selected { (p.accent_foreground, p.accent_foreground) } else { (p.text_secondary, p.text_secondary) };
            rows = rows.child(
                // `ListBoxItem` (padding 12,9,12,12) with the template's `Margin="4,2"`: the description, then the
                // format as a hint cut off with an ellipsis.
                div()
                    .id(("clipboard-format", index))
                    .pl(px(16.0))
                    .pr(px(16.0))
                    .pt(px(11.0))
                    // 15 rather than 14: Avalonia rounds each line up to whole pixels, which makes the rows 59px.
                    .pb(px(15.0))
                    .rounded(px(4.0))
                    .flex()
                    .flex_col()
                    .when(is_selected, |d| d.bg(sharex_ui::accent_gradient(&p)))
                    .when(!is_selected, |d| d.hover(move |s| s.bg(hover)))
                    .child(div().font_weight(FontWeight::NORMAL).text_color(hsla(fg)).child(format.description.clone()))
                    .child(
                        div()
                            .text_size(px(12.0))
                            .font_weight(FontWeight::NORMAL)
                            .text_color(hsla(secondary))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(format.format.replace(['\r', '\n'], " ")),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        window.focus(&this.list_focus, cx);
                        this.selected = Some(index);
                        cx.notify();
                    })),
            );
        }
        let has_selection = selected.is_some();
        let entity = cx.entity();
        let (add, edit, remove) = (entity.clone(), entity.clone(), entity);
        // `StackPanel Spacing="5"`: the `ListBox.settings-list` (min height 260, `Background.Main`, 1px border) and
        // the buttons.
        div()
            .flex()
            .flex_col()
            .gap(px(5.0))
            .child(
                div()
                    .id("clipboard-formats-list")
                    .track_focus(&self.list_focus)
                    .on_key_down(cx.listener(Self::on_list_key))
                    .min_h(px(260.0))
                    .bg(hsla(p.background_main))
                    .border_1()
                    .border_color(hsla(p.border))
                    .rounded(px(4.0))
                    .child(rows),
            )
            .child(
                div()
                    .flex()
                    .gap(px(5.0))
                    .child(compact_button("clipboard-format-add", tr(m::ApplicationSettingsWindow_Add), true, &p, move |w, cx| {
                        add.update(cx, |this, cx| this.open_editor(None, w, cx))
                    }))
                    .child(compact_button("clipboard-format-edit", tr(m::ApplicationSettingsWindow_Edit), has_selection, &p, move |w, cx| {
                        edit.update(cx, |this, cx| {
                            let selected = this.selection(cx);
                            if selected.is_some() {
                                this.open_editor(selected, w, cx);
                            }
                        })
                    }))
                    .child(compact_button("clipboard-format-remove", tr(m::ApplicationSettingsWindow_Remove), has_selection, &p, move |_, cx| {
                        remove.update(cx, |this, cx| this.remove_selected(cx))
                    })),
            )
            .children(self.editor.as_ref().map(|editor| self.editor_overlay(editor, window, cx)))
            .into_any_element()
    }

    /// `ClipboardFormatEditorOverlay`: the modal scrim over the whole window and the 640px editor on it.
    fn editor_overlay(&self, editor: &Editor, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = Theme::get(cx).clone();
        let p = theme.palette.clone();
        let label = |text: &'static str| div().font_weight(FontWeight::NORMAL).text_color(hsla(p.text_secondary)).child(text);
        // The variable menu replaces the input's own Cut, Copy and Paste menu: the builder opens it and returns the
        // empty native menu, which is not shown.
        let format_box = {
            let view = cx.entity().downgrade();
            let input = editor.format.downgrade();
            Textarea::new(&editor.format).appearance(false).with_size(gpui::component::Size::Size(px(16.0))).size_full().context_menu(move |menu, window, cx| {
                let (position, handle, input) = (window.mouse_position(), window.window_handle(), input.clone());
                let _ = view.update(cx, |this, cx| this.open_variable_menu(position, handle, input, cx));
                menu
            })
        };
        let title = tr(if editor.editing.is_some() { m::ApplicationSettingsWindow_EditClipboardFormat } else { m::ApplicationSettingsWindow_AddClipboardFormat });
        let (save, cancel) = (cx.entity(), cx.entity());
        let dialog = div()
            .id("clipboard-format-editor")
            .occlude()
            .w(px(640.0))
            .max_h(px(560.0))
            .p(px(16.0))
            .bg(hsla(p.background_panel))
            .border_1()
            .border_color(hsla(p.border))
            .rounded(px(8.0))
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(9.0))
                    .child(icon(i::CLIPBOARD_LIST, 21.0, p.accent_icon))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(1.0))
                            .child(div().text_size(px(19.0)).font_weight(FontWeight::SEMIBOLD).text_color(hsla(p.text_secondary)).child(title))
                            .child(hint(tr(m::ApplicationSettingsWindow_CustomizeTheTextCopiedFromCompletedUploads), &p).font_weight(FontWeight::NORMAL)),
                    ),
            )
            .child(
                div()
                    .id("clipboard-format-editor-body")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(
                        div()
                            .mr(px(4.0))
                            .flex()
                            .flex_col()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(3.0))
                                    .child(label(tr(m::ApplicationSettingsWindow_Description)))
                                    // `TextBox.form-control`: padding 8,4, so the text starts 8px in.
                                    .child(text_box_frame(true, &p).min_w(px(300.0)).child(Input::new(&editor.description).appearance(false).px_0())),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(3.0))
                                    .child(label(tr(m::ApplicationSettingsWindow_Format)))
                                    // `Height="150"`, `AcceptsReturn`, wrapping, text at the top.
                                    // The multi-line editor pads its text by its size (8,2 at `Size(16)`, with the 14px text of the
                                    // other inputs), which with 2px here gives the box's padding 8,4.
                                    .child(text_box_frame(true, &p).h(px(150.0)).items_start().px_0().py(px(2.0)).child(format_box))
                                    .child(hint(tr(m::ApplicationSettingsWindow_RightClickToInsertAVariable), &p).font_weight(FontWeight::NORMAL)),
                            )
                            .child(hint(supported_variables_text(), &p).font_weight(FontWeight::NORMAL))
                            .when_some(editor.error, |d, error| {
                                d.child(div().font_weight(FontWeight::NORMAL).text_color(hsla(p.task_cancel_border)).child(error.message()))
                            }),
                    ),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.0))
                    .child(compact_button("clipboard-format-save", tr(m::ApplicationSettingsWindow_Save), true, &p, move |w, cx| save.update(cx, |this, cx| this.save_editor(w, cx))).min_w(px(84.0)))
                    .child(compact_button("clipboard-format-cancel", tr(m::ApplicationSettingsWindow_Cancel), true, &p, move |_, cx| cancel.update(cx, |this, cx| this.close_editor(cx))).min_w(px(84.0))),
            );
        let viewport = window.viewport_size();
        let menu = editor.menu.clone();
        let close_menu = cx.entity().downgrade();
        let scrim = div()
            .id("clipboard-format-editor-overlay")
            .w(viewport.width)
            .h(viewport.height)
            .occlude()
            .font_family(theme.font_family)
            .text_size(px(13.0))
            .line_height(gpui::relative(theme.line_height))
            .text_color(hsla(p.text))
            .bg(hsla(p.overlay_modal))
            .on_key_down(cx.listener(Self::on_editor_key))
            .flex()
            .items_center()
            .justify_center()
            .child(dialog)
            .when_some(menu, |d, (position, menu)| {
                d.child(
                    div().id("clipboard-format-menu-dismiss").absolute().inset_0().occlude().on_mouse_down(gpui::MouseButton::Left, move |_, _, cx| {
                        let _ = close_menu.update(cx, |this, cx| this.close_menu(cx));
                    }),
                )
                .child(gpui::anchored().position(position).snap_to_window_with_margin(px(4.0)).child(menu))
            });
        gpui::deferred(gpui::anchored().position(point(px(0.0), px(0.0))).child(scrim)).with_priority(3).into_any_element()
    }
}

impl Render for ClipboardFormatsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The formats can change outside this view (Reset, Import); keep the selection on a format.
        if self.selected.is_some() && self.selection(cx).is_none() {
            let count = Self::formats(cx).len();
            self.selected = (count > 0).then(|| count - 1);
        }
        self.list(window, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn formats(names: &[&str]) -> Vec<ClipboardFormat> {
        names.iter().map(|n| ClipboardFormat::new(*n, format!("$url {n}"))).collect()
    }

    #[test]
    fn validate_checks_the_description_first() {
        assert_eq!(validate("", ""), Err(EditorError::DescriptionEmpty));
        assert_eq!(validate("  \t", "$url"), Err(EditorError::DescriptionEmpty));
        assert_eq!(validate("Link", " \r\n"), Err(EditorError::FormatEmpty));
        assert_eq!(validate(" Link ", "$url"), Ok(()));
    }

    #[test]
    fn adding_appends_and_selects_the_new_format() {
        let mut list = formats(&["a", "b"]);
        assert_eq!(save(&mut list, None, ClipboardFormat::new("c", "$url")), 2);
        assert_eq!(list.last(), Some(&ClipboardFormat::new("c", "$url")));
    }

    #[test]
    fn editing_changes_the_format_in_place() {
        let mut list = formats(&["a", "b", "c"]);
        assert_eq!(save(&mut list, Some(1), ClipboardFormat::new("B", "[$filename]($url)")), 1);
        assert_eq!(list.len(), 3);
        assert_eq!(list[1], ClipboardFormat::new("B", "[$filename]($url)"));
    }

    #[test]
    fn removing_selects_the_next_format_or_the_last() {
        let mut list = formats(&["a", "b", "c"]);
        assert_eq!(remove(&mut list, Some(1)), Some(1));
        assert_eq!(list.iter().map(|f| f.description.as_str()).collect::<Vec<_>>(), ["a", "c"]);
        assert_eq!(remove(&mut list, Some(1)), Some(0));
        assert_eq!(remove(&mut list, Some(0)), None);
        assert!(list.is_empty());
        assert_eq!(remove(&mut list, None), None);
    }

    #[test]
    fn the_variable_menu_has_every_filename_variable() {
        let groups = filename_token_groups();
        assert_eq!(groups.iter().map(|(_, t)| t.len()).sum::<usize>(), 37);
        assert_eq!(groups.last().map(|(c, t)| (c.is_none(), t.as_slice())), Some((true, ["%n"].as_slice())));
    }

    #[test]
    fn the_supported_variables_line_lists_the_upload_variables() {
        let text = supported_variables_text();
        assert!(text.contains("$result, $url, $shorturl"), "{text}");
        assert!(text.contains("%y, %mo, %d"), "{text}");
        assert!(!text.contains("{0}") && !text.contains("{1}"), "{text}");
    }

    fn task(name: &str) -> TaskItem {
        TaskItem {
            id: 1,
            file_name: name.into(),
            file_path: Some(std::path::PathBuf::from("dir").join(name)),
            url: None,
            status: sharex_core::TaskStatus::Completed,
            error: None,
            image: None,
            thumbnail_file: None,
            started: chrono::Local::now(),
            data_kind: sharex_uploaders::DataKind::Image,
            host: String::new(),
            thumbnail_url: None,
            deletion_url: None,
            shortened_url: None,
            progress: None,
            upload_cancel: None,
            upload_result: None,
        }
    }

    fn result(url: &str) -> UploadResult {
        UploadResult { url: url.into(), ..Default::default() }
    }

    #[test]
    fn copy_text_parses_each_task_with_a_url_and_joins_them_with_crlf() {
        let (a, b, c) = (task("a.png"), task("b.png"), task("c.png"));
        let (ra, rb, rc) = (result("https://x/a"), result(""), result("https://x/c"));
        let text = copy_text("[$filename]($url) $uploadtime", [(&a, &ra, 5), (&b, &rb, 6), (&c, &rc, 7)]);
        assert_eq!(text.as_deref(), Some("[a.png](https://x/a) 5\r\n[c.png](https://x/c) 7"));
    }

    #[test]
    fn copy_text_copies_nothing_without_a_format_or_a_url() {
        let a = task("a.png");
        let (with_url, without) = (result("https://x/a"), result(""));
        assert_eq!(copy_text("", [(&a, &with_url, 0)]), None);
        assert_eq!(copy_text("$url", [(&a, &without, 0)]), None);
        assert_eq!(copy_text("$url", std::iter::empty()), None);
    }
}
