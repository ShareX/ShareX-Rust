//! A text box paints its text in the colour of the box around it, not in GPUI Kit's theme foreground, which GPUI Kit
//! 0.11 and later give every `Input` and `Textarea`. ShareX leaves that theme light, so on the dark theme the text was
//! near black. Builds, and every other test, passed with that.

use gpui::component::input::{Input, InputState};
use gpui::prelude::FluentBuilder as _;
use gpui::{div, px, App, AppContext as _, Context, Entity, Hsla, IntoElement, ParentElement as _, Render, RenderOnce, Styled as _, Window};
use std::cell::Cell;
use std::rc::Rc;

/// Records the text colour the text box hands down to what is inside it, which its own text inherits too.
#[derive(IntoElement)]
struct Seen(Rc<Cell<Option<Hsla>>>);

impl RenderOnce for Seen {
    fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
        self.0.set(Some(window.text_style().color));
        div().w(px(8.0)).h(px(8.0))
    }
}

/// A text box in a box with its own text colour, as ShareX's frames are.
struct Boxed {
    state: Entity<InputState>,
    seen: Rc<Cell<Option<Hsla>>>,
    own: Option<Hsla>,
}

impl Render for Boxed {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let input = Input::new(&self.state).appearance(false).prefix(Seen(self.seen.clone())).when_some(self.own, |input, colour| input.text_color(colour));
        div().text_color(gpui::green()).child(sharex_ui::text_menu::input(input, &self.state))
    }
}

#[gpui::test]
fn text_takes_the_colour_of_the_box_around_it(cx: &mut gpui::TestAppContext) {
    cx.update(gpui::init);
    // A colour the text box sets itself, such as the Image Editor's on-canvas text, stays.
    for (own, expected) in [(None, gpui::green()), (Some(gpui::red()), gpui::red())] {
        let seen = Rc::new(Cell::new(None));
        let (_, cx) = cx.add_window_view({
            let seen = seen.clone();
            move |window, cx| Boxed { state: cx.new(|cx| InputState::new(window, cx)), seen, own }
        });
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert_eq!(seen.get(), Some(expected));
    }
}
