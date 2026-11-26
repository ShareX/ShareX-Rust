//! Screen reader support for a list whose keyboard focus stays on a container while the arrow keys move a focused
//! item inside it, as the main window's tasks do.
//!
//! The C# app moves the real keyboard focus onto the item (`FocusTaskItem`), and the item's automation peer
//! (`TaskTileAutomationPeer`) is a focusable `ListItem` named after it, with no selection pattern. GPUI keeps the
//! focus on one focus handle per view, so the same announcement comes from AccessKit's active descendant instead:
//!
//! - the element that holds the keyboard focus ([`focus_container`]) is a node of its own, so the focus has a place
//!   in the tree (an element with a focus handle but no role leaves screen readers on the window);
//! - the list ([`list`]) is a `List` node between it and the items;
//! - each item ([`list_item`]) is a `ListItem` named after it, and the focused one claims the focus with
//!   `aria_active_descendant`, which GPUI honours only while an ancestor holds the real focus. Each item answers a
//!   screen reader's request to focus it, which also makes it keyboard-focusable in the tree, as the C# items are.
//!
//! Every element needs an id as well (`div().id(..)`): GPUI makes a node only from an element with an id and a role.
//! The tree is built only while an assistive technology asks for it, so the roles cost nothing otherwise.
//!
//! Lists with a selection (the C# app's `ListBox` and `ComboBox` lists) use [`list_box`] and [`OptionA11y`] instead:
//! a `ListBox` whose items are `ListBoxOption`s with a selected state. UI Automation shows them as the `List` with the
//! Selection pattern and the `ListItem`s with the SelectionItem pattern that Avalonia's peers report, and AccessKit
//! announces a newly selected item even while the keyboard focus stays elsewhere (a search box's suggestions). Each
//! option knows its place in the whole list, so "3 of 16" is right when a virtual list draws only the rows in view.
//!
//! GPUI puts a deferred element (a drop-down list, a flyout) under the window in the tree, not under the element that
//! drew it, so an item of a deferred list can claim the focus only from a focus holder inside the same deferred
//! element (the date picker's flyout, an editable combo's list). A plain combo keeps the focus on its closed part,
//! which is why [`combo_box`] also reports the highlighted item as the combo's value while the list is open.
//!
//! AccessKit reports the tree to UI Automation on Windows, NSAccessibility on macOS and AT-SPI on Linux (X11 and
//! Wayland), with the same names. The platforms map the roles their own way: accesskit_macos 0.26 makes a `ListItem`
//! an `AXGroup` inside the `AXList`, and a `ListBoxOption` an `AXStaticText`.

use gpui::{AccessibleAction, App, Role, SharedString, StatefulInteractiveElement, Window};

/// What a list item reports to assistive technology.
#[derive(Clone, Debug, PartialEq)]
pub struct ListItemA11y {
    pub role: Role,
    /// The name screen readers read out.
    pub name: SharedString,
    /// Whether the item claims the focus of the container that holds the keyboard focus.
    pub focused: bool,
}

impl ListItemA11y {
    /// A `ListItem` named `name`, focused while the arrow keys put the keyboard focus on it. It has no selected
    /// state: `TaskTileAutomationPeer` has no selection pattern either.
    pub fn new(name: impl Into<SharedString>, focused: bool) -> Self {
        Self { role: Role::ListItem, name: name.into(), focused }
    }

    /// Puts the role, the name and the focus claim on `element`, with `on_focus` answering a screen reader's request
    /// to focus the item.
    pub fn apply<E: StatefulInteractiveElement>(self, element: E, mut on_focus: impl FnMut(&mut Window, &mut App) + 'static) -> E {
        let element = element
            .role(self.role)
            .aria_label(self.name)
            .on_a11y_action(AccessibleAction::Focus, move |_, window, cx| on_focus(window, cx));
        if self.focused {
            element.aria_active_descendant()
        } else {
            element
        }
    }
}

/// The role of the element that holds a list's keyboard focus: a plain `Pane`, so the focus has a node to stay on
/// while no item is focused.
pub const FOCUS_CONTAINER_ROLE: Role = Role::Pane;

/// Makes `element`, which tracks the keyboard focus for a list inside it, a node that holds the focus.
pub fn focus_container<E: StatefulInteractiveElement>(element: E) -> E {
    element.role(FOCUS_CONTAINER_ROLE)
}

/// Makes `element` the `List` node that holds the [`list_item`]s.
pub fn list<E: StatefulInteractiveElement>(element: E) -> E {
    element.role(Role::List)
}

/// Makes `element` a `ListItem` named `name`, reported as focused while `focused` (the item the arrow keys moved
/// to). `on_focus` runs when a screen reader asks to focus the item: it should give the item the keyboard focus.
pub fn list_item<E: StatefulInteractiveElement>(
    element: E,
    name: impl Into<SharedString>,
    focused: bool,
    on_focus: impl FnMut(&mut Window, &mut App) + 'static,
) -> E {
    ListItemA11y::new(name, focused).apply(element, on_focus)
}

/// The role of a list with a selection: UI Automation's `List` with the Selection pattern.
pub const LIST_BOX_ROLE: Role = Role::ListBox;
/// The role of an item of a [`list_box`]: UI Automation's `ListItem`, with the SelectionItem pattern once it has a
/// selected state.
pub const OPTION_ROLE: Role = Role::ListBoxOption;

/// Makes `element` the `ListBox` node of a list of `count` items. The element can also be the one that holds the
/// keyboard focus, so its items can claim it.
pub fn list_box<E: StatefulInteractiveElement>(element: E, count: usize) -> E {
    element.role(LIST_BOX_ROLE).aria_size_of_set(count)
}

/// What an item of a [`list_box`] reports to assistive technology.
#[derive(Clone, Debug, PartialEq)]
pub struct OptionA11y {
    /// The name screen readers read out.
    pub name: SharedString,
    /// Read after the name, for what the item shows besides it (a hotkey, a format).
    pub description: Option<SharedString>,
    /// The item's place in the whole list, from 0.
    pub index: usize,
    pub selected: bool,
    /// Whether the item claims the focus of the element that holds the keyboard focus: the item the keyboard is on.
    pub focused: bool,
}

impl OptionA11y {
    pub fn new(name: impl Into<SharedString>, index: usize, selected: bool, focused: bool) -> Self {
        Self { name: name.into(), description: None, index, selected, focused }
    }

    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        let description = description.into();
        self.description = (!description.is_empty()).then_some(description);
        self
    }

    /// Puts the role, the name, the place in the list, the selected state and the focus claim on `element`.
    pub fn apply<E: StatefulInteractiveElement>(self, element: E) -> E {
        let mut element = element.role(OPTION_ROLE).aria_label(self.name).aria_position_in_set(self.index).aria_selected(self.selected);
        if let Some(description) = self.description {
            element = element.aria_description(description);
        }
        if self.focused {
            element.aria_active_descendant()
        } else {
            element
        }
    }
}

/// Answers a screen reader's request to focus an item (UI Automation's `SetFocus`), which also makes the item
/// keyboard-focusable in the tree. `on_focus` should move the keyboard to the item, leaving the selection alone, as
/// Avalonia does when an item gets the focus from code.
pub fn on_focus_request<E: StatefulInteractiveElement>(element: E, mut on_focus: impl FnMut(&mut Window, &mut App) + 'static) -> E {
    element.on_a11y_action(AccessibleAction::Focus, move |_, window, cx| on_focus(window, cx))
}

/// The value a combo box reports: the highlighted item while its list is open, so moving the highlight is announced
/// from the closed part that keeps the focus, and otherwise the selected item (Avalonia's `ComboBox` value), or none.
pub fn combo_value(items: &[SharedString], selected: Option<usize>, highlight: Option<usize>, open: bool) -> Option<SharedString> {
    let shown = if open { highlight.or(selected) } else { selected };
    shown.and_then(|i| items.get(i)).cloned()
}

/// Makes `element`, the closed part of a combo box, a `ComboBox` node that is expanded while its list is open and
/// reports `value` (see [`combo_value`]).
pub fn combo_box<E: StatefulInteractiveElement>(element: E, value: Option<SharedString>, expanded: bool) -> E {
    let element = element.role(Role::ComboBox).aria_expanded(expanded);
    match value {
        Some(value) => element.aria_value(value),
        None => element,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_option_reports_its_name_place_selection_and_focus() {
        let option = OptionA11y::new("shot.png", 3, true, false);
        assert_eq!((option.name.as_ref(), option.index, option.selected, option.focused), ("shot.png", 3, true, false));
        assert_eq!(option.description, None);
        assert_eq!(OptionA11y::new("a", 0, false, false).description("Ctrl+Shift+4").description.as_deref(), Some("Ctrl+Shift+4"));
        // An empty description is no description.
        assert_eq!(OptionA11y::new("a", 0, false, false).description("").description, None);
    }

    #[test]
    fn lists_with_a_selection_use_the_roles_with_selection_patterns() {
        // AccessKit gives the Selection pattern to a `ListBox` and the SelectionItem pattern to an item with a
        // selected state; a plain `List` has no Selection pattern.
        assert_eq!(LIST_BOX_ROLE, Role::ListBox);
        assert_eq!(OPTION_ROLE, Role::ListBoxOption);
    }

    #[test]
    fn a_combo_reports_the_highlight_while_open_and_the_selection_otherwise() {
        let items: Vec<SharedString> = ["File", "Image", "Text"].map(SharedString::from).to_vec();
        assert_eq!(combo_value(&items, Some(0), Some(2), true).as_deref(), Some("Text"));
        assert_eq!(combo_value(&items, Some(0), None, true).as_deref(), Some("File"));
        assert_eq!(combo_value(&items, Some(0), Some(2), false).as_deref(), Some("File"));
        assert_eq!(combo_value(&items, None, None, false), None);
        // A selection past the items, as call sites pass for "none", reports nothing.
        assert_eq!(combo_value(&items, Some(usize::MAX), None, false), None);
    }

    #[test]
    fn an_item_is_a_list_item_named_after_it() {
        let item = ListItemA11y::new("shot.png", false);
        assert_eq!(item.role, Role::ListItem);
        assert_eq!(item.name.as_ref(), "shot.png");
        assert!(!item.focused);
    }

    #[test]
    fn only_the_keyboard_focused_item_claims_the_focus() {
        assert!(ListItemA11y::new("a.png", true).focused);
        assert!(!ListItemA11y::new("b.png", false).focused);
    }

    #[test]
    fn the_focus_container_is_not_a_filtered_out_generic_container() {
        // GPUI drops `GenericContainer` nodes, and the active descendant needs a focused node above it.
        assert_ne!(FOCUS_CONTAINER_ROLE, Role::GenericContainer);
    }
}
