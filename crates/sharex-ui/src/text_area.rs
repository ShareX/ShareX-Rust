//! The frame of a multi-line `TextBox` ([`text_area_box`]), and where its text sits when the box is taller than the
//! text: the box's `VerticalContentAlignment` ([`VerticalContent`]).
//!
//! What the C# app does (Avalonia 12.1.6 and Fluent, decompiled): the `TextBox` template's `PART_ScrollViewer` fills
//! the box inside its padding, and holds a panel with the `TextPresenter` (and the placeholder), whose
//! `VerticalAlignment` is bound to the box's `VerticalContentAlignment`. The presenter is as tall as its lines
//! (`MeasureOverride` returns the `TextLayout`'s height, one line for empty text), so:
//! - `Top` puts the first line at the top of the box. Most of ShareX's multi-line boxes set it, by attribute or class.
//! - `Center`, ShareX's `TextBox` style's default (`ControlStyles.axaml`), puts the lines in the middle of the room
//!   inside the padding, and an empty box's caret in the middle too. As lines are added the text grows evenly up and
//!   down. Once the lines are taller than that room the presenter fills it, the first line is at the top, and the
//!   scroll viewer scrolls. A box with a `MinHeight` and no `Height` in a scroll viewer (Custom uploader settings'
//!   Request data) grows with its lines instead, and its section scrolls.
//! - The scroll viewer, not the presenter, takes a press in the room above or below centred lines: `TextBox` places
//!   the caret at the nearest point of the text (`TextLayout.HitTestPoint` takes the first or last line), as a press
//!   beside a short line does. A press in the padding focuses the box and leaves the caret ([`crate::text_menu`]).
//! - A caret that moves out of view is brought into it (`TextPresenter` asks its ancestors to bring the caret's line
//!   into view), so typing past the bottom of a box that grew scrolls its section along.
//!
//! Measured on the reference (#650), Request data (MinHeight 300, padding 7,4, Cascadia Mono 14, 16.27px lines): one
//! line's caret at y=439..455 in a 290px room from y=303, the text centred up to 17 lines, and the box 303, 320, 336
//! and 499 high for 18, 19, 20 and 30 lines.

use crate::fields::text_box_for;
use gpui::component::input::TextareaState;
use gpui::{
    div, prelude::FluentBuilder as _, px, App, Bounds, Div, Element, ElementId, Entity, Focusable as _, GlobalElementId,
    InspectorElementId, IntoElement, LayoutId, ParentElement as _, Pixels, Style, Styled as _, Window,
};
use sharex_theme::Palette;

/// Where a multi-line `TextBox`'s text sits when the box is taller than its lines: its `VerticalContentAlignment`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum VerticalContent {
    /// The first line at the top of the box, and the text area filling it.
    #[default]
    Top,
    /// The lines in the middle of the box, and the box growing with them once they are taller than it.
    Center,
}

/// A text area state for a [`VerticalContent::Center`] box: as tall as its lines (wrapped lines too), so the box can
/// centre it and grow with it.
pub fn centred(state: TextareaState) -> TextareaState {
    state.auto_grow(1, usize::MAX)
}

/// A multi-line `TextBox` frame ([`text_box_for`], with its focused look and its padding as a press target) holding
/// `text_area`, the [`crate::text_menu::textarea`] of `state`, laid out as `alignment` says. Set the box's padding
/// and size on what this returns.
///
/// - [`VerticalContent::Top`]: give the text area `h_full`, and the box a height; the text area scrolls inside it.
/// - [`VerticalContent::Center`]: make `state` with [`centred`], give the text area no height, and the box a
///   `min_h` (no `h`): the lines sit in the middle, and the box grows with them past its minimum height. `size` is
///   the text area's GPUI Kit size, whose editor padding at the left and right of the text is padding too, so a
///   press above or below it there focuses the box and leaves the caret as a press in the box's padding does. Use
///   `Size::XSmall`, which pads no editor above or below the text, and put the box's padding on the frame.
pub fn text_area_box(
    state: &Entity<TextareaState>,
    alignment: VerticalContent,
    size: gpui::component::Size,
    enabled: bool,
    p: &Palette,
    text_area: impl IntoElement,
    cx: &App,
) -> Div {
    let frame = text_box_for(&state.focus_handle(cx), enabled, p);
    match alignment {
        VerticalContent::Top => frame.items_start().child(text_area),
        VerticalContent::Center => {
            let inset = size.input_px();
            // Above and below the text: the room a press places the caret from, at the nearest point of the text.
            // They are the text area's siblings, so a press on the text area (its editor padding too) isn't theirs.
            let room = move || crate::text_menu::beside_text(div().flex_1().flex_basis(px(0.0)).mx(inset).when(enabled, |d| d.cursor_text()));
            frame
                .child(div().flex_1().min_w_0().self_stretch().flex().flex_col().child(room()).child(div().flex_none().w_full().child(text_area)).child(room()))
                .child(CaretReveal { state: state.clone() })
        }
    }
}

/// Where a text box's caret is, what is selected and how long its text is: a caret that moves (typing moves it too,
/// and Enter over a selected character moves it to the next line without changing its offset or the length) comes
/// into view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Caret {
    offset: usize,
    selection: (usize, usize),
    len: usize,
}

/// Whether the caret should come into view: it moved, or the text changed, since the last frame, in a box that has
/// the focus. The first frame a box is drawn in moves nothing.
fn reveals(last: Option<Caret>, now: Caret, focused: bool) -> bool {
    focused && last.is_some_and(|last| last != now)
}

/// The line the caret is on, `caret` being the bounds GPUI Kit gives for the empty range at the caret (its top left,
/// a line high): the whole width of the text area from the caret's line, as `TextBox` brings the caret's line into
/// view in its section.
fn caret_line(caret: Bounds<Pixels>, text_area: Bounds<Pixels>) -> Bounds<Pixels> {
    Bounds::new(gpui::point(text_area.origin.x, caret.origin.y), gpui::size(text_area.size.width, caret.size.height))
}

/// Brings the caret of a growing text box into view in its [`crate::focus::scroll_viewer`] when it moves. Its last
/// child, so the text area has been laid out for this frame when it runs.
struct CaretReveal {
    state: Entity<TextareaState>,
}

impl IntoElement for CaretReveal {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for CaretReveal {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some(ElementId::NamedInteger("sharex-caret-reveal".into(), self.state.entity_id().as_u64()))
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        let style = Style { position: gpui::Position::Absolute, ..Style::default() };
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(&mut self, id: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), window: &mut Window, cx: &mut App) {
        let Some(id) = id else { return };
        let state = self.state.read(cx);
        let selection = state.selected_range();
        let now = Caret { offset: state.cursor(), selection: (selection.start, selection.end), len: state.text().len() };
        let focused = state.focus_handle(cx).is_focused(window);
        let last = window.with_element_state::<Option<Caret>, _>(id, |last, _| (last.flatten(), Some(now)));
        if !reveals(last, now, focused) {
            return;
        }
        let state = self.state.read(cx);
        // The text area's own bounds (`text_bounds` moves with a horizontal scroll).
        let text_area = state.input_bounds();
        if let Some(caret) = state.range_to_bounds(&(now.offset..now.offset))
            && text_area.size.width > px(0.0)
        {
            crate::focus::bring_into_view(caret_line(caret, text_area), window);
        }
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), _: &mut (), _: &mut Window, _: &mut App) {}
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{point, size};

    #[test]
    fn the_caret_comes_into_view_when_it_moves_in_a_focused_box() {
        let at = |offset, len| Caret { offset, selection: (offset, offset), len };
        // Typing moves the caret and lengthens the text.
        assert!(reveals(Some(at(3, 10)), at(4, 11), true));
        // An arrow key moves the caret only.
        assert!(reveals(Some(at(3, 10)), at(9, 10), true));
        // Delete changes the text under a caret that stays.
        assert!(reveals(Some(at(3, 10)), at(3, 9), true));
        // Nothing moved: the user may have scrolled the section away, and it stays there.
        assert!(!reveals(Some(at(3, 10)), at(3, 10), true));
        // A box without the focus, or the first frame it is drawn in, moves nothing.
        assert!(!reveals(Some(at(3, 10)), at(4, 11), false));
        assert!(!reveals(None, at(4, 11), true));
        // Enter over a selected character: the caret goes to the next line, at the same offset in a text as long.
        let selected = Caret { offset: 4, selection: (3, 4), len: 10 };
        assert!(reveals(Some(selected), at(4, 10), true));
    }

    #[test]
    fn the_caret_line_spans_the_text_area() {
        let caret = Bounds::new(point(px(400.0), px(700.0)), size(px(0.0), px(16.27)));
        let text_area = Bounds::new(point(px(297.0), px(303.0)), size(px(782.0), px(488.0)));
        assert_eq!(caret_line(caret, text_area), Bounds::new(point(px(297.0), px(700.0)), size(px(782.0), px(16.27))));
    }
}
