//! The adjustment editors (#122 part 8a, `Dialogs/AdjustmentEditor.cs`) and Image > Adjustments' dialogs
//! (`AdjustmentDialogAsync`, with a live preview): one form per adjustment kind, used by the dialog and by the
//! Properties panel for an adjustment layer. Levels, Curves, Color Lookup, Match Color, Replace Color and HDR Toning
//! have editors of their own, which come with parts 8b and 8c.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use gpui::prelude::*;
use gpui::{AnyElement, App, Context, SharedString, Window, WindowHandle, div, px};
use sharex_l10n::{Key, photo_editor as s, tr};
use sharex_photo_editor::adjustment::{AdjustmentKind, AdjustmentSettings};
use sharex_photo_editor::color::Color;
use sharex_photo_editor::geometry::RectI;
use sharex_photo_editor::imaging::adjustments;
use sharex_photo_editor::layer::LayerContent;
use sharex_photo_editor::resources::{FOREGROUND_TO_BACKGROUND, GradientDefinition};
use sharex_ui::hsla;

use crate::form::FormView;
use crate::window::PhotoEditorWindow;

/// What a change in the editor runs (`changed`).
pub(crate) type Changed = Rc<dyn Fn(&mut App)>;

/// The kinds whose editor this part has.
pub(crate) const PORTED_KINDS: [AdjustmentKind; 14] = [
    AdjustmentKind::BrightnessContrast,
    AdjustmentKind::Exposure,
    AdjustmentKind::Vibrance,
    AdjustmentKind::HueSaturation,
    AdjustmentKind::ColorBalance,
    AdjustmentKind::BlackAndWhite,
    AdjustmentKind::PhotoFilter,
    AdjustmentKind::ChannelMixer,
    AdjustmentKind::Posterize,
    AdjustmentKind::Threshold,
    AdjustmentKind::GradientMap,
    AdjustmentKind::SelectiveColor,
    AdjustmentKind::Invert,
    AdjustmentKind::Desaturate,
];

/// The kind of an Image > Adjustments command with a dialog this part has (`image.adjust.<Kind>`, not Invert or
/// Desaturate, which apply at once).
pub(crate) fn dialog_kind(id: &str) -> Option<AdjustmentKind> {
    let kind = AdjustmentKind::from_id(id.strip_prefix("image.adjust.")?)?;
    (PORTED_KINDS.contains(&kind) && !matches!(kind, AdjustmentKind::Invert | AdjustmentKind::Desaturate)).then_some(kind)
}

/// The window the editor's colour pickers and gradient editor answer to, and the colours a new gradient starts from.
#[derive(Clone)]
pub(crate) struct Host {
    pub editor: WindowHandle<PhotoEditorWindow>,
    pub foreground: Color,
    pub background: Color,
}

/// `HistogramControl`: the 256 levels as bars, scaled to the third-highest count.
fn histogram(values: [i32; 256], height: f32) -> AnyElement {
    gpui::canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            window.paint_quad(gpui::fill(bounds, hsla(sharex_theme::Rgba8::rgb(0x202020))));
            let mut sorted = values;
            sorted.sort_unstable_by(|a, b| b.cmp(a));
            let max = (sorted[2]).max(1) as f32;
            let bar = f32::from(bounds.size.width) / 256.0;
            for (i, v) in values.iter().enumerate() {
                let h = (*v as f32 / max).min(1.0) * f32::from(bounds.size.height);
                let origin = gpui::point(bounds.origin.x + px(i as f32 * bar), bounds.origin.y + bounds.size.height - px(h));
                window.paint_quad(gpui::fill(gpui::Bounds::new(origin, gpui::size(px(bar.max(1.0)), px(h))), hsla(sharex_theme::Rgba8::rgb(0xB0B0B0))));
            }
        },
    )
    .w_full()
    .min_w(px(256.0))
    .h(px(height))
    .into_any_element()
}

/// `AdjustmentEditor.Build`: the form for `settings`' kind, `changed` after every change. `histograms` are the image's
/// (`histogramSource`).
pub(crate) fn build(form: &mut FormView, settings: Rc<RefCell<AdjustmentSettings>>, changed: Changed, histograms: Option<[[i32; 256]; 4]>, host: Host, window: &mut Window, cx: &mut Context<FormView>) {
    let kind = settings.borrow().kind;
    // `Slider(label, key, min, max, default, step, format)`.
    let slider = |form: &mut FormView, label: Key, key: String, min: f64, max: f64, default: f64, step: f64, format: &'static str, window: &mut Window, cx: &mut Context<FormView>| -> usize {
        let cell = Rc::new(Cell::new(settings.borrow().get(&key, default as f32) as f64));
        let row = form.slider_decimal(tr(label), min, max, cell.clone(), step, format, window, cx);
        let (settings, changed) = (settings.clone(), changed.clone());
        form.on_change(row, move |_, _, cx| {
            settings.borrow_mut().set(&key, cell.get() as f32);
            changed(cx);
        });
        row
    };
    // `Check(label, key)`.
    let check = |form: &mut FormView, label: Key, key: &'static str| -> usize {
        let cell = Rc::new(Cell::new(settings.borrow().get(key, 0.0) > 0.0));
        let row = form.check(tr(label), cell.clone());
        let (settings, changed) = (settings.clone(), changed.clone());
        form.on_change(row, move |_, _, cx| {
            settings.borrow_mut().set(key, if cell.get() { 1.0 } else { 0.0 });
            changed(cx);
        });
        row
    };
    // `ColorRow(label)`: a 40 × 16 swatch button that opens the picker titled with the label.
    let color_row = |form: &mut FormView, label: Key| {
        let cell = Rc::new(Cell::new(settings.borrow().color));
        let (settings, changed, editor) = (settings.clone(), changed.clone(), host.editor);
        form.row(tr(label), move |_, _, cx| {
            let (settings, changed, cell2) = (settings.clone(), changed.clone(), cell.clone());
            let on_pick: Rc<dyn Fn(&mut App)> = Rc::new(move |cx| {
                settings.borrow_mut().color = cell2.get();
                changed(cx);
            });
            crate::edit_dialogs::color_button("pe-adjust-color", cell.clone(), tr(label).into(), editor, Some(on_pick), cx)
        });
    };
    // A combo that shows one group of rows at a time (`Build()` on `SelectionChanged`). The groups' rows come after
    // it, in a nested form of their own (section 1), and are handed back through the returned cell.
    let grouped = |form: &mut FormView, label: Key, names: Vec<SharedString>, initial: usize| -> (Rc<Cell<usize>>, Rc<RefCell<Vec<Vec<usize>>>>) {
        let selected = Rc::new(Cell::new(initial));
        let row = form.combo(tr(label), names, selected.clone());
        let groups: Rc<RefCell<Vec<Vec<usize>>>> = Rc::default();
        let (for_change, chosen) = (groups.clone(), selected.clone());
        form.on_change(row, move |form, _, cx| show_groups(form, &for_change.borrow(), chosen.get(), cx));
        form.section(1);
        (selected, groups)
    };
    match kind {
        AdjustmentKind::BrightnessContrast => {
            slider(form, s::AdjustmentEditor_BrightnessColon, "brightness".into(), -150.0, 150.0, 0.0, 1.0, "0", window, cx);
            slider(form, s::AdjustmentEditor_ContrastColon, "contrast".into(), -50.0, 100.0, 0.0, 1.0, "0", window, cx);
            check(form, s::AdjustmentEditor_UseLegacy, "legacy");
        }
        AdjustmentKind::Exposure => {
            slider(form, s::AdjustmentEditor_ExposureColon, "exposure".into(), -20.0, 20.0, 0.0, 0.01, "0.00", window, cx);
            slider(form, s::AdjustmentEditor_OffsetColon, "offset".into(), -0.5, 0.5, 0.0, 0.0001, "0.0000", window, cx);
            slider(form, s::AdjustmentEditor_GammaCorrectionColon, "gamma".into(), 0.01, 9.99, 1.0, 0.01, "0.00", window, cx);
        }
        AdjustmentKind::Vibrance => {
            slider(form, s::AdjustmentEditor_VibranceColon, "vibrance".into(), -100.0, 100.0, 0.0, 1.0, "0", window, cx);
            slider(form, s::AdjustmentEditor_SaturationColon, "saturation".into(), -100.0, 100.0, 0.0, 1.0, "0", window, cx);
        }
        AdjustmentKind::HueSaturation => {
            slider(form, s::AdjustmentEditor_HueColon, "hue".into(), -180.0, 180.0, 0.0, 1.0, "0", window, cx);
            slider(form, s::AdjustmentEditor_SaturationColon, "saturation".into(), -100.0, 100.0, 0.0, 1.0, "0", window, cx);
            slider(form, s::AdjustmentEditor_LightnessColon, "lightness".into(), -100.0, 100.0, 0.0, 1.0, "0", window, cx);
            check(form, s::AdjustmentEditor_Colorize, "colorize");
        }
        AdjustmentKind::ColorBalance => {
            // The tone combo, then the three sliders of the chosen tone (midtones at first).
            let ranges = ["shadows", "midtones", "highlights"];
            let names = vec![tr(s::AdjustmentEditor_Shadows).into(), tr(s::AdjustmentEditor_Midtones).into(), tr(s::AdjustmentEditor_Highlights).into()];
            let (selected, cell) = grouped(form, s::AdjustmentEditor_ToneColon, names, 1);
            let mut groups = Vec::new();
            for range in ranges {
                let rows = vec![
                    slider(form, s::AdjustmentEditor_CyanRedColon, format!("{range}.cr"), -100.0, 100.0, 0.0, 1.0, "0", window, cx),
                    slider(form, s::AdjustmentEditor_MagentaGreenColon, format!("{range}.mg"), -100.0, 100.0, 0.0, 1.0, "0", window, cx),
                    slider(form, s::AdjustmentEditor_YellowBlueColon, format!("{range}.yb"), -100.0, 100.0, 0.0, 1.0, "0", window, cx),
                ];
                groups.push(rows);
            }
            show_groups(form, &groups, selected.get(), cx);
            *cell.borrow_mut() = groups;
            form.section(0);
            check(form, s::AdjustmentEditor_PreserveLuminosity, "preserve");
        }
        AdjustmentKind::BlackAndWhite => {
            for (label, key, default) in [
                (s::AdjustmentEditor_RedsColon, "reds", 40.0),
                (s::AdjustmentEditor_YellowsColon, "yellows", 60.0),
                (s::AdjustmentEditor_GreensColon, "greens", 40.0),
                (s::AdjustmentEditor_CyansColon, "cyans", 60.0),
                (s::AdjustmentEditor_BluesColon, "blues", 20.0),
                (s::AdjustmentEditor_MagentasColon, "magentas", 80.0),
            ] {
                slider(form, label, key.into(), -200.0, 300.0, default, 1.0, "0", window, cx);
            }
            check(form, s::AdjustmentEditor_Tint, "tint");
            color_row(form, s::AdjustmentEditor_TintColorColon);
        }
        AdjustmentKind::PhotoFilter => {
            color_row(form, s::AdjustmentEditor_FilterColorColon);
            slider(form, s::AdjustmentEditor_DensityColon, "density".into(), 1.0, 100.0, 25.0, 1.0, "0", window, cx);
            check(form, s::AdjustmentEditor_PreserveLuminosity, "preserve");
        }
        AdjustmentKind::ChannelMixer => {
            let names = vec![tr(s::AdjustmentEditor_Red).into(), tr(s::AdjustmentEditor_Green).into(), tr(s::AdjustmentEditor_Blue).into()];
            let (selected, cell) = grouped(form, s::AdjustmentEditor_OutputChannelColon, names, 0);
            let mut groups = Vec::new();
            for output in ["r", "g", "b"] {
                let mut rows = Vec::new();
                for (label, source) in [(s::AdjustmentEditor_RedColon, "r"), (s::AdjustmentEditor_GreenColon, "g"), (s::AdjustmentEditor_BlueColon, "b"), (s::AdjustmentEditor_ConstantColon, "c")] {
                    let default = if output == source { 100.0 } else { 0.0 };
                    rows.push(slider(form, label, format!("{output}.{source}"), -200.0, 200.0, default, 1.0, "0", window, cx));
                }
                groups.push(rows);
            }
            show_groups(form, &groups, selected.get(), cx);
            *cell.borrow_mut() = groups;
            form.section(0);
            check(form, s::AdjustmentEditor_Monochrome, "monochrome");
        }
        AdjustmentKind::Posterize => {
            slider(form, s::AdjustmentEditor_LevelsColon, "levels".into(), 2.0, 255.0, 4.0, 1.0, "0", window, cx);
        }
        AdjustmentKind::Threshold => {
            if let Some(h) = histograms {
                form.full(move |_, _, _| histogram(h[0], 80.0));
            }
            slider(form, s::AdjustmentEditor_ThresholdLevelColon, "level".into(), 1.0, 255.0, 128.0, 1.0, "0", window, cx);
        }
        AdjustmentKind::GradientMap => {
            // `s.Gradient ??= GradientDefinition.CreateDefault(host.Foreground, host.Background)`.
            if settings.borrow().gradient.is_none() {
                settings.borrow_mut().gradient = Some(GradientDefinition::two_color(host.foreground, host.background, FOREGROUND_TO_BACKGROUND));
            }
            let (for_edit, changed_edit, editor) = (settings.clone(), changed.clone(), host.editor);
            form.full(move |_, _, cx| {
                let (settings, changed) = (for_edit.clone(), changed_edit.clone());
                div()
                    .flex()
                    .child(crate::controls::button("pe-adjust-edit-gradient", tr(s::AdjustmentEditor_EditGradientEllipsis), None).on_click(cx.listener(move |_, _, window, cx| {
                        let owner = window.window_handle();
                        let Some(initial) = settings.borrow().gradient.clone() else { return };
                        let (settings, changed) = (settings.clone(), changed.clone());
                        // After the press: the form may be in the editor's own window (the Properties panel).
                        cx.defer(move |cx| {
                            let _ = editor.update(cx, move |v, window, cx| {
                                v.edit_gradient_over(owner, initial, window, cx, move |_, g, _, cx| {
                                    settings.borrow_mut().gradient = Some(g);
                                    changed(cx);
                                });
                            });
                        });
                    })))
                    .into_any_element()
            });
            let reverse = Rc::new(Cell::new(settings.borrow().gradient.as_ref().is_some_and(|g| g.reverse)));
            let row = form.check(tr(s::AdjustmentEditor_Reverse), reverse.clone());
            let (settings, changed) = (settings.clone(), changed.clone());
            form.on_change(row, move |_, _, cx| {
                if let Some(g) = settings.borrow_mut().gradient.as_mut() {
                    g.reverse = reverse.get();
                }
                changed(cx);
            });
        }
        AdjustmentKind::SelectiveColor => {
            let names: Vec<SharedString> = [
                s::AdjustmentEditor_Reds,
                s::AdjustmentEditor_Yellows,
                s::AdjustmentEditor_Greens,
                s::AdjustmentEditor_Cyans,
                s::AdjustmentEditor_Blues,
                s::AdjustmentEditor_Magentas,
                s::AdjustmentEditor_Whites,
                s::AdjustmentEditor_Neutrals,
                s::AdjustmentEditor_Blacks,
            ]
            .iter()
            .map(|k| tr(*k).into())
            .collect();
            let (selected, cell) = grouped(form, s::AdjustmentEditor_ColorsColon, names, 0);
            let groups_keys = ["reds", "yellows", "greens", "cyans", "blues", "magentas", "whites", "neutrals", "blacks"];
            let mut groups = Vec::new();
            for group in groups_keys {
                let mut rows = Vec::new();
                for (label, c) in [(s::AdjustmentEditor_CyanColon, "c"), (s::AdjustmentEditor_MagentaColon, "m"), (s::AdjustmentEditor_YellowColon, "y"), (s::AdjustmentEditor_BlackColon, "k")] {
                    rows.push(slider(form, label, format!("{group}.{c}"), -100.0, 100.0, 0.0, 1.0, "0", window, cx));
                }
                groups.push(rows);
            }
            show_groups(form, &groups, selected.get(), cx);
            *cell.borrow_mut() = groups;
            form.section(0);
        }
        _ => {
            // `AddFull(form, new TextBlock { Text = NoOptions })`.
            form.full(|_, _, _| div().child(tr(s::AdjustmentEditor_NoOptions)).into_any_element());
        }
    }
}

/// Shows the rows of group `chosen` and hides the other groups' rows.
fn show_groups(form: &mut FormView, groups: &[Vec<usize>], chosen: usize, cx: &mut Context<FormView>) {
    for (g, rows) in groups.iter().enumerate() {
        for r in rows {
            form.set_visible(*r, g == chosen, cx);
        }
    }
}

/// The image's histograms for an editor (`Adjustments.Histogram(source)`).
pub(crate) fn histograms_of(pixmap: &tiny_skia::Pixmap) -> [[i32; 256]; 4] {
    adjustments::histogram(pixmap, None)
}

/// The filter an adjustment previews and commits with: a copy of the settings applied to the region.
pub(crate) fn filter_for(settings: &AdjustmentSettings) -> crate::preview_session::Filter {
    let snapshot = settings.clone();
    Arc::new(move |input: &tiny_skia::Pixmap| {
        let mut copy = input.clone();
        let area = RectI::from_xywh(0, 0, copy.width() as i32, copy.height() as i32);
        adjustments::apply(&snapshot, &mut copy, area, None);
        copy
    })
}

impl PhotoEditorWindow {
    /// Image > Adjustments > a kind with a dialog (`AdjustmentDialogAsync`).
    pub(crate) fn adjustment_dialog(&mut self, kind: AdjustmentKind, window: &mut Window, cx: &mut Context<Self>) {
        let Some(handle) = window.window_handle().downcast::<PhotoEditorWindow>() else { return };
        let Some(doc) = self.active_doc() else { return };
        let name = kind.name().to_string();
        let host = Host { editor: handle, foreground: self.foreground, background: self.background };
        let settings = Rc::new(RefCell::new(AdjustmentSettings::new(kind)));
        let layer = doc.active();
        // An adjustment layer of the kind is edited in the Properties panel.
        if let Some(LayerContent::Adjustment(a)) = layer.map(|l| &l.content)
            && a.settings.kind == kind
        {
            crate::dock::show(&mut self.dock.layout, "properties");
            cx.notify();
            return;
        }
        // On a smart object the editor (with no preview) makes a smart filter.
        if let Some(LayerContent::SmartObject(smart)) = layer.map(|l| &l.content) {
            let source = histograms_of(smart.source.pixmap());
            let (for_form, host2) = (settings.clone(), host.clone());
            crate::dialogs::show(
                handle.into(),
                name.clone(),
                move |window, cx| FormView::build(window, cx, move |form, window, cx| build(form, for_form, Rc::new(|_| {}), Some(source), host2, window, cx)).into(),
                460.0,
                None,
                move |ok, cx| {
                    if !ok {
                        return;
                    }
                    let _ = handle.update(cx, |v, _, cx| {
                        let Some(i) = v.active else { return };
                        let doc = &mut v.docs[i].doc;
                        let Some(LayerContent::SmartObject(smart)) = doc.active_mut().map(|l| &mut l.content) else { return };
                        let filter = sharex_photo_editor::imaging::smart_filters::create_adjustment(&name, &settings.borrow(), smart.filters.len());
                        let history = tr(s::EditorCommands_SmartFilterHistory).replacen("{0}", &filter.name, 1);
                        smart.filters.push(filter);
                        doc.notify_structure_changed();
                        doc.invalidate(None);
                        doc.commit(&history);
                        cx.notify();
                    });
                },
                cx,
            );
            return;
        }
        let layer = match crate::doc_commands::editable_raster(doc, tr(s::EditorCommands_ActionApplyAdjustment)) {
            Ok(layer) => layer,
            Err(message) => return self.show_message(message, window, cx),
        };
        let source = self.with_tools(window, cx, |_, h| h.sample_image(false));
        let histograms = histograms_of(&source);
        if !self.begin_preview(layer, 0) {
            return;
        }
        let preview_on = Rc::new(Cell::new(true));
        let changed: Changed = {
            let settings = settings.clone();
            Rc::new(move |cx| {
                let filter = filter_for(&settings.borrow());
                // After the event: the editor may be the one handling it (the first preview, the gradient editor's
                // answer), and a window being updated takes no other update.
                cx.defer(move |cx| {
                    let _ = handle.update(cx, move |v, window, cx| v.preview(filter, window, cx));
                });
            })
        };
        let (for_form, for_changed, for_preview) = (settings.clone(), changed.clone(), preview_on.clone());
        crate::dialogs::show(
            handle.into(),
            name.clone(),
            move |window, cx| {
                FormView::build(window, cx, move |form, window, cx| {
                    build(form, for_form, for_changed.clone(), Some(histograms), host, window, cx);
                    // `StackPanelWith(editor, preview)`: the Preview check 10 under the editor.
                    form.gap_before_next(10.0);
                    let row = form.check(tr(s::EditorCommands_Preview), for_preview.clone());
                    let (on, changed) = (for_preview.clone(), for_changed.clone());
                    form.on_change(row, move |_, _, cx| {
                        let enabled = on.get();
                        let _ = handle.update(cx, |v, _, _| {
                            if let Some(session) = v.preview_session.as_mut() {
                                session.preview_enabled = enabled;
                            }
                        });
                        changed(cx);
                    });
                })
                .into()
            },
            480.0,
            None,
            move |ok, cx| {
                let _ = handle.update(cx, |v, window, cx| {
                    if ok {
                        let filter = filter_for(&settings.borrow());
                        v.commit_preview(filter, name, window, cx);
                    } else {
                        v.cancel_preview(cx);
                    }
                });
            },
            cx,
        );
        // `session.Preview(Filter())`.
        changed(cx);
    }
}
