//! Layer > Layer Style (#122 part 7c1, `LayerStyleDialog.cs`): the styles listed on the left, each but Blending
//! Options with its check, and the chosen one's settings on the right, every change shown on the canvas at once;
//! OK records "Layer Style", Cancel puts the layer back. Also Layer > New Fill Layer > Solid Color and Pattern.

use std::cell::Cell;
use std::rc::Rc;

use gpui::prelude::FluentBuilder;
use gpui::{
    div, px, AnyElement, App, AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement, Render, SharedString,
    Styled, Window, WindowHandle,
};
use sharex_l10n::{photo_editor as s, tr};
use sharex_photo_editor::color::Color;
use sharex_photo_editor::kinds::{FillContent, FillKind};
use sharex_photo_editor::layer::Layer;
use sharex_photo_editor::shape::StrokePosition;
use sharex_photo_editor::style::LayerStyle;
use sharex_photo_editor::{blend, LayerBlendMode};
use sharex_theme::Rgba8;
use sharex_ui::hsla;

use crate::dialogs;
use crate::form::FormView;
use crate::window::PhotoEditorWindow;

fn cell<T>(value: T) -> Rc<Cell<T>> {
    Rc::new(Cell::new(value))
}

/// A 0..1 amount as its box shows it (`value * 100` in floats).
fn percent(v: f32) -> Rc<Cell<f64>> {
    cell((v * 100.0) as f64)
}

/// `(float)v / 100`.
fn fraction(c: &Rc<Cell<f64>>) -> f32 {
    c.get() as f32 / 100.0
}

/// The stroke position's name (`EnumNames.Get`).
fn position_name(p: StrokePosition) -> &'static str {
    tr(match p {
        StrokePosition::Outside => s::Enum_StrokePosition_Outside,
        StrokePosition::Inside => s::Enum_StrokePosition_Inside,
        StrokePosition::Center => s::Enum_StrokePosition_Center,
    })
}

/// Every value the dialog edits, as its controls hold them.
#[derive(Clone)]
struct Cells {
    mode: Rc<Cell<usize>>,
    opacity: Rc<Cell<f64>>,
    fill: Rc<Cell<f64>>,
    drop_shadow: Rc<Cell<bool>>,
    shadow_color: Rc<Cell<Color>>,
    shadow_opacity: Rc<Cell<f64>>,
    shadow_angle: Rc<Cell<f64>>,
    shadow_distance: Rc<Cell<f64>>,
    shadow_size: Rc<Cell<f64>>,
    inner_shadow: Rc<Cell<bool>>,
    inner_color: Rc<Cell<Color>>,
    inner_opacity: Rc<Cell<f64>>,
    inner_distance: Rc<Cell<f64>>,
    inner_size: Rc<Cell<f64>>,
    outer_glow: Rc<Cell<bool>>,
    glow_color: Rc<Cell<Color>>,
    glow_opacity: Rc<Cell<f64>>,
    glow_size: Rc<Cell<f64>>,
    stroke: Rc<Cell<bool>>,
    stroke_size: Rc<Cell<f64>>,
    stroke_position: Rc<Cell<usize>>,
    stroke_opacity: Rc<Cell<f64>>,
    stroke_color: Rc<Cell<Color>>,
    color_overlay: Rc<Cell<bool>>,
    overlay_color: Rc<Cell<Color>>,
    overlay_opacity: Rc<Cell<f64>>,
}

impl Cells {
    fn new(layer: &Layer, style: &LayerStyle, modes: &[LayerBlendMode]) -> Self {
        Cells {
            mode: cell(modes.iter().position(|m| *m == layer.blend_mode).unwrap_or(0)),
            opacity: percent(layer.opacity),
            fill: percent(layer.fill_opacity),
            drop_shadow: cell(style.drop_shadow),
            shadow_color: cell(style.shadow_color),
            shadow_opacity: percent(style.shadow_opacity),
            shadow_angle: cell(style.shadow_angle as f64),
            shadow_distance: cell(style.shadow_distance as f64),
            shadow_size: cell(style.shadow_size as f64),
            inner_shadow: cell(style.inner_shadow),
            inner_color: cell(style.inner_shadow_color),
            inner_opacity: percent(style.inner_shadow_opacity),
            inner_distance: cell(style.inner_shadow_distance as f64),
            inner_size: cell(style.inner_shadow_size as f64),
            outer_glow: cell(style.outer_glow),
            glow_color: cell(style.glow_color),
            glow_opacity: percent(style.glow_opacity),
            glow_size: cell(style.glow_size as f64),
            stroke: cell(style.stroke),
            stroke_size: cell(style.stroke_size as f64),
            stroke_position: cell(StrokePosition::ALL.iter().position(|p| *p == style.stroke_position).unwrap_or(0)),
            stroke_opacity: percent(style.stroke_opacity),
            stroke_color: cell(style.stroke_color),
            color_overlay: cell(style.color_overlay),
            overlay_color: cell(style.overlay_color),
            overlay_opacity: percent(style.overlay_opacity),
        }
    }

    /// The values onto the layer and its style (each control's `ValueChanged` sets its own; all at once is the same).
    fn write(&self, layer: &mut Layer, modes: &[LayerBlendMode]) {
        layer.blend_mode = modes[self.mode.get().min(modes.len() - 1)];
        layer.opacity = fraction(&self.opacity);
        layer.fill_opacity = fraction(&self.fill);
        let style = layer.style.get_or_insert_with(LayerStyle::default);
        style.drop_shadow = self.drop_shadow.get();
        style.shadow_color = self.shadow_color.get();
        style.shadow_opacity = fraction(&self.shadow_opacity);
        style.shadow_angle = self.shadow_angle.get() as f32;
        style.shadow_distance = self.shadow_distance.get() as f32;
        style.shadow_size = self.shadow_size.get() as f32;
        style.inner_shadow = self.inner_shadow.get();
        style.inner_shadow_color = self.inner_color.get();
        style.inner_shadow_opacity = fraction(&self.inner_opacity);
        style.inner_shadow_distance = self.inner_distance.get() as f32;
        style.inner_shadow_size = self.inner_size.get() as f32;
        style.outer_glow = self.outer_glow.get();
        style.glow_color = self.glow_color.get();
        style.glow_opacity = fraction(&self.glow_opacity);
        style.glow_size = self.glow_size.get() as f32;
        style.stroke = self.stroke.get();
        style.stroke_size = self.stroke_size.get() as f32;
        style.stroke_position = StrokePosition::ALL[self.stroke_position.get().min(2)];
        style.stroke_opacity = fraction(&self.stroke_opacity);
        style.stroke_color = self.stroke_color.get();
        style.color_overlay = self.color_overlay.get();
        style.overlay_color = self.overlay_color.get();
        style.overlay_opacity = fraction(&self.overlay_opacity);
    }
}

/// One entry of the list: its title, its check (none for Blending Options) and its settings.
struct Section {
    title: SharedString,
    enabled: Option<Rc<Cell<bool>>>,
    form: Entity<FormView>,
}

/// The dialog's content: the 180 wide list and the chosen section's title and settings.
pub(crate) struct LayerStyleView {
    sections: Vec<Section>,
    selected: usize,
    changed: Rc<dyn Fn(&mut App)>,
}

/// The list's fills: the panel, its outline and the chosen row.
const SIDEBAR: Rgba8 = Rgba8::rgb(0x282828);
const SIDEBAR_BORDER: Rgba8 = Rgba8::rgb(0x1E1E1E);
const ROW_SELECTED: Rgba8 = Rgba8::rgb(0x4B4B4B);
/// `TextBlock.header`'s colour.
const HEADER: Rgba8 = Rgba8::rgb(0xEDEDED);

impl Render for LayerStyleView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rows = self.sections.iter().enumerate().map(|(i, section)| {
            let selected = i == self.selected;
            let label: AnyElement = match &section.enabled {
                Some(enabled) => {
                    let (enabled, view, changed) = (enabled.clone(), cx.entity().downgrade(), self.changed.clone());
                    crate::controls::check_box(SharedString::from(format!("pe-style-check-{i}")), section.title.clone(), enabled.get(), move |now, _, cx| {
                        enabled.set(now);
                        changed(cx);
                        let _ = view.update(cx, |v, cx| {
                            v.selected = i;
                            cx.notify();
                        });
                    })
                    .into_any_element()
                }
                None => div().ml(px(4.0)).font_weight(FontWeight::SEMIBOLD).child(section.title.clone()).into_any_element(),
            };
            div()
                .id(SharedString::from(format!("pe-style-row-{i}")))
                .h(px(30.0))
                .px(px(8.0))
                .flex()
                .items_center()
                .cursor_pointer()
                .when(selected, |d| d.bg(hsla(ROW_SELECTED)))
                .on_any_mouse_down(cx.listener(move |v, _, _, cx| {
                    v.selected = i;
                    cx.notify();
                }))
                .child(label)
        });
        let sidebar = div().flex_none().w(px(180.0)).py(px(4.0)).bg(hsla(SIDEBAR)).border_1().border_color(hsla(SIDEBAR_BORDER)).flex().flex_col().children(rows);
        let section = &self.sections[self.selected];
        let detail = div()
            .flex_1()
            .min_w(px(380.0))
            .ml(px(16.0))
            .mt(px(4.0))
            .mr(px(4.0))
            .mb(px(4.0))
            .flex()
            .flex_col()
            // 13px Segoe UI's line (17.3) rounded up by layout to 18.
            .child(div().h(px(18.0)).mb(px(10.0)).text_size(px(13.0)).font_weight(FontWeight::SEMIBOLD).text_color(hsla(HEADER)).child(section.title.clone()))
            .child(section.form.clone());
        div().min_h(px(340.0)).flex().child(sidebar).child(detail)
    }
}

impl PhotoEditorWindow {
    /// `LayerStyle`: the active layer's style edited live; OK records "Layer Style" (dropping a style with nothing
    /// on), Cancel puts the style, opacity, fill opacity and blend mode back.
    pub(crate) fn layer_style(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(handle), Some(i)) = (window.window_handle().downcast::<PhotoEditorWindow>(), self.active) else { return };
        let doc_id = self.docs[i].id;
        let doc = &mut self.docs[i].doc;
        let Some(layer) = doc.active_mut() else { return };
        if layer.is_background {
            return self.show_message(tr(s::EditorCommands_BackgroundCannotHaveStyles).to_string(), window, cx);
        }
        let layer_id = layer.id();
        let original = (layer.style.clone(), layer.opacity, layer.fill_opacity, layer.blend_mode);
        let style = layer.style.get_or_insert_with(LayerStyle::default).clone();
        let modes = blend::layer_modes();
        let cells = Cells::new(layer, &style, &modes);
        let for_view = (cells.clone(), modes.clone());
        dialogs::show(
            handle.into(),
            tr(s::EditorCommands_LayerStyle).to_string(),
            move |window, cx| {
                let (cells, modes) = for_view;
                // `Changed`: the values onto the layer and the canvas redrawn.
                let changed: Rc<dyn Fn(&mut App)> = {
                    let (cells, modes) = (cells.clone(), modes.clone());
                    Rc::new(move |cx: &mut App| {
                        let _ = handle.update(cx, |v, _, cx| {
                            if let Some(doc) = v.docs.iter_mut().find(|e| e.id == doc_id).map(|e| &mut e.doc) {
                                if let Some(layer) = doc.find_layer_mut(layer_id) {
                                    cells.write(layer, &modes);
                                }
                                doc.invalidate(None);
                            }
                            cx.notify();
                        });
                    })
                };
                LayerStyleView::build(cells, modes, handle, changed, window, cx).into()
            },
            640.0,
            None,
            move |ok, cx| {
                let _ = handle.update(cx, |v, _, cx| {
                    let Some(doc) = v.docs.iter_mut().find(|e| e.id == doc_id).map(|e| &mut e.doc) else { return };
                    if let Some(layer) = doc.find_layer_mut(layer_id) {
                        if ok {
                            if layer.style.as_ref().is_some_and(|s| !s.has_any()) {
                                layer.style = None;
                            }
                        } else {
                            (layer.style, layer.opacity, layer.fill_opacity, layer.blend_mode) = original;
                        }
                    }
                    if ok {
                        doc.commit(tr(s::EditorCommands_LayerStyle));
                    }
                    doc.invalidate(None);
                    cx.notify();
                });
            },
            cx,
        );
    }

    /// `NewFillLayerAsync` for a solid colour (picked first) or the current pattern: a fill layer above the active
    /// one, masked by the selection, recorded as "New Fill Layer", with the Properties panel shown.
    pub(crate) fn new_fill_layer(&mut self, kind: FillKind, window: &mut Window, cx: &mut Context<Self>) {
        let Some(i) = self.active else { return };
        let id = self.docs[i].id;
        match kind {
            FillKind::SolidColor => {
                let foreground = self.foreground;
                self.pick_color(foreground, tr(s::EditorCommands_SolidColor), move |v, c, _, cx| {
                    v.add_fill_layer(id, FillContent { fill_kind: FillKind::SolidColor, color: c, ..FillContent::default() }, cx);
                }, window, cx);
            }
            FillKind::Pattern => {
                let pattern = self.pattern().or_else(|| self.patterns().first().cloned());
                self.add_fill_layer(id, FillContent { fill_kind: FillKind::Pattern, pattern, ..FillContent::default() }, cx);
            }
            // The gradient editor comes with #122 part 7c2.
            FillKind::Gradient => {}
        }
    }

    fn add_fill_layer(&mut self, id: u64, content: FillContent, cx: &mut Context<Self>) {
        let Some(i) = self.docs.iter().position(|e| e.id == id) else { return };
        let name = tr(match content.fill_kind {
            FillKind::Gradient => s::EditorCommands_GradientFill,
            FillKind::Pattern => s::EditorCommands_PatternFill,
            FillKind::SolidColor => s::EditorCommands_ColorFill,
        });
        let doc = &mut self.docs[i].doc;
        let mut layer = Layer::fill(name, content);
        layer.mask = doc.selection().map(|m| m.deep_clone());
        doc.add_layer(layer, None);
        doc.commit(tr(s::EditorCommands_NewFillLayer));
        doc.invalidate(None);
        crate::dock::show(&mut self.dock.layout, "properties");
        self.dock.changed();
        cx.notify();
    }
}

impl LayerStyleView {
    fn build(cells: Cells, modes: Vec<LayerBlendMode>, editor: WindowHandle<PhotoEditorWindow>, changed: Rc<dyn Fn(&mut App)>, window: &mut Window, cx: &mut App) -> Entity<LayerStyleView> {
        let form = |build: Box<dyn FnOnce(&mut FormView, &mut Window, &mut Context<FormView>)>, window: &mut Window, cx: &mut App| {
            let changed = changed.clone();
            FormView::build(window, cx, move |form, window, cx| {
                build(form, window, cx);
                form.on_any_change(move |_, _, cx| changed(cx));
            })
        };
        let color_row = |form: &mut FormView, id: &'static str, color: Rc<Cell<Color>>, title: sharex_l10n::Key| {
            let (title, changed): (SharedString, _) = (tr(title).into(), changed.clone());
            form.row(tr(s::EditorCommands_ColorColon), move |_, _, cx| {
                div().flex().child(crate::edit_dialogs::color_button(id, color.clone(), title.clone(), editor, Some(changed.clone()), cx)).into_any_element()
            });
        };
        let c = cells.clone();
        let blending = form(
            Box::new(move |form, window, cx| {
                form.combo(tr(s::LayerStyleDialog_BlendModeColon), modes.iter().map(|m| m.name().into()).collect(), c.mode.clone());
                form.slider_decimal(tr(s::EditorCommands_OpacityColon), 0.0, 100.0, c.opacity.clone(), 1.0, "0", window, cx);
                form.slider_decimal(tr(s::LayerStyleDialog_FillOpacityColon), 0.0, 100.0, c.fill.clone(), 1.0, "0", window, cx);
            }),
            window,
            cx,
        );
        let c = cells.clone();
        let stroke = {
            let color_row = color_row.clone();
            form(
                Box::new(move |form, window, cx| {
                    form.slider_decimal(tr(s::PropertiesPanel_SizeColon), 1.0, 250.0, c.stroke_size.clone(), 1.0, "0", window, cx);
                    form.combo(tr(s::LayerStyleDialog_PositionColon), StrokePosition::ALL.iter().map(|p| position_name(*p).into()).collect(), c.stroke_position.clone());
                    form.slider_decimal(tr(s::EditorCommands_OpacityColon), 0.0, 100.0, c.stroke_opacity.clone(), 1.0, "0", window, cx);
                    color_row(form, "pe-style-stroke-color", c.stroke_color.clone(), s::EditorCommands_StrokeColor);
                }),
                window,
                cx,
            )
        };
        let c = cells.clone();
        let inner = {
            let color_row = color_row.clone();
            form(
                Box::new(move |form, window, cx| {
                    color_row(form, "pe-style-inner-color", c.inner_color.clone(), s::LayerStyleDialog_InnerShadowColor);
                    form.slider_decimal(tr(s::EditorCommands_OpacityColon), 0.0, 100.0, c.inner_opacity.clone(), 1.0, "0", window, cx);
                    form.slider_decimal(tr(s::LayerStyleDialog_DistanceColon), 0.0, 300.0, c.inner_distance.clone(), 1.0, "0", window, cx);
                    form.slider_decimal(tr(s::PropertiesPanel_SizeColon), 0.0, 250.0, c.inner_size.clone(), 1.0, "0", window, cx);
                }),
                window,
                cx,
            )
        };
        let c = cells.clone();
        let overlay = {
            let color_row = color_row.clone();
            form(
                Box::new(move |form, window, cx| {
                    color_row(form, "pe-style-overlay-color", c.overlay_color.clone(), s::LayerStyleDialog_OverlayColor);
                    form.slider_decimal(tr(s::EditorCommands_OpacityColon), 0.0, 100.0, c.overlay_opacity.clone(), 1.0, "0", window, cx);
                }),
                window,
                cx,
            )
        };
        let c = cells.clone();
        let glow = {
            let color_row = color_row.clone();
            form(
                Box::new(move |form, window, cx| {
                    color_row(form, "pe-style-glow-color", c.glow_color.clone(), s::LayerStyleDialog_GlowColor);
                    form.slider_decimal(tr(s::EditorCommands_OpacityColon), 0.0, 100.0, c.glow_opacity.clone(), 1.0, "0", window, cx);
                    form.slider_decimal(tr(s::PropertiesPanel_SizeColon), 0.0, 250.0, c.glow_size.clone(), 1.0, "0", window, cx);
                }),
                window,
                cx,
            )
        };
        let c = cells.clone();
        let shadow = form(
            Box::new(move |form, window, cx| {
                color_row(form, "pe-style-shadow-color", c.shadow_color.clone(), s::LayerStyleDialog_ShadowColor);
                form.slider_decimal(tr(s::EditorCommands_OpacityColon), 0.0, 100.0, c.shadow_opacity.clone(), 1.0, "0", window, cx);
                form.slider_decimal(tr(s::LayerStyleDialog_AngleColon), -180.0, 180.0, c.shadow_angle.clone(), 1.0, "0", window, cx);
                form.slider_decimal(tr(s::LayerStyleDialog_DistanceColon), 0.0, 300.0, c.shadow_distance.clone(), 1.0, "0", window, cx);
                form.slider_decimal(tr(s::PropertiesPanel_SizeColon), 0.0, 250.0, c.shadow_size.clone(), 1.0, "0", window, cx);
            }),
            window,
            cx,
        );
        let section = |title: sharex_l10n::Key, enabled: Option<Rc<Cell<bool>>>, form: Entity<FormView>| Section { title: tr(title).into(), enabled, form };
        let sections = vec![
            section(s::LayerStyleDialog_BlendingOptions, None, blending),
            section(s::EditorCommands_Stroke, Some(cells.stroke.clone()), stroke),
            section(s::LayerStyleDialog_InnerShadow, Some(cells.inner_shadow.clone()), inner),
            section(s::LayerStyleDialog_ColorOverlay, Some(cells.color_overlay.clone()), overlay),
            section(s::LayerStyleDialog_OuterGlow, Some(cells.outer_glow.clone()), glow),
            section(s::LayerStyleDialog_DropShadow, Some(cells.drop_shadow.clone()), shadow),
        ];
        cx.new(|_| LayerStyleView { sections, selected: 0, changed })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cells_round_trip_a_layer_and_its_style() {
        let mut layer = Layer::group("L");
        layer.opacity = 0.75;
        layer.fill_opacity = 0.5;
        layer.blend_mode = LayerBlendMode::Multiply;
        let style = LayerStyle { drop_shadow: true, shadow_angle: 45.0, stroke_position: StrokePosition::Center, ..LayerStyle::default() };
        let modes = blend::layer_modes();
        let cells = Cells::new(&layer, &style, &modes);
        assert_eq!(cells.opacity.get(), 75.0);
        let mut copy = Layer::group("C");
        cells.write(&mut copy, &modes);
        assert_eq!((copy.opacity, copy.fill_opacity, copy.blend_mode), (0.75, 0.5, LayerBlendMode::Multiply));
        let written = copy.style.unwrap();
        assert!(written.drop_shadow);
        assert_eq!(written.shadow_angle, 45.0);
        assert_eq!(written.stroke_position, StrokePosition::Center);
        assert_eq!(position_name(StrokePosition::Outside), tr(s::Enum_StrokePosition_Outside));
    }
}
