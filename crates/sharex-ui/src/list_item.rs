//! A list item's background at rest, with the pointer over it and pressed, for the lists that take Fluent's item looks
//! ([`sharex_theme::ListItemBrushes`], #697).
//!
//! Avalonia's `:pointerover` follows the pointer whatever the keyboard does, and a left press on an item holds the
//! pointer until it is released: while it is held no other item shows the pointer over it, and a `TreeViewItem` dragged
//! off shows its rest look. GPUI's `hover()` drops after any key press until the pointer moves, `active()` stays on
//! wherever the pointer goes, and `hover()` follows the pointer during a press, so both are tracked here instead, by
//! each item's key (a filter can drop items or move them).

use gpui::{App, Context, Entity, HoverListenerMode, MouseButton, SharedString, StatefulInteractiveElement, Styled, Window};
use sharex_theme::{ListItemBrushes, ListItemState, Rgba8};

/// Which item of a list the pointer is over, and which one a left press is held on, by key.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ListPointer {
    pub over: Option<SharedString>,
    pub held: Option<SharedString>,
}

impl ListPointer {
    /// Forgets items that are no longer listed: one dropped from the list while the pointer was over it never hears
    /// the pointer leave. Returns whether anything changed.
    pub fn retain(&mut self, listed: &[&str]) -> bool {
        let mut changed = false;
        for key in [&mut self.over, &mut self.held] {
            if key.as_ref().is_some_and(|k| !listed.contains(&k.as_ref())) {
                *key = None;
                changed = true;
            }
        }
        changed
    }
}

/// The pointer state of the list `list`, whose items are `listed` this frame, kept across frames. A press ends when the
/// window is deactivated, as the press's pointer capture does in Avalonia.
pub fn pointer(list: &str, listed: &[&str], window: &mut Window, cx: &mut App) -> Entity<ListPointer> {
    let state = window.use_keyed_state(SharedString::from(format!("{list}-pointer")), cx, |_, _| ListPointer::default());
    let inactive = !window.is_window_active();
    state.update(cx, |s, _| {
        s.retain(listed);
        if inactive {
            s.held = None;
        }
    });
    state
}

/// The background of the item `key`.
pub fn background(brushes: &ListItemBrushes, selected: bool, key: &str, p: &ListPointer) -> Rgba8 {
    let is = |k: &Option<SharedString>| k.as_ref().is_some_and(|k| k.as_ref() == key);
    // A held press keeps the pointer: no other item is under it until the press ends.
    let pointer_over = is(&p.over) && (p.held.is_none() || is(&p.held));
    brushes.background(ListItemState { selected, pointer_over, pressed: is(&p.held) })
}

/// Gives `element`, the item `key` of the list whose pointer is tracked in `state`, its background, and tracks the
/// pointer over it and a left press on it.
pub fn item<E: StatefulInteractiveElement + Styled>(
    element: E,
    brushes: &ListItemBrushes,
    selected: bool,
    key: SharedString,
    state: &Entity<ListPointer>,
    window: &Window,
    cx: &App,
) -> E {
    let mut p = state.read(cx).clone();
    // GPUI hit-tests the last position it saw after the pointer leaves the window, and Windows sends no event then.
    if crate::sys::pointer_left_window(window) {
        p.over = None;
    }
    let bg = background(brushes, selected, &key, &p);
    let (hover, down, up, out) = (state.clone(), state.clone(), state.clone(), state.clone());
    let (k_hover, k_down) = (key.clone(), key);
    element
        .bg(crate::hsla(bg))
        .hover_listener_mode(HoverListenerMode::InputModalityIndependent)
        .on_hover(move |&over, _, cx| {
            hover.update(cx, |s, cx| {
                if over {
                    s.over = Some(k_hover.clone());
                } else if s.over.as_ref() == Some(&k_hover) {
                    s.over = None;
                } else {
                    return;
                }
                cx.notify();
            })
        })
        .on_mouse_down(MouseButton::Left, move |_, _, cx| down.update(cx, |s, cx| set_held(s, Some(k_down.clone()), cx)))
        .on_mouse_up(MouseButton::Left, move |_, _, cx| up.update(cx, |s, cx| set_held(s, None, cx)))
        .on_mouse_up_out(MouseButton::Left, move |_, _, cx| out.update(cx, |s, cx| set_held(s, None, cx)))
}

fn set_held(s: &mut ListPointer, held: Option<SharedString>, cx: &mut Context<ListPointer>) {
    if s.held != held {
        s.held = held;
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(over: Option<&'static str>, held: Option<&'static str>) -> ListPointer {
        ListPointer { over: over.map(SharedString::from), held: held.map(SharedString::from) }
    }

    #[test]
    fn a_held_press_shows_on_its_item_only_while_the_pointer_is_over_it_and_stops_the_others_hovering() {
        let b = sharex_theme::Palette::dark().tree_view_item();
        // Nothing held: the item under the pointer shows its pointer-over look, the others their rest look.
        assert_eq!(background(&b, false, "b", &at(Some("b"), None)), b.pointer_over);
        assert_eq!(background(&b, true, "a", &at(Some("a"), None)), b.selected_pointer_over);
        assert_eq!(background(&b, true, "a", &at(Some("b"), None)), b.selected);
        // Held on "a" (a left press selects it at once): pressed while the pointer is over it, at rest off it.
        assert_eq!(background(&b, true, "a", &at(Some("a"), Some("a"))), b.selected_pressed);
        assert_eq!(background(&b, true, "a", &at(Some("c"), Some("a"))), b.selected);
        // The item the held press was dragged onto shows nothing under the pointer.
        assert_eq!(background(&b, false, "c", &at(Some("c"), Some("a"))), b.rest);
    }

    #[test]
    fn an_item_dropped_from_the_list_is_forgotten() {
        // The pointer was over "c" when a search hid it; it comes back with the pointer elsewhere.
        let mut p = at(Some("c"), None);
        assert!(!p.retain(&["a", "b", "c"]));
        assert!(p.retain(&["a"]));
        assert_eq!(p, at(None, None));
        let mut p = at(Some("a"), Some("b"));
        assert!(p.retain(&["a"]));
        assert_eq!(p, at(Some("a"), None));
    }
}
