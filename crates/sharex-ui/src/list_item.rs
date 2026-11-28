//! A list item's background at rest, with the pointer over it and pressed, for the lists that take Fluent's item looks
//! ([`sharex_theme::ListItemBrushes`], #697).
//!
//! A left press on an Avalonia item holds the pointer until it is released, so while it is held no other item shows
//! the pointer over it, and a `TreeViewItem` dragged off shows its rest look. GPUI's `active()` stays on wherever the
//! pointer goes and its `hover()` follows the pointer during a press, so the held item is tracked here instead.

use gpui::{App, Entity, InteractiveElement, MouseButton, MouseMoveEvent, SharedString, Styled, Window};
use sharex_theme::{ListItemBrushes, ListItemState, Rgba8};

/// Which item of the list `list` a left press is held on, kept across frames.
pub fn held(list: &str, window: &mut Window, cx: &mut App) -> Entity<Option<usize>> {
    window.use_keyed_state(SharedString::from(format!("{list}-held")), cx, |_, _| None)
}

/// The backgrounds of item `index`: at rest, and with the pointer over it. `None` for the second while a press is
/// held on another item, which holds the pointer.
pub fn looks(brushes: &ListItemBrushes, selected: bool, index: usize, held: Option<usize>) -> (Rgba8, Option<Rgba8>) {
    let look = |pointer_over, pressed| brushes.background(ListItemState { selected, pointer_over, pressed });
    let over = match held {
        Some(h) if h == index => Some(look(true, true)),
        Some(_) => None,
        None => Some(look(true, false)),
    };
    let rest = look(false, held == Some(index));
    (rest, over)
}

/// Gives `element`, item `index` of the list whose press is tracked in `held`, its backgrounds in each state.
pub fn item<E: InteractiveElement + Styled>(element: E, brushes: &ListItemBrushes, selected: bool, index: usize, held: &Entity<Option<usize>>, cx: &App) -> E {
    let (rest, over) = looks(brushes, selected, index, *held.read(cx));
    let (down, up, out, moved) = (held.clone(), held.clone(), held.clone(), held.clone());
    let element = element.bg(crate::hsla(rest));
    let element = match over {
        Some(over) => element.hover(move |s| s.bg(crate::hsla(over))),
        None => element,
    };
    element
        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
            down.update(cx, |h, cx| {
                *h = Some(index);
                cx.notify();
            })
        })
        .on_mouse_up(MouseButton::Left, move |_, _, cx| release(&up, cx))
        .on_mouse_up_out(MouseButton::Left, move |_, _, cx| release(&out, cx))
        // A release GPUI never delivered (the window lost the pointer while it was held) ends the press on the next move.
        .on_mouse_move(move |e: &MouseMoveEvent, _, cx| {
            if e.pressed_button != Some(MouseButton::Left) {
                release(&moved, cx);
            }
        })
}

fn release(held: &Entity<Option<usize>>, cx: &mut App) {
    held.update(cx, |h, cx| {
        if h.take().is_some() {
            cx.notify();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_held_press_shows_on_its_item_only_while_the_pointer_is_over_it_and_stops_the_others_hovering() {
        let b = sharex_theme::Palette::dark().tree_view_item();
        // Nothing held: the pointer over an item shows its pointer-over look.
        assert_eq!(looks(&b, false, 1, None), (b.rest, Some(b.pointer_over)));
        assert_eq!(looks(&b, true, 0, None), (b.selected, Some(b.selected_pointer_over)));
        // Held on item 0 (a left press selects it at once): pressed while the pointer is over it, at rest off it.
        assert_eq!(looks(&b, true, 0, Some(0)), (b.selected, Some(b.selected_pressed)));
        // The other items show nothing under the pointer while the press is held.
        assert_eq!(looks(&b, false, 2, Some(0)), (b.rest, None));
    }

    #[test]
    fn an_item_whose_press_needs_no_pointer_keeps_its_pressed_look_off_it() {
        let b = ListItemBrushes { pressed_needs_pointer: false, ..sharex_theme::Palette::light().tree_view_item() };
        assert_eq!(looks(&b, true, 3, Some(3)), (b.selected_pressed, Some(b.selected_pressed)));
    }
}
