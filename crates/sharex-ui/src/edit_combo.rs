//! The keyboard of Avalonia 12.1.6's editable `ComboBox` (`IsEditable`): a text box with a drop-down list, where
//! the text selects the item it equals, ignoring case (`ComboBox.TextChanged`), and a selected item puts its text in
//! the box.
//!
//! While the text box has the keyboard, it keeps every key it types or moves with, and the combo takes:
//! - F4 or Alt+Up/Down to open or close the list, Esc to close it, and Tab to close it as the focus moves on.
//! - Up and Down, closed, to select the previous or next item at once, stopping at the ends. Enter and Space type
//!   into the text box instead of opening the list, and the wheel selects nothing (the box, not the combo, has the
//!   focus), though it does nothing either while the list is open.
//!
//! Opening the list with an item selected, or selecting one while it is open, gives the keyboard to that item
//! (`TryFocusSelectedItem`): the list then has the keys of a plain combo's open list ([`crate::combo`]), and typing
//! selects by the first letters instead of editing. Closing the list in any way gives the text box the keyboard back
//! with all its text selected (`PopupClosed`, `OnGotFocus`).

use crate::combo::{self, key_action, typed_text, Action, ListKeys, Mods, TextSearch};
use gpui::component::input::InputState;
use gpui::{
    div, App, ElementId, Entity, FocusHandle, Focusable, InteractiveElement, IntoElement, KeyDownEvent, ParentElement, ScrollEvent,
    ScrollHandle, SharedString, Window,
};
use std::rc::Rc;
use std::time::Instant;

/// The item `text` selects: the first equal to it, ignoring case (`StringComparison.CurrentCultureIgnoreCase`).
pub fn matching_item(items: &[SharedString], text: &str) -> Option<usize> {
    let text = text.to_lowercase();
    items.iter().position(|item| item.to_lowercase() == text)
}

/// Up or Down in a single-line text box with text selected (`TextBox.MoveVertical`): the selection collapses to its
/// start (Up) or end (Down), and the key is the text box's if that moved the caret. Returns whether it did.
pub fn collapse_selection(input: &Entity<InputState>, up: bool, cx: &mut App) -> bool {
    input.update(cx, |s, cx| {
        let range = s.selected_range();
        if range.is_empty() {
            return false;
        }
        let to = if up { range.start } else { range.end };
        let moved = s.cursor() != to;
        s.set_selected_range(to..to, cx);
        moved
    })
}

/// What a key in the text box does to the combo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BoxKey {
    /// Open or close the list.
    Toggle,
    /// Close the list.
    Close,
    /// Select this item; its text goes into the box.
    Select(usize),
}

/// What `key` does while the text box has the keyboard (`ComboBox.OnKeyDown`, after the text box, which keeps the
/// keys it uses: single-line, it lets Up and Down through, and Shift+Up/Down select its text). `None` leaves the key
/// to the text box.
fn box_key(key: &str, mods: Mods, open: bool, selected: Option<usize>, count: usize) -> Option<BoxKey> {
    match key {
        "f4" if !mods.alt => return Some(BoxKey::Toggle),
        "up" | "down" if mods.alt => return Some(BoxKey::Toggle),
        "escape" if open => return Some(BoxKey::Close),
        _ => {}
    }
    // Open with nothing selected, Up and Down do nothing: the combo itself has no focus to move into the list.
    if open || mods.shift || !matches!(key, "up" | "down") {
        return None;
    }
    match key_action(key, mods, false, selected, None, count) {
        Some(Action::Select(i)) => Some(BoxKey::Select(i)),
        _ => None,
    }
}

/// The keyboard state of the open list, kept by [`state`].
#[derive(Clone, Debug, Default)]
struct Nav {
    highlight: Option<usize>,
    /// The keyboard moved the highlight, so Fluent's focus rectangle shows.
    ring: bool,
    was_open: bool,
    last_selected: Option<usize>,
    search: TextSearch,
}

/// What [`Nav::sync`] asks for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Sync {
    /// Give the list the keyboard and scroll to this item.
    focus_list: Option<usize>,
    /// The list closed.
    closed: bool,
}

impl Nav {
    /// Follows the call site's open state and selection: opening with an item selected, or selecting one while
    /// open, highlights it and gives it the keyboard without the focus rectangle.
    fn sync(&mut self, open: bool, selected: Option<usize>) -> Sync {
        let mut out = Sync::default();
        if open && (!self.was_open || selected != self.last_selected) {
            if let Some(i) = selected {
                self.highlight = Some(i);
                self.ring = false;
                out.focus_list = Some(i);
            } else if !self.was_open {
                self.highlight = None;
                self.ring = false;
            }
        } else if !open && self.was_open {
            self.highlight = None;
            self.ring = false;
            out.closed = true;
        }
        self.was_open = open;
        self.last_selected = selected;
        out
    }
}

/// The keyboard state of one editable combo.
pub struct EditComboState {
    list_focus: FocusHandle,
    scroll: ScrollHandle,
    nav: Nav,
}

impl EditComboState {
    /// The highlight to draw in the open list.
    pub fn list(&self) -> ListKeys {
        ListKeys { highlight: self.nav.highlight, ring: self.nav.ring, scroll: self.scroll.clone() }
    }
}

/// The keyboard state of the editable combo `id`, kept while it is drawn in consecutive frames.
pub fn state(id: impl Into<ElementId>, window: &mut Window, cx: &mut App) -> Entity<EditComboState> {
    window.use_keyed_state(id, cx, |_, cx| EditComboState { list_focus: cx.focus_handle(), scroll: ScrollHandle::new(), nav: Nav::default() })
}

/// What an editable combo's call site knows and does. `select` puts an item's text into the box (and does what a
/// text change does) without closing the list.
pub struct EditComboKeys {
    pub open: bool,
    pub items: Vec<SharedString>,
    pub input: Entity<InputState>,
    pub set_open: combo::OnOpen,
    pub select: combo::OnSelect,
}

impl EditComboKeys {
    fn selected(&self, cx: &App) -> Option<usize> {
        matching_item(&self.items, &self.input.read(cx).value())
    }
}

/// Gives the frame around the text box and its drop-down button the combo's keys, and the open list the keyboard
/// when it should have it. Call it before drawing the list with [`EditComboState::list`] and [`list`].
pub fn keyboard(frame: gpui::Stateful<gpui::Div>, state: &Entity<EditComboState>, keys: EditComboKeys, window: &mut Window, cx: &mut App) -> (gpui::Stateful<gpui::Div>, Rc<EditComboKeys>) {
    let selected = keys.selected(cx);
    let list_focus = state.read(cx).list_focus.clone();
    let input_focus = keys.input.read(cx).focus_handle(cx);
    let had_keyboard = list_focus.is_focused(window) || input_focus.is_focused(window) || window.focused(cx).is_none();
    let sync = state.update(cx, |s, _| s.nav.sync(keys.open, selected));
    if let Some(i) = sync.focus_list {
        state.read(cx).scroll.scroll_to_item(i);
        window.focus(&list_focus, cx);
    }
    if sync.closed && had_keyboard {
        keys.input.update(cx, |s, cx| {
            s.focus(window, cx);
            s.select_all(window, cx);
        });
    }
    // A `ComboBox` node whose value is the text, as Avalonia's editable `ComboBox` reports it.
    let frame = crate::a11y::combo_box(frame, Some(keys.input.read(cx).value()), keys.open);
    let keys = Rc::new(keys);
    let (on_key, on_wheel, on_next, on_prev) = (keys.clone(), keys.clone(), keys.clone(), keys.clone());
    let frame = frame
        // Tab is a binding of the window's, so it comes as an action, before the key handlers.
        .key_context(combo::CONTEXT)
        .on_action(move |_: &combo::FocusNextControl, window, cx| tab(false, false, &on_next, window, cx))
        .on_action(move |_: &combo::FocusPreviousControl, window, cx| tab(true, false, &on_prev, window, cx))
        .capture_key_down(move |e: &KeyDownEvent, window, cx| {
            let m = e.keystroke.modifiers;
            if m.platform {
                return;
            }
            let keys = &on_key;
            let key = e.keystroke.key.as_str();
            if matches!(key, "up" | "down") && !m.shift && collapse_selection(&keys.input, key == "up", cx) {
                return cx.stop_propagation();
            }
            match box_key(e.keystroke.key.as_str(), Mods { alt: m.alt, shift: m.shift }, keys.open, keys.selected(cx), keys.items.len()) {
                Some(BoxKey::Toggle) => (keys.set_open)(!keys.open, window, cx),
                Some(BoxKey::Close) => (keys.set_open)(false, window, cx),
                Some(BoxKey::Select(i)) => (keys.select)(i, window, cx),
                None => return,
            }
            cx.stop_propagation();
        })
        .on_scroll(move |_: &ScrollEvent, _, cx| {
            if on_wheel.open {
                cx.stop_propagation();
            }
        });
    (frame, keys)
}

/// The open list of an editable combo, holding the keyboard while it has it: the keys of a plain combo's open list,
/// and typing to select by the first letters. It is a node of its own for screen readers, so the highlighted item can
/// claim its focus.
pub fn list(state: &Entity<EditComboState>, keys: Rc<EditComboKeys>, list: gpui::AnyElement, cx: &App) -> impl IntoElement {
    let focus = state.read(cx).list_focus.clone();
    let (on_key, on_next, on_prev) = ((state.clone(), keys.clone()), keys.clone(), keys);
    combo::shrinkable(crate::a11y::focus_container(div().id("edit-combo-list")))
        .track_focus(&focus)
        .key_context(combo::CONTEXT)
        .child(list)
        .on_key_down(move |e: &KeyDownEvent, window, cx| {
            let (state, keys) = &on_key;
            let m = e.keystroke.modifiers;
            let highlight = state.read(cx).nav.highlight;
            let action = key_action(e.keystroke.key.as_str(), Mods { alt: m.alt, shift: m.shift }, true, keys.selected(cx), highlight, keys.items.len());
            match action {
                Some(Action::Highlight(i)) => state.update(cx, |s, cx| {
                    s.nav.highlight = Some(i);
                    s.nav.ring = true;
                    s.scroll.scroll_to_item(i);
                    cx.notify();
                }),
                Some(Action::Commit(i)) => {
                    (keys.select)(i, window, cx);
                    (keys.set_open)(false, window, cx);
                }
                Some(Action::Close) => (keys.set_open)(false, window, cx),
                Some(Action::Tab { back }) => tab(back, true, keys, window, cx),
                Some(Action::Page(down)) => state.update(cx, |s, cx| {
                    combo::page(&s.scroll, down, window.scale_factor());
                    cx.notify();
                }),
                Some(_) => {}
                None => {
                    let Some(text) = typed_text(e) else { return };
                    let found = state.update(cx, |s, _| s.nav.search.push(text, Instant::now(), &keys.items));
                    if let Some(i) = found.filter(|&i| Some(i) != keys.selected(cx)) {
                        (keys.select)(i, window, cx);
                    }
                }
            }
            cx.stop_propagation();
        })
        .on_action(move |_: &combo::FocusNextControl, window, cx| tab(false, true, &on_next, window, cx))
        .on_action(move |_: &combo::FocusPreviousControl, window, cx| tab(true, true, &on_prev, window, cx))
}

/// Tab closes an open list (`ComboBox.OnKeyDown`) and the focus moves on from the combo; from the list, the combo
/// takes the focus back first (`PopupClosed`).
fn tab(back: bool, from_list: bool, keys: &EditComboKeys, window: &mut Window, cx: &mut App) {
    if keys.open {
        (keys.set_open)(false, window, cx);
    }
    if from_list {
        keys.input.update(cx, |s, cx| s.focus(window, cx));
    }
    crate::focus::advance(back, window, cx);
    cx.stop_propagation();
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: Mods = Mods { alt: false, shift: false };
    const ALT: Mods = Mods { alt: true, shift: false };
    const SHIFT: Mods = Mods { alt: false, shift: true };

    fn items(names: &[&'static str]) -> Vec<SharedString> {
        names.iter().map(|n| SharedString::from(*n)).collect()
    }

    #[test]
    fn the_text_selects_the_item_it_equals_ignoring_case() {
        let hosts = items(&["Imgur", "imgur", "Dropbox"]);
        assert_eq!(matching_item(&hosts, "dropbox"), Some(2));
        // The first match wins, so the second Imgur cannot be selected from the text.
        assert_eq!(matching_item(&hosts, "imgur"), Some(0));
        assert_eq!(matching_item(&hosts, "Drop"), None);
        assert_eq!(matching_item(&hosts, ""), None);
    }

    #[test]
    fn f4_and_alt_arrows_toggle_and_escape_closes_an_open_list() {
        assert_eq!(box_key("f4", NONE, false, None, 3), Some(BoxKey::Toggle));
        assert_eq!(box_key("f4", NONE, true, None, 3), Some(BoxKey::Toggle));
        assert_eq!(box_key("f4", ALT, false, None, 3), None);
        assert_eq!(box_key("down", ALT, false, None, 3), Some(BoxKey::Toggle));
        assert_eq!(box_key("up", ALT, true, None, 3), Some(BoxKey::Toggle));
        assert_eq!(box_key("escape", NONE, true, None, 3), Some(BoxKey::Close));
        // Closed, Esc is the window's.
        assert_eq!(box_key("escape", NONE, false, None, 3), None);
    }

    #[test]
    fn enter_and_space_are_the_text_boxs() {
        for key in ["enter", "space", "home", "end", "left", "a"] {
            assert_eq!(box_key(key, NONE, false, Some(1), 3), None, "{key}");
        }
    }

    #[test]
    fn arrows_on_a_closed_list_select_without_wrapping() {
        assert_eq!(box_key("down", NONE, false, Some(1), 3), Some(BoxKey::Select(2)));
        assert_eq!(box_key("up", NONE, false, Some(1), 3), Some(BoxKey::Select(0)));
        assert_eq!(box_key("down", NONE, false, Some(2), 3), None);
        assert_eq!(box_key("up", NONE, false, Some(0), 3), None);
        assert_eq!(box_key("down", NONE, false, None, 3), Some(BoxKey::Select(0)));
        assert_eq!(box_key("up", NONE, false, None, 3), None);
        // Shift+Up/Down select text, and an open list with nothing selected ignores the arrows.
        assert_eq!(box_key("down", SHIFT, false, Some(1), 3), None);
        assert_eq!(box_key("down", NONE, true, None, 3), None);
    }

    #[test]
    fn the_list_takes_the_keyboard_when_it_opens_on_a_selection_or_one_is_made() {
        let mut nav = Nav::default();
        // Opening with nothing selected leaves the keyboard in the text box.
        assert_eq!(nav.sync(true, None), Sync::default());
        // Typing an item's name while open selects it and moves the keyboard to it.
        assert_eq!(nav.sync(true, Some(2)), Sync { focus_list: Some(2), closed: false });
        assert_eq!((nav.highlight, nav.ring), (Some(2), false));
        // Moving the highlight leaves the selection alone, and nothing more happens.
        nav.highlight = Some(0);
        nav.ring = true;
        assert_eq!(nav.sync(true, Some(2)), Sync::default());
        assert_eq!(nav.highlight, Some(0));
        assert_eq!(nav.sync(false, Some(2)), Sync { focus_list: None, closed: true });
        assert_eq!((nav.highlight, nav.ring), (None, false));
        assert_eq!(nav.sync(true, Some(1)), Sync { focus_list: Some(1), closed: false });
    }
}
