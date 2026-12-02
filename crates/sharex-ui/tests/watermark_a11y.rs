//! A text box's watermark ([`sharex_ui::fields::watermark`]) reaches assistive technology as the input's placeholder,
//! as C#'s `PlaceholderText` reaches UI Automation as the box's `HelpText` (#1136), while GPUI Kit still draws no
//! placeholder of its own over it.

use gpui::base::test_support;
use gpui::component::input::{Input, InputState};
use gpui::{div, AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render, Role, Styled as _, Window};
use sharex_theme::ThemeKind;
use sharex_ui::Theme;

const NAME: &str = "Target hash";
const HINT: &str = "Paste a hash to compare";

struct Watermarked {
    state: Entity<InputState>,
}

impl Render for Watermarked {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let input = sharex_ui::a11y::text_input(Input::new(&self.state).appearance(false), NAME);
        div()
            .relative()
            .w(gpui::px(300.0))
            .h(gpui::px(40.0))
            .child(sharex_ui::text_menu::input(input, &self.state))
            .children(sharex_ui::fields::watermark(&self.state, HINT, 8.0, cx))
    }
}

/// The text input's node and the state's own placeholder after a frame.
fn input_node(cx: &mut gpui::VisualTestContext, state: &Entity<InputState>) -> (test_support::ElementSnapshot, String) {
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.update(|window, cx| {
        let nodes: Vec<_> = test_support::snapshots(window).into_iter().filter(|s| s.role() == Some(Role::TextInput)).collect();
        assert_eq!(nodes.len(), 1, "one text input node: {nodes:?}");
        (nodes[0].clone(), state.read(cx).presentation().placeholder().to_string())
    })
}

#[gpui::test]
fn the_watermark_is_the_inputs_placeholder_and_the_kit_draws_none(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        gpui::init(cx);
        Theme::init(cx, ThemeKind::Dark);
    });
    let (view, cx) = cx.add_window_view(|window, cx| Watermarked { state: cx.new(|cx| InputState::new(window, cx)) });
    let state = cx.update(|_, cx| view.read(cx).state.clone());
    cx.run_until_parked();

    let (node, own) = input_node(cx, &state);
    assert_eq!(node.label(), Some(NAME), "the box keeps its name");
    assert_eq!(node.placeholder(), Some(HINT), "the watermark is the node's placeholder");
    assert_eq!(own, "", "the state has no placeholder for the kit to draw");
    // The kit shapes the placeholder it draws as the editor's line; an empty line has no width.
    let drawn = cx.update(|_, cx| state.read(cx).range_to_bounds(&(0..HINT.len())).map(|b| b.size.width));
    assert_eq!(drawn, Some(gpui::px(0.0)), "the kit drew no placeholder");

    // A second frame finds it again: the watermark is noted every time the box is drawn.
    let (node, _) = input_node(cx, &state);
    assert_eq!(node.placeholder(), Some(HINT));

    let empty_path = node.path().to_vec();

    // With text in the box there is no watermark, and no placeholder (AccessKit would drop it anyway).
    cx.update(|window, cx| state.update(cx, |s, cx| s.set_value("abc123", window, cx)));
    let (node, own) = input_node(cx, &state);
    assert_eq!(node.placeholder(), None);
    assert_eq!(own, "");
    // The node keeps its identity as the box fills and empties, so a screen reader sees no focus change.
    assert_eq!(node.path(), empty_path.as_slice(), "the same node with text in the box");
    cx.update(|window, cx| state.update(cx, |s, cx| s.set_value("", window, cx)));
    let (node, _) = input_node(cx, &state);
    assert_eq!(node.placeholder(), Some(HINT));
    assert_eq!(node.path(), empty_path.as_slice(), "the same node once the box is empty again");
}
