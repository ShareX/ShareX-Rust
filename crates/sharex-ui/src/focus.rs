//! Keyboard focus between a window's controls, as Avalonia 12.1.6 moves it (`KeyboardNavigationHandler`,
//! `TabNavigation`):
//!
//! - Tab moves the focus to the next control in layout order, Shift+Tab to the previous one. A window is a `Cycle`
//!   container (`TopLevel` overrides `KeyboardNavigation.TabNavigation`), so the focus wraps around at either end.
//! - A control is a tab stop while it is focusable, visible and enabled (`TabNavigation.IsTabStop`), so disabled
//!   controls and the controls of hidden pages are skipped.
//! - Text boxes don't take Tab: none of ShareX's sets `AcceptsTab`, so Tab leaves single-line and multi-line text
//!   boxes alike.
//! - A focused button, check box or toggle switch answers Enter and Space, and the window's own Enter (a dialog's OK)
//!   does not see them. In a window without [`tab_navigation`] (the editor and the other windows that keep their
//!   own keys) Enter and Space stay the window's, as before.
//! - Keyboard focus shows Fluent's focus adorner: a square 2px `SystemControlFocusVisualPrimaryBrush` border over
//!   the control's edge with a 1px `SystemControlFocusVisualSecondaryBrush` border inside it
//!   (`SystemControlFocusVisualMargin` is 0). Focus from a click does not (`:focus-visible`). Text boxes and combo
//!   boxes have no adorner (their Fluent themes set `FocusAdorner` to null); a combo shows its own highlight
//!   (`crate::combo`) and a text box its caret.
//!
//! GPUI keeps the order: every focusable element registers in paint order, which is the layout order, and
//! `Window::focus_next` wraps. A window takes part by putting [`tab_navigation`] on its root element; controls
//! built with this crate's helpers are tab stops already, and a control built by hand becomes one with
//! [`tab_stop`]. A disabled text input stays focusable in GPUI, so its owner marks it with [`skip_input`].

use crate::hsla;
use gpui::{
    px, App, BoxShadow, Entity, FocusHandle, Focusable, Global, InteractiveElement, KeyDownEvent, StatefulInteractiveElement,
    Styled, WeakFocusHandle, Window,
};
use sharex_theme::{Palette, Rgba8};
use std::cell::RefCell;

gpui::actions!(sharex_focus, [FocusNextControl, FocusPreviousControl, WindowTabNavigation]);

struct Bound;
impl Global for Bound {}

/// Binds Tab and Shift+Tab, once. Call it after GPUI Kit's own bindings (`gpui::init`): the bindings have no
/// context, which ranks them with the deepest one, and being added later puts them ahead of a text input's
/// indent. A view that doesn't handle the actions (a window without [`tab_navigation`]) lets Tab fall through to
/// the bindings it had before.
pub fn init(cx: &mut App) {
    if cx.has_global::<Bound>() {
        return;
    }
    cx.bind_keys([gpui::KeyBinding::new("tab", FocusNextControl, None), gpui::KeyBinding::new("shift-tab", FocusPreviousControl, None)]);
    cx.set_global(Bound);
    cx.set_global(Skipped::default());
}

/// Puts Tab and Shift+Tab on a window: add it to the window's root element.
pub fn tab_navigation<E: InteractiveElement>(element: E) -> E {
    element
        // Never dispatched: it marks the window for `takes_part`. A combo handles `FocusNextControl` on its own
        // trigger, so that action can't tell whether the window takes part.
        .on_action(|_: &WindowTabNavigation, _, _| {})
        .on_action(|_: &FocusNextControl, window, cx| advance(false, window, cx))
        .on_action(|_: &FocusPreviousControl, window, cx| advance(true, window, cx))
}

/// Moves the focus to the next tab stop, or the previous one when `back`, past the inputs marked with
/// [`skip_input`]. It wraps around at the ends.
///
/// In a window without [`tab_navigation`] (only a combo box's Tab gets here) the focus moves between text inputs
/// and combo boxes only, as it did before the window-wide order: that window's buttons don't answer the keyboard.
pub fn advance(back: bool, window: &mut Window, cx: &mut App) {
    let start = window.focused(cx);
    let takes_part = takes_part(window, cx);
    let skipped = move |handle: &FocusHandle, window: &Window, cx: &App| {
        cx.try_global::<Skipped>().is_some_and(|s| s.contains(handle))
            || (!takes_part
                && !window.is_action_available_in(&gpui::component::input::MoveLeft, handle)
                && !window.is_action_available_in(&FocusNextControl, handle))
    };
    walk(
        start,
        |window: &mut Window, cx: &mut App| {
            if back {
                window.focus_prev(cx);
            } else {
                window.focus_next(cx);
            }
            window.focused(cx)
        },
        skipped,
        window,
        cx,
    );
}

/// Steps the focus with `step` until it lands on a control `skip` doesn't reject, or comes back to one it has
/// already been on (only skipped controls left, or no tab stops at all).
fn walk<C, W, S>(start: Option<S>, mut step: impl FnMut(&mut W, &mut C) -> Option<S>, skip: impl Fn(&S, &W, &C) -> bool, w: &mut W, cx: &mut C) -> Option<S>
where
    S: PartialEq + Clone,
{
    let mut seen: Vec<Option<S>> = vec![start];
    loop {
        let now = step(w, cx);
        match &now {
            Some(s) if !skip(s, w, cx) => return now,
            _ if seen.contains(&now) => return now,
            _ => seen.push(now),
        }
    }
}

/// The text inputs that are disabled, which GPUI still treats as tab stops. Inputs are marked while they are
/// drawn, from `&App`, so the list is behind a `RefCell`.
#[derive(Default)]
struct Skipped(RefCell<Vec<WeakFocusHandle>>);

impl Global for Skipped {}

impl Skipped {
    fn contains(&self, handle: &FocusHandle) -> bool {
        self.0.borrow().iter().any(|h| h == handle)
    }

    fn set(&self, handle: &FocusHandle, skip: bool) {
        let mut list = self.0.borrow_mut();
        // Dropped inputs leave the list here too.
        list.retain(|h| h.upgrade().is_some() && h != handle);
        if skip {
            list.push(handle.downgrade());
        }
    }
}

/// Takes a text input out of the tab order while `disabled`, as Avalonia skips a disabled `TextBox`. Call it
/// whenever the input is drawn with `Input::disabled(disabled)`.
pub fn skip_input<T: Focusable>(state: &Entity<T>, disabled: bool, cx: &App) {
    let Some(skipped) = cx.try_global::<Skipped>() else { return };
    let handle = state.read(cx).focus_handle(cx);
    if disabled || skipped.contains(&handle) {
        skipped.set(&handle, disabled);
    }
}

/// Makes a clickable control a tab stop while `enabled`: it takes the focus from Tab or a click, shows Fluent's
/// focus adorner while focused from the keyboard, and Enter and Space click it.
///
/// A disabled control is not a tab stop and a click doesn't focus it, but it stays focusable: a button that
/// disables itself when pressed (Split, Check, Run while they work) keeps the focus, without the adorner, so Tab
/// goes on from it. GPUI would otherwise leave the window with a focus that is no longer drawn, where Tab finds
/// no window to handle it.
///
/// Enter and Space click the control only in a window with [`tab_navigation`]; elsewhere they go on to the window
/// (the editor's Enter continues its task even after a toolbar button was clicked).
pub fn tab_stop<E>(element: E, enabled: bool, p: &Palette) -> E
where
    E: StatefulInteractiveElement + Styled,
{
    let element = element.tab_index(0);
    if !enabled {
        return element
            .tab_stop(false)
            .capture_any_mouse_down(|_, window, cx| {
                if takes_part(window, cx) {
                    window.prevent_default();
                }
            })
            .capture_key_down(|e: &KeyDownEvent, window, _| {
                if is_activation_key(e) {
                    window.prevent_default();
                }
            });
    }
    let (primary, secondary) = focus_colors(p);
    element
        .focus_visible(move |s| adorner(s, primary, secondary))
        // Before GPUI's key-down listener, which runs in the bubble phase and skips a prevented key.
        .capture_key_down(|e: &KeyDownEvent, window, cx| {
            if is_activation_key(e) && !takes_part(window, cx) {
                window.prevent_default();
            }
        })
        // GPUI clicks the element when Enter or Space is released after being pressed on it. Its key-down listener
        // comes before this one, so stopping the key here keeps it from the window (a dialog's Enter) only.
        // A window that took the key first (`Window::prevent_default` while it captures a hotkey) gets it back.
        .on_key_down(|e: &KeyDownEvent, window, cx| {
            if is_activation_key(e) && !window.default_prevented() {
                cx.stop_propagation();
            }
        })
}

/// A view's focus handle, focused: for a window's root, so that Tab has a window to start from (with nothing
/// focused, GPUI dispatches keys to no element of the view).
pub fn initial_focus(window: &mut Window, cx: &mut App) -> FocusHandle {
    let handle = cx.focus_handle();
    window.focus(&handle, cx);
    handle
}

/// Whether the focused control is in a window with [`tab_navigation`].
fn takes_part(window: &Window, cx: &App) -> bool {
    window.is_action_available(&WindowTabNavigation, cx)
}

fn is_activation_key(e: &KeyDownEvent) -> bool {
    matches!(e.keystroke.key.as_str(), "enter" | "space") && !e.keystroke.modifiers.modified()
}

/// The adorner on a focused element's own style: the element's square corners (the adorner has no corner radius
/// and is opaque over the control's corners), its border in the primary brush, and two inset rings inside it.
/// Nothing changes size, so the layout stays put.
pub(crate) fn adorner(s: gpui::StyleRefinement, primary: Rgba8, secondary: Rgba8) -> gpui::StyleRefinement {
    let ring = |color: Rgba8, width: f32| BoxShadow { color: hsla(color), offset: gpui::point(px(0.0), px(0.0)), blur_radius: px(0.0), spread_radius: px(width), inset: true };
    s.rounded(px(0.0)).border_color(hsla(primary)).shadow(vec![ring(secondary, 3.0), ring(primary, 2.0)])
}

/// The focus adorner on an element whose keyboard focus GPUI doesn't track (a menu's highlighted item).
pub(crate) fn adorn<E: Styled>(mut element: E, primary: Rgba8, secondary: Rgba8) -> E {
    let style = std::mem::take(element.style());
    *element.style() = adorner(style, primary, secondary);
    element
}

/// `SystemControlFocusVisualPrimaryBrush` and `SystemControlFocusVisualSecondaryBrush`. Measured on the C# app in
/// the dark theme (#FFFFFF, then #111111 over #2B2B2B, so black at 60%); the light theme's black and white at 60%
/// are Fluent's light resources, not measured.
pub fn focus_colors(p: &Palette) -> (Rgba8, Rgba8) {
    if p.is_dark() {
        (Rgba8::rgb(0xFFFFFF), Rgba8::argb(0x99000000))
    } else {
        (Rgba8::rgb(0x000000), Rgba8::argb(0x99FFFFFF))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Steps through `order` from `start` (wrapping, like `Window::focus_next`) and returns where the focus lands.
    fn land(order: &[u32], start: Option<u32>, back: bool, skip: &[u32]) -> Option<u32> {
        let mut at = start;
        walk(
            start,
            |_: &mut (), _: &mut ()| {
                if order.is_empty() {
                    return at;
                }
                let i = match at.and_then(|a| order.iter().position(|&o| o == a)) {
                    Some(i) if back => (i + order.len() - 1) % order.len(),
                    Some(i) => (i + 1) % order.len(),
                    None if back => order.len() - 1,
                    None => 0,
                };
                at = Some(order[i]);
                at
            },
            |s, _, _| skip.contains(s),
            &mut (),
            &mut (),
        )
    }

    #[test]
    fn tab_moves_to_the_next_stop_and_wraps() {
        assert_eq!(land(&[1, 2, 3], Some(1), false, &[]), Some(2));
        assert_eq!(land(&[1, 2, 3], Some(3), false, &[]), Some(1));
        assert_eq!(land(&[1, 2, 3], Some(1), true, &[]), Some(3));
        assert_eq!(land(&[1, 2, 3], Some(2), true, &[]), Some(1));
    }

    #[test]
    fn with_nothing_focused_tab_starts_at_either_end() {
        assert_eq!(land(&[1, 2, 3], None, false, &[]), Some(1));
        assert_eq!(land(&[1, 2, 3], None, true, &[]), Some(3));
    }

    #[test]
    fn disabled_inputs_are_skipped_in_both_directions() {
        assert_eq!(land(&[1, 2, 3, 4], Some(1), false, &[2, 3]), Some(4));
        assert_eq!(land(&[1, 2, 3, 4], Some(4), true, &[2, 3]), Some(1));
        assert_eq!(land(&[1, 2, 3], Some(2), false, &[3]), Some(1));
    }

    #[test]
    fn the_walk_stops_when_only_skipped_stops_are_left() {
        // Back on the control it started from.
        assert_eq!(land(&[1, 2, 3], Some(1), false, &[2, 3]), Some(1));
        // Nothing to land on: it ends on a repeat instead of looping.
        assert_eq!(land(&[2, 3], None, false, &[2, 3]), Some(2));
        assert_eq!(land(&[], None, false, &[]), None);
        assert_eq!(land(&[], Some(7), false, &[]), Some(7));
    }

    #[test]
    fn only_unmodified_enter_and_space_activate() {
        let key = |s: &'static str| KeyDownEvent { keystroke: gpui::Keystroke::parse(s).unwrap(), is_held: false, prefer_character_input: false };
        assert!(is_activation_key(&key("enter")));
        assert!(is_activation_key(&key("space")));
        assert!(!is_activation_key(&key("ctrl-enter")));
        assert!(!is_activation_key(&key("shift-space")));
        assert!(!is_activation_key(&key("tab")));
    }

    #[test]
    fn the_adorner_brushes_follow_the_theme() {
        assert_eq!(focus_colors(&Palette::get(sharex_theme::ThemeKind::Dark)), (Rgba8::rgb(0xFFFFFF), Rgba8::argb(0x99000000)));
        assert_eq!(focus_colors(&Palette::get(sharex_theme::ThemeKind::Light)), (Rgba8::rgb(0x000000), Rgba8::argb(0x99FFFFFF)));
    }
}
