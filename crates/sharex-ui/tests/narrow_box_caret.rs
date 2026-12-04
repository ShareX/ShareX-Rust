//! A digit typed into a narrow box shows in full (#1389). GPUI Kit keeps a left-aligned input's caret 10px inside its
//! right edge and scrolls the text left to make room, so in the Image combiner's number boxes (12px for the text at the
//! window's size) a typed digit was pushed out to the left and only a sliver of it showed, on every platform.

use gpui::component::input::InputState;
use gpui::{div, px, AppContext as _, Context, Entity, IntoElement, ParentElement as _, Pixels, Render, Styled as _, Window};

/// A text box `width` wide, as ShareX's frames hold one.
struct Slot {
    state: Entity<InputState>,
    width: f32,
}

impl Render for Slot {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().flex().child(div().w(px(self.width)).child(sharex_ui::text_menu::input(sharex_ui::fields::input(&self.state), &self.state)))
    }
}

/// Types `text` into a fresh box `width` wide and gives where GPUI Kit lays out its text: the scroll, and the caret's
/// right edge from the slot's left.
fn type_into(width: f32, text: &str, cx: &mut gpui::TestAppContext) -> (Pixels, Pixels) {
    let (view, cx) = cx.add_window_view(move |window, cx| Slot { state: cx.new(|cx| InputState::new(window, cx)), width });
    let state = cx.update(|_, cx| view.read(cx).state.clone());
    cx.update(|window, cx| state.update(cx, |s, cx| s.focus(window, cx)));
    cx.run_until_parked();
    cx.simulate_input(text);
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.update(|_, cx| {
        let s = state.read(cx);
        assert_eq!(s.value().as_ref(), text);
        let caret = s.prepaint_caret_geometry().expect("the box was laid out");
        let slot_left = caret.input_bounds().left();
        (caret.scroll_offset().x, caret.cursor_bounds().right() - slot_left)
    })
}

#[gpui::test]
fn a_digit_in_a_narrow_box_is_not_scrolled(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        gpui::init(cx);
        sharex_ui::Theme::init(cx, sharex_theme::ThemeKind::Dark);
    });
    let (scroll, caret) = type_into(12.0, "8", cx);
    assert_eq!(scroll, px(0.0), "the digit fits: nothing scrolls (caret at {caret:?})");
    assert!(caret <= px(12.0), "the caret shows: {caret:?}");
}

#[gpui::test]
fn a_text_longer_than_its_box_scrolls_to_show_the_caret_at_the_edge(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        gpui::init(cx);
        sharex_ui::Theme::init(cx, sharex_theme::ThemeKind::Dark);
    });
    let (scroll, caret) = type_into(30.0, "123456789012", cx);
    assert!(scroll < px(0.0), "the text is wider than the box: it scrolls");
    // The caret's right edge is the slot's, not 10px inside it.
    assert!((caret - px(30.0)).abs() < px(0.5), "the caret ends at the slot's edge: {caret:?}");
}
