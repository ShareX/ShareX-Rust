//! The Properties panel (#122 part 5c, `PropertiesPanel.cs`): the document's or the active layer's properties, by
//! kind. Part 5c1 has the document, pixel layers, the mask being edited, smart objects, frames and fill layers; text,
//! shape and artboard layers come with 5c2, and adjustment layers with the adjustment editors (part 8).

use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{AnyElement, Context, FocusHandle, FontWeight, SharedString, Window, div, px};
use sharex_l10n::{Key, photo_editor as s, tr};
use sharex_photo_editor::color::Color;
use sharex_photo_editor::commands::{CommandOutcome, MaskMode};
use sharex_photo_editor::geometry::Matrix;
use sharex_photo_editor::imaging::mask_ops;
use sharex_photo_editor::kinds::FillKind;
use sharex_photo_editor::layer::{Layer, LayerContent};
use sharex_photo_editor::tools::dotnet_fixed;
use sharex_ui::hsla;

use crate::controls;
use crate::window::PhotoEditorWindow;

/// How long slider changes settle before they are one history step (`_commitTimer`).
const SETTLE_MS: u64 = 600;

/// The number boxes the panel has, by id: (min, max).
pub(crate) const NUMBERS: [(&str, f64, f64); 3] = [("pe-prop-frame-stroke", 0.0, 100.0), ("pe-prop-fill-angle", -180.0, 180.0), ("pe-prop-fill-scale", 1.0, 1000.0)];

/// The fill kinds in the order of the combo (`Enum.GetValues<FillKind>`).
const FILL_KINDS: [(FillKind, Key); 3] = [(FillKind::SolidColor, s::Enum_FillKind_SolidColor), (FillKind::Gradient, s::Enum_FillKind_Gradient), (FillKind::Pattern, s::Enum_FillKind_Pattern)];

/// The panel's controls and its history step waiting for the changes to settle.
#[derive(Default)]
pub(crate) struct PropertiesPanel {
    sliders: HashMap<&'static str, (controls::SliderState, FocusHandle)>,
    combos: HashMap<&'static str, Rc<Cell<f32>>>,
    open_combo: Option<&'static str>,
    /// The document and layer the controls were made for: another one gets new controls (`Refresh` rebuilds them).
    shown_for: Option<(u64, Option<sharex_photo_editor::layer::LayerId>, bool)>,
    /// `_pendingHistory`, recorded once no change came for [`SETTLE_MS`].
    pending: Option<String>,
    generation: u64,
    drawn: bool,
}

impl PropertiesPanel {
    pub(crate) fn begin_frame(&mut self) {
        self.drawn = false;
    }

    /// A panel not drawn this frame ends its sliders' drags and closes its list.
    pub(crate) fn end_frame(&mut self) {
        if !self.drawn {
            for (slider, _) in self.sliders.values() {
                slider.end_drag();
            }
            self.open_combo = None;
        }
    }
}

/// The text of a resolution (`{0:0} ppi`).
pub(crate) fn resolution_text(resolution: f32) -> String {
    tr(s::PropertiesPanel_Resolution).replace("{0:0}", &dotnet_fixed(resolution, 0))
}

/// A pixel layer's opaque bounds as the panel shows them, or "Empty layer".
pub(crate) fn bounds_text(bounds: Option<(i32, i32, i32, i32)>) -> String {
    match bounds {
        Some((x, y, w, h)) => format!("W: {w} px   H: {h} px\nX: {x} px   Y: {y} px"),
        None => tr(s::PropertiesPanel_EmptyLayer).to_string(),
    }
}

fn header(text: impl Into<SharedString>) -> AnyElement {
    // `Text(text, 13, true)`: Avalonia's 13 px line is 18 high (17.3 rounded up).
    div().text_size(px(13.0)).line_height(px(18.0)).font_weight(FontWeight::SEMIBOLD).child(text.into()).into_any_element()
}

fn text(t: impl Into<SharedString>) -> AnyElement {
    div().child(t.into()).into_any_element()
}

/// `Row(...)`: a horizontal stack 6 apart.
fn row(children: Vec<AnyElement>) -> AnyElement {
    div().flex().items_center().gap(px(6.0)).children(children).into_any_element()
}

/// Fluent's `Separator` in the stack: a 1 px line, the stack's spacing around it (measured on the reference).
fn separator() -> AnyElement {
    div().h(px(1.0)).bg(hsla(sharex_theme::photo_editor::colors::DIVIDER)).into_any_element()
}

impl PhotoEditorWindow {
    /// `Changed(history)`: the canvas drawn again now, and one history step once the changes settle.
    fn property_changed(&mut self, history: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(i) = self.active {
            self.docs[i].doc.invalidate(None);
        }
        self.properties.pending = Some(history.to_string());
        self.properties.generation += 1;
        let generation = self.properties.generation;
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(SETTLE_MS)).await;
            let _ = this.update(cx, |v, cx| {
                if v.properties.generation != generation {
                    return;
                }
                // `Doc.History.Push`: on the document active then.
                if let (Some(name), Some(i)) = (v.properties.pending.take(), v.active) {
                    v.docs[i].doc.commit(&name);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// `Editor.Commit(name)` after `change` on the active layer.
    fn commit_layer(&mut self, name: Key, change: impl FnOnce(&mut Layer), window: &mut Window, cx: &mut Context<Self>) {
        self.run_panel(
            move |doc| {
                let Some(layer) = doc.active_mut() else { return Ok(CommandOutcome::Nothing) };
                change(layer);
                doc.invalidate(None);
                doc.commit(tr(name));
                Ok(CommandOutcome::Committed(name))
            },
            window,
            cx,
        );
    }

    /// A Properties panel number box's new value (from its box or its slider).
    pub(crate) fn property_number(&mut self, id: &'static str, value: f64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(i) = self.active else { return };
        let Some(layer) = self.docs[i].doc.active_mut() else { return };
        let history = match (id, &mut layer.content) {
            ("pe-prop-frame-stroke", LayerContent::Frame(frame)) => {
                frame.stroke_width = value as f32;
                if frame.stroke_color.a == 0 {
                    frame.stroke_color = Color::BLACK;
                }
                s::PropertiesPanel_FrameStroke
            }
            ("pe-prop-fill-angle", LayerContent::Fill(fill)) => {
                fill.gradient.angle = value as f32;
                s::PropertiesPanel_ChangeFill
            }
            ("pe-prop-fill-scale", LayerContent::Fill(fill)) => {
                fill.pattern_scale = value as f32 / 100.0;
                s::PropertiesPanel_ChangeFill
            }
            _ => return,
        };
        self.property_changed(tr(history), window, cx);
    }

    fn property_slider(&mut self, id: &'static str, name: &str, value: f64, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (min, max) = NUMBERS.iter().find(|(n, ..)| *n == id).map(|(_, a, b)| (*a, *b)).unwrap_or((0.0, 100.0));
        let (slider, focus) = self.properties.sliders.entry(id).or_insert_with(|| (controls::SliderState::default(), cx.focus_handle().tab_stop(true))).clone();
        let enabled = !self.tools.busy;
        self.slider_number(id, name, value, min, max, &slider, &focus, enabled, window, cx)
    }

    /// A colour button: a `width` × `height` swatch that opens the picker, then `done` with the colour picked.
    fn property_color_button(
        &mut self,
        id: &'static str,
        color: Option<Color>,
        (width, height): (f32, f32),
        title: &'static str,
        initial: Color,
        done: impl Fn(&mut Self, Color, &mut Window, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let swatch = div().w(px(width)).h(px(height)).map(|d| match color {
            Some(c) => d.bg(hsla(sharex_theme::Rgba8 { r: c.r, g: c.g, b: c.b, a: c.a })),
            None => d,
        });
        let done = Rc::new(done);
        controls::button_frame(id, title, None)
            .child(swatch)
            .on_click(cx.listener(move |v, _, window, cx| {
                let Some(handle) = window.window_handle().downcast::<PhotoEditorWindow>() else { return };
                let done = done.clone();
                let add: Rc<dyn Fn(Color, &mut gpui::App)> = Rc::new(move |c, cx| {
                    let _ = handle.update(cx, |v, _, cx| {
                        v.settings.swatches.push(crate::color_panels::setting_hex(c));
                        cx.notify();
                    });
                });
                let _ = v;
                crate::color_picker::pick_color_with_swatches(window.window_handle(), initial, title, Some(add), move |picked, cx| {
                    if let Some(c) = picked {
                        let _ = handle.update(cx, |v, window, cx| done(v, c, window, cx));
                    }
                }, cx);
            }))
            .into_any_element()
    }

    fn property_button(&self, id: &'static str, label: impl Into<SharedString>, on_click: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static, cx: &mut Context<Self>) -> AnyElement {
        controls::button(id, label, None).on_click(cx.listener(move |v, _, window, cx| on_click(v, window, cx))).into_any_element()
    }

    /// The panel (`Refresh`): built from the document and its active layer every frame.
    pub(crate) fn properties_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        self.properties.drawn = true;
        // Another document, layer or mask view: the controls are made anew, so a drag on the old slider ends and a
        // number box being typed in shows the new layer's value.
        let shown = self.active.map(|i| (self.docs[i].id, self.docs[i].doc.active().map(|l| l.id()), self.docs[i].doc.editing_mask));
        if shown != self.properties.shown_for {
            self.properties.shown_for = shown;
            for (slider, _) in self.properties.sliders.values() {
                slider.end_drag();
            }
            self.properties.sliders.clear();
            self.properties.open_combo = None;
            let ids: Vec<&str> = NUMBERS.iter().map(|(id, ..)| *id).collect();
            self.drop_number_boxes(&ids);
        }
        let mut items: Vec<AnyElement> = Vec::new();
        match self.active {
            None => items.push(text(tr(s::PropertiesPanel_NoDocument))),
            Some(i) => {
                let doc = &self.docs[i].doc;
                let layer = doc.active();
                let editing_mask = doc.editing_mask && layer.is_some_and(|l| l.mask.is_some());
                let kind = layer.map(|l| match &l.content {
                    LayerContent::Raster(_) => 0,
                    LayerContent::Fill(_) => 1,
                    LayerContent::SmartObject(_) => 2,
                    LayerContent::Frame(_) => 3,
                    LayerContent::Adjustment(_) => 4,
                    LayerContent::Group(g) if g.is_artboard() => 5,
                    LayerContent::Text(_) => 6,
                    LayerContent::Shape(_) => 7,
                    LayerContent::Group(_) => 8,
                });
                if editing_mask {
                    self.mask_properties(&mut items, cx);
                } else {
                    match kind {
                        Some(0) => self.raster_properties(&mut items, cx),
                        Some(1) => self.fill_properties(&mut items, window, cx),
                        Some(2) => self.smart_properties(&mut items, cx),
                        Some(3) => self.frame_properties(&mut items, window, cx),
                        // Adjustment layers come with the adjustment editors (part 8); text, shape and artboard
                        // layers with 5c2.
                        Some(4) => {
                            if let Some(LayerContent::Adjustment(a)) = self.active_doc().and_then(|d| d.active()).map(|l| &l.content) {
                                items.push(header(a.settings.kind.name()));
                            }
                        }
                        Some(5) => items.push(header(tr(s::PropertiesPanel_Artboard))),
                        Some(6) => items.push(header(tr(s::PropertiesPanel_Character))),
                        Some(7) => items.push(header(tr(s::PropertiesPanel_ShapeProperties))),
                        _ => self.document_properties(&mut items, cx),
                    }
                }
                // Layer Style... under every layer's but an adjustment layer's, and not under the mask's (`BuildMask`
                // returns before it).
                if !editing_mask && kind.is_some_and(|k| k != 4) {
                    items.push(separator());
                    items.push(div().flex().child(self.property_button("pe-prop-style", tr(s::EditorCommands_LayerStyleEllipsis), |v, window, cx| v.layer_style(window, cx), cx)).into_any_element());
                }
            }
        }
        let scroll = self.properties_scroll();
        let content = sharex_ui::focus::scroll_viewer(div(), &scroll)
            .id("pe-properties")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&scroll)
            // `StackPanel { Spacing = 8, Margin = 8 }`, the margin as padding so the scroll extent counts it.
            .child(div().p(px(8.0)).flex().flex_col().gap(px(8.0)).children(items));
        sharex_ui::scroll_bar::ScrollBarExt::vertical_scroll_bar(div().relative().flex_1().min_h_0().flex().child(content), &scroll, cx).into_any_element()
    }

    fn properties_scroll(&self) -> gpui::ScrollHandle {
        self.dock.properties_scroll.clone()
    }

    /// `BuildDocument`.
    fn document_properties(&mut self, items: &mut Vec<AnyElement>, cx: &mut Context<Self>) {
        let Some(doc) = self.active_doc() else { return };
        let size = tr(s::PropertiesPanel_DocumentSize).replace("{0}", &doc.width().to_string()).replace("{1}", &doc.height().to_string());
        let resolution = resolution_text(doc.resolution);
        items.push(header(tr(s::PropertiesPanel_Document)));
        items.push(text(size));
        items.push(text(resolution));
        let image = self.property_button("pe-prop-image-size", tr(s::EditorCommands_ImageSizeEllipsis), |v, window, cx| v.execute("image.imageSize", window, cx), cx);
        let canvas = self.property_button("pe-prop-canvas-size", tr(s::EditorCommands_CanvasSizeEllipsis), |v, window, cx| v.execute("image.canvasSize", window, cx), cx);
        items.push(row(vec![image, canvas]));
    }

    /// `BuildRaster`.
    fn raster_properties(&mut self, items: &mut Vec<AnyElement>, cx: &mut Context<Self>) {
        let Some(layer) = self.active_doc().and_then(|d| d.active()) else { return };
        let Some(raster) = layer.as_raster() else { return };
        let (background, has_mask) = (layer.is_background, layer.mask.is_some());
        let b = raster.opaque_bounds();
        let bounds = (!b.is_empty()).then(|| (b.left, b.top, b.width(), b.height()));
        items.push(header(tr(if background { s::LayerNames_Background } else { s::PropertiesPanel_PixelLayer })));
        items.push(text(bounds_text(bounds)));
        if background {
            items.push(self.left(self.property_button("pe-prop-to-layer", tr(s::PropertiesPanel_ConvertToLayer), |v, window, cx| v.execute("layer.fromBackground", window, cx), cx)));
        }
        items.push(self.left(self.property_button("pe-prop-smart", tr(s::EditorCommands_ConvertToSmartObject), |v, window, cx| v.execute("layer.smart.convert", window, cx), cx)));
        if !has_mask {
            items.push(self.left(self.property_button("pe-prop-add-mask", tr(s::PropertiesPanel_AddMask), |v, window, cx| v.run_panel(|d| Ok(d.add_mask(MaskMode::RevealAll)), window, cx), cx)));
        }
    }

    /// A button at its own width in the stack (`HorizontalAlignment.Left` of a Fluent button).
    fn left(&self, element: AnyElement) -> AnyElement {
        div().flex().child(element).into_any_element()
    }

    /// `BuildMask`: while the mask is being edited.
    fn mask_properties(&mut self, items: &mut Vec<AnyElement>, cx: &mut Context<Self>) {
        let enabled = self.active_doc().and_then(|d| d.active()).is_some_and(|l| l.mask_enabled);
        items.push(header(tr(s::EditorCommands_LayerMask)));
        items.push(div().child(tr(s::PropertiesPanel_MaskEditHint)).into_any_element());
        let feather = self.property_button("pe-prop-mask-feather", tr(s::EditorCommands_FeatherEllipsis), |v, window, cx| v.feather_mask(window, cx), cx);
        let invert = self.property_button("pe-prop-mask-invert", tr(s::PropertiesPanel_Invert), |v, window, cx| {
            v.run_panel(
                |doc| {
                    let (w, h) = (doc.width(), doc.height());
                    let Some(layer) = doc.active_mut().filter(|l| l.mask.is_some()) else { return Ok(CommandOutcome::Nothing) };
                    layer.writable_mask(w, h).invert();
                    doc.invalidate(None);
                    doc.commit(tr(s::PropertiesPanel_InvertMask));
                    Ok(CommandOutcome::Committed(s::PropertiesPanel_InvertMask))
                },
                window,
                cx,
            )
        }, cx);
        let load = self.property_button("pe-prop-mask-load", tr(s::PropertiesPanel_LoadAsSelection), |v, window, cx| {
            v.run_panel(
                |doc| {
                    let Some(mask) = doc.active().and_then(|l| l.mask.as_ref()).map(|m| m.deep_clone()) else { return Ok(CommandOutcome::Nothing) };
                    doc.set_selection(Some(mask));
                    doc.commit(tr(s::EditorCommands_LoadSelection));
                    Ok(CommandOutcome::Committed(s::EditorCommands_LoadSelection))
                },
                window,
                cx,
            )
        }, cx);
        let apply = self.property_button("pe-prop-mask-apply", tr(s::PropertiesPanel_ApplyMask), |v, window, cx| v.execute("layer.mask.apply", window, cx), cx);
        let toggle_label = tr(if enabled { s::EditorCommands_Disable } else { s::PropertiesPanel_Enable });
        let toggle = self.property_button("pe-prop-mask-toggle", toggle_label, |v, window, cx| v.run_panel(|d| Ok(d.toggle_mask_enabled()), window, cx), cx);
        let delete = self.property_button("pe-prop-mask-delete", tr(s::PropertiesPanel_DeleteMask), |v, window, cx| v.execute("layer.mask.delete", window, cx), cx);
        items.push(row(vec![feather, invert]));
        items.push(row(vec![load, apply]));
        items.push(row(vec![toggle, delete]));
    }

    /// Feather... of the mask: a radius prompted for ("5"), the mask blurred by it.
    fn feather_mask(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(handle), Some(id)) = (window.window_handle().downcast::<PhotoEditorWindow>(), self.active_doc_id()) else { return };
        crate::dialogs::prompt(handle.into(), tr(s::PropertiesPanel_FeatherMask).to_string(), tr(s::PropertiesPanel_RadiusPxColon).to_string(), "5".to_string(), move |text, cx| {
            // `float.TryParse(text, out radius) && radius > 0`.
            let Some(radius) = text.and_then(|t| t.trim().parse::<f32>().ok()).filter(|r| *r > 0.0) else { return };
            let _ = handle.update(cx, |v, window, cx| {
                // The document the prompt was opened on (the panel's `layer` and `doc`).
                let Some(i) = v.docs.iter().position(|e| e.id == id) else { return };
                let doc = &mut v.docs[i].doc;
                let (w, h) = (doc.width(), doc.height());
                let Some(layer) = doc.active_mut().filter(|l| l.mask.is_some()) else { return };
                mask_ops::blur(layer.writable_mask(w, h), radius);
                doc.invalidate(None);
                doc.commit(tr(s::PropertiesPanel_FeatherMask));
                let _ = window;
                cx.notify();
            });
        }, cx);
    }

    /// `BuildSmart`.
    fn smart_properties(&mut self, items: &mut Vec<AnyElement>, cx: &mut Context<Self>) {
        let Some(LayerContent::SmartObject(smart)) = self.active_doc().and_then(|d| d.active()).map(|l| &l.content) else { return };
        let (w, h) = (smart.source.width(), smart.source.height());
        let filters: Vec<(String, bool)> = smart.filters.iter().map(|f| (f.name.clone(), f.enabled)).collect();
        items.push(header(tr(s::PropertiesPanel_SmartObject)));
        // C# writes this line in English.
        items.push(text(format!("Source: {w} × {h} px\nTransforms are non-destructive.")));
        if !filters.is_empty() {
            items.push(header(tr(s::PropertiesPanel_SmartFilters)));
            for (n, (name, on)) in filters.into_iter().enumerate() {
                let view = cx.entity().downgrade();
                let check = controls::check_box(("pe-prop-filter", n), name, on, move |value, window, cx| {
                    let _ = view.update(cx, |v, cx| {
                        v.commit_layer(s::PropertiesPanel_ToggleSmartFilter, move |l| {
                            if let LayerContent::SmartObject(smart) = &mut l.content
                                && let Some(f) = smart.filters.get_mut(n)
                            {
                                f.enabled = value;
                            }
                        }, window, cx);
                    });
                });
                let remove = controls::icon_button(("pe-prop-filter-remove", n), tr(s::PropertiesPanel_DeleteSmartFilterTip), sharex_icons::photo_editor::CLOSE, 10.0, (20.0, 20.0), false)
                    .on_click(cx.listener(move |v, _, window, cx| {
                        v.commit_layer(s::PropertiesPanel_DeleteSmartFilter, move |l| {
                            if let LayerContent::SmartObject(smart) = &mut l.content
                                && n < smart.filters.len()
                            {
                                smart.filters.remove(n);
                            }
                        }, window, cx);
                    }));
                items.push(row(vec![check.into_any_element(), remove.into_any_element()]));
            }
        }
        let reset = self.property_button("pe-prop-reset-transform", tr(s::PropertiesPanel_ResetTransform), |v, window, cx| {
            v.commit_layer(s::PropertiesPanel_ResetTransform, |l| {
                if let LayerContent::SmartObject(smart) = &mut l.content {
                    smart.transform = Matrix::IDENTITY;
                }
            }, window, cx)
        }, cx);
        let rasterize = self.property_button("pe-prop-rasterize", tr(s::EditorCommands_Rasterize), |v, window, cx| v.execute("layer.rasterize", window, cx), cx);
        items.push(row(vec![reset, rasterize]));
    }

    /// `BuildFrame`.
    fn frame_properties(&mut self, items: &mut Vec<AnyElement>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(LayerContent::Frame(frame)) = self.active_doc().and_then(|d| d.active()).map(|l| &l.content) else { return };
        let (w, h, full, stroke) = (frame.frame.width(), frame.frame.height(), frame.content.is_some(), frame.stroke_width);
        items.push(header(tr(s::PropertiesPanel_Frame)));
        let contents = tr(if full { s::PropertiesPanel_ContainsImage } else { s::PropertiesPanel_EmptyFrame });
        items.push(text(format!("W: {} px   H: {} px\n{contents}", dotnet_fixed(w, 0), dotnet_fixed(h, 0))));
        items.push(self.left(self.property_button("pe-prop-place", tr(s::PropertiesPanel_PlaceImageEllipsis), |v, window, cx| v.place_into_frame(window, cx), cx)));
        let label = tr(s::PropertiesPanel_StrokeColon);
        let slider = self.property_slider("pe-prop-frame-stroke", label, stroke as f64, window, cx);
        let family = sharex_ui::Theme::get(cx).font_family;
        let width = crate::brush_picker::text_width(label, family, window).ceil();
        // A `Form()` row: the label column, 10, then the slider and its box.
        items.push(div().flex().items_center().gap(px(10.0)).child(div().flex_none().w(px(width)).child(label)).child(div().flex_1().child(slider)).into_any_element());
    }

    /// `BuildFill`.
    fn fill_properties(&mut self, items: &mut Vec<AnyElement>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(LayerContent::Fill(fill)) = self.active_doc().and_then(|d| d.active()).map(|l| &l.content) else { return };
        let fill = fill.clone();
        items.push(header(tr(s::PropertiesPanel_FillLayer)));
        // The kind: a change is a step at once, and the panel shows the new kind's controls.
        let kind_index = FILL_KINDS.iter().position(|(k, _)| *k == fill.fill_kind).unwrap_or(0);
        let kinds: Vec<SharedString> = FILL_KINDS.iter().map(|(_, n)| tr(*n).into()).collect();
        items.push(self.property_combo("pe-prop-fill-kind", kinds, kind_index, |v, n, window, cx| {
            let kind = FILL_KINDS[n].0;
            v.commit_layer(s::PropertiesPanel_ChangeFill, move |l| {
                if let LayerContent::Fill(f) = &mut l.content {
                    f.fill_kind = kind;
                }
            }, window, cx);
        }, window, cx));
        match fill.fill_kind {
            FillKind::SolidColor => {
                let button = self.property_color_button("pe-prop-fill-color", Some(fill.color), (60.0, 20.0), tr(s::EditorCommands_SolidColor), fill.color, |v, c, window, cx| {
                    v.commit_layer(s::PropertiesPanel_ChangeFill, move |l| {
                        if let LayerContent::Fill(f) = &mut l.content {
                            f.color = c;
                        }
                    }, window, cx);
                }, cx);
                items.push(self.left(button));
            }
            FillKind::Gradient => {
                let gradient = fill.gradient.clone();
                let edit = self.property_button("pe-prop-edit-gradient", tr(s::AdjustmentEditor_EditGradientEllipsis), move |v, window, cx| {
                    let angle = gradient.angle;
                    v.edit_gradient(gradient.clone(), window, cx, move |v, mut g, window, cx| {
                        // `g.Angle = fill.Gradient.Angle`.
                        g.angle = angle;
                        v.commit_layer(s::PropertiesPanel_ChangeFill, move |l| {
                            if let LayerContent::Fill(f) = &mut l.content {
                                f.gradient = g;
                            }
                        }, window, cx);
                    });
                }, cx);
                items.push(self.left(edit));
                items.push(self.property_slider("pe-prop-fill-angle", tr(s::PropertiesPanel_FillLayer), fill.gradient.angle as f64, window, cx));
            }
            FillKind::Pattern => {
                let patterns: Vec<_> = self.patterns().to_vec();
                // `fill.Pattern ??= Editor.Patterns[0]` when the panel is built: after the step that chose the kind,
                // so the canvas shows the first pattern and the step keeps none.
                if fill.pattern.is_none()
                    && let (Some(first), Some(i)) = (patterns.first().cloned(), self.active)
                {
                    let doc = &mut self.docs[i].doc;
                    if let Some(LayerContent::Fill(f)) = doc.active_mut().map(|l| &mut l.content) {
                        f.pattern = Some(first);
                    }
                    // This frame took the document's changes already, and a notify while drawing asks for no frame:
                    // the next frame is asked for once this one is done.
                    doc.invalidate(None);
                    window.on_next_frame(|window, _| window.refresh());
                }
                // `fill.Pattern ?? Editor.Patterns[0]`.
                let current = fill.pattern.as_ref().and_then(|p| patterns.iter().position(|q| q.name == p.name)).unwrap_or(0);
                let names: Vec<SharedString> = patterns.iter().map(|p| p.name.clone().into()).collect();
                items.push(self.property_combo("pe-prop-fill-pattern", names, current, move |v, n, window, cx| {
                    let Some(pattern) = v.patterns().get(n).cloned() else { return };
                    v.commit_layer(s::PropertiesPanel_ChangeFill, move |l| {
                        if let LayerContent::Fill(f) = &mut l.content {
                            f.pattern = Some(pattern);
                        }
                    }, window, cx);
                }, window, cx));
                items.push(self.property_slider("pe-prop-fill-scale", tr(s::PropertiesPanel_FillLayer), (fill.pattern_scale * 100.0) as f64, window, cx));
            }
        }
    }

    /// A combo of the panel (`DialogBuilder.Combo`): `select` takes the index picked.
    fn property_combo(
        &mut self,
        key: &'static str,
        items: Vec<SharedString>,
        selected: usize,
        select: impl Fn(&mut Self, usize, &mut Window, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let width = self.properties.combos.entry(key).or_default().clone();
        let text = items.get(selected).cloned().unwrap_or_default();
        let spec = crate::combo_list::Combo {
            key: key.into(),
            items,
            selected: Some(selected),
            text,
            open: self.properties.open_combo == Some(key),
            enabled: !self.tools.busy,
            min_width: 0.0,
            fluent_glyph: true,
        };
        let view = cx.entity().downgrade();
        let set_open = move |open: bool, _: &mut Window, cx: &mut gpui::App| {
            let _ = view.update(cx, |v, cx| {
                v.properties.open_combo = open.then_some(key);
                cx.notify();
            });
        };
        let view = cx.entity().downgrade();
        let select = Rc::new(select);
        let pick: crate::combo_list::Select = Rc::new(move |n, window, cx| {
            let select = select.clone();
            let _ = view.update(cx, |v, cx| {
                v.properties.open_combo = None;
                // `SelectionChanged`: only another item is a change.
                if n != selected {
                    select(v, n, window, cx);
                }
                cx.notify();
            });
        });
        crate::combo_list::element(spec, width, set_open, pick, window, cx).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts_follow_the_reference() {
        assert_eq!(resolution_text(72.0), tr(s::PropertiesPanel_Resolution).replace("{0:0}", "72"));
        // `{0:0}` rounds half away from zero.
        assert!(resolution_text(299.5).contains("300"));
        assert_eq!(bounds_text(Some((3, 4, 10, 20))), "W: 10 px   H: 20 px\nX: 3 px   Y: 4 px");
        assert_eq!(bounds_text(None), tr(s::PropertiesPanel_EmptyLayer));
    }
}
