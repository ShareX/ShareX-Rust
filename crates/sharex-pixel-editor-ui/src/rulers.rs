//! `Ruler`: the rulers along the top and left of the canvas, in sprite pixels, with the sprite's extent, the guides and
//! the pointer marked; dragging out of one adds a guide.

use gpui::{
    AnyElement, Bounds, ContentMask, Context, Corners, CursorStyle, DispatchPhase, Entity, HitboxBehavior, IntoElement, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, Point, Styled, Window, canvas, fill, point, px, size,
};
use sharex_l10n::{pixel_editor as s, tr};
use sharex_photo_editor_ui::text_image::text_image;
use sharex_pixel_editor::view::Guide;
use sharex_theme::photo_editor::colors as c;
use sharex_theme::pixel_editor::{colors as pc, metrics as pm};
use sharex_ui::hairline::line;
use sharex_ui::hsla;

use crate::window::PixelEditorWindow;

/// The tick steps, in sprite pixels (`Steps`).
const STEPS: [i32; 14] = [1, 2, 5, 10, 20, 25, 50, 100, 200, 250, 500, 1000, 2000, 5000];

/// A ruler's ticks: the numbered ones (where, value) and, for each, the ones after it up to the next (where, where
/// they start across the ruler).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Ticks {
    pub major: Vec<(f64, i32)>,
    pub minor: Vec<Vec<(f64, f64)>>,
}

/// `Render`'s ticks for a ruler `length` long: a numbered tick at least 48 screen pixels apart, and smaller ones
/// between when they are at least 4 apart; the middle one longer. Positions sit on pixel centres (`Math.Round` rounds
/// halves to even).
pub(crate) fn ticks(zoom: f64, pan: f64, length: f64) -> Ticks {
    let step = STEPS.iter().copied().find(|&s| s as f64 * zoom >= 48.0).unwrap_or(STEPS[STEPS.len() - 1]);
    let mut minor = if step >= 10 {
        step / if step % 25 == 0 && step >= 25 { 5 } else { 10 }
    } else if step >= 5 {
        1
    } else {
        0
    };
    if minor > 0 && minor as f64 * zoom < 4.0 {
        minor = if (step / 2) as f64 * zoom >= 4.0 { step / 2 } else { 0 };
    }
    let thickness = pm::RULER_SIZE as f64;
    let step_f = step as f64;
    let first = (-pan / zoom / step_f).floor() * step_f;
    let last = (length - pan) / zoom;
    let at = |v: f64| (pan + v * zoom).round_ties_even() + 0.5;
    let mut out = Ticks::default();
    let mut value = first;
    while value <= last {
        out.major.push((at(value), value as i32));
        let mut between = Vec::new();
        if minor > 0 {
            let mut sub = value + minor as f64;
            while sub < value + step_f - 0.001 {
                let from = thickness * if (sub - value - step_f / 2.0).abs() < 0.001 { 0.45 } else { 0.7 };
                between.push((at(sub), from));
                sub += minor as f64;
            }
        }
        out.minor.push(between);
        value += step_f;
    }
    out
}

/// What one ruler draws, from the window's state.
pub(crate) struct RulerFrame {
    pub vertical: bool,
    pub zoom: f64,
    pub pan: f64,
    /// The sprite's size along the ruler.
    pub size: i32,
    /// The guides across this ruler (sprite pixels).
    pub guides: Vec<i32>,
    /// The pointer, in sprite pixels (`SetMarker`).
    pub marker: Option<f64>,
}

/// The top (`vertical` false) or left ruler. It draws nothing but its background while no sprite is open.
pub(crate) fn element(owner: Entity<PixelEditorWindow>, vertical: bool, frame: Option<RulerFrame>) -> AnyElement {
    let thickness = pm::RULER_SIZE;
    let ruler = canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |bounds, hitbox, window, _| {
            window.with_content_mask(Some(ContentMask { bounds }), |window| {
                window.paint_quad(fill(bounds, hsla(pc::RULER_BACKGROUND)));
                if let Some(f) = &frame {
                    paint(f, bounds, window);
                }
                // The edge next to the canvas.
                let edge = if vertical {
                    Bounds::new(point(bounds.origin.x + bounds.size.width - px(1.0), bounds.origin.y), size(px(1.0), bounds.size.height))
                } else {
                    Bounds::new(point(bounds.origin.x, bounds.origin.y + bounds.size.height - px(1.0)), size(bounds.size.width, px(1.0)))
                };
                window.paint_quad(fill(edge, hsla(c::GUTTER)));
            });
            window.set_cursor_style(if vertical { CursorStyle::ResizeLeftRight } else { CursorStyle::ResizeUpDown }, &hitbox);
            let (o, h) = (owner.clone(), hitbox.clone());
            window.on_mouse_event(move |e: &MouseDownEvent, phase, window, cx| {
                if phase == DispatchPhase::Bubble && e.button == MouseButton::Left && h.is_hovered(window) && o.update(cx, |v, cx| v.ruler_press(vertical, e.position, cx)) {
                    cx.stop_propagation();
                }
            });
            let o = owner.clone();
            window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                if phase == DispatchPhase::Bubble {
                    o.update(cx, |v, cx| v.ruler_drag(e.position, cx));
                }
            });
            window.on_mouse_event(move |e: &MouseUpEvent, phase, _, cx| {
                if phase == DispatchPhase::Bubble {
                    owner.update(cx, |v, cx| v.ruler_release(e.position, cx));
                }
            });
        },
    );
    if vertical { ruler.w(px(thickness)).h_full().into_any_element() } else { ruler.h(px(thickness)).w_full().into_any_element() }
}

fn paint(f: &RulerFrame, bounds: Bounds<Pixels>, window: &mut Window) {
    let thickness = pm::RULER_SIZE;
    let (bx, by) = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
    let length = f32::from(if f.vertical { bounds.size.height } else { bounds.size.width }) as f64;
    // A line across the ruler at `at` (along it), from `from` to `to` across.
    let across = |window: &mut Window, at: f64, from: f32, to: f32, color| {
        if f.vertical {
            line(window, false, by + at as f32, bx + from, to - from, color);
        } else {
            line(window, true, bx + at as f32, by + from, to - from, color);
        }
    };
    // The extent of the sprite.
    let (start, end) = (f.pan as f32, (f.pan + f.size as f64 * f.zoom) as f32);
    let extent = if f.vertical {
        Bounds::new(point(px(bx), px(by + start)), size(px(thickness), px(end - start)))
    } else {
        Bounds::new(point(px(bx + start), px(by)), size(px(end - start), px(thickness)))
    };
    window.paint_quad(fill(extent, hsla(pc::RULER_SPRITE)));
    let t = ticks(f.zoom, f.pan, length);
    let scale = window.scale_factor();
    // Each number, then the ticks up to the next, so a tick crossing the next number is drawn under it.
    for (&(at, value), between) in t.major.iter().zip(&t.minor) {
        across(window, at, 0.0, thickness, pc::RULER_TICK);
        if let Some((image, w, h)) = text_image(&value.to_string(), pm::RULER_LABEL_SIZE, pc::RULER_TICK, f.vertical, scale) {
            let (w, h) = (w as f32 / scale, h as f32 / scale);
            // Horizontal: right of the tick at the top. Vertical: turned a quarter left, ending 2px above the tick.
            // The offsets are measured against captures of the reference (the digits' centroids within a quarter
            // pixel), not taken from its `CreateTranslation(2, at - 2)`: our glyph images sit differently in their
            // box than Avalonia's text does.
            let at = at as f32;
            let place = if f.vertical { point(px(bx + 1.0), px(by + at - 2.0 - h + 1.0)) } else { point(px(bx + at + 2.0), px(by + 1.0)) };
            let b = Bounds::new(place, size(px(w), px(h)));
            let _ = window.paint_image(b, b, Corners::default(), image, 0, false);
        }
        for &(at, from) in between {
            across(window, at, from as f32, thickness, pc::RULER_TICK);
        }
    }
    let mark = |v: f64| (f.pan + v * f.zoom).round_ties_even() + 0.5;
    for &g in &f.guides {
        across(window, mark(g as f64), 0.0, thickness, pc::GUIDE);
    }
    if let Some(m) = f.marker {
        across(window, mark(m), 0.0, thickness, pc::RULER_MARKER);
    }
}

/// A guide being dragged out of a ruler: the view it belongs to and its index in the view's guides.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct GuideDrag {
    pub view: u64,
    pub index: usize,
    /// A vertical guide (dragged out of the left ruler, or taken on the canvas).
    pub vertical: bool,
    /// Taken on the canvas by the Move tool (`_guideDrag`), rather than dragged out of a ruler.
    pub canvas: bool,
}

impl PixelEditorWindow {
    /// What each ruler draws: the view's zoom and pan along it, the guides across it and the pointer.
    pub(crate) fn ruler_frames(&self) -> (Option<RulerFrame>, Option<RulerFrame>) {
        let Some(view) = self.editor.view() else { return (None, None) };
        let (pan, zoom) = (view.pan(), view.zoom());
        let marker = self.canvas.marker;
        let frame = |vertical: bool| RulerFrame {
            vertical,
            zoom,
            pan: if vertical { pan.1 } else { pan.0 },
            size: if vertical { view.sprite.height() } else { view.sprite.width() },
            // A horizontal ruler marks the vertical guides, the lines across it.
            guides: view.guides.iter().filter(|g| g.vertical != vertical).map(|g| g.position).collect(),
            marker: marker.map(|m| if vertical { m.1 } else { m.0 }),
        };
        (Some(frame(false)), Some(frame(true)))
    }

    /// `OnPointerPressed`: a guide starts where the pointer is. A horizontal ruler makes horizontal guides.
    fn ruler_press(&mut self, vertical: bool, at: Point<Pixels>, cx: &mut Context<Self>) -> bool {
        let Some(view) = self.editor.view_mut() else { return false };
        view.guides.push(Guide { vertical, position: 0 });
        self.ruler_drag = Some(GuideDrag { view: view.id(), index: view.guides.len() - 1, vertical, canvas: false });
        self.ruler_drag(at, cx);
        true
    }

    /// `Drag`: the guide follows the pointer, to the nearest pixel edge, with its position in the status bar.
    fn ruler_drag(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(drag) = self.ruler_drag else { return };
        let (x, y) = self.canvas_point(at);
        let Some(view) = self.editor.view_mut().filter(|v| v.id() == drag.view) else { return };
        let (dx, dy) = view.to_document(x, y);
        let Some(guide) = view.guides.get_mut(drag.index) else { return };
        guide.position = (if guide.vertical { dx } else { dy }).round_ties_even() as i32;
        let text = tr(s::Ruler_GuideAt).replace("{0}", &guide.position.to_string());
        self.set_status(Some(text));
        cx.notify();
    }

    /// `OnPointerReleased`: a guide let go over a ruler, or outside the canvas, is dropped.
    fn ruler_release(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(drag) = self.ruler_drag.take() else { return };
        let (x, y) = self.canvas_point(at);
        let g = self.canvas.geometry.get();
        let outside = x < 0.0 || y < 0.0 || x > g.width as f64 || y > g.height as f64;
        if outside
            && let Some(view) = self.editor.view_mut().filter(|v| v.id() == drag.view)
            && drag.index < view.guides.len()
        {
            view.guides.remove(drag.index);
        }
        // The canvas's guide drag clears the status (`SetStatus(null)`); a ruler's leaves it.
        if drag.canvas {
            self.set_status(None);
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::ticks;

    #[test]
    fn ticks_are_48_pixels_apart_with_smaller_ones_between() {
        // At 600%: steps of 10 (60px) with a tick every pixel (6px), the fifth one longer.
        let t = ticks(6.0, 0.0, 130.0);
        assert_eq!(t.major, vec![(0.5, 0), (60.5, 10), (120.5, 20)]);
        assert_eq!(t.minor.iter().map(Vec::len).collect::<Vec<_>>(), [9, 9, 9]);
        assert_eq!(t.minor[0][0], (6.5, 18.0 * 0.7));
        assert_eq!(t.minor[0][4], (30.5, 18.0 * 0.45));
        // At 100%: steps of 50, a tick every 10; at 25%: steps of 200, a tick every 40 (10px).
        let t = ticks(1.0, 0.0, 100.0);
        assert_eq!(t.major, vec![(0.5, 0), (50.5, 50), (100.5, 100)]);
        assert_eq!(t.minor.concat()[..4].iter().map(|m| m.0).collect::<Vec<_>>(), [10.5, 20.5, 30.5, 40.5]);
        let t = ticks(0.25, 0.0, 100.0);
        assert_eq!(t.major, vec![(0.5, 0), (50.5, 200), (100.5, 400)]);
        assert_eq!(t.minor.concat()[..4].iter().map(|m| m.0).collect::<Vec<_>>(), [10.5, 20.5, 30.5, 40.5]);
        // Scrolled: the first numbered tick is the one at or before the ruler's start.
        let t = ticks(2.0, -45.0, 100.0);
        assert_eq!(t.major[0], (-44.5, 0));
        let t = ticks(6.0, 10.0, 130.0);
        assert_eq!(t.major[0], (-49.5, -10));
        // At 1600%: steps of 5 (80px), a tick every pixel.
        let t = ticks(16.0, 0.0, 100.0);
        assert_eq!(t.major[..2], [(0.5, 0), (80.5, 5)]);
        assert_eq!(t.minor.concat()[..4].iter().map(|m| m.0).collect::<Vec<_>>(), [16.5, 32.5, 48.5, 64.5]);
    }
}
