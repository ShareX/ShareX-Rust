//! `BrushesPanel` with a painting tool active: the tool's name, its brush in a `Form()` (Size, Hardness, Spacing,
//! Angle, Roundness, Size Jitter and Scatter as `SliderNumber`s), Square Tip and the pressure checks, New Brush
//! Preset and the presets, which a click puts on the tool.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{div, prelude::FluentBuilder, px, AnyElement, Context, ElementId, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled, Window};
use sharex_l10n::{photo_editor as s, tr};
use sharex_photo_editor::resources::{BrushPreset, BrushTipShape};
use sharex_photo_editor::tools::{BrushBase, ToolId};
use sharex_theme::photo_editor::colors as c;
use sharex_ui::hsla;

use crate::controls;
use crate::form::FormView;
use crate::window::PhotoEditorWindow;

/// The form's rows: label, range, and how a row's whole number maps to the brush.
const ROWS: [(sharex_l10n::Key, i32, i32); 7] = [
    (s::BrushesPanel_Size, 1, 2500),
    (s::BrushesPanel_Hardness, 0, 100),
    (s::BrushesPanel_Spacing, 1, 1000),
    (s::BrushesPanel_Angle, -180, 180),
    (s::BrushesPanel_Roundness, 5, 100),
    (s::BrushesPanel_SizeJitter, 0, 100),
    (s::BrushesPanel_Scatter, 0, 1000),
];

/// What the panel shows of the active painting tool.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct BrushView {
    pub tool: ToolId,
    pub name: &'static str,
    pub values: [i32; 7],
    pub square: bool,
    pub pressure_size: bool,
    pub pressure_opacity: bool,
    pub tip_name: String,
    pub size: f32,
}

/// The rows' values of a brush: the size, hardness, spacing, roundness, jitter and scatter as the boxes show them
/// (percent for the fractions), the angle in degrees.
pub(crate) fn row_values(b: &BrushBase) -> [i32; 7] {
    let pct = |v: f32| (v * 100.0).round() as i32;
    [b.size.round() as i32, pct(b.tip.hardness), pct(b.tip.spacing), b.tip.angle.round() as i32, pct(b.tip.roundness), pct(b.tip.size_jitter), pct(b.tip.scatter)]
}

/// A row's value put on the brush (`tool.Size = v`, `tool.Tip.Hardness = v / 100`, ...).
pub(crate) fn apply_row(b: &mut BrushBase, row: usize, v: i32) {
    let f = v as f32;
    match row {
        0 => b.size = f,
        1 => b.tip.hardness = f / 100.0,
        2 => b.tip.spacing = f / 100.0,
        3 => b.tip.angle = f,
        4 => b.tip.roundness = f / 100.0,
        5 => b.tip.size_jitter = f / 100.0,
        6 => b.tip.scatter = f / 100.0,
        _ => {}
    }
}

/// The form for one tool, and the values it was last given.
struct BrushForm {
    tool: ToolId,
    shown: [i32; 7],
    form: Entity<FormView>,
}

#[derive(Default)]
pub(crate) struct BrushesPanel {
    form: Option<BrushForm>,
}

impl PhotoEditorWindow {
    /// The panel: the tool's form, or with no painting tool active the hint and the presets.
    pub(crate) fn brushes_panel_view(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(brush) = self.active_brush() else {
            self.brushes.form = None;
            return self.brushes_panel(cx);
        };
        // `Refresh`: a form for another tool, or for values changed elsewhere (the options bar), is made again; a
        // change the form made itself keeps it, so a drag or typing goes on.
        let stale = self.brushes.form.as_ref().is_none_or(|f| f.tool != brush.tool || f.shown != brush.values);
        if stale {
            self.brushes.form = Some(self.make_brush_form(&brush, window, cx));
        }
        let form = self.brushes.form.as_ref().map(|f| f.form.clone());
        let check = |id: &'static str, label: &str, on: bool, set: fn(&mut BrushBase, bool), cx: &mut Context<Self>| {
            let view = cx.entity().downgrade();
            let handle = window.window_handle();
            let check = controls::check_box(id, label.to_owned(), on, move |value, _, cx| {
                let view = view.clone();
                cx.defer(move |cx| {
                    let _ = handle.update(cx, |_, window, cx| {
                        let _ = view.update(cx, |v, cx| v.edit_active_brush(window, cx, |b| set(b, value)));
                    });
                });
            });
            // A `CheckBox` in a `StackPanel` is Fluent's 32 high (the theme's `MinHeight` 20 doesn't take), the box
            // centred in it: measured 37 apart with the panel's spacing of 6.
            div().min_h(px(32.0)).flex().items_center().child(check).into_any_element()
        };
        let square = check("pe-brush-square", tr(s::BrushesPanel_SquareTip), brush.square, |b, on| b.tip.shape = if on { BrushTipShape::Square } else { BrushTipShape::Round }, cx);
        let pressure_size = check("pe-brush-pressure-size", tr(s::BrushesPanel_PressureSize), brush.pressure_size, |b, on| b.tip.pressure_size = on, cx);
        let pressure_flow = check("pe-brush-pressure-flow", tr(s::BrushesPanel_PressureFlow), brush.pressure_opacity, |b, on| b.tip.pressure_opacity = on, cx);
        let initial = format!("{} {}", brush.tip_name, crate::options_bar::format_number(brush.size as f64, "0"));
        let save = controls::button("pe-brush-save", tr(s::BrushesPanel_NewBrushPresetEllipsis), None)
            .self_start()
            .on_click(cx.listener(move |v, _, window, cx| v.new_brush_preset(initial.clone(), window, cx)));
        let presets = self.brush_preset_list(true, cx);
        let scroll = self.colors.brushes_scroll();
        let content = div()
            .id("pe-brushes")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&scroll)
            .child(
                // `Margin = 8` of the scroller's content: as padding, so the scroller's extent counts it (GPUI leaves
                // a child's margin out and would stop short of the last row).
                div()
                    .p(px(8.0))
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(brush.name))
                    .children(form)
                    .child(square)
                    .child(pressure_size)
                    .child(pressure_flow)
                    .child(save)
                    .child(presets),
            );
        sharex_ui::scroll_bar::ScrollBarExt::vertical_scroll_bar(div().relative().flex_1().min_h_0().flex().child(content), &scroll, cx).into_any_element()
    }

    /// The `Form()` of the seven `SliderNumber` rows with the tool's values; a change goes to the tool.
    fn make_brush_form(&mut self, brush: &BrushView, window: &mut Window, cx: &mut Context<Self>) -> BrushForm {
        let form_cells: [Rc<Cell<i32>>; 7] = std::array::from_fn(|i| Rc::new(Cell::new(brush.values[i])));
        let view = cx.entity().downgrade();
        let form = FormView::build(window, cx, move |form, window, fcx| {
            for (i, (label, min, max)) in ROWS.iter().enumerate() {
                let row = form.slider(tr(*label), *min, *max, form_cells[i].clone(), window, fcx);
                let (view, cell) = (view.clone(), form_cells[i].clone());
                form.on_change(row, move |_, window, cx| {
                    let value = cell.get();
                    let _ = view.update(cx, |v, cx| {
                        // The form made this change: it stays (its shown values follow).
                        if let Some(f) = v.brushes.form.as_mut() {
                            f.shown[i] = value;
                        }
                        v.edit_active_brush(window, cx, |b| apply_row(b, i, value));
                    });
                });
            }
        });
        // The boxes show the values clamped to their ranges; the tool keeps its own until a row changes it.
        BrushForm { tool: brush.tool, shown: brush.values, form }
    }

    /// `PresetList(tool)`: the presets as "name (size px)", at most 260 high; with a tool, a click puts the preset on
    /// it (its tip and size).
    pub(crate) fn brush_preset_list(&mut self, selectable: bool, cx: &mut Context<Self>) -> AnyElement {
        let presets = self.brush_presets.clone();
        let rows = presets.into_iter().enumerate().map(|(n, p)| {
            let text = format!("{} ({} px)", p.name, sharex_photo_editor::tools::dotnet_fixed(p.size, 0));
            // `ListBoxItem`: at least 22 high, padding 8,2, the text centred; Avalonia places it a pixel higher than
            // GPUI's centring, as measured, so the padding is 1 above and 3 below.
            div()
                .id(ElementId::named_usize("pe-brush-list", n))
                .min_h(px(22.0))
                .px(px(8.0))
                .pt(px(1.0))
                .pb(px(3.0))
                .flex()
                .items_center()
                .whitespace_nowrap()
                .when(selectable, |d| {
                    d.hover(|s| s.bg(hsla(c::HOVER))).on_click(cx.listener(move |v, _, window, cx| {
                        let preset = p.clone();
                        v.edit_active_brush(window, cx, move |b| {
                            b.size = preset.size;
                            b.tip = preset;
                        });
                    }))
                })
                .child(text)
        });
        div()
            .id("pe-brush-presets")
            .max_h(px(260.0))
            .overflow_y_scroll()
            .border_1()
            .border_color(hsla(c::FIELD_BORDER))
            .bg(hsla(c::DEEP))
            .children(rows)
            .into_any_element()
    }

    /// New Brush Preset: asks for a name (the tip's name and the size), then adds the tool's tip at its size.
    fn new_brush_preset(&mut self, initial: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.tools.busy {
            return;
        }
        let (handle, view) = (window.window_handle(), cx.entity().downgrade());
        crate::dialogs::prompt(
            handle,
            tr(s::EditorCommands_BrushName).to_owned(),
            tr(s::EditorCommands_NameColon).to_owned(),
            initial,
            move |name, cx| {
                let Some(name) = name.filter(|n| !n.trim().is_empty()) else { return };
                let _ = view.update(cx, |v, cx| {
                    if let Some(mut preset) = v.active_brush_tip() {
                        preset.0.name = name;
                        preset.0.size = preset.1;
                        v.brush_presets.push(preset.0);
                    }
                    cx.notify();
                });
            },
            cx,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_read_and_write_the_brush() {
        let mut b = BrushBase::default();
        b.size = 30.4;
        b.tip = BrushPreset { hardness: 0.25, spacing: 0.1, angle: -45.0, roundness: 0.5, size_jitter: 0.0, scatter: 1.5, ..BrushPreset::default() };
        assert_eq!(row_values(&b), [30, 25, 10, -45, 50, 0, 150]);
        for (row, v) in [(0, 120), (1, 80), (2, 25), (3, 90), (4, 20), (5, 10), (6, 300)] {
            apply_row(&mut b, row, v);
        }
        assert_eq!(row_values(&b), [120, 80, 25, 90, 20, 10, 300]);
    }
}
