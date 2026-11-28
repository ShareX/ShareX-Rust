//! A list item's background at rest, with the pointer over it and pressed, for the lists that take Fluent's item looks
//! ([`sharex_theme::ListItemBrushes`], #697).
//!
//! Avalonia's `:pointerover` follows the pointer whatever the keyboard does, and a left press on an item holds the
//! pointer until it is released: while it is held no other item shows the pointer over it, and a `TreeViewItem` dragged
//! off shows its rest look. GPUI's `hover()` drops after any key press until the pointer moves, `active()` stays on
//! wherever the pointer goes, and `hover()` follows the pointer during a press, so both are tracked here instead.

use gpui::{App, Context, Entity, HoverListenerMode, MouseButton, SharedString, StatefulInteractiveElement, Styled, Window};
use sharex_theme::{ListItemBrushes, ListItemState, Rgba8};

/// Which item of a list the pointer is over, and which one a left press is held on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ListPointer {
    pub over: Option<usize>,
    pub held: Option<usize>,
}

/// The pointer state of the list `list`, kept across frames. A press ends when the window is deactivated, as the
/// press's pointer capture does in Avalonia.
pub fn pointer(list: &str, window: &mut Window, cx: &mut App) -> Entity<ListPointer> {
    let state = window.use_keyed_state(SharedString::from(format!("{list}-pointer")), cx, |_, _| ListPointer::default());
    if !window.is_window_active() && state.read(cx).held.is_some() {
        state.update(cx, |s, _| s.held = None);
    }
    state
}

/// The background of item `index`.
pub fn background(brushes: &ListItemBrushes, selected: bool, index: usize, p: ListPointer) -> Rgba8 {
    // A held press keeps the pointer: no other item is under it until the press ends.
    let pointer_over = p.over == Some(index) && p.held.is_none_or(|h| h == index);
    brushes.background(ListItemState { selected, pointer_over, pressed: p.held == Some(index) })
}

/// Gives `element`, item `index` of the list whose pointer is tracked in `state`, its background, and tracks the pointer
/// over it and a left press on it.
pub fn item<E: StatefulInteractiveElement + Styled>(
    element: E,
    brushes: &ListItemBrushes,
    selected: bool,
    index: usize,
    state: &Entity<ListPointer>,
    window: &Window,
    cx: &App,
) -> E {
    let mut p = *state.read(cx);
    // Windows sends no event when the pointer leaves the window (X11, Wayland and macOS do, and `on_hover` ends there).
    if crate::sys::pointer_left_window(window) {
        p.over = None;
    }
    let (hover, down, up, out) = (state.clone(), state.clone(), state.clone(), state.clone());
    element
        .bg(crate::hsla(background(brushes, selected, index, p)))
        .hover_listener_mode(HoverListenerMode::InputModalityIndependent)
        .on_hover(move |&over, _, cx| {
            hover.update(cx, |s, cx| {
                if over {
                    s.over = Some(index);
                } else if s.over == Some(index) {
                    s.over = None;
                } else {
                    return;
                }
                cx.notify();
            })
        })
        .on_mouse_down(MouseButton::Left, move |_, _, cx| down.update(cx, |s, cx| set_held(s, Some(index), cx)))
        .on_mouse_up(MouseButton::Left, move |_, _, cx| up.update(cx, |s, cx| set_held(s, None, cx)))
        .on_mouse_up_out(MouseButton::Left, move |_, _, cx| out.update(cx, |s, cx| set_held(s, None, cx)))
}

fn set_held(s: &mut ListPointer, held: Option<usize>, cx: &mut Context<ListPointer>) {
    if s.held != held {
        s.held = held;
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_held_press_shows_on_its_item_only_while_the_pointer_is_over_it_and_stops_the_others_hovering() {
        let b = sharex_theme::Palette::dark().tree_view_item();
        let at = |over, held| ListPointer { over, held };
        // Nothing held: the item under the pointer shows its pointer-over look, the others their rest look.
        assert_eq!(background(&b, false, 1, at(Some(1), None)), b.pointer_over);
        assert_eq!(background(&b, true, 0, at(Some(0), None)), b.selected_pointer_over);
        assert_eq!(background(&b, true, 0, at(Some(1), None)), b.selected);
        // Held on item 0 (a left press selects it at once): pressed while the pointer is over it, at rest off it.
        assert_eq!(background(&b, true, 0, at(Some(0), Some(0))), b.selected_pressed);
        assert_eq!(background(&b, true, 0, at(Some(2), Some(0))), b.selected);
        // The item the held press was dragged onto shows nothing under the pointer.
        assert_eq!(background(&b, false, 2, at(Some(2), Some(0))), b.rest);
    }
}
