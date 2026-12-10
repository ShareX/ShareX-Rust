//! The editor's movable top toolbar (`EditorBuiltInToolbars`): a drag handle before the File menu moves the main and
//! options toolbars together, kept inside the view; a double click puts them back. The offset is saved in
//! `TopToolbarOffsetX` and `TopToolbarOffsetY`.

use gpui::{div, px, AnyElement, Bounds, Context, InteractiveElement, IntoElement, MouseButton, MouseDownEvent, ParentElement, Pixels, Point, Size, StatefulInteractiveElement, Styled};
use sharex_l10n::{image_editor as s, tr};
use std::cell::Cell;
use std::rc::Rc;

/// The toolbar's offset and an ongoing drag.
#[derive(Default)]
pub struct TopToolbar {
    /// The offset the user chose; the drawn offset is clamped so the toolbar stays inside the view.
    pub offset: Point<f32>,
    drag: Option<Drag>,
    /// The toolbar's bounds without the offset, measured each frame.
    pub bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// The offset drawn in the last frame.
    pub drawn: Cell<Point<f32>>,
}

struct Drag {
    start_pointer: Point<Pixels>,
    start_offset: Point<f32>,
    before: Point<f32>,
}

impl TopToolbar {
    pub fn new(x: f64, y: f64) -> Self {
        let sanitize = |v: f64| if v.is_finite() { v as f32 } else { 0.0 };
        Self { offset: Point::new(sanitize(x), sanitize(y)), ..Default::default() }
    }

    /// The offset to draw at, clamped inside a view of `view` size (`ApplyTopToolbarOffset`).
    pub fn clamped(&self, view: Size<Pixels>) -> Point<f32> {
        let Some(b) = self.bounds.get() else { return Point::default() };
        let (left, top) = (f32::from(b.origin.x), f32::from(b.origin.y));
        let (w, h) = (f32::from(b.size.width), f32::from(b.size.height));
        let (vw, vh) = (f32::from(view.width), f32::from(view.height));
        if w <= 0.0 || vw <= 0.0 {
            return Point::default();
        }
        let x = self.offset.x.clamp((-left).min(0.0), (vw - left - w).max(0.0));
        let y = self.offset.y.clamp((-top).min(0.0), (vh - top - h).max(0.0));
        let drawn = Point::new(x, y);
        self.drawn.set(drawn);
        drawn
    }

    /// Docked to the top edge the toolbar keeps its flat top; anywhere else it has four round corners.
    pub fn floating(&self) -> bool {
        self.drawn.get().y > 0.0
    }

    pub fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// Starts a drag, or resets the offset on a double click. Returns whether the offset should be saved.
    pub fn mouse_down(&mut self, e: &MouseDownEvent) -> bool {
        if e.click_count >= 2 {
            self.drag = None;
            self.offset = Point::default();
            return true;
        }
        // Start from where the toolbar is drawn, which may be clamped inside the view. A drag that ends where it
        // started keeps the remembered offset, so a larger window can still restore it.
        self.drag = Some(Drag { start_pointer: e.position, start_offset: self.drawn.get(), before: self.offset });
        false
    }

    pub fn mouse_move(&mut self, position: Point<Pixels>) -> bool {
        let Some(d) = &self.drag else { return false };
        let delta = Point::new(f32::from(position.x - d.start_pointer.x), f32::from(position.y - d.start_pointer.y));
        self.offset = if delta == Point::default() { d.before } else { Point::new(d.start_offset.x + delta.x, d.start_offset.y + delta.y) };
        true
    }

    /// Ends a drag. Returns whether the offset changed and should be saved: where the toolbar ended up after clamping,
    /// not where the pointer was released.
    pub fn mouse_up(&mut self) -> bool {
        let Some(d) = self.drag.take() else { return false };
        if self.offset == d.before {
            return false;
        }
        self.offset = self.drawn.get();
        true
    }
}

/// The drag handle (`toolbar-drag-handle`: 14px wide, eight 2px dots in two columns, `Text.Secondary`, `Text` while
/// hovered).
pub fn drag_handle<V: 'static>(p: &sharex_theme::Palette, on_down: impl Fn(&mut V, &MouseDownEvent, &mut gpui::Window, &mut Context<V>) + 'static, cx: &mut Context<V>) -> AnyElement {
    let dots = |color: sharex_theme::Rgba8| {
        sharex_ui::vector::vector(
            format!(
                "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 6 14\" width=\"6\" height=\"14\"><path fill=\"{}\" d=\"M0,0h2v2h-2z M4,0h2v2h-2z M0,4h2v2h-2z M4,4h2v2h-2z M0,8h2v2h-2z M4,8h2v2h-2z M0,12h2v2h-2z M4,12h2v2h-2z\"/></svg>",
                sharex_ui::vector::svg_hex(color)
            ),
            6.0,
            14.0,
        )
    };
    let tip = tr(s::EditorBuiltInToolbars_MoveToolbar);
    div()
        .id("top-toolbar-drag-handle")
        .group("top-toolbar-drag-handle")
        .w(px(14.0))
        .flex_none()
        .self_stretch()
        .flex()
        .items_center()
        .justify_center()
        // `Cursor="SizeAll"`.
        .cursor(sharex_ui::cursor::size_all())
        .relative()
        .child(div().group_hover("top-toolbar-drag-handle", |d| d.invisible()).child(dots(p.text_secondary)))
        .child(div().absolute().inset_0().flex().items_center().justify_center().invisible().group_hover("top-toolbar-drag-handle", |d| d.visible()).child(dots(p.text)))
        .tooltip(move |window, cx| sharex_ui::tooltip::Tooltip::view(tip.into(), window, cx))
        .on_mouse_down(MouseButton::Left, cx.listener(move |this, e: &MouseDownEvent, window, cx| {
            cx.stop_propagation();
            on_down(this, e, window, cx);
        }))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{point, size};

    #[test]
    fn offset_stays_inside_the_view() {
        let t = TopToolbar::new(-5000.0, 300.0);
        t.bounds.set(Some(Bounds::new(point(px(100.0), px(0.0)), size(px(600.0), px(90.0)))));
        let d = t.clamped(size(px(800.0), px(600.0)));
        assert_eq!(d, Point::new(-100.0, 300.0));
        assert!(t.floating());
        let t = TopToolbar::new(f64::NAN, 0.0);
        assert_eq!(t.offset, Point::default());
    }

    /// A plain click on the handle, in a view too small for the remembered offset, keeps that offset for a larger view.
    #[test]
    fn a_click_on_the_handle_keeps_the_remembered_offset() {
        let mut t = TopToolbar::new(0.0, 5000.0);
        t.bounds.set(Some(Bounds::new(point(px(100.0), px(0.0)), size(px(600.0), px(90.0)))));
        assert_eq!(t.clamped(size(px(800.0), px(600.0))), Point::new(0.0, 510.0));
        let at = point(px(400.0), px(540.0));
        let down = MouseDownEvent { button: MouseButton::Left, position: at, modifiers: Default::default(), click_count: 1, first_mouse: false };
        assert!(!t.mouse_down(&down));
        assert!(t.mouse_move(at));
        assert!(!t.mouse_up(), "nothing to save");
        assert_eq!(t.offset, Point::new(0.0, 5000.0));
    }
}
