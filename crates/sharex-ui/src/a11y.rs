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
//! AccessKit reports the tree to UI Automation on Windows, NSAccessibility on macOS and AT-SPI on Linux (X11 and
//! Wayland), with the same names. The platforms map the roles their own way: accesskit_macos 0.26 makes a `ListItem`
//! an `AXGroup` inside the `AXList`.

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

#[cfg(test)]
mod tests {
    use super::*;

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
