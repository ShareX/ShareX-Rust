//! The Shortcuts dialog (`ShortcutsDialog`): every tool and command with its shortcut; the commands' can be changed,
//! and Reset puts them all back. OK keeps those that differ from the standard ones and parse.

use sharex_ui::border::ScaledBorder;
use std::cell::RefCell;
use std::rc::Rc;

use gpui::component::input::InputState;
use gpui::prelude::FluentBuilder;
use gpui::{AnyElement, App, AppContext, Context, Entity, Focusable, FontWeight, InteractiveElement, IntoElement, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Window, div, px};
use sharex_l10n::{pixel_editor as s, tr};
use sharex_photo_editor_ui::dialogs::{self, ExtraButton};
use sharex_pixel_editor::settings::EditorSettings;
use sharex_pixel_editor::tools::ToolManager;
use sharex_theme::photo_editor::colors as c;
use sharex_ui::hsla;

use crate::commands;
use crate::window::PixelEditorWindow;
use sharex_ui::text_undo::SetText as _;

/// The command rows' boxes, by command id.
type Boxes = Rc<RefCell<Vec<(&'static str, Entity<InputState>)>>>;

enum Row {
    Header(String),
    Fixed(String, String),
    Command(String, Entity<InputState>),
}

/// The dialog's body: the note over the list (`DockPanel` 520 high), which scrolls.
struct ShortcutsView {
    rows: Vec<Row>,
    scroll: gpui::ScrollHandle,
    _focus: Vec<gpui::Subscription>,
}

/// The commands in the dialog's order: by the id's group, then by the text (`OrderBy(Id.Split('.')[0]).ThenBy(Text)`).
pub(crate) fn ordered_commands() -> Vec<&'static commands::CommandDef> {
    let mut list: Vec<&'static commands::CommandDef> = commands::all().iter().collect();
    list.sort_by(|a, b| {
        let group = |c: &commands::CommandDef| c.id.split('.').next().unwrap_or_default().to_lowercase();
        group(a).cmp(&group(b)).then_with(|| a.text().to_lowercase().cmp(&b.text().to_lowercase()))
    });
    list
}

/// Avalonia's `Key` names a shortcut can end in (`KeyGesture.Parse` takes a `Key`, case aside), besides the letters,
/// `D0` to `D9`, `NumPad0` to `NumPad9` and `F1` to `F24`.
const KEY_NAMES: [&str; 46] = [
    "Back", "Tab", "Enter", "Return", "Pause", "CapsLock", "Escape", "Space", "PageUp", "Prior", "PageDown", "Next", "End", "Home", "Left", "Up",
    "Right", "Down", "Insert", "Delete", "Multiply", "Add", "Separator", "Subtract", "Decimal", "Divide", "OemSemicolon", "Oem1", "OemPlus",
    "OemComma", "OemMinus", "OemPeriod", "OemQuestion", "Oem2", "OemTilde", "Oem3", "OemOpenBrackets", "Oem4", "OemPipe", "Oem5",
    "OemCloseBrackets", "Oem6", "OemQuotes", "Oem7", "OemBackslash", "Oem102",
];

/// Whether `key` is a `Key` name.
fn is_key_name(key: &str) -> bool {
    let k = key.to_ascii_lowercase();
    let numbered = |prefix: &str, max: u32| k.strip_prefix(prefix).and_then(|n| n.parse::<u32>().ok()).is_some_and(|n| n <= max && !k[prefix.len()..].starts_with('0') || k == format!("{prefix}0"));
    (k.len() == 1 && k.chars().all(|c| c.is_ascii_lowercase()))
        || numbered("d", 9)
        || numbered("numpad", 9)
        || k.strip_prefix('f').and_then(|n| n.parse::<u32>().ok()).is_some_and(|n| (1..=24).contains(&n))
        || KEY_NAMES.iter().any(|name| name.eq_ignore_ascii_case(key))
}

/// One gesture as the shortcut stores it: `+` as the key is `OemPlus` (`Ctrl++`), and the key must be a `Key` name;
/// `None` for text `KeyGesture.Parse` wouldn't take.
fn gesture(part: &str) -> Option<String> {
    let part = part.trim();
    let part = match part.strip_suffix("++") {
        Some(head) => format!("{head}+OemPlus"),
        None if part == "+" => "OemPlus".to_owned(),
        None => part.to_owned(),
    };
    let g = sharex_photo_editor_ui::commands::parse(&part)?;
    is_key_name(&g.key).then_some(part)
}

/// OK's rule for one command: `None` when the text is the standard shortcut (the custom one goes), `Some(text)` when it
/// is blank or every part is a gesture (as stored), and nothing changes otherwise.
pub(crate) fn shortcut_for(text: &str, standard: &str) -> Option<Option<String>> {
    let text = text.trim();
    if text == standard {
        return Some(None);
    }
    if text.is_empty() {
        return Some(Some(String::new()));
    }
    let parts: Option<Vec<String>> = text.split(',').map(gesture).collect();
    let stored = parts?.join(", ");
    if stored == standard {
        return Some(None);
    }
    Some(Some(stored))
}

/// Applies the dialog's boxes to the settings.
fn apply(settings: &mut EditorSettings, values: &[(&'static str, String)]) {
    for (id, text) in values {
        let standard = commands::get(id).and_then(|c| c.gesture).unwrap_or("");
        match shortcut_for(text, standard) {
            Some(None) => settings.shortcuts.retain(|(c, _)| c != id),
            Some(Some(text)) => match settings.shortcuts.iter_mut().find(|(c, _)| c == id) {
                Some(entry) => entry.1 = Some(text),
                None => settings.shortcuts.push((id.to_string(), Some(text))),
            },
            None => {}
        }
    }
}

impl ShortcutsView {
    fn new(settings: &EditorSettings, tools: &ToolManager, boxes: Boxes, window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let mut rows = vec![Row::Header(tr(s::Shortcuts_Tools).to_owned())];
            for tool in tools.all() {
                rows.push(Row::Fixed(tr(tool.title()).to_owned(), tool.shortcut().to_string()));
            }
            for (text, keys) in [
                (s::Shortcuts_Pan, format!("Space, {}", tr(s::Shortcuts_MiddleButton))),
                (s::Shortcuts_Zoom, tr(s::Shortcuts_Wheel).to_owned()),
                (s::Shortcuts_PickColor, "Alt".to_owned()),
                (s::Shortcuts_StraightLine, "Shift".to_owned()),
                (s::Shortcuts_BackgroundColor, tr(s::Shortcuts_RightButton).to_owned()),
                (s::Shortcuts_HidePanels, "Tab".to_owned()),
            ] {
                rows.push(Row::Fixed(tr(text).to_owned(), keys));
            }
            rows.push(Row::Header(tr(s::Shortcuts_Commands).to_owned()));
            let mut focus = Vec::new();
            for command in ordered_commands() {
                let text = commands::gesture_of(command.id, settings).unwrap_or_default();
                let input = cx.new(|cx| InputState::new(window, cx).default_value(text));
                boxes.borrow_mut().push((command.id, input.clone()));
                // A box that takes the keyboard (Tab) comes into view, as Avalonia's `ScrollViewer` brings it.
                let index = rows.len();
                focus.push(cx.subscribe_in(&input, window, move |v: &mut ShortcutsView, _, e: &gpui::component::input::InputEvent, _, cx| {
                    if let gpui::component::input::InputEvent::Focus = e {
                        v.scroll.scroll_to_item(index);
                        cx.notify();
                    }
                }));
                rows.push(Row::Command(command.text().replace("...", "").replace('_', ""), input));
            }
            ShortcutsView { rows, scroll: gpui::ScrollHandle::new(), _focus: focus }
        })
    }
}

impl Render for ShortcutsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        sharex_ui::border::set_scale(window);
        let accent = sharex_theme::photo_editor::palette(&sharex_ui::Theme::get(cx).palette).accent_border;
        // Avalonia rounds a `TextBlock`'s line and each part of a `TextBox` to whole device pixels, and the `StackPanel`
        // adds its 2px spacing unrounded before it rounds each row's origin: at 125% the lines are 20 device pixels and
        // 22 or 23 apart, where GPUI rounded the line (19.95) and the gap (2.5) each and left them 22 apart.
        let lh = sharex_ui::Theme::get(cx).line_height;
        let text_line = sharex_ui::size_to_content::text_block_line(12.0, lh);
        let scale = window.scale_factor();
        let box_height = sharex_photo_editor_ui::controls::text_box_height(0.0, 12.0, lh, scale);
        let margin = |v: f32| px(sharex_ui::layout_round::round(v, scale));
        let rows: Vec<(f32, AnyElement)> = self
            .rows
            .iter()
            .map(|row| match row {
                // `TextBlock.header`: SemiBold, #EDEDED, margin 0,8,0,2 (as padding, so the row is its whole slot).
                Row::Header(text) => (
                    sharex_ui::layout_round::round(8.0, scale) + text_line + sharex_ui::layout_round::round(2.0, scale),
                    div()
                    .pt(margin(8.0))
                    .pb(margin(2.0))
                    .line_height(px(text_line))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(hsla(c::HEADER_TEXT))
                    .child(text.clone())
                    .into_any_element(),
                ),
                Row::Fixed(text, keys) => (text_line, line(text, div().text_color(hsla(c::TEXT_DIM)).child(keys.clone()).into_any_element(), text_line)),
                Row::Command(text, input) => {
                    let focused = input.read(cx).focus_handle(cx).is_focused(window);
                    let field = div()
                        .w_full()
                        .h(px(box_height))
                        .rounded(px(2.0))
                        .bg(hsla(c::FIELD))
                        .text_color(hsla(c::TEXT))
                        .flex()
                        .items_center()
                        .map(|d| if focused { d.scaled_border(2.0).border_color(hsla(accent)).px(px(4.0)) } else { d.scaled_border(1.0).border_color(hsla(c::FIELD_BORDER)).px(px(5.0)) })
                        .child(sharex_ui::text_menu::input(
                            gpui::component::Sizable::with_size(sharex_ui::fields::input(input), gpui::component::Size::XSmall).h(px(16.0)),
                            input,
                        ));
                    (text_line.max(box_height), line(text, field.into_any_element(), text_line))
                }
            })
            .collect();
        let sizes: Vec<f32> = rows.iter().map(|(size, _)| *size).collect();
        let (gaps, _) = sharex_ui::layout_round::stack(&sizes, 2.0, scale);
        let rows = rows.into_iter().enumerate().map(|(i, (_, row))| div().when(i > 0, |d| d.mt(px(gaps[i - 1]))).child(row));
        let list = div().id("px-shortcuts-list").flex_1().min_h_0().overflow_y_scroll().track_scroll(&self.scroll).pr(px(8.0)).flex().flex_col().children(rows);
        let list = sharex_ui::scroll_bar::ScrollBarExt::vertical_scroll_bar(div().relative().flex_1().min_h_0().flex().child(list), &self.scroll, cx);
        div()
            .h(px(520.0))
            .flex()
            .flex_col()
            .child(div().mb(px(8.0)).text_color(hsla(c::TEXT_DIM)).child(sharex_ui::line_text::wrapping(SharedString::from(tr(s::Shortcuts_Note)))))
            .child(list)
    }
}

/// A row: the text (trimmed with an ellipsis) and its value 150 wide on one line, clipped (a `TextBlock` without
/// wrapping), 8 apart (`ColumnDefinitions("*,150")`), the text's line `text_line` high.
fn line(text: &str, value: AnyElement, text_line: f32) -> AnyElement {
    div()
        .line_height(px(text_line))
        .flex()
        .items_center()
        .gap(px(8.0))
        .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().child(text.to_owned()))
        .child(div().flex_none().w(px(150.0)).whitespace_nowrap().overflow_hidden().child(value))
        .into_any_element()
}

impl PixelEditorWindow {
    /// `ShortcutsDialog.ShowAsync`.
    pub(crate) fn shortcuts_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let owner = window.window_handle();
        let view = cx.entity().downgrade();
        let boxes: Boxes = Rc::default();
        let settings = self.editor.settings.clone();
        let tools = ToolManager::new();
        let for_view = boxes.clone();
        let for_reset = boxes.clone();
        let reset = ExtraButton {
            // `Classes = { "secondary" }`.
            plain: false,
            text: tr(s::Shortcuts_Reset).to_owned(),
            on_click: Rc::new(move |window, cx| {
                for (id, input) in for_reset.borrow().iter() {
                    let standard = commands::get(id).and_then(|c| c.gesture).unwrap_or("").to_owned();
                    input.set_text(standard, window, cx);
                }
            }),
        };
        dialogs::show_with(
            owner,
            tr(s::Command_Shortcuts).replace("...", ""),
            move |window, cx| ShortcutsView::new(&settings, &tools, for_view, window, cx).into(),
            520.0,
            None,
            vec![reset],
            move |ok, cx| {
                if !ok {
                    return;
                }
                let values: Vec<(&'static str, String)> = boxes.borrow().iter().map(|(id, input)| (*id, input.read(cx).value().to_string())).collect();
                let _ = owner.update(cx, |_, _, cx| {
                    let _ = view.update(cx, |v, cx| {
                        apply(&mut v.editor.settings, &values);
                        v.save_settings();
                        cx.notify();
                    });
                });
            },
            cx,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ok_keeps_only_changed_shortcuts_that_parse() {
        assert_eq!(shortcut_for("Ctrl+N", "Ctrl+N"), Some(None));
        assert_eq!(shortcut_for(" Ctrl+Shift+N ", "Ctrl+N"), Some(Some("Ctrl+Shift+N".into())));
        assert_eq!(shortcut_for("", "Ctrl+N"), Some(Some(String::new())));
        assert_eq!(shortcut_for("Ctrl+Nonsense+", "Ctrl+N"), None);
        // Only `Key` names; `+` as the key is `OemPlus`.
        assert_eq!(shortcut_for("Ctrl+NoSuchKey", "Ctrl+N"), None);
        assert_eq!(shortcut_for("Ctrl++", "Ctrl+N"), Some(Some("Ctrl+OemPlus".into())));
        assert_eq!(shortcut_for("ctrl+shift+f12, Alt+D5", "Ctrl+N"), Some(Some("ctrl+shift+f12, Alt+D5".into())));
        assert_eq!(shortcut_for("F25", "Ctrl+N"), None);
        let mut s = EditorSettings::default();
        apply(&mut s, &[("file.new", "Ctrl+Alt+N".into())]);
        assert_eq!(commands::gesture_of("file.new", &s).as_deref(), Some("Ctrl+Alt+N"));
        apply(&mut s, &[("file.new", "Ctrl+N".into())]);
        assert!(s.shortcuts.is_empty());
    }

    #[test]
    fn commands_are_listed_by_group_then_text() {
        let list = ordered_commands();
        assert_eq!(list.len(), commands::all().len());
        let groups: Vec<String> = list.iter().map(|c| c.id.split('.').next().unwrap().to_lowercase()).collect();
        assert!(groups.windows(2).all(|w| w[0] <= w[1]));
    }
}
