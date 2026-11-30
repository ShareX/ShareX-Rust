//! `DialogBuilder`'s form kit (`UI/Dialogs/DialogBuilder.cs`: `Form`, `AddRow`, `AddFull`, `Number`, `SliderNumber`,
//! `Combo`), shared by both editors' dialogs as the C# Pixel editor's `Form` wraps it: a view of labelled rows, made in
//! the dialog's window (the body [`crate::dialogs::show`] asks for), whose values the caller reads from the cells it
//! passed in once the dialog closes.
//!
//! A row's control is a number box (`NumericUpDown`, with Fluent's spinner or without), a slider with its number box,
//! a check box, a combo box, a text box, a note, or any element. Changes run the row's listeners and the form's
//! (`ValueChanged`, `Form.Changed`), which may set other rows ([`FormView::set_number`]).

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui::component::input::{InputEvent, InputState, Textarea, TextareaState};
use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, App, AppContext, Context, Entity, Focusable, InteractiveElement, IntoElement, ParentElement, Pixels, Point, Render, SharedString,
    StatefulInteractiveElement, Styled, Subscription, Window, div, px,
};
use sharex_theme::Rgba8;
use sharex_theme::photo_editor::colors as c;
use sharex_ui::flyout::{FlyoutEntry, FlyoutMenu, Toggle};
use sharex_ui::{hsla, icon};

use crate::controls;

/// The grid's column and row spacing (`ColumnSpacing = 10`, `RowSpacing = 8`).
const COLUMN_GAP: f32 = 10.0;
const ROW_GAP: f32 = 8.0;
/// A spinner button's width, each with a 1px line before it (measured on the reference at 100%: the box 124 wide
/// with 55 for the text).
const SPIN_BUTTON: f32 = 33.0;
/// A disabled spinner button's fill (`RepeatButtonBackgroundDisabled` over the field).
const SPIN_DISABLED: Rgba8 = Rgba8::rgb(0x454545);

/// Runs on a change of a row or of the form, with the form to read and set.
pub type Listener = Rc<dyn Fn(&mut FormView, &mut Window, &mut Context<FormView>)>;
/// Draws a row's own element.
pub type Build = Rc<dyn Fn(&mut FormView, &mut Window, &mut Context<FormView>) -> AnyElement>;

/// A number box: its text, value cell and range.
struct Number {
    input: Entity<InputState>,
    value: Rc<Cell<i32>>,
    min: i32,
    max: i32,
    increment: i32,
    width: f32,
    spinner: bool,
    _subscription: Subscription,
}

/// A combo box's items and chosen one.
struct Combo {
    items: Vec<SharedString>,
    selected: Rc<Cell<usize>>,
    min_width: f32,
}

enum Control {
    Number(Number),
    Slider { number: Number, slider: controls::SliderState, focus: gpui::FocusHandle },
    Check { label: SharedString, value: Rc<Cell<bool>> },
    Combo(Combo),
    Text { input: Entity<InputState>, _subscription: Subscription },
    /// `Form.Text(multiline: true)`: lines that wrap, at least 80 high.
    TextArea { state: Entity<TextareaState>, _subscription: Subscription },
    Note(SharedString),
    /// A colour (ARGB) and the picker's title.
    Color { value: Rc<Cell<u32>>, title: SharedString },
    Element(Build),
}

struct Row {
    label: Option<SharedString>,
    control: Control,
    listeners: Vec<Listener>,
}

/// The form (`DialogBuilder.Form()`): an `Auto,*` grid, the labels in the first column.
pub struct FormView {
    rows: Vec<Row>,
    changed: Vec<Listener>,
    /// The open combo list and its row.
    menu: Option<(usize, Point<Pixels>, Entity<FlyoutMenu>)>,
    /// The first text box takes the keyboard with its text selected when the form first shows.
    focus_first: Option<Entity<InputState>>,
    /// The same for a multi-line first box.
    focus_first_area: Option<Entity<TextareaState>>,
    label_width: f32,
}

impl FormView {
    /// A form filled by `build`, in the dialog's window.
    pub fn build(window: &mut Window, cx: &mut App, build: impl FnOnce(&mut FormView, &mut Window, &mut Context<FormView>)) -> Entity<FormView> {
        cx.new(|cx| {
            let mut form = FormView { rows: Vec::new(), changed: Vec::new(), menu: None, focus_first: None, focus_first_area: None, label_width: 0.0 };
            build(&mut form, window, cx);
            form
        })
    }

    fn number_state(&mut self, value: Rc<Cell<i32>>, min: i32, max: i32, window: &mut Window, cx: &mut Context<FormView>) -> (Entity<InputState>, Subscription) {
        value.set(value.get().clamp(min, max));
        let input = cx.new(|cx| InputState::new(window, cx).default_value(value.get().to_string()));
        let index = self.rows.len();
        let subscription = cx.subscribe_in(&input, window, move |form: &mut FormView, input, e: &InputEvent, window, cx| match e {
            // Text that is a number takes the value, kept in the range (`NumericUpDown` coerces it).
            InputEvent::Change => {
                // Text that is a number in the range is the value; other text (C#'s decimal parse takes no NaN or
                // infinity, `NumericUpDown` no value out of its range) leaves it.
                if let Some(n) = form.parse_number(index, input.read(cx).value().trim()) {
                    form.take_number(index, n as i64, false, window, cx);
                }
            }
            // `OnLostFocus` shows the value again over text that wasn't one, or was out of the range.
            InputEvent::Blur => {
                if let Some(number) = form.number_at(index) {
                    let shown = number.value.get().to_string();
                    if input.read(cx).value().trim() != shown {
                        input.update(cx, |s, cx| s.set_value(shown, window, cx));
                    }
                }
                cx.notify();
            }
            _ => {}
        });
        (input, subscription)
    }

    /// `AddRow(label, Number(min, max, value, increment))`: a number box `width` wide, with Fluent's spinner on its
    /// right or without it (`ShowButtonSpinner`). Returns the row.
    #[allow(clippy::too_many_arguments)]
    pub fn number(&mut self, label: impl Into<SharedString>, min: i32, max: i32, value: Rc<Cell<i32>>, increment: i32, width: f32, spinner: bool, window: &mut Window, cx: &mut Context<FormView>) -> usize {
        let (input, subscription) = self.number_state(value.clone(), min, max, window, cx);
        self.push(Some(label.into()), Control::Number(Number { input, value, min, max, increment, width, spinner, _subscription: subscription }))
    }

    /// `AddRow(label, SliderNumber(min, max, value))`: a slider (at least 100, 6 in) and a 58 wide number box without
    /// a spinner, 8 apart, kept in step; the slider rounds to whole numbers.
    pub fn slider(&mut self, label: impl Into<SharedString>, min: i32, max: i32, value: Rc<Cell<i32>>, window: &mut Window, cx: &mut Context<FormView>) -> usize {
        let (input, subscription) = self.number_state(value.clone(), min, max, window, cx);
        let number = Number { input, value, min, max, increment: 1, width: 58.0, spinner: false, _subscription: subscription };
        let focus = cx.focus_handle().tab_stop(true);
        self.push(Some(label.into()), Control::Slider { number, slider: Default::default(), focus })
    }

    /// `AddFull(CheckBox)`.
    pub fn check(&mut self, label: impl Into<SharedString>, value: Rc<Cell<bool>>) -> usize {
        self.push(None, Control::Check { label: label.into(), value })
    }

    /// `AddRow(label, Combo(items, selected))`: at least 160 wide, stretched over the column.
    pub fn combo(&mut self, label: impl Into<SharedString>, items: Vec<SharedString>, selected: Rc<Cell<usize>>) -> usize {
        selected.set(selected.get().min(items.len().saturating_sub(1)));
        self.push(Some(label.into()), Control::Combo(Combo { items, selected, min_width: 160.0 }))
    }

    /// `AddRow(label, TextBox)` on one line: the first text box of a form takes the keyboard with its text selected.
    pub fn text(&mut self, label: impl Into<SharedString>, value: Rc<RefCell<String>>, window: &mut Window, cx: &mut Context<FormView>) -> usize {
        let input = cx.new(|cx| InputState::new(window, cx).default_value(value.borrow().clone()));
        let index = self.rows.len();
        let subscription = cx.subscribe_in(&input, window, move |form: &mut FormView, input, e: &InputEvent, window, cx| {
            if let InputEvent::Change = e {
                *value.borrow_mut() = input.read(cx).value().to_string();
                form.changed_row(index, window, cx);
            }
        });
        if self.rows.is_empty() {
            self.focus_first = Some(input.clone());
        }
        self.push(Some(label.into()), Control::Text { input, _subscription: subscription })
    }

    /// `AddRow(label, TextBox)` with `AcceptsReturn` (`Form.Text(..., multiline: true)`): lines that wrap, Enter a new
    /// line, at least 80 high; as the first box of a form it takes the keyboard with its text selected.
    pub fn text_area(&mut self, label: impl Into<SharedString>, value: Rc<RefCell<String>>, window: &mut Window, cx: &mut Context<FormView>) -> usize {
        // As tall as its lines, so the box can centre them (`VerticalContentAlignment = Center`, ShareX's `TextBox`
        // default) and grow with them past its minimum height.
        let state = cx.new(|cx| sharex_ui::text_area::centred(TextareaState::new(window, cx).soft_wrap(true), cx).default_value(value.borrow().clone()));
        let index = self.rows.len();
        let subscription = cx.subscribe_in(&state, window, move |form: &mut FormView, state, e: &InputEvent, window, cx| {
            if let InputEvent::Change = e {
                *value.borrow_mut() = state.read(cx).value().to_string();
                form.changed_row(index, window, cx);
            }
        });
        if self.rows.is_empty() {
            self.focus_first_area = Some(state.clone());
        }
        self.push(Some(label.into()), Control::TextArea { state, _subscription: subscription })
    }

    /// `Form.Color`: a 48 by 22 swatch of the colour (ARGB) over a checker, which opens the colour picker titled with
    /// the label.
    pub fn color(&mut self, label: impl Into<SharedString>, value: Rc<Cell<u32>>) -> usize {
        let label = label.into();
        self.push(Some(label.clone()), Control::Color { value, title: label })
    }

    /// A note across the form (`TextBlock.dim`, wrapped, at most 380 wide).
    pub fn note(&mut self, text: impl Into<SharedString>) -> usize {
        self.push(None, Control::Note(text.into()))
    }

    /// `AddRow(label, control)` with an element of the caller's.
    pub fn row(&mut self, label: impl Into<SharedString>, build: impl Fn(&mut FormView, &mut Window, &mut Context<FormView>) -> AnyElement + 'static) -> usize {
        self.push(Some(label.into()), Control::Element(Rc::new(build)))
    }

    /// `AddFull(control)` with an element of the caller's.
    pub fn full(&mut self, build: impl Fn(&mut FormView, &mut Window, &mut Context<FormView>) -> AnyElement + 'static) -> usize {
        self.push(None, Control::Element(Rc::new(build)))
    }

    fn push(&mut self, label: Option<SharedString>, control: Control) -> usize {
        self.rows.push(Row { label, control, listeners: Vec::new() });
        self.rows.len() - 1
    }

    /// Runs `f` when row `row` changes (`ValueChanged`, `IsCheckedChanged`, `SelectionChanged`).
    pub fn on_change(&mut self, row: usize, f: impl Fn(&mut FormView, &mut Window, &mut Context<FormView>) + 'static) {
        if let Some(r) = self.rows.get_mut(row) {
            r.listeners.push(Rc::new(f));
        }
    }

    /// Runs `f` when any row changes (`Form.Changed`).
    pub fn on_any_change(&mut self, f: impl Fn(&mut FormView, &mut Window, &mut Context<FormView>) + 'static) {
        self.changed.push(Rc::new(f));
    }

    fn number_at(&self, row: usize) -> Option<&Number> {
        match &self.rows.get(row)?.control {
            Control::Number(n) | Control::Slider { number: n, .. } => Some(n),
            _ => None,
        }
    }

    /// Text as number row `row`'s value: a finite number, rounded, within its range.
    fn parse_number(&self, row: usize, text: &str) -> Option<i32> {
        let number = self.number_at(row)?;
        let n = text.parse::<f64>().ok().filter(|n| n.is_finite())?;
        if n < number.min as f64 || n > number.max as f64 {
            return None;
        }
        // `Form.Number`'s `(int)(box.Value ?? value)` truncates a fraction; `Form.Slider` rounds it (`Math.Round`).
        let slider = matches!(self.rows.get(row).map(|r| &r.control), Some(Control::Slider { .. }));
        Some(if slider { n.round_ties_even() } else { n.trunc() } as i32)
    }

    /// A number row's value.
    pub fn number_value(&self, row: usize) -> i32 {
        self.number_at(row).map_or(0, |n| n.value.get())
    }

    /// A check row's value.
    pub fn checked(&self, row: usize) -> bool {
        match self.rows.get(row).map(|r| &r.control) {
            Some(Control::Check { value, .. }) => value.get(),
            _ => false,
        }
    }

    /// Sets a number row (`box.Value = v`), kept in its range; a change runs its listeners.
    pub fn set_number(&mut self, row: usize, value: i32, window: &mut Window, cx: &mut Context<FormView>) {
        self.take_number(row, value as i64, true, window, cx);
    }

    /// A number row takes `value` (clamped): its cell, its text when `show` (or when it was set from elsewhere), and
    /// its listeners when it changed.
    fn take_number(&mut self, row: usize, value: i64, show: bool, window: &mut Window, cx: &mut Context<FormView>) {
        let Some(number) = self.number_at(row) else { return };
        let value = value.clamp(number.min as i64, number.max as i64) as i32;
        let changed = number.value.get() != value;
        number.value.set(value);
        if show {
            let input = number.input.clone();
            input.update(cx, |s, cx| s.set_value(value.to_string(), window, cx));
        }
        if changed {
            self.changed_row(row, window, cx);
        }
        cx.notify();
    }

    /// Row `row` changed: its listeners, then the form's.
    fn changed_row(&mut self, row: usize, window: &mut Window, cx: &mut Context<FormView>) {
        let listeners: Vec<Listener> = self.rows.get(row).map(|r| r.listeners.clone()).unwrap_or_default();
        for f in listeners {
            f(self, window, cx);
        }
        for f in self.changed.clone() {
            f(self, window, cx);
        }
        cx.notify();
    }

    /// A number box's spin by its increment (Up, Down, the wheel while it has the keyboard, or its buttons).
    fn spin(&mut self, row: usize, up: bool, window: &mut Window, cx: &mut Context<FormView>) {
        let Some(number) = self.number_at(row) else { return };
        let delta = if up { number.increment } else { -number.increment };
        let next = number.value.get() as i64 + delta as i64;
        self.take_number(row, next, true, window, cx);
    }

    /// Opens the combo list of row `row` under its box.
    fn open_combo(&mut self, row: usize, at: Point<Pixels>, window: &mut Window, cx: &mut Context<FormView>) {
        let handle = window.window_handle();
        let Some(Control::Combo(combo)) = self.rows.get(row).map(|r| &r.control) else { return };
        let selected = combo.selected.get();
        let view = cx.entity().downgrade();
        let entries: Vec<FlyoutEntry> = combo
            .items
            .iter()
            .enumerate()
            .map(|(i, text)| {
                let view = view.clone();
                FlyoutEntry::item(text.to_string(), "", move |cx: &mut App| {
                    let view = view.clone();
                    cx.defer(move |cx| {
                        let _ = handle.update(cx, |_, window, cx| {
                            let _ = view.update(cx, |form, cx| {
                                form.menu = None;
                                if let Some(Control::Combo(combo)) = form.rows.get(row).map(|r| &r.control)
                                    && combo.selected.get() != i
                                {
                                    combo.selected.set(i);
                                    form.changed_row(row, window, cx);
                                }
                                cx.notify();
                            });
                        });
                    });
                })
                .toggle(Toggle::Radio(i == selected))
            })
            .collect();
        let close = view.clone();
        let look = crate::menu_bar::menu_look(cx);
        let menu = cx.new(move |_| {
            FlyoutMenu::new("form-combo-list", move |_| entries.clone(), move |_, cx| {
                let _ = close.update(cx, |form, cx| {
                    form.menu = None;
                    cx.notify();
                });
            })
            .look(look)
            .focused(selected)
            .priority(4)
        });
        self.menu = Some((row, at, menu));
        cx.notify();
    }

    /// The width of the labels' column: the widest label.
    fn measure_labels(&mut self, window: &mut Window) {
        let size = window.text_style().font_size.to_pixels(window.rem_size());
        let font = window.text_style().font();
        let mut widest = 0.0f32;
        for label in self.rows.iter().filter_map(|r| r.label.clone()) {
            let run = gpui::TextRun { len: label.len(), font: font.clone(), color: gpui::black(), background_color: None, underline: None, strikethrough: None };
            let line = window.text_system().shape_line(label, size, &[run], None);
            widest = widest.max(f32::from(line.width));
        }
        self.label_width = widest.ceil();
    }

    fn control(&mut self, index: usize, window: &mut Window, cx: &mut Context<FormView>) -> AnyElement {
        let id = |kind: &str| SharedString::from(format!("form-{kind}-{index}"));
        match &self.rows[index].control {
            Control::Number(number) => number_box(index, number, window, cx).into_any_element(),
            Control::Slider { number, slider, focus } => {
                let value = number.value.get() as f32;
                let (min, max) = (number.min as f32, number.max as f32);
                let view = cx.entity().downgrade();
                let slider = controls::slider(id("slider"), focus, slider, value, min, max, move |v, window, cx| {
                    let _ = view.update(cx, |form, cx| form.take_number(index, v.round() as i64, true, window, cx));
                }, cx);
                // `SliderNumber`'s `*,Auto` grid stretches over the column.
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(div().flex_1().min_w(px(100.0)).ml(px(6.0)).child(slider))
                    .child(number_box(index, number, window, cx))
                    .into_any_element()
            }
            Control::Check { label, value } => {
                let (label, checked, value) = (label.clone(), value.get(), value.clone());
                let view = cx.entity().downgrade();
                // Fluent's `CheckBox` is at least 32 high in a form.
                div()
                    .min_h(px(32.0))
                    .flex()
                    .items_center()
                    .child(controls::check_box(id("check"), label, checked, move |now, window, cx| {
                        value.set(now);
                        let _ = view.update(cx, |form, cx| form.changed_row(index, window, cx));
                    }))
                    .into_any_element()
            }
            Control::Combo(combo) => {
                let text = combo.items.get(combo.selected.get()).cloned().unwrap_or_default();
                controls::combo_box_fluent(id("combo"), text, combo.min_width)
                    .w_full()
                    .on_click(cx.listener(move |form, e: &gpui::ClickEvent, window, cx| {
                        let at = e.position();
                        form.open_combo(index, gpui::point(at.x, at.y), window, cx);
                    }))
                    .into_any_element()
            }
            Control::Text { input, .. } => {
                // Fluent's `TextBox` as the prompt draws it: 20 high, a 1px outline, a 2px accent one with the keyboard.
                let focused = input.read(cx).focus_handle(cx).is_focused(window);
                let accent = sharex_theme::photo_editor::palette(&sharex_ui::Theme::get(cx).palette).accent_border;
                div()
                    .w_full()
                    .h(px(20.0))
                    .rounded(px(2.0))
                    .bg(hsla(c::FIELD))
                    .text_color(hsla(c::TEXT))
                    .flex()
                    .items_center()
                    .map(|d| if focused { d.border_2().border_color(hsla(accent)).px(px(4.0)) } else { d.border_1().border_color(hsla(c::FIELD_BORDER)).px(px(5.0)) })
                    .child(sharex_ui::text_menu::input(
                        gpui::component::Sizable::with_size(sharex_ui::fields::input(input), gpui::component::Size::XSmall).h(px(16.0)),
                        input,
                    ))
                    .into_any_element()
            }
            Control::TextArea { state, .. } => {
                // The one-line box's frame, at least 80 high, the lines in its middle.
                let focused = state.read(cx).focus_handle(cx).is_focused(window);
                let accent = sharex_theme::photo_editor::palette(&sharex_ui::Theme::get(cx).palette).accent_border;
                let area = gpui::component::Sizable::with_size(Textarea::new(state).appearance(false), gpui::component::Size::XSmall).w_full();
                div()
                    .w_full()
                    .min_h(px(80.0))
                    .rounded(px(2.0))
                    .bg(hsla(c::FIELD))
                    .text_color(hsla(c::TEXT))
                    .flex()
                    .items_center()
                    .map(|d| if focused { d.border_2().border_color(hsla(accent)).px(px(4.0)).py(px(1.0)) } else { d.border_1().border_color(hsla(c::FIELD_BORDER)).px(px(5.0)).py(px(2.0)) })
                    .child(div().w_full().child(sharex_ui::text_menu::textarea(area, state)))
                    .into_any_element()
            }
            // The grid cell holds it to the form's width, where it wraps (`MaxWidth = 380` within the cell).
            Control::Note(text) => div().min_w_0().max_w(px(380.0)).text_color(hsla(c::TEXT_DIM)).child(text.clone()).into_any_element(),
            Control::Color { value, title } => {
                let argb = value.get();
                let fill = Rgba8 { r: (argb >> 16) as u8, g: (argb >> 8) as u8, b: argb as u8, a: (argb >> 24) as u8 };
                let (value, title) = (value.clone(), title.clone());
                let checker = gpui::canvas(
                    |_, _, _| (),
                    |b, _, window, _| {
                        let (w, h) = (f32::from(b.size.width), f32::from(b.size.height));
                        for y in 0..(h / 4.0).ceil() as i32 {
                            for x in 0..(w / 4.0).ceil() as i32 {
                                let color = if (x + y) % 2 == 0 { Rgba8::rgb(0xFFFFFF) } else { Rgba8::rgb(0xC8C8C8) };
                                let cell = gpui::Bounds::new(gpui::point(b.origin.x + px(x as f32 * 4.0), b.origin.y + px(y as f32 * 4.0)), gpui::size(px(4.0), px(4.0)));
                                window.paint_quad(gpui::fill(cell.intersect(&b), hsla(color)));
                            }
                        }
                    },
                )
                .absolute()
                .inset_0();
                div()
                    .id(id("color"))
                    .relative()
                    .flex_none()
                    .w(px(48.0))
                    .h(px(22.0))
                    .border_1()
                    .border_color(hsla(c::DIVIDER))
                    .cursor_pointer()
                    .child(div().relative().size_full().child(checker).child(div().absolute().inset_0().bg(hsla(fill))))
                    // `PointerPressed`: any button opens the picker over the dialog.
                    .on_any_mouse_down(cx.listener(move |_, _, window, cx| {
                        let owner = window.window_handle();
                        let view = cx.entity().downgrade();
                        let (value, argb) = (value.clone(), value.get());
                        let initial = crate::color_picker::Color::rgba((argb >> 16) as u8, (argb >> 8) as u8, argb as u8, (argb >> 24) as u8);
                        crate::color_picker::pick_color(owner, initial, &title, move |picked, cx| {
                            let Some(c) = picked else { return };
                            value.set((c.a as u32) << 24 | (c.r as u32) << 16 | (c.g as u32) << 8 | c.b as u32);
                            let _ = owner.update(cx, |_, window, cx| {
                                let _ = view.update(cx, |form, cx| form.changed_row(index, window, cx));
                            });
                        }, cx);
                    }))
                    .into_any_element()
            }
            Control::Element(build) => {
                let build = build.clone();
                build(self, window, cx)
            }
        }
    }
}

/// `NumericUpDown` in the editor's theme: the field, 22 high, `width` wide, the text 5 in, and with a spinner its two
/// 33px buttons on the right, each after a 1px line, with Fluent's chevrons; a button at its end of the range is
/// disabled.
fn number_box(index: usize, number: &Number, window: &mut Window, cx: &mut Context<FormView>) -> gpui::Stateful<gpui::Div> {
    let focus = number.input.read(cx).focus_handle(cx);
    let value = number.value.get();
    let (can_up, can_down) = (value < number.max, value > number.min);
    let mut frame = controls::field(&focus, window, cx)
        .id(SharedString::from(format!("form-number-{index}")))
        .flex_none()
        .w(px(number.width))
        .h(px(22.0))
        .overflow_hidden()
        // Up and Down spin before the input's own keys; Enter over text that isn't a value puts the value back and goes
        // no further, as `NumericUpDown` handles it when its commit fails, so the dialog's OK doesn't take it.
        .capture_key_down(cx.listener(move |form, e: &gpui::KeyDownEvent, window, cx| {
            let up = match e.keystroke.key.as_str() {
                "up" => true,
                "down" => false,
                "enter" => {
                    let Some(number) = form.number_at(index) else { return };
                    let input = number.input.clone();
                    let value = number.value.get();
                    if form.parse_number(index, input.read(cx).value().trim()).is_none() {
                        cx.stop_propagation();
                        input.update(cx, |s, cx| s.set_value(value.to_string(), window, cx));
                    }
                    return;
                }
                _ => return,
            };
            cx.stop_propagation();
            form.spin(index, up, window, cx);
        }))
        .on_scroll(cx.listener(move |form, e: &gpui::ScrollEvent, window, cx| {
            let focused = form.number_at(index).is_some_and(|n| n.input.read(cx).focus_handle(cx).is_focused(window));
            let (_, dy) = sharex_ui::wheel::notches(e.delta, e.modifiers.shift);
            if focused && dy != 0.0 {
                cx.stop_propagation();
                form.spin(index, dy > 0.0, window, cx);
            }
        }))
        .child(
            div().flex_1().min_w_0().child(sharex_ui::text_menu::input(
                gpui::component::Sizable::with_size(sharex_ui::fields::input(&number.input), gpui::component::Size::XSmall),
                &number.input,
            )),
        );
    if number.spinner {
        let button = |suffix: &str, glyph: &'static str, enabled: bool, up: bool, cx: &mut Context<FormView>| {
            div()
                .id(SharedString::from(format!("form-number-{index}-{suffix}")))
                .flex_none()
                .w(px(SPIN_BUTTON + 1.0))
                .h_full()
                .border_l_1()
                .border_color(hsla(c::FIELD_BORDER))
                .flex()
                .items_center()
                .justify_center()
                .when(!enabled, |d| d.bg(hsla(SPIN_DISABLED)))
                .when(enabled, |d| {
                    d.hover(|s| s.bg(hsla(c::HOVER))).on_click(cx.listener(move |form, _, window, cx| form.spin(index, up, window, cx)))
                })
                .child(icon(glyph, 16.0, if enabled { c::TEXT } else { c::TEXT_DIM }))
        };
        // The box's own padding stops at the spinner.
        frame = frame.pr_0().child(sharex_ui::text_menu::keeps_press(div().h_full().flex()).child(button("up", sharex_icons::app::SPINNER_UP, can_up, true, cx)).child(button(
            "down",
            sharex_icons::app::SPINNER_DOWN,
            can_down,
            false,
            cx,
        )));
    }
    frame
}

impl Render for FormView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(state) = self.focus_first_area.take() {
            state.update(cx, |s, cx| {
                s.focus(window, cx);
                s.select_all(window, cx);
            });
        }
        if let Some(input) = self.focus_first.take() {
            input.update(cx, |s, cx| {
                s.focus(window, cx);
                s.select_all(window, cx);
            });
        }
        self.measure_labels(window);
        let label_width = self.label_width;
        let rows: Vec<AnyElement> = (0..self.rows.len())
            .map(|i| {
                let control = self.control(i, window, cx);
                match self.rows[i].label.clone() {
                    Some(label) => div()
                        .flex()
                        .items_center()
                        .gap(px(COLUMN_GAP))
                        .child(div().flex_none().w(px(label_width)).whitespace_nowrap().child(label))
                        .child(div().flex_1().min_w_0().flex().child(control))
                        .into_any_element(),
                    None => div().flex().child(control).into_any_element(),
                }
            })
            .collect();
        let menu = self.menu.clone();
        div()
            .flex()
            .flex_col()
            .gap(px(ROW_GAP))
            .children(rows)
            .when_some(menu, |d, (_, at, menu)| {
                let view = cx.entity().downgrade();
                d.child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .child(sharex_ui::flyout::dismiss_layer(sharex_ui::dismiss::Kind::Popup, move |_, cx| {
                            let _ = view.update(cx, |form, cx| {
                                form.menu = None;
                                cx.notify();
                            });
                        }))
                        .child(gpui::deferred(gpui::anchored().position(at).snap_to_window_with_margin(px(4.0)).child(menu)).with_priority(4)),
                )
            })
    }
}
