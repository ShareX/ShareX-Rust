//! The editor theme's own controls, for its dialogs and panels (`PhotoEditorTheme.axaml`): the slider and the text
//! field frame.

use gpui::prelude::FluentBuilder;
use gpui::{
    canvas, div, px, relative, App, Bounds, ElementId, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent,
    ParentElement, Pixels, Styled, Window,
};
use sharex_theme::photo_editor::colors as c;
use sharex_theme::Rgba8;
use sharex_ui::{hsla, Theme};
use std::cell::Cell;
use std::rc::Rc;

/// `Slider:horizontal`'s track (`Background`).
const SLIDER_TRACK: Rgba8 = Rgba8::rgb(0x5A5A5A);
/// The thumb's fill and ring.
const SLIDER_THUMB: Rgba8 = Rgba8::rgb(0xE6E6E6);
const SLIDER_THUMB_RING: Rgba8 = Rgba8::rgb(0x262626);
/// `TextBox:pointerover`'s border.
const FIELD_BORDER_HOVER: Rgba8 = Rgba8::rgb(0x5C5C5C);

/// The thumb's size (`Thumb Width="12" Height="12"`).
const THUMB: f32 = 12.0;

/// `Track`: the value at `x` in a track `left`..`left + width` wide with the thumb's width taken off, clamped to the
/// range.
pub fn slider_value_at(x: f32, left: f32, width: f32, min: f32, max: f32) -> f32 {
    let room = (width - THUMB).max(1.0);
    let fraction = ((x - left - THUMB / 2.0) / room).clamp(0.0, 1.0);
    min + fraction * (max - min)
}

/// The value a key moves the slider to (`Slider.OnKeyDown`: arrows by `SmallChange` 1, Page Up and Down by
/// `LargeChange` 10, Home and End to the ends), or `None` for a key it doesn't take.
pub fn slider_key_value(key: &str, value: f32, min: f32, max: f32) -> Option<f32> {
    let v = match key {
        "left" | "down" => value - 1.0,
        "right" | "up" => value + 1.0,
        "pagedown" => value - 10.0,
        "pageup" => value + 10.0,
        "home" => min,
        "end" => max,
        _ => return None,
    };
    Some(v.clamp(min, max))
}

/// What a [`slider`] keeps between frames: where it was drawn, and whether a drag is on. Keep one per slider in the
/// view that draws it.
#[derive(Clone, Default)]
pub struct SliderState {
    bounds: Rc<Cell<Bounds<Pixels>>>,
    dragging: Rc<Cell<bool>>,
}

/// `Slider:horizontal` in the editor theme: 18 high, a 2px #5A5A5A track 6px in from each end (radius 1), and a 12px
/// round #E6E6E6 thumb with a 1px #262626 ring placed along the track by the value. A press moves the thumb there and
/// a drag follows the pointer, outside the slider too; the keys move it as [`slider_key_value`] says. `on_change` gets
/// every new value (rounding is the caller's, as `SliderNumber` rounds).
pub fn slider(
    id: impl Into<ElementId>,
    focus: &FocusHandle,
    state: &SliderState,
    value: f32,
    min: f32,
    max: f32,
    on_change: impl Fn(f32, &mut Window, &mut App) + 'static,
    cx: &App,
) -> impl IntoElement {
    let p = sharex_theme::photo_editor::palette(&Theme::get(cx).palette);
    let fraction = if max > min { ((value - min) / (max - min)).clamp(0.0, 1.0) } else { 0.0 };
    let (bounds, dragging) = (state.bounds.clone(), state.dragging.clone());
    let on_change = Rc::new(on_change);
    let set_at = {
        let (bounds, on_change) = (bounds.clone(), on_change.clone());
        move |x: Pixels, window: &mut Window, cx: &mut App| {
            let b = bounds.get();
            on_change(slider_value_at(f32::from(x), f32::from(b.origin.x), f32::from(b.size.width), min, max), window, cx);
        }
    };
    let press = {
        let (set_at, dragging) = (set_at.clone(), dragging.clone());
        move |e: &MouseDownEvent, window: &mut Window, cx: &mut App| {
            dragging.set(true);
            set_at(e.position.x, window, cx);
        }
    };
    let key = {
        let on_change = on_change.clone();
        move |e: &KeyDownEvent, window: &mut Window, cx: &mut App| {
            let m = &e.keystroke.modifiers;
            if m.control || m.alt || m.shift || m.platform {
                return;
            }
            if let Some(v) = slider_key_value(&e.keystroke.key, value, min, max) {
                cx.stop_propagation();
                on_change(v, window, cx);
            }
        }
    };
    let track = div().absolute().left(px(6.0)).right(px(6.0)).top(px(8.0)).h(px(2.0)).rounded(px(1.0)).bg(hsla(SLIDER_TRACK));
    // The thumb at `fraction` of the room the track leaves it.
    let thumb = div()
        .absolute()
        .top(px(3.0))
        .left(relative(fraction))
        .ml(px(-fraction * THUMB))
        .size(px(THUMB))
        .rounded_full()
        .border_1()
        .border_color(hsla(SLIDER_THUMB_RING))
        .bg(hsla(SLIDER_THUMB));
    let element = div()
        .id(id)
        .track_focus(focus)
        .relative()
        .h(px(18.0))
        .w_full()
        .child(track)
        .child(thumb)
        .child({
            let (bounds, dragging, set_at) = (bounds.clone(), dragging.clone(), set_at.clone());
            canvas(
                move |b, _, _| bounds.set(b),
                move |_, _, window, _| {
                    // A drag follows the pointer anywhere until the button comes up.
                    if !dragging.get() {
                        return;
                    }
                    let (dragging, set_at) = (dragging.clone(), set_at.clone());
                    window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
                        if phase != gpui::DispatchPhase::Bubble || !dragging.get() {
                            return;
                        }
                        if e.pressed_button != Some(MouseButton::Left) {
                            dragging.set(false);
                            return;
                        }
                        set_at(e.position.x, window, cx);
                    });
                },
            )
            .absolute()
            .inset_0()
        })
        .on_mouse_down(MouseButton::Left, move |e, window, cx| {
            press(e, window, cx);
            window.refresh();
        })
        .on_mouse_up(MouseButton::Left, {
            let dragging = dragging.clone();
            move |_, _, _| dragging.set(false)
        })
        .on_key_down(key)
        // The focus adorner while the keyboard focused it; Enter goes on to the dialog's default button, as the
        // slider doesn't take it.
        .child(sharex_ui::focus::adorner_for(focus, &p));
    element
}

/// `TextBox` in the editor theme around an input: a #262626 field with a 1px #454545 border (#5C5C5C under the
/// pointer, the accent border while `focus` has it), radius 2, at least 22 high, 5 in from the sides (an extra-small
/// input inside is 20 high, which with the border makes the 22).
pub fn field(focus: &FocusHandle, window: &Window, cx: &App) -> gpui::Div {
    let p = sharex_theme::photo_editor::palette(&Theme::get(cx).palette);
    let focused = focus.is_focused(window);
    div()
        .min_h(px(22.0))
        .px(px(5.0))
        .flex()
        .items_center()
        .rounded(px(2.0))
        .border_1()
        .border_color(hsla(if focused { p.accent_border } else { c::FIELD_BORDER }))
        .when(!focused, |d| d.hover(|s| s.border_color(hsla(FIELD_BORDER_HOVER))))
        .bg(hsla(c::FIELD))
        .text_color(hsla(c::TEXT))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_track_maps_the_room_left_by_the_thumb() {
        // A 112 wide track: the thumb's centre runs from 6 to 106.
        assert_eq!(slider_value_at(6.0, 0.0, 112.0, 1.0, 101.0), 1.0);
        assert_eq!(slider_value_at(106.0, 0.0, 112.0, 1.0, 101.0), 101.0);
        assert_eq!(slider_value_at(56.0, 0.0, 112.0, 1.0, 101.0), 51.0);
        assert_eq!(slider_value_at(-50.0, 0.0, 112.0, 1.0, 101.0), 1.0);
    }

    #[test]
    fn keys_move_by_small_and_large_changes() {
        assert_eq!(slider_key_value("right", 90.0, 1.0, 100.0), Some(91.0));
        assert_eq!(slider_key_value("pageup", 95.0, 1.0, 100.0), Some(100.0));
        assert_eq!(slider_key_value("home", 50.0, 1.0, 100.0), Some(1.0));
        assert_eq!(slider_key_value("a", 50.0, 1.0, 100.0), None);
    }
}
