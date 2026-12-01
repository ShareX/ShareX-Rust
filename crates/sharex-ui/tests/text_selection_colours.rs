//! Text boxes draw their selection as ShareX's `TextBox` style does: the solid accent behind dark selected text
//! (`SelectionBrush` `ShareX.Brush.Accent.Start`, `SelectionForegroundBrush` `ShareX.Brush.Accent.Foreground`), not
//! GPUI Kit's own light theme selection at 30% under unchanged text (#696). It follows an accent changed while the app
//! runs.

use gpui::component::input::{Input, InputState, TextareaState};
use gpui::{div, AppContext as _, Context, Entity, Hsla, IntoElement, ParentElement as _, Render, Window};
use sharex_theme::{Rgba8, ThemeKind};
use sharex_ui::{text_selection, Theme};

struct Boxes {
    input: Entity<InputState>,
    area: Entity<TextareaState>,
}

impl Render for Boxes {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().child(Input::new(&self.input)).child(gpui::component::input::Textarea::new(&self.area))
    }
}

/// The colour of each text decoration on the box: the selected text's.
fn text_colours(decorations: &[gpui::component::input::TextDecoration]) -> Vec<(std::ops::Range<usize>, Option<Hsla>)> {
    decorations.iter().map(|d| (d.range.clone(), d.style.color)).collect()
}

#[gpui::test]
fn selection_is_the_accent_with_its_foreground(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        gpui::init(cx);
        Theme::init(cx, ThemeKind::Dark);
    });
    let (view, cx) = cx.add_window_view(|window, cx| Boxes {
        input: cx.new(|cx| InputState::new(window, cx).default_value("hash value")),
        area: cx.new(|cx| TextareaState::new(window, cx).default_value("one\ntwo")),
    });
    let (input, area) = view.read_with(cx, |v, _| (v.input.clone(), v.area.clone()));
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();

    let palette = cx.update(|_, cx| Theme::get(cx).palette.clone());
    let fill = text_selection::kit_selection(&palette);
    let text = text_selection::selected_text(&palette);
    assert_eq!(cx.update(|_, cx| gpui::component::Theme::global(cx).selection), fill, "the kit's selection is the solid accent");

    // Nothing selected: the text keeps its colour.
    cx.update(|window, cx| input.update(cx, |s, cx| s.focus(window, cx)));
    cx.run_until_parked();
    assert!(input.read_with(cx, |s, _| s.decorations().is_empty()));

    // Ctrl+A: the whole text in the accent foreground.
    cx.update(|window, cx| input.update(cx, |s, cx| s.select_all(window, cx)));
    cx.run_until_parked();
    assert_eq!(input.read_with(cx, |s, _| text_colours(s.decorations())), vec![(0..10, Some(text))]);

    // The focus moves on: the kit stops painting the selection, and the text goes back to its colour.
    cx.update(|window, cx| area.update(cx, |s, cx| s.focus(window, cx)));
    cx.run_until_parked();
    assert!(input.read_with(cx, |s, _| s.decorations().is_empty()));

    // A text area, selected backwards across a line break.
    cx.update(|_, cx| area.update(cx, |s, cx| s.set_selected_range_with_direction(1..6, true, cx)));
    cx.run_until_parked();
    assert_eq!(area.read_with(cx, |s, _| text_colours(s.decorations())), vec![(1..6, Some(text))]);

    // The accent changes while the selection shows: the fill and the text follow it.
    cx.update(|_, cx| cx.global_mut::<Theme>().palette = palette.clone().with_accent(Rgba8::rgb(0xE81123)));
    cx.run_until_parked();
    let red = cx.update(|_, cx| Theme::get(cx).palette.clone());
    assert_ne!(red.accent_start, palette.accent_start);
    assert_eq!(cx.update(|_, cx| gpui::component::Theme::global(cx).selection), text_selection::kit_selection(&red));
    assert_eq!(area.read_with(cx, |s, _| text_colours(s.decorations())), vec![(1..6, Some(text_selection::selected_text(&red)))]);
}

/// A selection with the window inactive: GPUI Kit paints no fill then (C# keeps drawing it), so the text keeps its
/// colour too, and gets the accent foreground back when the window is active again (`DIFFERENCES.md`).
#[gpui::test]
fn the_selection_hides_while_the_window_is_inactive(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        gpui::init(cx);
        Theme::init(cx, ThemeKind::Dark);
    });
    let (view, cx) = cx.add_window_view(|window, cx| Boxes {
        input: cx.new(|cx| InputState::new(window, cx).default_value("hash value")),
        area: cx.new(|cx| TextareaState::new(window, cx)),
    });
    let input = view.read_with(cx, |v, _| v.input.clone());
    cx.update(|window, _| window.activate_window());
    cx.update(|window, cx| input.update(cx, |s, cx| {
        s.focus(window, cx);
        s.select_all(window, cx);
    }));
    cx.run_until_parked();
    let text = cx.update(|_, cx| text_selection::selected_text(&Theme::get(cx).palette));
    assert_eq!(input.read_with(cx, |s, _| text_colours(s.decorations())), vec![(0..10, Some(text))]);

    cx.deactivate_window();
    cx.run_until_parked();
    assert!(input.read_with(cx, |s, _| s.decorations().is_empty()));

    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    assert_eq!(input.read_with(cx, |s, _| text_colours(s.decorations())), vec![(0..10, Some(text))]);
}

/// A masked box (a password): GPUI Kit draws no text decorations in it, so its dots keep the text colour on the accent
/// fill, where C# draws them in the accent foreground (`DIFFERENCES.md`).
#[gpui::test]
fn a_masked_box_keeps_its_dots_in_the_text_colour(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        gpui::init(cx);
        Theme::init(cx, ThemeKind::Dark);
    });
    let (view, cx) = cx.add_window_view(|window, cx| Boxes {
        input: cx.new(|cx| InputState::new(window, cx).masked(true).default_value("password123")),
        area: cx.new(|cx| TextareaState::new(window, cx)),
    });
    let input = view.read_with(cx, |v, _| v.input.clone());
    cx.update(|window, _| window.activate_window());
    cx.update(|window, cx| input.update(cx, |s, cx| {
        s.focus(window, cx);
        s.select_all(window, cx);
    }));
    cx.run_until_parked();
    assert_eq!(input.read_with(cx, |s, _| s.selected_range()), 0..11);
    assert!(input.read_with(cx, |s, _| s.decorations().is_empty()));
}
