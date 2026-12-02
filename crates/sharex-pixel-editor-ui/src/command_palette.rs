//! `CommandPalette`: a search box over every command, tool and recent file, so anything can be run by typing part of
//! its name. The entries and their ranking are plain data ([`entries`], [`filter`]); the box is drawn over the window.

use sharex_ui::border::ScaledBorder;
use std::path::PathBuf;

use gpui::component::input::{Input, InputEvent, InputState};
use gpui::{
    AnyElement, AppContext, Context, Entity, Focusable, FontWeight, InteractiveElement, IntoElement, MouseButton, ParentElement, ScrollHandle, StatefulInteractiveElement,
    Styled, Subscription, Window, div, prelude::FluentBuilder, px,
};
use sharex_l10n::{pixel_editor as s, tr};
use sharex_photo_editor_ui::settings::PanelGroupLayout;
use sharex_pixel_editor::editor::Editor;
use sharex_pixel_editor::settings::EditorSettings;
use sharex_pixel_editor::tools::{ToolId, ToolManager};
use sharex_theme::photo_editor::colors as c;
use sharex_theme::pixel_editor::{colors as pc, metrics as pm};
use sharex_ui::hsla;
use sharex_ui::scroll_bar::ScrollBarExt as _;

use crate::commands::{self, Host, MENU_HEADERS, MenuNode};
use crate::window::PixelEditorWindow;

/// At most this many results, and remembered recent entries (`MaxResults`, `MaxRecent`).
const MAX_RESULTS: usize = 80;
const MAX_RECENT: usize = 8;

/// What an entry runs.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Run {
    Command(&'static str),
    Tool(ToolId),
    File(PathBuf),
    /// A dock panel, shown or closed (`TogglePanel`).
    Panel(&'static str),
}

/// An entry (`Entry`): its key in the recent list, title, the menu path it lives under, its gesture, what it runs,
/// and the normalized texts it is searched by.
#[derive(Clone, Debug)]
pub(crate) struct Entry {
    pub key: String,
    pub title: String,
    pub path: String,
    pub gesture: Option<String>,
    pub run: Run,
    title_text: String,
    search_text: String,
}

impl Entry {
    fn new(key: String, title: String, path: String, gesture: Option<String>, run: Run) -> Self {
        let title_text = normalize(&title);
        let search_text = normalize(&format!("{path} {title}"));
        Self { key, title, path, gesture, run, title_text, search_text }
    }

    /// `IsEnabled`.
    pub fn enabled(&self, editor: &Editor, host: Host) -> bool {
        match &self.run {
            Run::Command(id) => commands::can_execute(id, editor, host),
            Run::Tool(_) | Run::File(_) | Run::Panel(_) => true,
        }
    }

    /// `IsChecked`.
    pub fn checked(&self, editor: &Editor, tools: &ToolManager, panels: &[PanelGroupLayout]) -> Option<bool> {
        match &self.run {
            Run::Command(id) => commands::is_checked(id, editor),
            Run::Tool(id) => Some(tools.active_id() == *id),
            Run::Panel(id) => Some(sharex_photo_editor_ui::dock::is_visible(panels, id)),
            Run::File(_) => None,
        }
    }
}

/// `CleanHeader`: a menu header without its access key marker.
fn clean_header(header: &str) -> String {
    header.replace('_', "")
}

/// `Normalize`: without ellipses or access key markers, in lower case.
fn normalize(text: &str) -> String {
    text.replace("...", "").replace(['\u{2026}', '_'], "").chars().map(invariant_lower).collect()
}

/// `char.ToLowerInvariant`: one character for one, so a character whose lower case is longer (Turkish `\u{130}`)
/// stays as it is.
fn invariant_lower(ch: char) -> char {
    let mut lower = ch.to_lowercase();
    match (lower.next(), lower.next()) {
        (Some(l), None) => l,
        _ => ch,
    }
}

/// `BuildEntries`: the commands in menu order with their menu paths, then the commands no menu has, the tools, the
/// dock's panels, and the recent files that exist (the first 12).
pub(crate) fn entries(settings: &EditorSettings, tools: &ToolManager) -> Vec<Entry> {
    let mut out = Vec::new();
    let mut listed = std::collections::HashSet::new();
    fn add(nodes: &[MenuNode], path: &str, settings: &EditorSettings, out: &mut Vec<Entry>, listed: &mut std::collections::HashSet<&'static str>) {
        for node in nodes {
            match node {
                MenuNode::Command(id) => {
                    if let Some(command) = commands::get(id)
                        && listed.insert(command.id)
                    {
                        out.push(command_entry(command, path, settings));
                    }
                }
                MenuNode::Submenu(header, children) => {
                    let header = clean_header(tr(*header));
                    let child_path = if path.is_empty() { header } else { format!("{path} \u{203A} {header}") };
                    add(children, &child_path, settings, out, listed);
                }
                MenuNode::Separator | MenuNode::Dynamic(..) => {}
            }
        }
    }
    for (header, nodes) in MENU_HEADERS.iter().zip(commands::main_menu()) {
        add(&nodes, &clean_header(tr(*header)), settings, &mut out, &mut listed);
    }
    for command in commands::all() {
        if listed.insert(command.id) {
            out.push(command_entry(command, "", settings));
        }
    }
    for tool in tools.all() {
        out.push(Entry::new(format!("tool:{}", tool.name()), tr(tool.title()).to_owned(), tr(s::CommandPalette_Tool).to_owned(), Some(tool.shortcut().to_string()), Run::Tool(tool)));
    }
    let panels = format!("{} \u{203A} {}", clean_header(tr(s::Menu_View)), clean_header(tr(s::Menu_Panels)));
    for (id, _) in crate::panels::PANELS {
        out.push(Entry::new(format!("panel:{id}"), crate::panels::title(id).to_owned(), panels.clone(), None, Run::Panel(id)));
    }
    let recent = format!("{} \u{203A} {}", clean_header(tr(s::Menu_File)), clean_header(tr(s::Menu_OpenRecent)));
    for path in settings.recent_files.iter().filter(|p| std::path::Path::new(p).is_file()).take(12) {
        let name = std::path::Path::new(path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        out.push(Entry::new(format!("file:{path}"), name, recent.clone(), None, Run::File(PathBuf::from(path))));
    }
    out
}

fn command_entry(command: &commands::CommandDef, path: &str, settings: &EditorSettings) -> Entry {
    Entry::new(command.id.to_owned(), command.text().to_owned(), path.to_owned(), commands::gesture_of(command.id, settings), Run::Command(command.id))
}

/// `Score`: a title starting with the query beats words starting each typed word, which beats plain containment and
/// finally the letters in order; a recently run entry is lifted, a disabled one lowered.
fn score(entry: &Entry, query: &str, words: &[&str], recent: &[String], enabled: bool) -> i32 {
    let mut score = 0;
    if entry.title_text.starts_with(query) {
        score += 1000;
    } else if entry.title_text.contains(query) {
        score += 400;
    }
    for word in words {
        let Some(at) = entry.search_text.find(word) else {
            score = 0;
            break;
        };
        let word_start = entry.search_text[..at].chars().next_back().is_none_or(|c| !c.is_alphanumeric());
        let in_title = entry.title_text.contains(word);
        score += if word_start { 60 } else { 20 } + if in_title { 40 } else { 0 };
    }
    if score == 0 && is_subsequence(&query.replace(' ', ""), &entry.title_text) {
        score = 5;
    }
    if score > 0 && recent.contains(&entry.key) {
        score += 30;
    }
    if score > 0 && !enabled {
        score -= 4;
    }
    score
}

/// Whether the query's letters appear in the text in order.
fn is_subsequence(query: &str, text: &str) -> bool {
    let q: Vec<char> = query.chars().collect();
    let mut i = 0;
    for ch in text.chars() {
        if i < q.len() && ch == q[i] {
            i += 1;
        }
    }
    !q.is_empty() && i == q.len()
}

/// `Filter`: with no query, the recently run entries first and then all in menu order; else the matches by score,
/// ties in entry order. Indices into `entries`, at most [`MAX_RESULTS`].
pub(crate) fn filter(entries: &[Entry], query: &str, recent: &[String], enabled: impl Fn(&Entry) -> bool) -> Vec<usize> {
    let query = normalize(query);
    let query = query.trim();
    if query.is_empty() {
        let mut out: Vec<usize> = recent.iter().filter_map(|key| entries.iter().position(|e| &e.key == key)).collect();
        out.extend((0..entries.len()).filter(|&i| !recent.contains(&entries[i].key)));
        out.truncate(MAX_RESULTS);
        return out;
    }
    let words: Vec<&str> = query.split(' ').filter(|w| !w.is_empty()).collect();
    let mut scored: Vec<(usize, i32)> = entries.iter().enumerate().map(|(i, e)| (i, score(e, query, &words, recent, enabled(e)))).filter(|&(_, s)| s > 0).collect();
    scored.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    scored.into_iter().take(MAX_RESULTS).map(|(i, _)| i).collect()
}

/// `FormatGesture`: the first gesture as a menu shows it.
fn format_gesture(gesture: &str) -> String {
    let first = gesture.split(',').next().unwrap_or("").trim();
    sharex_photo_editor_ui::commands::parse(first).map(|g| sharex_photo_editor_ui::commands::display(&g)).unwrap_or_else(|| first.to_owned())
}

/// The open palette: the query box, the entries made when it opened, the results and the selected one.
pub(crate) struct Palette {
    query: Entity<InputState>,
    /// What had the keyboard when the palette opened (`_returnFocus`).
    return_focus: Option<gpui::FocusHandle>,
    entries: Vec<Entry>,
    results: Vec<usize>,
    selected: usize,
    scroll: ScrollHandle,
    _subscription: Subscription,
}

impl PixelEditorWindow {
    /// `Open`: the palette over the window with an empty query; when it is open already its query is selected.
    pub(crate) fn open_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(palette) = &self.palette {
            let query = palette.query.clone();
            query.update(cx, |q, cx| {
                q.select_all(window, cx);
                q.focus(window, cx);
            });
            return;
        }
        let query = cx.new(|cx| InputState::new(window, cx));
        let subscription = cx.subscribe_in(&query, window, |v, _, e: &InputEvent, _, cx| {
            if matches!(e, InputEvent::Change) {
                v.filter_palette(cx);
            }
        });
        let entries = entries(&self.editor.settings, &self.tools);
        // What had the keyboard: a menu holding it borrowed it from something, which is what gets it back.
        let return_focus = if sharex_ui::flyout::has_focus(window) { sharex_ui::flyout::focus_to_give_back(window, cx) } else { window.focused(cx) };
        // Open menus and popups close; their dismiss layers would sit over the palette.
        self.close_menu(cx);
        self.close_brush_menu();
        self.close_toolbar_flyout();
        self.options_bar.preset_menu = None;
        self.options_bar.open_combo = None;
        // The panels' context menus too: a shortcut opens the palette from one (#872).
        self.layers_panel.menu = None;
        self.palette_panel.menu = None;
        self.timeline.menu = None;
        self.dock.menu = None;
        self.palette = Some(Palette { query: query.clone(), return_focus, entries, results: Vec::new(), selected: 0, scroll: ScrollHandle::new(), _subscription: subscription });
        self.filter_palette(cx);
        query.update(cx, |q, cx| q.focus(window, cx));
        cx.notify();
    }

    /// `Close`: the palette goes and the window has the keyboard again.
    pub(crate) fn close_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(palette) = self.palette.take() {
            // What had the keyboard gets it back, else the window.
            let back = palette.return_focus.unwrap_or_else(|| self.focus.clone());
            window.focus(&back, cx);
            cx.notify();
        }
    }

    pub(crate) fn palette_has_keyboard(&self, window: &Window, cx: &gpui::App) -> bool {
        self.palette.as_ref().is_some_and(|p| p.query.read(cx).focus_handle(cx).is_focused(window))
    }

    fn filter_palette(&mut self, cx: &mut Context<Self>) {
        let host = self.command_host();
        let Some(palette) = self.palette.as_mut() else { return };
        let query = palette.query.read(cx).value().to_string();
        let editor = &self.editor;
        palette.results = filter(&palette.entries, &query, &editor.settings.recent_commands, |e| e.enabled(editor, host));
        palette.selected = 0;
        palette.scroll.scroll_to_item(0);
        cx.notify();
    }

    /// `Move`: the selection steps through the results, staying inside them.
    fn move_palette(&mut self, delta: i32, cx: &mut Context<Self>) {
        let Some(palette) = self.palette.as_mut() else { return };
        if palette.results.is_empty() {
            return;
        }
        palette.selected = (palette.selected as i32 + delta).clamp(0, palette.results.len() as i32 - 1) as usize;
        palette.scroll.scroll_to_item(palette.selected);
        cx.notify();
    }

    /// `Run`: the selected entry, when it can run, goes first in the recent list, the palette closes, and it runs
    /// after that.
    fn run_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let host = self.command_host();
        let Some(palette) = self.palette.as_ref() else { return };
        let Some(entry) = palette.results.get(palette.selected).map(|&i| palette.entries[i].clone()) else { return };
        if !entry.enabled(&self.editor, host) {
            return;
        }
        let recent = &mut self.editor.settings.recent_commands;
        recent.retain(|k| k != &entry.key);
        recent.insert(0, entry.key.clone());
        recent.truncate(MAX_RECENT);
        self.close_palette(window, cx);
        let Some(handle) = window.window_handle().downcast::<PixelEditorWindow>() else { return };
        cx.defer(move |cx| {
            let _ = handle.update(cx, |v, window, cx| match &entry.run {
                Run::Command(id) => v.execute(id, window, cx),
                Run::Tool(tool) => {
                    v.tools.select(&mut v.editor, *tool);
                    v.after_tool(cx);
                }
                Run::File(path) => v.open_file(path, window, cx),
                Run::Panel(id) => v.toggle_panel(id, cx),
            });
        });
    }

    /// `OnQueryKeyDown`: the keys that work the palette, before the query box sees them. Only while the query has the
    /// keyboard, as the C# handler is the query box's: the list's scroll bar menu takes its own keys.
    fn palette_key(&mut self, e: &gpui::KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.palette_has_keyboard(window, cx) {
            return;
        }
        let shift = e.keystroke.modifiers.shift;
        match e.keystroke.key.as_str() {
            "escape" => self.close_palette(window, cx),
            "enter" => self.run_palette(window, cx),
            "down" => self.move_palette(1, cx),
            "up" => self.move_palette(-1, cx),
            "pagedown" => self.move_palette(10, cx),
            "pageup" => self.move_palette(-10, cx),
            "tab" => self.move_palette(if shift { -1 } else { 1 }, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    /// The palette over the window: the dimmed backdrop (a press on it closes the palette) and the box 64 from the top,
    /// 580 wide, with the query, "No results" or the list of rows.
    pub(crate) fn palette_layer(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let host = self.command_host();
        let palette = self.palette.as_ref()?;
        let rows: Vec<AnyElement> = palette
            .results
            .iter()
            .enumerate()
            .map(|(row, &i)| {
                let entry = &palette.entries[i];
                let enabled = entry.enabled(&self.editor, host);
                let checked = entry.checked(&self.editor, &self.tools, &self.dock.layout) == Some(true);
                let selected = row == palette.selected;
                div()
                    .id(("px-palette-row", row))
                    .px(px(6.0))
                    .py(px(5.0))
                    .rounded(px(4.0))
                    .flex()
                    .items_center()
                    .cursor_pointer()
                    .when(!enabled, |d| d.opacity(0.6))
                    .when(selected, |d| d.bg(hsla(pc::PALETTE_SELECTED)))
                    .when(!selected, |d| d.hover(|s| s.bg(hsla(c::HOVER))))
                    .on_mouse_down(MouseButton::Left, cx.listener(move |v, _, window, cx| {
                        cx.stop_propagation();
                        if let Some(p) = v.palette.as_mut() {
                            p.selected = row;
                        }
                        v.run_palette(window, cx);
                    }))
                    .child(div().flex_none().w(px(16.0)).text_size(px(12.0)).text_color(hsla(c::TEXT)).when(!checked, |d| d.opacity(0.0)).child("\u{2713}"))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .when(!entry.path.is_empty(), |d| d.child(div().flex_none().text_color(hsla(pc::DIM_BRUSH)).child(format!("{} \u{203A} ", entry.path))))
                            .child(
                                div()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .text_color(if enabled { gpui::white() } else { hsla(pc::DIM_BRUSH) })
                                    .child(entry.title.replace("...", "")),
                            ),
                    )
                    .children(entry.gesture.as_deref().map(|g| {
                        div()
                            .flex_none()
                            .ml(px(8.0))
                            .px(px(6.0))
                            .py(px(1.0))
                            .rounded(px(3.0))
                            .bg(hsla(c::DEEP))
                            .text_size(px(11.0))
                            .text_color(hsla(pc::DIM_BRUSH))
                            .child(format_gesture(g))
                    }))
                    .into_any_element()
            })
            .collect();
        let empty = rows.is_empty();
        let query = palette.query.clone();
        let scroll = palette.scroll.clone();
        let close = cx.listener(|v, _, window, cx| v.close_palette(window, cx));
        let box_ = div()
            .id("px-palette")
            .w(px(pm::PALETTE_WIDTH))
            .mt(px(pm::PALETTE_TOP))
            .p(px(6.0))
            .rounded(px(6.0))
            .scaled_border(1.0)
            .border_color(hsla(c::DIVIDER))
            .bg(hsla(c::CHROME))
            .shadow(vec![gpui::BoxShadow { color: hsla(pc::PALETTE_SHADOW), offset: gpui::point(px(0.0), px(10.0)), blur_radius: px(28.0), spread_radius: px(0.0), inset: false }])
            .flex()
            .flex_col()
            .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
            .capture_key_down(cx.listener(Self::palette_key))
            // Tab and Shift+Tab move the selection too, while the query has the keyboard ([`Self::palette_key`]).
            .capture_action(cx.listener(|v, _: &sharex_ui::focus::FocusNextControl, window, cx| {
                if v.palette_has_keyboard(window, cx) {
                    v.move_palette(1, cx);
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|v, _: &sharex_ui::focus::FocusPreviousControl, window, cx| {
                if v.palette_has_keyboard(window, cx) {
                    v.move_palette(-1, cx);
                    cx.stop_propagation();
                }
            }))
            .child(
                // The editor theme's `TextBox` (FontSize 14, Padding 8,6, MinHeight 32), its outline the accent while
                // it has the keyboard. Its placeholder is the theme's 12px one, where the text starts (#1135).
                sharex_photo_editor_ui::controls::field(&query.read(cx).focus_handle(cx), window, cx)
                    .relative()
                    .min_h(px(32.0))
                    .px(px(3.0))
                    .child(sharex_ui::text_menu::input(
                        sharex_ui::a11y::text_input(Input::new(&query).appearance(false).text_size(px(14.0)).px(px(5.0)).h(px(30.0)), tr(s::CommandPalette_Placeholder)),
                        &query,
                    ))
                    .children(sharex_photo_editor_ui::controls::watermark(&query, tr(s::CommandPalette_Placeholder), 8.0, cx)),
            )
            .when(empty, |d| d.child(div().mx(px(8.0)).my(px(10.0)).text_color(hsla(c::TEXT_DIM)).child(tr(s::CommandPalette_NoResults))))
            .when(!empty, |d| {
                d.child(div().id("px-palette-list").mt(px(6.0)).max_h(px(pm::PALETTE_LIST_MAX_HEIGHT)).overflow_y_scroll().track_scroll(&scroll).flex().flex_col().children(rows).vertical_scroll_bar(&scroll, cx))
            });
        Some(
            div()
                .id("px-palette-backdrop")
                .absolute()
                .inset_0()
                .bg(hsla(pc::PALETTE_BACKDROP))
                .flex()
                .justify_center()
                .items_start()
                .font_weight(FontWeight::NORMAL)
                .occlude()
                // A press of any button on the backdrop closes the palette.
                .on_any_mouse_down(move |e, window, cx| {
                    cx.stop_propagation();
                    close(e, window, cx);
                })
                .child(box_),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(title: &str, path: &str) -> Entry {
        Entry::new(title.to_owned(), title.to_owned(), path.to_owned(), None, Run::Command("file.new"))
    }

    #[test]
    fn titles_starting_with_the_query_rank_first() {
        let list = vec![entry("Flip Horizontal", "Edit"), entry("Fill", "Edit"), entry("Show Grid", "View"), entry("Fit on Screen", "View")];
        let order = filter(&list, "fi", &[], |_| true);
        // "Fill", "Fit on Screen" and "Flip Horizontal" start with "f"... only "fi": Fill and Fit (1000 + 60 + 40), Flip
        // only by its letters in order.
        assert_eq!(order[..2], [1, 3]);
        assert_eq!(filter(&list, "grid", &[], |_| true), [2]);
        // Words match anywhere in the path and title; all must match.
        assert_eq!(filter(&list, "view grid", &[], |_| true), [2]);
        assert!(filter(&list, "view fill", &[], |_| true).is_empty());
    }

    #[test]
    fn letters_in_order_match_last_and_recent_entries_rise() {
        // A Turkish capital dotted I stays as it is, as in C#: "i" doesn't find it.
        assert_eq!(normalize("\u{130}lk"), "\u{130}lk");
        assert!(filter(&[entry("\u{130}lk Kare", "")], "ik", &[], |_| true).is_empty());
        let list = vec![entry("Flip Horizontal", "Edit"), entry("Flatten", "Layer")];
        // "fh" is in neither as a word: letters in order give 5.
        assert_eq!(filter(&list, "fh", &[], |_| true), [0]);
        let recent = vec!["Flatten".to_owned()];
        assert_eq!(filter(&list, "f", &recent, |_| true), [1, 0]);
        // No query: the recent ones first, then the rest in order.
        assert_eq!(filter(&list, "", &recent, |_| true), [1, 0]);
        // A disabled entry loses a little.
        assert_eq!(filter(&list, "fl", &[], |e| e.title != "Flip Horizontal"), [1, 0]);
    }

    #[test]
    fn entries_cover_the_menus_the_other_commands_and_the_tools() {
        let tools = ToolManager::new();
        let list = entries(&EditorSettings::default(), &tools);
        let first = &list[0];
        assert_eq!((first.key.as_str(), first.path.as_str()), ("file.new", "File"));
        let shift = list.iter().find(|e| e.key == "edit.shiftLeft").unwrap();
        assert_eq!(shift.path, format!("Edit \u{203A} {}", clean_header(tr(s::Menu_Shift))));
        // Every command once.
        assert_eq!(list.iter().filter(|e| matches!(e.run, Run::Command(_))).count(), commands::all().len());
        assert!(list.iter().any(|e| e.run == Run::Tool(ToolId::Pencil) && e.path == tr(s::CommandPalette_Tool)));
        // The panels after the tools, under View › Panels, in the window's order.
        let panels: Vec<&Entry> = list.iter().filter(|e| matches!(e.run, Run::Panel(_))).collect();
        assert_eq!(panels.iter().map(|e| e.key.as_str()).collect::<Vec<_>>(), ["panel:color", "panel:palette", "panel:layers", "panel:preview", "panel:history", "panel:tiles"]);
        assert_eq!(panels[0].path, "View \u{203A} Panels");
        assert_eq!(panels[0].checked(&Editor::new(EditorSettings::default()), &tools, &crate::panels::default_layout()), Some(true));
        assert_eq!(format_gesture("Ctrl+Y,Ctrl+Shift+Z"), "Ctrl+Y");
    }
}
