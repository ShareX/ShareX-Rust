//! Ctrl+Z and Ctrl+Y in text boxes go through ShareX's undo steps (`sharex_ui::text_undo`), which take the steps
//! Avalonia's `TextBox` takes, not GPUI Kit's own history (#1299).

use gpui::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui::{div, AppContext as _, Context, Entity, EntityInputHandler as _, IntoElement, ParentElement as _, Render, VisualTestContext, Window};
use sharex_theme::ThemeKind;
use sharex_ui::{text_undo, Theme};
use std::{cell::RefCell, rc::Rc};

struct Boxes {
    input: Entity<InputState>,
    area: Entity<TextareaState>,
}

impl Render for Boxes {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().child(Input::new(&self.input)).child(Textarea::new(&self.area))
    }
}

/// The two boxes, the text box focused; `number` marks it as a number box in the update that creates it, as the
/// editors' panels do.
fn open<'a>(cx: &'a mut gpui::TestAppContext, text: &str, number: bool) -> (Entity<InputState>, Entity<TextareaState>, &'a mut VisualTestContext) {
    cx.update(|cx| {
        gpui::init(cx);
        Theme::init(cx, ThemeKind::Dark);
    });
    let text = text.to_string();
    let (view, cx) = cx.add_window_view(move |window, cx| {
        let input = cx.new(|cx| InputState::new(window, cx).default_value(text));
        if number {
            text_undo::number_box(&input, cx);
        }
        Boxes { input, area: cx.new(|cx| TextareaState::new(window, cx)) }
    });
    let (input, area) = view.read_with(cx, |v, _| (v.input.clone(), v.area.clone()));
    cx.update(|window, _| window.activate_window());
    cx.update(|window, cx| input.update(cx, |s, cx| s.focus(window, cx)));
    cx.run_until_parked();
    (input, area, cx)
}

fn text(input: &Entity<InputState>, cx: &mut VisualTestContext) -> String {
    input.read_with(cx, |s, _| s.value().to_string())
}

/// `keys` with `secondary` as Ctrl, or Cmd on macOS.
fn keys(keys: &str, cx: &mut VisualTestContext) -> String {
    let secondary = cx.update(|_, cx| text_undo::secondary(cx));
    keys.replace("secondary", secondary)
}

/// Presses `keys` and gives the text after each.
fn press(keys_: &[&str], input: &Entity<InputState>, cx: &mut VisualTestContext) -> Vec<String> {
    keys_
        .iter()
        .map(|k| {
            let k = keys(k, cx);
            cx.simulate_keystrokes(&k);
            cx.run_until_parked();
            text(input, cx)
        })
        .collect()
}

/// The issue's case: a box at 100 emptied and 47 typed in it undoes to 4, then empty, then 100, as C# does, and redoes
/// back. Each step reaches the box's subscribers as a change, as Avalonia's `TextChanged` reaches `NumericUpDown`.
#[gpui::test]
fn typing_undoes_a_character_at_a_time(cx: &mut gpui::TestAppContext) {
    let (input, _, cx) = open(cx, "100", false);
    let changes = Rc::new(RefCell::new(Vec::new()));
    cx.update(|_, cx| {
        let changes = changes.clone();
        cx.subscribe(&input, move |s, e: &InputEvent, cx| {
            if matches!(e, InputEvent::Change) {
                changes.borrow_mut().push(s.read(cx).value().to_string());
            }
        })
        .detach();
    });
    cx.update(|window, cx| input.update(cx, |s, cx| s.select_all(window, cx)));
    cx.simulate_keystrokes("backspace");
    cx.simulate_input("47");
    cx.run_until_parked();
    assert_eq!(text(&input, cx), "47");
    changes.borrow_mut().clear();

    assert_eq!(press(&["secondary-z", "secondary-z", "secondary-z", "secondary-z"], &input, cx), ["4", "", "100", "100"]);
    assert_eq!(*changes.borrow(), ["4", "", "100"]);
    assert_eq!(press(&["secondary-y", "secondary-shift-z", "secondary-y", "secondary-y"], &input, cx), ["", "4", "47", "47"]);
}

/// Backspace and Delete take a step on both sides; Space takes one before it.
#[gpui::test]
fn backspace_and_space_take_their_own_steps(cx: &mut gpui::TestAppContext) {
    let (input, _, cx) = open(cx, "", false);
    cx.simulate_input("ab");
    cx.simulate_keystrokes("space");
    cx.simulate_input("c");
    cx.simulate_keystrokes("backspace backspace");
    cx.run_until_parked();
    assert_eq!(text(&input, cx), "ab");
    let steps = press(&["secondary-z"; 7], &input, cx);
    assert_eq!(steps, ["ab ", "ab c", "ab ", "ab", "a", "", ""]);
}

/// Text set from code clears the steps (`TextMutationKind.ExternalReplacement`), and an undo after it does nothing.
#[gpui::test]
fn text_set_from_code_starts_the_steps_again(cx: &mut gpui::TestAppContext) {
    let (input, _, cx) = open(cx, "abc", false);
    cx.simulate_input("de");
    cx.run_until_parked();
    cx.update(|window, cx| input.update(cx, |s, cx| s.set_value("xyz", window, cx)));
    cx.run_until_parked();
    assert!(!cx.update(|_, cx| text_undo::can_undo(&input, cx)));
    assert_eq!(press(&["secondary-z"], &input, cx), ["xyz"]);
    cx.simulate_input("1");
    cx.run_until_parked();
    assert_eq!(press(&["secondary-z", "secondary-z"], &input, cx), ["xyz", "xyz"]);
}

/// A number box writes its text back when it is left, which clears its steps even when the text stays the same: an
/// emptied box left and typed in again undoes no further than empty (`NumericUpDown.OnLostFocus`).
#[gpui::test]
fn a_number_box_left_forgets_its_steps(cx: &mut gpui::TestAppContext) {
    let (input, area, cx) = open(cx, "100", true);
    cx.update(|window, cx| input.update(cx, |s, cx| s.select_all(window, cx)));
    cx.simulate_keystrokes("backspace");
    cx.run_until_parked();
    cx.update(|window, cx| area.update(cx, |s, cx| s.focus(window, cx)));
    cx.run_until_parked();
    cx.update(|window, cx| input.update(cx, |s, cx| s.focus(window, cx)));
    cx.simulate_input("47");
    cx.run_until_parked();
    assert_eq!(press(&["secondary-z", "secondary-z", "secondary-z"], &input, cx), ["4", "", ""]);
    // Enter writes it back too.
    cx.simulate_input("5");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(press(&["secondary-z"], &input, cx), ["5"]);
}

/// GPUI blurs a box when its window is deactivated, where Avalonia keeps the focus: a number box keeps its steps then.
#[gpui::test]
fn a_number_box_keeps_its_steps_when_its_window_is_deactivated(cx: &mut gpui::TestAppContext) {
    let (input, _, cx) = open(cx, "", true);
    cx.simulate_input("12");
    cx.run_until_parked();
    cx.deactivate_window();
    cx.run_until_parked();
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    assert_eq!(press(&["secondary-z", "secondary-z", "secondary-z"], &input, cx), ["1", "", ""]);
}

/// An IME composition's text is not the box's until it is committed: the steps before it stay, and the committed text
/// undoes to the text before the composition.
#[gpui::test]
fn an_ime_composition_takes_one_step_when_committed(cx: &mut gpui::TestAppContext) {
    let (input, _, cx) = open(cx, "", false);
    cx.simulate_input("ab");
    cx.run_until_parked();
    for marked in ["k", "ka"] {
        cx.update(|window, cx| input.update(cx, |s, cx| s.replace_and_mark_text_in_range(None, marked, None, window, cx)));
        cx.run_until_parked();
    }
    cx.update(|window, cx| input.update(cx, |s, cx| s.replace_text_in_range(None, "\u{304B}", window, cx)));
    cx.run_until_parked();
    assert_eq!(text(&input, cx), "ab\u{304B}");
    assert_eq!(press(&["secondary-z", "secondary-z", "secondary-z", "secondary-z"], &input, cx), ["ab", "a", "", ""]);
}

/// A text area takes the same steps, with Enter taking one before the line break it types.
#[gpui::test]
fn a_text_area_undoes_in_the_same_steps(cx: &mut gpui::TestAppContext) {
    let (_, area, cx) = open(cx, "", false);
    cx.update(|window, cx| area.update(cx, |s, cx| s.focus(window, cx)));
    cx.simulate_input("ab");
    cx.simulate_keystrokes("enter");
    cx.simulate_input("c");
    cx.run_until_parked();
    let mut steps = Vec::new();
    let undo = keys("secondary-z", cx);
    for _ in 0..5 {
        cx.simulate_keystrokes(&undo);
        cx.run_until_parked();
        steps.push(area.read_with(cx, |s, _| s.value().to_string()));
    }
    assert_eq!(steps, ["ab\n", "ab", "a", "", ""]);
}
