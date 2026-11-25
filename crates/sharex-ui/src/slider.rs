//! A horizontal slider in the Fluent style ShareX uses (`Slider:horizontal` in `ControlStyles.axaml`): a 4px track,
//! filled in `Accent.Border` up to the value, and a 20px thumb in `Accent.Border` with a 4px `Control.Background` ring
//! that thins to 3px when hovered.

use crate::{hsla, Theme};
use gpui::{
    canvas, point, prelude::FluentBuilder, px, size, App, Bounds, Corners, DispatchPhase, Edges, ElementId, HitboxBehavior, IntoElement,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, RenderOnce, Styled, Window,
};
use sharex_theme::Rgba8;
use std::rc::Rc;

type OnChange = Rc<dyn Fn(f32, &mut Window, &mut App)>;

const THUMB: f32 = 20.0;
const TRACK: f32 = 4.0;

#[derive(IntoElement)]
pub struct Slider {
    id: ElementId,
    value: f32,
    min: f32,
    max: f32,
    step: f32,
    width: f32,
    height: f32,
    track: Option<Rgba8>,
    track_height: f32,
    /// Takes the width of its column (`*`) instead of `width`.
    fill: bool,
    on_change: Option<OnChange>,
}

impl Slider {
    pub fn new(id: impl Into<ElementId>, value: f32, min: f32, max: f32) -> Self {
        Self { id: id.into(), value, min, max, step: 1.0, width: 120.0, height: 32.0, track: None, track_height: TRACK, fill: false, on_change: None }
    }

    /// The values snap to multiples of `step` (`TickFrequency` with `IsSnapToTickEnabled`); 0 does not snap.
    pub fn step(mut self, step: f32) -> Self {
        self.step = step;
        self
    }

    pub fn width(mut self, w: f32) -> Self {
        self.width = w;
        self
    }

    /// Stretches over the space its row leaves it (a `*` grid column).
    pub fn fill(mut self) -> Self {
        self.fill = true;
        self
    }

    pub fn height(mut self, h: f32) -> Self {
        self.height = h;
        self
    }

    /// The color of the unfilled track (`Background`).
    pub fn track(mut self, color: Rgba8) -> Self {
        self.track = Some(color);
        self
    }

    /// The track's thickness (4 by default). Fluent's own template draws a 2px track.
    pub fn track_height(mut self, h: f32) -> Self {
        self.track_height = h;
        self
    }

    pub fn on_change(mut self, f: impl Fn(f32, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(f));
        self
    }
}

/// The value at a horizontal position: the thumb's centre travels from half a thumb in from each end.
pub fn value_at(x: f32, left: f32, width: f32, min: f32, max: f32, step: f32) -> f32 {
    let travel = (width - THUMB).max(1.0);
    let f = ((x - left - THUMB / 2.0) / travel).clamp(0.0, 1.0);
    let v = min + f * (max - min);
    let v = if step > 0.0 { min + ((v - min) / step).round() * step } else { v };
    v.clamp(min.min(max), max.max(min))
}

struct DragState {
    dragging: bool,
}

impl RenderOnce for Slider {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = Theme::get(cx).palette.clone();
        let state = window.use_keyed_state(self.id.clone(), cx, |_, _| DragState { dragging: false });
        let (value, min, max, step) = (self.value, self.min, self.max, self.step);
        let accent = p.accent_border;
        let track = self.track.unwrap_or(p.control_background_disabled);
        let ring = p.control_background;
        let on_change = self.on_change.clone();
        let track_height = self.track_height;
        let (fill, width) = (self.fill, self.width);
        canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |bounds: Bounds<Pixels>, hitbox, window, cx| {
                let w = f32::from(bounds.size.width);
                let left = f32::from(bounds.origin.x);
                let cy = bounds.origin.y + bounds.size.height / 2.0;
                let f = if max > min { ((value - min) / (max - min)).clamp(0.0, 1.0) } else { 0.0 };
                let thumb_x = left + THUMB / 2.0 + f * (w - THUMB).max(0.0);
                let track_bounds = Bounds::new(point(bounds.origin.x, cy - px(track_height / 2.0)), size(bounds.size.width, px(track_height)));
                let r = Corners::all(px(track_height / 2.0));
                window.paint_quad(gpui::quad(track_bounds, r, hsla(track), Edges::default(), gpui::transparent_black(), gpui::BorderStyle::Solid));
                let filled = Bounds::new(track_bounds.origin, size(px(thumb_x - left), px(track_height)));
                window.paint_quad(gpui::quad(filled, r, hsla(accent), Edges::default(), gpui::transparent_black(), gpui::BorderStyle::Solid));
                let hovered = hitbox.is_hovered(window) || state.read(cx).dragging;
                let ring_width = if hovered { 3.0 } else { 4.0 };
                let thumb = Bounds::new(point(px(thumb_x - THUMB / 2.0), cy - px(THUMB / 2.0)), size(px(THUMB), px(THUMB)));
                window.paint_quad(gpui::quad(thumb, Corners::all(px(THUMB / 2.0)), hsla(accent), Edges::all(px(ring_width)), hsla(ring), gpui::BorderStyle::Solid));
                window.set_cursor_style(gpui::CursorStyle::Arrow, &hitbox);

                let set = {
                    let on_change = on_change.clone();
                    move |x: f32, window: &mut Window, cx: &mut App| {
                        let v = value_at(x, left, w, min, max, step);
                        if let Some(f) = &on_change {
                            f(v, window, cx);
                        }
                    }
                };
                let hb = hitbox.clone();
                let st = state.clone();
                let set_down = set.clone();
                window.on_mouse_event(move |e: &MouseDownEvent, phase, window, cx| {
                    if phase == DispatchPhase::Bubble && e.button == MouseButton::Left && hb.is_hovered(window) {
                        st.update(cx, |s, _| s.dragging = true);
                        set_down(f32::from(e.position.x), window, cx);
                        cx.stop_propagation();
                    }
                });
                let st = state.clone();
                window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
                    if phase == DispatchPhase::Bubble && st.read(cx).dragging {
                        if e.pressed_button == Some(MouseButton::Left) {
                            set(f32::from(e.position.x), window, cx);
                        } else {
                            st.update(cx, |s, _| s.dragging = false);
                        }
                        window.refresh();
                    }
                });
                let st = state.clone();
                window.on_mouse_event(move |e: &MouseUpEvent, phase, window, cx| {
                    if phase == DispatchPhase::Bubble && e.button == MouseButton::Left && st.read(cx).dragging {
                        st.update(cx, |s, _| s.dragging = false);
                        window.refresh();
                    }
                });
            },
        )
        .map(|c| if fill { c.flex_1().min_w_0() } else { c.w(px(width)) })
        .h(px(self.height))
    }
}

#[cfg(test)]
mod tests {
    use super::value_at;

    #[test]
    fn values_follow_the_thumb_travel_and_snap() {
        // 120 wide: the thumb centre goes from 10 to 110.
        assert_eq!(value_at(10.0, 0.0, 120.0, 1.0, 30.0, 1.0), 1.0);
        assert_eq!(value_at(110.0, 0.0, 120.0, 1.0, 30.0, 1.0), 30.0);
        assert_eq!(value_at(60.0, 0.0, 120.0, 0.0, 100.0, 1.0), 50.0);
        assert_eq!(value_at(-50.0, 0.0, 120.0, 0.0, 100.0, 1.0), 0.0);
        assert_eq!(value_at(61.0, 0.0, 120.0, 0.0, 1.0, 0.01), 0.51);
    }
}
