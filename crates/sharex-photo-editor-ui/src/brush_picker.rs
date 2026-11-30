//! `OptionsBuilder.BrushPicker`: the brush tools' preset button (the tip over its size, a chevron) and its flyout with
//! the Size and Hardness rows and the presets.

use std::collections::HashMap;
use std::sync::Arc;

use gpui::component::input::{Input, InputEvent, InputState};
use gpui::{
    canvas, deferred, div, px, AnyElement, AppContext, Context, Corners, ElementId, Entity, Focusable, InteractiveElement,
    IntoElement, ParentElement, RenderImage, StatefulInteractiveElement, Styled, Subscription, Window,
};
use sharex_icons::photo_editor as icons;
use sharex_l10n::{photo_editor as s, tr};
use sharex_photo_editor::resources::BrushPreset;
use sharex_photo_editor::tools::OptionValue;
use sharex_theme::photo_editor::colors as c;
use sharex_ui::{hsla, icon};

use crate::controls;
use crate::window::{tooltip, PhotoEditorWindow};

/// A `SliderNumber` row of the flyout: its number box and slider.
struct Row {
    input: Entity<InputState>,
    slider: controls::SliderState,
    slider_focus: gpui::FocusHandle,
    _subscription: Subscription,
}

/// The flyout's rows while it is open, and the tip pictures drawn so far.
#[derive(Default)]
pub(crate) struct BrushPickerState {
    pub(crate) open: bool,
    rows: Option<[Row; 2]>,
    tips: HashMap<String, Arc<RenderImage>>,
}

/// The flyout's two rows: `Size:` 1 to 2500 and `Hardness:` 0 to 100 (percent).
const SIZE: usize = 0;
const HARDNESS: usize = 1;
const RANGES: [(f64, f64, &str); 2] = [(1.0, 2500.0, "brushsize"), (0.0, 100.0, "brushhardness")];

impl BrushPickerState {
    /// The picture of `preset`'s tip in a `size` square at `scale`, drawn once.
    fn tip(&mut self, preset: &BrushPreset, size: f32, scale: f32) -> Option<Arc<RenderImage>> {
        let key = format!("{size}:{scale}:{}:{}:{}:{:?}:{}", preset.hardness, preset.roundness, preset.angle, preset.shape, preset.size.min(100.0));
        if let Some(image) = self.tips.get(&key) {
            return Some(image.clone());
        }
        let image = crate::thumbnails::to_image(&crate::brush_tip::render(preset, size, scale)?);
        self.tips.insert(key, image.clone());
        Some(image)
    }
}

/// A tip picture element, `size` square.
fn tip_element(image: Option<Arc<RenderImage>>, size: f32) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            if let Some(image) = image.clone() {
                let _ = window.paint_image(bounds, bounds, Corners::default(), image, 0, false);
            }
        },
    )
    .flex_none()
    .size(px(size))
}

impl PhotoEditorWindow {
    /// The button (`Button.icon`, padding 4,0, 30 high): the 18px tip over the size in 11px text, a 10px chevron 2
    /// after; a click opens the flyout under it from its left edge.
    pub(crate) fn brush_picker(&mut self, preset: BrushPreset, size: f32, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let scale = window.scale_factor();
        let tip = self.options.brush.tip(&preset, 18.0, scale);
        let open = self.options.brush.open;
        let flyout = open.then(|| self.brush_flyout(&preset, size, window, cx));
        // `StackPanel { Spacing = -2 }`: the tip centred, the size under it from the left. 31 high in the 30 high
        // button, it starts at the top (Avalonia rounds the -0.5 offset to 0).
        let tip_stack = div()
            .self_start()
            .flex()
            .flex_col()
            .child(div().flex().justify_center().child(tip_element(tip, 18.0)))
            .child(div().mt(px(-2.0)).text_size(px(11.0)).line_height(px(15.0)).child(crate::options_bar::format_number(size as f64, "0")));
        sharex_ui::a11y::button(div().id("pe-opt-brush"), tr(s::OptionsBuilder_BrushPresetPickerTip))
            .relative()
            .flex_none()
            .h(px(30.0))
            .px(px(4.0))
            .rounded(px(3.0))
            .flex()
            .items_center()
            .gap(px(2.0))
            .hover(|s| s.bg(hsla(c::HOVER)))
            .tooltip(tooltip(tr(s::OptionsBuilder_BrushPresetPickerTip)))
            .on_click(cx.listener(|v, _, _, cx| {
                if v.tools.busy {
                    return;
                }
                v.options.brush.open = true;
                cx.notify();
            }))
            .child(tip_stack)
            .child(icon(icons::CHEVRON_DOWN, 10.0, c::TEXT))
            .children(flyout)
            .into_any_element()
    }

    /// The flyout's rows, made when it opens with the tool's values.
    fn brush_rows(&mut self, preset: &BrushPreset, size: f32, window: &mut Window, cx: &mut Context<Self>) {
        if self.options.brush.rows.is_some() {
            return;
        }
        let values = [size as f64, (preset.hardness * 100.0) as f64];
        let size_row = brush_row_state(SIZE, values[SIZE], window, cx);
        let hardness_row = brush_row_state(HARDNESS, values[HARDNESS], window, cx);
        self.options.brush.rows = Some([size_row, hardness_row]);
    }

    /// Closes the flyout.
    pub(crate) fn close_brush_picker(&mut self) {
        self.options.brush.open = false;
        self.options.brush.rows = None;
    }

    /// `Flyout { Placement = BottomEdgeAlignedLeft }` of a 270 wide panel: the `Form()` rows, a divider and the
    /// presets 52 apart in a scroller at most 240 high, 8 between them.
    fn brush_flyout(&mut self, preset: &BrushPreset, size: f32, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        self.brush_rows(preset, size, window, cx);
        let values = [size as f64, (preset.hardness * 100.0) as f64];
        let labels = [tr(s::PropertiesPanel_SizeColon), tr(s::OptionsBuilder_HardnessColon)];
        // The `Auto` column: as wide as the wider label.
        let family = sharex_ui::Theme::get(cx).font_family;
        let label_width = labels.iter().map(|l| text_width(l, family, window)).fold(0.0, f32::max).ceil();
        let mut rows: Vec<AnyElement> = Vec::new();
        for which in [SIZE, HARDNESS] {
            rows.push(self.brush_row(which, labels[which], label_width, values[which], window, cx));
        }
        let scale = window.scale_factor();
        let presets: Vec<BrushPreset> = BrushPreset::defaults();
        let cells: Vec<AnyElement> = presets
            .into_iter()
            .enumerate()
            .map(|(n, p)| {
                let tip = self.options.brush.tip(&p, 30.0, scale);
                let name = p.name.clone();
                let label = crate::options_bar::format_number(p.size as f64, "0");
                div()
                    .size(px(52.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        sharex_ui::a11y::button(div().id(ElementId::named_usize("pe-brush-preset", n)), name.clone())
                            .size(px(50.0))
                            .p(px(4.0))
                            .rounded(px(3.0))
                            .flex()
                            .flex_col()
                            .items_center()
                            // The 44 high tip and size don't fit the 42 inside the padding: Avalonia gives no negative
                            // offset, so they start at the top.
                            .justify_start()
                            .hover(|s| s.bg(hsla(c::HOVER)))
                            .tooltip(tooltip(name))
                            .on_click(cx.listener(move |v, _, window, cx| {
                                // `set(preset.Clone())`, its size, then the flyout hides.
                                v.close_brush_picker();
                                v.set_tool_option("brush", OptionValue::Brush(p.clone()), window, cx);
                            }))
                            .child(tip_element(tip, 30.0))
                            .child(div().text_size(px(10.0)).line_height(px(14.0)).text_color(hsla(c::TEXT_DIM)).child(label)),
                    )
                    .into_any_element()
            })
            .collect();
        let panel = div()
            .w(px(270.0))
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(div().flex().flex_col().gap(px(8.0)).children(rows))
            .child(div().h(px(1.0)).bg(hsla(c::DIVIDER)))
            .child(div().id("pe-brush-presets").max_h(px(240.0)).overflow_y_scroll().child(div().flex().flex_wrap().children(cells)));
        div().absolute().top_full().left_0().child(
            deferred(
                gpui::anchored().snap_to_window_with_margin(px(4.0)).child(
                    div()
                        .id("pe-brush-flyout")
                        .occlude()
                        .p(px(crate::options_bar::FLYOUT_PADDING))
                        .rounded(px(3.0))
                        .border_1()
                        .border_color(hsla(c::GUTTER))
                        .bg(hsla(c::MENU))
                        .text_size(px(12.0))
                        .text_color(hsla(c::TEXT))
                        .child(panel),
                ),
            )
            .with_priority(4),
        )
    }

    /// A `Form()` row: the label (the `Auto` column, 10 before the control), then `SliderNumber`: the slider 6 in,
    /// at least 100 wide, and the 58 wide number box 8 after it.
    fn brush_row(&mut self, which: usize, label: &str, label_width: f32, value: f64, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(rows) = self.options.brush.rows.as_ref() else { return div().into_any_element() };
        let row = &rows[which];
        let (min, max, id) = RANGES[which];
        let (input, slider_state, slider_focus) = (row.input.clone(), row.slider.clone(), row.slider_focus.clone());
        let focus = input.read(cx).focus_handle(cx);
        let text = crate::options_bar::format_number(value, "0");
        if !focus.is_focused(window) && input.read(cx).value().trim() != text {
            input.update(cx, |s, cx| s.set_value(text, window, cx));
        }
        let view = cx.entity().downgrade();
        let handle = window.window_handle();
        let slider = controls::slider(ElementId::named_usize("pe-brush-slider", which), &slider_focus, &slider_state, value as f32, min as f32, max as f32, move |v, _, cx| {
            // `SliderNumber` rounds to whole numbers (step 1).
            let v = (v as f64).round();
            let view = view.clone();
            cx.defer(move |cx| {
                let _ = handle.update(cx, |_, window, cx| {
                    let _ = view.update(cx, |w, cx| w.set_tool_option(id, OptionValue::Number(v), window, cx));
                });
            });
        }, cx);
        let step = cx.listener(move |v, e: &gpui::KeyDownEvent, window, cx| {
            let up = match e.keystroke.key.as_str() {
                "up" => true,
                "down" => false,
                _ => return,
            };
            cx.stop_propagation();
            let next = (value + if up { 1.0 } else { -1.0 }).clamp(min, max);
            v.set_tool_option(id, OptionValue::Number(next), window, cx);
        });
        let number = controls::field(&focus, window, cx)
            .id(ElementId::named_usize("pe-brush-number", which))
            .flex_none()
            .w(px(58.0))
            .h(px(22.0))
            .pl(px(5.0))
            .pr(px(6.0))
            .overflow_hidden()
            .capture_key_down(step)
            .child(sharex_ui::text_menu::input(
                sharex_ui::a11y::text_input(Input::new(&input).appearance(false).px_0().h(px(20.0)).text_size(px(12.0)), label.to_owned()),
                &input,
            ));
        div()
            .flex()
            .items_center()
            .gap(px(10.0))
            .child(div().flex_none().w(px(label_width)).whitespace_nowrap().child(label.to_owned()))
            .child(div().flex_1().flex().items_center().gap(px(8.0)).child(div().flex_1().min_w(px(100.0)).ml(px(6.0)).child(slider)).child(number))
            .into_any_element()
    }
}

/// A row's number box and slider, the box handing typed numbers in the range to the tool (`NumericUpDown`: a number in
/// the range is the value at once).
fn brush_row_state(which: usize, value: f64, window: &mut Window, cx: &mut Context<PhotoEditorWindow>) -> Row {
    let (min, max, id) = RANGES[which];
    let input = cx.new(|cx| InputState::new(window, cx).default_value(crate::options_bar::format_number(value, "0")));
    let subscription = cx.subscribe_in(&input, window, move |v, input, e: &InputEvent, window, cx| match e {
        InputEvent::Change => {
            if let Ok(n) = input.read(cx).value().trim().parse::<f64>()
                && (min..=max).contains(&n)
            {
                v.set_tool_option(id, OptionValue::Number(n), window, cx);
            }
        }
        InputEvent::Blur => cx.notify(),
        _ => {}
    });
    Row { input, slider: controls::SliderState::default(), slider_focus: cx.focus_handle().tab_stop(true), _subscription: subscription }
}

/// The width of `text` in the editor's 12px font.
fn text_width(text: &str, family: &'static str, window: &mut Window) -> f32 {
    let font = gpui::font(family);
    let run = gpui::TextRun { len: text.len(), font, color: gpui::black(), background_color: None, underline: None, strikethrough: None };
    f32::from(window.text_system().shape_line(gpui::SharedString::from(text.to_owned()), px(12.0), &[run], None).width)
}
