//! The adjustment editors (#122 part 8a, `Dialogs/AdjustmentEditor.cs`) and Image > Adjustments' dialogs
//! (`AdjustmentDialogAsync`, with a live preview): one form per adjustment kind, used by the dialog and by the
//! Properties panel for an adjustment layer. Levels, Curves and Color Lookup came with part 8b; Match Color, Replace
//! Color and HDR Toning, with editors of their own, come with part 8c.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use gpui::prelude::*;
use gpui::{AnyElement, App, Context, SharedString, Window, WindowHandle, div, px};
use sharex_l10n::{Key, photo_editor as s, tr};
use sharex_photo_editor::adjustment::{AdjustmentKind, AdjustmentSettings};
use sharex_photo_editor::color::Color;
use sharex_photo_editor::geometry::RectI;
use sharex_photo_editor::imaging::{adjustments, color_match};
use sharex_photo_editor::layer::{LayerContent, LayerId};
use sharex_photo_editor::resources::{FOREGROUND_TO_BACKGROUND, GradientDefinition};
use sharex_ui::hsla;

use crate::form::FormView;
use crate::window::PhotoEditorWindow;

/// What a change in the editor runs (`changed`).
pub(crate) type Changed = Rc<dyn Fn(&mut App)>;

/// The kinds whose editor is ported.
pub(crate) const PORTED_KINDS: [AdjustmentKind; 19] = [
    AdjustmentKind::MatchColor,
    AdjustmentKind::HdrToning,
    AdjustmentKind::Levels,
    AdjustmentKind::Curves,
    AdjustmentKind::ColorLookup,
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
    /// The image the editor shows the histogram of and Levels' Auto reads (`histogramSource`).
    pub source: Option<Rc<tiny_skia::Pixmap>>,
    /// What Match Color reads of the editor, for that kind only.
    pub match_color: Option<Rc<MatchContext>>,
}

/// What Match Color's editor reads of the editor (`IEditorHost`): the target document, its active layer and selection,
/// and the open documents a source can come from.
pub(crate) struct MatchContext {
    pub target_doc: u64,
    /// The active layer when the editor was made: the adjustment layer itself in the Properties panel.
    pub target_layer: Option<LayerId>,
    /// `"{DisplayName} ({ActiveLayer.Name}, RGB/8)"`.
    pub label: String,
    /// Whether the target has a selection (Use Selection in Target is enabled); the selection itself is read when
    /// measured, as `SelectionAt` reads it.
    pub target_has_selection: bool,
    /// The target is the document as shown now (the Properties panel's editor, whose `Composite` C# repaints in place),
    /// not the image the dialog was opened on.
    pub live_target: bool,
    /// `editor.Views`, in tab order.
    pub docs: Vec<MatchDoc>,
}

/// An open document as a Match Color source: its name, whether it has a selection, and its layers for the Layer combo.
pub(crate) struct MatchDoc {
    pub id: u64,
    pub name: SharedString,
    pub has_selection: bool,
    /// Top-down, without groups, adjustment layers and the target layer (which changes under the live preview).
    pub layers: Vec<(LayerId, SharedString)>,
}

impl PhotoEditorWindow {
    /// Match Color's context from the active document, `None` with no document; `live_target` for the Properties
    /// panel's editor.
    pub(crate) fn match_context(&self, live_target: bool) -> Option<Rc<MatchContext>> {
        let entry = &self.docs[self.active?];
        let doc = &entry.doc;
        let target_layer = doc.active().map(|l| l.id());
        let label = format!("{} ({}, RGB/8)", doc.display_name(), doc.active().map_or("", |l| l.name.as_str()));
        let docs = self
            .docs
            .iter()
            .map(|e| MatchDoc {
                id: e.id,
                name: e.doc.display_name().into(),
                has_selection: e.doc.has_selection(),
                layers: e
                    .doc
                    .all_layers()
                    .into_iter()
                    .filter(|l| !l.is_group() && !matches!(l.content, LayerContent::Adjustment(_)) && !(e.id == entry.id && Some(l.id()) == target_layer))
                    .rev()
                    .map(|l| (l.id(), l.name.clone().into()))
                    .collect(),
            })
            .collect();
        Some(Rc::new(MatchContext { target_doc: entry.id, target_layer, label, target_has_selection: doc.has_selection(), live_target, docs }))
    }
}

/// `MatchColorEditor.MeasureTarget`: the target's statistics into the settings, over the document's selection when
/// `use_selection` and the image is the document's size (`doc_size`).
fn measure_target(settings: &mut AdjustmentSettings, target: Option<&tiny_skia::Pixmap>, selection: Option<&sharex_photo_editor::surface::Mask>, doc_size: (i32, i32), use_selection: bool) {
    let Some(target) = target else { return };
    let mask = selection.filter(|_| use_selection && (target.width() as i32, target.height() as i32) == doc_size);
    let weight = |x: i32, y: i32| mask.map_or(1.0, |m| m.get(x, y) as f32 / 255.0);
    if let Some(statistics) = color_match::measure(target, mask.map(|_| &weight as adjustments::Weight)) {
        color_match::store(settings, "target", statistics);
    }
}

/// `MatchColorEditor.MeasureSource`'s work: the source document flattened, or one of its layers, measured (over its
/// selection when `use_selection`), and its thumbnail at most 128 on a side.
fn measure_source(doc: &sharex_photo_editor::document::PhotoDocument, layer: Option<LayerId>, use_selection: bool) -> (Option<color_match::Statistics>, tiny_skia::Pixmap) {
    let bitmap = match layer.and_then(|id| doc.find_layer(id)) {
        Some(layer) => sharex_photo_editor::compositor::render_layer(doc, layer, true),
        None => sharex_photo_editor::compositor::flatten(doc),
    };
    let mask = doc.selection().filter(|_| use_selection);
    let weight = |x: i32, y: i32| mask.map_or(1.0, |m| m.get(x, y) as f32 / 255.0);
    let statistics = color_match::measure(&bitmap, mask.map(|_| &weight as adjustments::Weight));
    let (w, h) = thumbnail_size(bitmap.width() as i32, bitmap.height() as i32);
    (statistics, sharex_photo_editor::transforms::resize_image_pixels(&bitmap, w, h, sharex_photo_editor::resample::ResampleMethod::Bilinear))
}

/// The source preview's size: scaled to at most 128 on a side, never up, at least 1 (`(int)(width * scale)`).
fn thumbnail_size(width: i32, height: i32) -> (i32, i32) {
    let scale = (128.0 / width.max(height) as f32).min(1.0);
    (((width as f32 * scale) as i32).max(1), ((height as f32 * scale) as i32).max(1))
}

/// The room a kind's editor leaves under itself: C#'s `Build` adds its own empty form after an editor of its own
/// (Levels, Curves, ...), which the stack's spacing of 8 puts under it.
pub(crate) fn trailing_gap(kind: AdjustmentKind) -> f32 {
    if matches!(kind, AdjustmentKind::Levels | AdjustmentKind::Curves | AdjustmentKind::ColorLookup | AdjustmentKind::ReplaceColor | AdjustmentKind::MatchColor | AdjustmentKind::HdrToning) {
        8.0
    } else {
        0.0
    }
}

/// `CurveControl`'s points of `channel`, made the identity when they are missing (as its constructor does).
fn curve_points(settings: &mut AdjustmentSettings, channel: usize) -> &mut Vec<sharex_photo_editor::geometry::Point> {
    use sharex_photo_editor::geometry::Point;
    let curve = &mut settings.curves[channel];
    if curve.as_ref().is_none_or(|c| c.len() < 2) {
        *curve = Some(vec![Point::new(0.0, 0.0), Point::new(255.0, 255.0)]);
    }
    curve.as_mut().expect("set above")
}

/// `CurveControl`: the curve of `channel` over the histogram in a 256 × 256 box; a press on a point drags it, a press
/// elsewhere adds one, and a middle point dragged 20 out of the box goes.
/// A dragged point's x between its neighbours (`Math.Clamp(c.X, minX, maxX)`). C# throws when the neighbours are less
/// than 2 apart (`minX > maxX`); here the upper bound wins (D089).
pub(crate) fn drag_x(x: f32, min_x: f32, max_x: f32) -> f32 {
    x.max(min_x).min(max_x)
}

/// `CurveControl`'s own state, kept between frames: where its plot was drawn and the point being dragged.
#[derive(Clone, Default)]
struct CurveState {
    bounds: Rc<Cell<gpui::Bounds<gpui::Pixels>>>,
    drag: Rc<Cell<Option<usize>>>,
}

fn curve_control(settings: Rc<RefCell<AdjustmentSettings>>, channel: Rc<Cell<usize>>, histogram: [i32; 256], changed: Changed, state: CurveState) -> AnyElement {
    use sharex_photo_editor::geometry::Point;
    let CurveState { bounds, drag } = state;
    let to_curve = |b: gpui::Bounds<gpui::Pixels>, p: gpui::Point<gpui::Pixels>| {
        let (x, y) = (f32::from(p.x - b.origin.x), f32::from(p.y - b.origin.y));
        let (w, h) = (f32::from(b.size.width), f32::from(b.size.height));
        Point::new((x / w * 255.0).clamp(0.0, 255.0), ((h - y) / h * 255.0).clamp(0.0, 255.0))
    };
    let to_screen = |b: gpui::Bounds<gpui::Pixels>, p: Point| {
        let (w, h) = (f32::from(b.size.width), f32::from(b.size.height));
        gpui::point(b.origin.x + px(p.x / 255.0 * w), b.origin.y + px(h - p.y / 255.0 * h))
    };
    let paint = {
        let (settings, channel, bounds, drag, changed) = (settings.clone(), channel.clone(), bounds.clone(), drag.clone(), changed.clone());
        move |outer: gpui::Bounds<gpui::Pixels>, window: &mut Window, _: &mut App| {
            // The canvas reaches 4 past the box on every side, so the points' squares show whole at its edges; the box's
            // 1 px gray border is drawn here, under them, as the control draws over its `Border`.
            let frame = gpui::Bounds::new(gpui::point(outer.origin.x + px(4.0), outer.origin.y + px(4.0)), gpui::size(outer.size.width - px(8.0), outer.size.height - px(8.0)));
            window.paint_quad(gpui::outline(frame, hsla(sharex_theme::Rgba8::rgb(0x808080)), gpui::BorderStyle::Solid));
            let b = gpui::Bounds::new(gpui::point(frame.origin.x + px(1.0), frame.origin.y + px(1.0)), gpui::size(frame.size.width - px(2.0), frame.size.height - px(2.0)));
            bounds.set(b);
            window.paint_quad(gpui::fill(b, hsla(sharex_theme::Rgba8::rgb(0x1E1E1E))));
            let mut sorted = histogram;
            sorted.sort_unstable_by(|a, b| b.cmp(a));
            let max = sorted[2].max(1) as f32;
            let (w, h) = (f32::from(b.size.width), f32::from(b.size.height));
            let bars = hsla(sharex_theme::Rgba8 { r: 200, g: 200, b: 200, a: 80 });
            for (i, v) in histogram.iter().enumerate() {
                let bh = (*v as f32 / max).min(1.0) * h;
                let origin = gpui::point(b.origin.x + px(i as f32 * w / 256.0), b.origin.y + px(h - bh));
                window.paint_quad(gpui::fill(gpui::Bounds::new(origin, gpui::size(px(w / 256.0 + 0.5), px(bh))), bars));
            }
            // The grid: quarters across and down, and the diagonal. A 1 px line on a pixel edge covers half of the two
            // pixels beside it, as Avalonia draws it.
            let grid = hsla(sharex_theme::Rgba8 { r: 255, g: 255, b: 255, a: 60 });
            let half = hsla(sharex_theme::Rgba8 { r: 255, g: 255, b: 255, a: 30 });
            for i in 1..4 {
                let x = b.origin.x + px(w * i as f32 / 4.0);
                for dx in [-1.0, 0.0] {
                    window.paint_quad(gpui::fill(gpui::Bounds::new(gpui::point(x + px(dx), b.origin.y), gpui::size(px(1.0), b.size.height)), half));
                }
                let y = b.origin.y + px(h * i as f32 / 4.0);
                for dy in [-1.0, 0.0] {
                    window.paint_quad(gpui::fill(gpui::Bounds::new(gpui::point(b.origin.x, y + px(dy)), gpui::size(b.size.width, px(1.0))), half));
                }
            }
            let mut diagonal = gpui::PathBuilder::stroke(px(1.0));
            diagonal.move_to(gpui::point(b.origin.x, b.origin.y + b.size.height));
            diagonal.line_to(gpui::point(b.origin.x + b.size.width, b.origin.y));
            if let Ok(path) = diagonal.build() {
                window.paint_path(path, grid);
            }
            let mut s = settings.borrow_mut();
            let ch = channel.get();
            let points = curve_points(&mut s, ch).clone();
            let lut = adjustments::curve_lut(Some(&points));
            let color = match ch {
                1 => sharex_theme::Rgba8::rgb(0xFF0000),
                2 => sharex_theme::Rgba8::rgb(0x32CD32),
                3 => sharex_theme::Rgba8::rgb(0x1E90FF),
                _ => sharex_theme::Rgba8::rgb(0xFFFFFF),
            };
            let mut curve = gpui::PathBuilder::stroke(px(1.5));
            curve.move_to(to_screen(b, Point::new(0.0, lut[0] * 255.0)));
            for (x, v) in lut.iter().enumerate().skip(1) {
                curve.line_to(to_screen(b, Point::new(x as f32, v * 255.0)));
            }
            if let Ok(path) = curve.build() {
                window.paint_path(path, hsla(color));
            }
            for p in &points {
                let c = to_screen(b, *p);
                // An 8 × 8 rectangle with a 1 px pen on its edge: 9 × 9 to the pen's outer edge.
                let square = gpui::Bounds::new(gpui::point(c.x - px(4.5), c.y - px(4.5)), gpui::size(px(9.0), px(9.0)));
                window.paint_quad(gpui::quad(square, px(0.0), hsla(sharex_theme::Rgba8::rgb(0xFFFFFF)), px(1.0), hsla(sharex_theme::Rgba8::rgb(0x000000)), gpui::BorderStyle::Solid));
            }
            // While a point is dragged the window's moves and its release are the control's (`Pointer.Capture`).
            if drag.get().is_some() {
                let (settings, channel, drag, changed) = (settings.clone(), channel.clone(), drag.clone(), changed.clone());
                let released = drag.clone();
                window.on_mouse_event(move |_: &gpui::MouseUpEvent, phase, _, _| {
                    if phase == gpui::DispatchPhase::Capture {
                        released.set(None);
                    }
                });
                window.on_mouse_event(move |e: &gpui::MouseMoveEvent, phase, window, cx| {
                    if phase != gpui::DispatchPhase::Capture {
                        return;
                    }
                    let Some(index) = drag.get() else { return };
                    // The pointer is the control's while a button is held (`Pointer.Capture`), whichever it is.
                    if e.pressed_button.is_none() {
                        drag.set(None);
                        return;
                    }
                    let (x, y) = (f32::from(e.position.x - b.origin.x), f32::from(e.position.y - b.origin.y));
                    let (w, h) = (f32::from(b.size.width), f32::from(b.size.height));
                    let outside = x < -20.0 || y < -20.0 || x > w + 20.0 || y > h + 20.0;
                    {
                        let mut s = settings.borrow_mut();
                        let points = curve_points(&mut s, channel.get());
                        if index >= points.len() {
                            drag.set(None);
                            return;
                        }
                        if outside && points.len() > 2 && index > 0 && index < points.len() - 1 {
                            points.remove(index);
                            drag.set(None);
                        } else {
                            let c = to_curve(b, e.position);
                            let min_x = if index > 0 { points[index - 1].x + 1.0 } else { 0.0 };
                            let max_x = if index < points.len() - 1 { points[index + 1].x - 1.0 } else { 255.0 };
                            points[index] = Point::new(drag_x(c.x, min_x, max_x), c.y);
                        }
                    }
                    window.refresh();
                    changed(cx);
                });
            }
        }
    };
    let (for_press, for_bounds, for_drag, for_changed) = (settings.clone(), bounds.clone(), drag.clone(), changed.clone());
    let press = move |e: &gpui::MouseDownEvent, window: &mut Window, cx: &mut App| {
        let b = for_bounds.get();
        // The control is the plot; its border is the `Border` around it, which takes no press.
        if !b.contains(&e.position) {
            return;
        }
        let mut s = for_press.borrow_mut();
        let points = curve_points(&mut s, channel.get());
        let screen = |p: Point| to_screen(b, p);
        let hit = points.iter().position(|p| {
            let c = screen(*p);
            (f32::from(c.x - e.position.x)).abs() < 7.0 && (f32::from(c.y - e.position.y)).abs() < 7.0
        });
        let index = match hit {
            Some(i) => i,
            None => {
                let added = to_curve(b, e.position);
                points.push(added);
                points.sort_by(|a, b| a.x.total_cmp(&b.x));
                let i = points.iter().position(|p| *p == added).unwrap_or(0);
                drop(s);
                for_changed(cx);
                i
            }
        };
        for_drag.set(Some(index));
        window.refresh();
    };
    div()
        .id("pe-adjust-curve")
        .flex_none()
        .w(px(258.0))
        .h(px(258.0))
        .cursor_crosshair()
        .relative()
        .child(gpui::canvas(|_, _, _| (), move |b, _, window, cx| paint(b, window, cx)).absolute().top(px(-4.0)).left(px(-4.0)).w(px(266.0)).h(px(266.0)))
        // `OnPointerPressed` takes any button.
        .on_any_mouse_down(press)
        .into_any_element()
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
        AdjustmentKind::Levels => {
            // `LevelsEditor`: the channel, its histogram, its five sliders and Auto, 6 apart.
            let channels = ["rgb", "r", "g", "b"];
            let histograms = histograms.unwrap_or([[0; 256]; 4]);
            let names = vec!["RGB".into(), tr(s::AdjustmentEditor_Red).into(), tr(s::AdjustmentEditor_Green).into(), tr(s::AdjustmentEditor_Blue).into()];
            let (selected, cell) = grouped(form, s::AdjustmentEditor_ChannelColon, names, 0);
            // The histogram follows the channel.
            form.section(0);
            form.gap_before_next(6.0);
            let for_histogram = selected.clone();
            form.full(move |_, _, _| histogram(histograms[for_histogram.get().min(3)], 110.0));
            form.section(2);
            let mut groups = Vec::new();
            let mut sliders: Vec<(usize, String, f64)> = Vec::new();
            for channel in channels {
                let specs = [
                    (s::AdjustmentEditor_InputBlackColon, "inBlack", 0.0, 253.0, 0.0, 1.0, "0"),
                    (s::AdjustmentEditor_GammaColon, "gamma", 0.1, 9.99, 1.0, 0.01, "0.00"),
                    (s::AdjustmentEditor_InputWhiteColon, "inWhite", 2.0, 255.0, 255.0, 1.0, "0"),
                    (s::AdjustmentEditor_OutputBlackColon, "outBlack", 0.0, 255.0, 0.0, 1.0, "0"),
                    (s::AdjustmentEditor_OutputWhiteColon, "outWhite", 0.0, 255.0, 255.0, 1.0, "0"),
                ];
                let mut rows = Vec::new();
                for (label, key, min, max, default, step, format) in specs {
                    let key = format!("{channel}.{key}");
                    let row = slider(form, label, key.clone(), min, max, default, step, format, window, cx);
                    sliders.push((row, key, default));
                    rows.push(row);
                }
                // The inputs sit 6 under the histogram.
                form.set_gap_before(rows[0], 6.0);
                groups.push(rows);
            }
            show_groups(form, &groups, selected.get(), cx);
            *cell.borrow_mut() = groups;
            form.section(0);
            form.gap_before_next(6.0);
            // Auto: Auto Levels of the image per channel, into every channel's sliders.
            let (source, for_auto, changed_auto, sliders) = (host.source.clone(), settings.clone(), changed.clone(), Rc::new(sliders));
            form.full(move |_, _, cx| {
                let (source, settings, changed, sliders) = (source.clone(), for_auto.clone(), changed_auto.clone(), sliders.clone());
                div()
                    .flex()
                    .child(crate::controls::button("pe-adjust-auto", tr(s::AdjustmentEditor_Auto), None).on_click(cx.listener(move |form, _, window, cx| {
                        let Some(source) = &source else { return };
                        let computed = adjustments::auto_levels(source, true, 0.001);
                        {
                            let mut s = settings.borrow_mut();
                            for (key, value) in &computed.values {
                                s.set(key, *value);
                            }
                        }
                        for (row, key, default) in sliders.iter() {
                            let value = settings.borrow().get(key, *default as f32) as f64;
                            form.set_decimal(*row, value, window, cx);
                        }
                        changed(cx);
                    })))
                    .into_any_element()
            });
        }
        AdjustmentKind::Curves => {
            // `CurvesEditor`: the channel, the curve in its 1-px gray border, the hint and Reset Channel, 6 apart.
            let histogram = histograms.map(|h| h[0]).unwrap_or([0; 256]);
            let channel = Rc::new(Cell::new(0usize));
            let state = CurveState::default();
            let names = vec!["RGB".into(), tr(s::AdjustmentEditor_Red).into(), tr(s::AdjustmentEditor_Green).into(), tr(s::AdjustmentEditor_Blue).into()];
            let row = form.combo(tr(s::AdjustmentEditor_ChannelColon), names, channel.clone());
            // Another channel's points: a drag on this one's ends.
            let drag = state.drag.clone();
            form.on_change(row, move |_, _, cx| {
                drag.set(None);
                cx.notify();
            });
            // `CurveControl`'s constructor makes every channel's curve the identity where it has none.
            for c in 0..4 {
                curve_points(&mut settings.borrow_mut(), c);
            }
            form.gap_before_next(6.0);
            let (for_curve, for_channel, changed_curve) = (settings.clone(), channel.clone(), changed.clone());
            form.full(move |_, _, _| curve_control(for_curve.clone(), for_channel.clone(), histogram, changed_curve.clone(), state.clone()));
            form.gap_before_next(6.0);
            form.full(|_, _, _| div().text_size(px(11.0)).child(tr(s::AdjustmentEditor_CurvesHint)).into_any_element());
            form.gap_before_next(6.0);
            let (for_reset, reset_channel, changed_reset) = (settings.clone(), channel.clone(), changed.clone());
            form.full(move |_, _, cx| {
                let (settings, channel, changed) = (for_reset.clone(), reset_channel.clone(), changed_reset.clone());
                div()
                    .flex()
                    .child(crate::controls::button("pe-adjust-reset-channel", tr(s::AdjustmentEditor_ResetChannel), None).on_click(cx.listener(move |_, _, _, cx| {
                        use sharex_photo_editor::geometry::Point;
                        settings.borrow_mut().curves[channel.get()] = Some(vec![Point::new(0.0, 0.0), Point::new(255.0, 255.0)]);
                        cx.notify();
                        changed(cx);
                    })))
                    .into_any_element()
            });
        }
        AdjustmentKind::ColorLookup => {
            // `ColorLookupEditor`: the LUT's name and Load LUT...
            let name = Rc::new(RefCell::new(settings.borrow().lut.as_ref().map(|l| l.name.clone()).unwrap_or_else(|| tr(s::PropertiesPanel_None).to_string())));
            let (for_load, changed_load) = (settings.clone(), changed.clone());
            form.row(tr(s::ColorLookupEditor_LutFileColon), move |_, _, cx| {
                let (settings, changed, name) = (for_load.clone(), changed_load.clone(), name.clone());
                let label = name.borrow().clone();
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(label))
                    .child(crate::controls::button("pe-adjust-load-lut", tr(s::ColorLookupEditor_LoadLutEllipsis), None).on_click(cx.listener(move |_, _, window, cx| {
                        crate::dialogs::system_dialog_opened();
                        let receiver = cx.prompt_for_paths(gpui::PathPromptOptions { files: true, directories: false, multiple: false, prompt: None });
                        let owner = window.window_handle();
                        let (settings, changed, name) = (settings.clone(), changed.clone(), name.clone());
                        cx.spawn_in(window, async move |this, cx| {
                            let Some(path) = receiver.await.ok().and_then(|r| r.ok()).flatten().and_then(|p| p.into_iter().next()) else { return };
                            let loaded = cx.background_executor().spawn(async move { sharex_photo_editor::adjustment::ColorLut::load(&path) }).await;
                            let _ = this.update(cx, |_, cx| match loaded {
                                Ok(lut) => {
                                    *name.borrow_mut() = lut.name.clone();
                                    settings.borrow_mut().lut = Some(lut);
                                    cx.notify();
                                    changed(cx);
                                }
                                Err(e) => {
                                    let text = tr(s::ColorLookupEditor_CouldNotLoad).replacen("{0}", &e.to_string(), 1);
                                    crate::dialogs::message(owner, tr(s::Adjustments_ColorLookup).to_string(), text, |_| {}, cx);
                                }
                            });
                        })
                        .detach();
                    })))
                    .into_any_element()
            });
        }
        AdjustmentKind::MatchColor => {
            // `MatchColorEditor`: the destination, the image options and the statistics, each its own form.
            let context = host.match_color.clone();
            form.full(|_, _, _| header_row(tr(s::MatchColorEditor_DestinationImage)));
            let label: SharedString = context.as_ref().map_or_else(|| " (, RGB/8)".to_string(), |c| c.label.clone()).into();
            form.row(tr(s::MatchColorEditor_TargetColon), move |_, _, _| div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(label.clone()).into_any_element());
            form.full(|_, _, _| hsep_row());
            form.full(|_, _, _| header_row(tr(s::EditorCommands_ImageOptions)));
            form.section(1);
            slider(form, s::MatchColorEditor_LuminanceColon, "luminance".into(), 1.0, 200.0, 100.0, 1.0, "0", window, cx);
            slider(form, s::MatchColorEditor_ColorIntensityColon, "intensity".into(), 1.0, 200.0, 100.0, 1.0, "0", window, cx);
            slider(form, s::MatchColorEditor_FadeColon, "fade".into(), 0.0, 100.0, 0.0, 1.0, "0", window, cx);
            check(form, s::MatchColorEditor_Neutralize, "neutralize");
            form.full(|_, _, _| hsep_row());
            form.full(|_, _, _| header_row(tr(s::MatchColorEditor_ImageStatistics)));
            form.section(2);
            match_statistics(form, settings.clone(), changed.clone(), &host, context, cx);
        }
        AdjustmentKind::HdrToning => {
            // `HdrToningEditor`: its own form in a scroll viewer at most 640 high.
            let histogram = histograms.map(|h| h[0]).unwrap_or([0; 256]);
            let (for_inner, changed_inner) = (settings.clone(), changed.clone());
            let inner = FormView::build(window, cx, move |inner, window, cx| hdr_editor(inner, for_inner, changed_inner, histogram, window, cx));
            let scroll = gpui::ScrollHandle::new();
            form.full(move |_, _, cx| {
                let content = div().id("pe-hdr-scroll").flex_1().max_h(px(640.0)).overflow_y_scroll().track_scroll(&scroll).child(inner.clone());
                sharex_ui::scroll_bar::ScrollBarExt::vertical_scroll_bar(div().relative().flex_1().flex().child(content), &scroll, cx).into_any_element()
            });
        }
        _ => {
            // `AddFull(form, new TextBlock { Text = NoOptions })`.
            form.full(|_, _, _| div().child(tr(s::AdjustmentEditor_NoOptions)).into_any_element());
        }
    }
}

/// `MatchColorEditor.BuildStatistics`: the selection checks, the source document and layer, and the source's preview;
/// then the target measured (`MeasureTarget`).
fn match_statistics(form: &mut FormView, settings: Rc<RefCell<AdjustmentSettings>>, changed: Changed, host: &Host, context: Option<Rc<MatchContext>>, cx: &mut Context<FormView>) {
    let target = host.source.clone();
    let docs: Rc<[(u64, bool, Vec<(LayerId, SharedString)>)]> = context.iter().flat_map(|c| c.docs.iter().map(|d| (d.id, d.has_selection, d.layers.clone()))).collect();
    let (use_source, use_target) = (Rc::new(Cell::new(false)), Rc::new(Cell::new(false)));
    let source_row = form.check(tr(s::MatchColorEditor_UseSourceSelection), use_source.clone());
    form.set_enabled(source_row, false, cx);
    let target_row = form.check(tr(s::MatchColorEditor_UseTargetSelection), use_target.clone());
    form.set_enabled(target_row, context.as_ref().is_some_and(|c| c.target_has_selection), cx);
    let names: Vec<SharedString> = std::iter::once(SharedString::from(tr(s::PropertiesPanel_None))).chain(context.iter().flat_map(|c| c.docs.iter().map(|d| d.name.clone()))).collect();
    let (doc_choice, layer_choice) = (Rc::new(Cell::new(0usize)), Rc::new(Cell::new(0usize)));
    let doc_row = form.combo(tr(s::MatchColorEditor_SourceColon), names, doc_choice.clone());
    let layer_row = form.combo(tr(s::MatchColorEditor_LayerColon), vec![tr(s::EditorCommands_Merged).into()], layer_choice.clone());
    form.set_enabled(layer_row, false, cx);
    // `_sourcePreview`: the thumbnail at its own size, centred, hidden until a source is measured. Hidden, its grid row
    // still has the form's row spacing above it (measured: the Preview check is 8 lower than without it).
    let preview: Rc<RefCell<crate::form::FormImage>> = Rc::default();
    let size = Rc::new(Cell::new((0.0f32, 0.0f32)));
    form.keep_image(preview.clone());
    let (for_row, for_size) = (preview.clone(), size.clone());
    form.full(move |_, window, _| {
        let mut shown = for_row.borrow_mut();
        shown.release(window);
        let Some(image) = shown.current() else { return div().into_any_element() };
        let (w, h) = for_size.get();
        div().flex_1().flex().justify_center().child(gpui::img(gpui::ImageSource::Render(image)).w(px(w)).h(px(h))).into_any_element()
    });

    // `MeasureSource`, then `_changed()`: the source is the editor's document, measured after the event.
    let editor = host.editor;
    let measure: Rc<dyn Fn(&mut FormView, &mut Context<FormView>)> = {
        let (settings, changed, docs, use_source, doc_choice, layer_choice) = (settings.clone(), changed.clone(), docs.clone(), use_source.clone(), doc_choice.clone(), layer_choice.clone());
        // The panel's own adjustment layer and its document.
        let own_layer = context.as_ref().filter(|c| c.live_target).and_then(|c| Some((c.target_doc, c.target_layer?)));
        Rc::new(move |_, cx| {
            settings.borrow_mut().set("hasSource", 0.0);
            preview.borrow_mut().set(None);
            cx.notify();
            let Some((doc_id, _, layers)) = doc_choice.get().checked_sub(1).and_then(|i| docs.get(i)).cloned() else {
                changed(cx);
                return;
            };
            let for_changed = changed.clone();
            let layer = layer_choice.get().checked_sub(1).and_then(|i| layers.get(i)).map(|(id, _)| *id);
            let (settings, changed, preview, size, use_source, form_view) = (settings.clone(), changed.clone(), preview.clone(), size.clone(), use_source.clone(), cx.entity().downgrade());
            // The Properties panel's editor edits the layer's own settings in C#, so `hasSource` is already cleared on
            // the layer when its document is flattened as the source: the same here.
            let own_layer = own_layer.filter(|(doc, _)| *doc == doc_id).map(|(_, layer)| (layer, settings.borrow().clone()));
            cx.defer(move |cx| {
                let measured = editor
                    .update(cx, |v, _, _| {
                        let entry = v.docs.iter_mut().find(|e| e.id == doc_id)?;
                        if let Some((id, current)) = own_layer
                            && let Some(LayerContent::Adjustment(a)) = entry.doc.find_layer_mut(id).map(|l| &mut l.content)
                        {
                            a.settings = current;
                        }
                        Some(measure_source(&entry.doc, layer, use_source.get()))
                    })
                    .ok()
                    .flatten();
                // The document was closed since the list was made: no source, as with None.
                let Some((statistics, thumbnail)) = measured else {
                    for_changed(cx);
                    return;
                };
                if let Some(statistics) = statistics {
                    color_match::store(&mut settings.borrow_mut(), "source", statistics);
                    settings.borrow_mut().set("hasSource", 1.0);
                }
                size.set((thumbnail.width() as f32, thumbnail.height() as f32));
                preview.borrow_mut().set(Some(crate::thumbnails::to_image(&thumbnail)));
                let _ = form_view.update(cx, |_, cx| cx.notify());
                changed(cx);
            });
        })
    };
    {
        let measure = measure.clone();
        form.on_change(source_row, move |form, _, cx| measure(form, cx));
    }
    {
        let (settings, changed, target, use_target) = (settings.clone(), changed.clone(), target.clone(), use_target.clone());
        let (target_doc, live) = (context.as_ref().map(|c| c.target_doc), context.as_ref().is_some_and(|c| c.live_target));
        form.on_change(target_row, move |_, _, cx| {
            // The document's selection as it is now (and, in the Properties panel, the image as shown now), read from the
            // editor after the event.
            let (settings, changed, target, use_target) = (settings.clone(), changed.clone(), target.clone(), use_target.clone());
            cx.defer(move |cx| {
                let read = editor
                    .update(cx, |v, _, _| {
                        v.docs.iter().find(|e| Some(e.id) == target_doc).map(|e| {
                            let shown = if live { e.display.composite().map(|c| Rc::new(c.clone())) } else { None };
                            (e.doc.selection().cloned(), (e.doc.width(), e.doc.height()), shown)
                        })
                    })
                    .ok()
                    .flatten();
                let (mask, size, shown) = read.unwrap_or((None, (0, 0), None));
                let image = shown.or_else(|| target.clone());
                measure_target(&mut settings.borrow_mut(), image.as_deref(), mask.as_ref(), size, use_target.get());
                changed(cx);
            });
        });
    }
    {
        let (measure, docs, doc_choice, layer_choice) = (measure.clone(), docs.clone(), doc_choice.clone(), layer_choice.clone());
        form.on_change(doc_row, move |form, _, cx| {
            let doc = doc_choice.get().checked_sub(1).and_then(|i| docs.get(i));
            // `useSource.IsEnabled`: a source with a selection; `RebuildLayers`: Merged and the source's layers.
            form.set_enabled(source_row, doc.is_some_and(|d| d.1), cx);
            let items = std::iter::once(SharedString::from(tr(s::EditorCommands_Merged))).chain(doc.iter().flat_map(|d| d.2.iter().map(|(_, name)| name.clone()))).collect();
            form.set_items(layer_row, items, cx);
            layer_choice.set(0);
            form.set_enabled(layer_row, doc.is_some(), cx);
            measure(form, cx);
        });
    }
    form.on_change(layer_row, move |form, _, cx| measure(form, cx));
    if measures_target_when_made(context.as_deref(), &settings.borrow()) {
        measure_target(&mut settings.borrow_mut(), target.as_deref(), None, (0, 0), false);
    }
}

/// Whether the editor measures the target as it is made (`MeasureTarget()` in the constructor). The Properties
/// panel's does only for a layer with no target statistics yet (D090): otherwise it would measure the image the layer
/// already adjusts and write over the layer's saved statistics with no history step; ticking Use Selection in Target
/// measures it.
fn measures_target_when_made(context: Option<&MatchContext>, settings: &AdjustmentSettings) -> bool {
    !context.is_some_and(|c| c.live_target) || settings.get("target.meanL", f32::NAN).is_nan()
}

/// A `TextBlock.header`: semibold, #EDEDED.
fn header_row(text: &'static str) -> AnyElement {
    div().font_weight(gpui::FontWeight::SEMIBOLD).text_color(hsla(sharex_theme::Rgba8::rgb(0xEDEDED))).child(text).into_any_element()
}

/// A `Border.hsep`: a 1 px divider 4 in from each side and 4 above and below.
fn hsep_row() -> AnyElement {
    div().flex_1().mx(px(4.0)).my(px(4.0)).h(px(1.0)).bg(hsla(sharex_theme::photo_editor::colors::DIVIDER)).into_any_element()
}

/// Fluent's `Expander`: a 48-high header with the text and a chevron, the content under it while open.
fn expander(open: Rc<Cell<bool>>, header: &'static str, content: AnyElement, cx: &mut Context<FormView>) -> AnyElement {
    let is_open = open.get();
    let border = hsla(sharex_theme::Rgba8::rgb(0x565656));
    let head = div()
        .id("pe-expander-header")
        .h(px(48.0))
        .px(px(8.0))
        .flex()
        .items_center()
        .justify_between()
        .group("pe-expander")
        .bg(hsla(sharex_theme::Rgba8::rgb(0x262626)))
        .hover(|s| s.bg(hsla(sharex_theme::Rgba8::rgb(0x0A0A0A))))
        .border_1()
        .border_color(border)
        .rounded(px(4.0))
        .when(is_open, |d| d.rounded_b(px(0.0)))
        .child(header)
        .child(div().w(px(32.0)).h(px(32.0)).rounded(px(4.0)).group_hover("pe-expander", |s| s.bg(hsla(sharex_theme::Rgba8::rgb(0x222222)))).flex().items_center().justify_center().child(sharex_ui::icon(if is_open { sharex_icons::app::CHEVRON_UP } else { sharex_icons::app::CHEVRON_DOWN }, 20.0, sharex_theme::photo_editor::colors::TEXT)))
        .on_click(cx.listener(move |_, _, _, cx| {
            open.set(!open.get());
            cx.notify();
        }));
    div()
        .w_full()
        .flex()
        .flex_col()
        .child(head)
        .when(is_open, |d| d.child(div().border_1().border_t_0().border_color(hsla(sharex_theme::Rgba8::rgb(0x5B5B5B))).rounded_b(px(4.0)).pl(px(8.0)).pt(px(4.0)).pb(px(8.0)).child(content)))
        .into_any_element()
}

/// `HdrToningEditor`: the preset and the method, then the method's controls: Local Adaptation's sections and toning
/// curve, Exposure and Gamma's sliders, or "No options".
fn hdr_editor(form: &mut FormView, settings: Rc<RefCell<AdjustmentSettings>>, changed: Changed, histogram: [i32; 256], window: &mut Window, cx: &mut Context<FormView>) {
    use sharex_photo_editor::imaging::hdr_toning::{self, PRESETS};
    let add_slider = |form: &mut FormView, label: Key, key: &'static str, min: f64, max: f64, default: f64, step: f64, format: &'static str, window: &mut Window, cx: &mut Context<FormView>| -> usize {
        let cell = Rc::new(Cell::new(settings.borrow().get(key, default as f32) as f64));
        let row = form.slider_decimal(tr(label), min, max, cell.clone(), step, format, window, cx);
        let (settings, changed) = (settings.clone(), changed.clone());
        form.on_change(row, move |_, _, cx| {
            settings.borrow_mut().set(key, cell.get() as f32);
            changed(cx);
        });
        row
    };
    // The preset and the method.
    let preset = Rc::new(Cell::new(0usize));
    let preset_row = form.combo(tr(s::HdrToningEditor_PresetColon), PRESETS.iter().map(|p| p.name().into()).collect(), preset.clone());
    // `(HdrMethod)(int)settings.Get("method")`: a value outside the four selects the first in the combo
    // (`Math.Max(0, FindIndex)`), and `Rebuild`'s switch shows "No options" for it.
    let raw = settings.borrow().get("method", 0.0) as i32;
    let known = (0..4).contains(&raw);
    let method = Rc::new(Cell::new(if known { raw as usize } else { 0 }));
    let shown_group = if known { raw as usize } else { 1 };
    let method_names = vec![
        tr(s::HdrToningEditor_LocalAdaptation).into(),
        tr(s::HdrToningEditor_EqualizeHistogram).into(),
        tr(s::HdrToningEditor_ExposureAndGamma).into(),
        tr(s::HdrToningEditor_HighlightCompression).into(),
    ];
    let method_row = form.combo(tr(s::HdrToningEditor_MethodColon), method_names, method.clone());
    form.full(|_, _, _| hsep_row());
    // Local Adaptation.
    let mut local = Vec::new();
    local.push(form.full(|_, _, _| header_row(tr(s::HdrToningEditor_EdgeGlow))));
    form.section(1);
    let radius = add_slider(form, s::HdrToningEditor_RadiusColon, "radius", 1.0, 500.0, 300.0, 1.0, "0", window, cx);
    let strength = add_slider(form, s::HdrToningEditor_StrengthColon, "strength", 0.1, 4.0, 0.52, 0.01, "0.00", window, cx);
    let smooth = Rc::new(Cell::new(settings.borrow().get("smoothEdges", 0.0) > 0.0));
    let smooth_row = form.check(tr(s::HdrToningEditor_SmoothEdges), smooth.clone());
    {
        let (settings, changed, smooth) = (settings.clone(), changed.clone(), smooth.clone());
        form.on_change(smooth_row, move |_, _, cx| {
            settings.borrow_mut().set("smoothEdges", if smooth.get() { 1.0 } else { 0.0 });
            changed(cx);
        });
    }
    local.extend([radius, strength, smooth_row]);
    form.section(0);
    local.push(form.full(|_, _, _| header_row(tr(s::HdrToningEditor_ToneAndDetail))));
    form.section(2);
    let gamma = add_slider(form, s::AdjustmentEditor_GammaColon, "gamma", 0.1, 2.0, 1.0, 0.01, "0.00", window, cx);
    let exposure = add_slider(form, s::AdjustmentEditor_ExposureColon, "exposure", -5.0, 5.0, 0.0, 0.01, "0.00", window, cx);
    let detail = add_slider(form, s::HdrToningEditor_DetailColon, "detail", -100.0, 300.0, 30.0, 1.0, "0", window, cx);
    local.extend([gamma, exposure, detail]);
    form.section(0);
    local.push(form.full(|_, _, _| header_row(tr(s::HdrToningEditor_Advanced))));
    form.section(3);
    let shadow = add_slider(form, s::HdrToningEditor_ShadowColon, "shadow", -100.0, 100.0, 0.0, 1.0, "0", window, cx);
    let highlight = add_slider(form, s::HdrToningEditor_HighlightColon, "highlight", -100.0, 100.0, 0.0, 1.0, "0", window, cx);
    let vibrance = add_slider(form, s::AdjustmentEditor_VibranceColon, "vibrance", -100.0, 100.0, 0.0, 1.0, "0", window, cx);
    let saturation = add_slider(form, s::AdjustmentEditor_SaturationColon, "saturation", -100.0, 100.0, 20.0, 1.0, "0", window, cx);
    local.extend([shadow, highlight, vibrance, saturation]);
    form.section(0);
    // The toning curve in an expander, closed at first; `CurveControl`'s constructor makes curve 0 the identity where
    // it has none, when Local Adaptation is built.
    if shown_group == 0 {
        curve_points(&mut settings.borrow_mut(), 0);
    }
    let open = Rc::new(Cell::new(false));
    let (for_expander, state, for_curve, changed_curve) = (open.clone(), CurveState::default(), settings.clone(), changed.clone());
    local.push(form.full(move |_, _, cx| {
        let (settings, changed) = (for_curve.clone(), changed_curve.clone());
        let curve = curve_control(settings.clone(), Rc::new(Cell::new(0)), histogram, changed.clone(), state.clone());
        let reset = crate::controls::button("pe-hdr-reset-curve", tr(s::HdrToningEditor_ResetCurve), None).on_click(cx.listener(move |_, _, _, cx| {
            use sharex_photo_editor::geometry::Point;
            settings.borrow_mut().curves[0] = Some(vec![Point::new(0.0, 0.0), Point::new(255.0, 255.0)]);
            cx.notify();
            changed(cx);
        }));
        let content = div().flex().flex_col().gap(px(6.0)).child(curve).child(div().flex().child(reset)).into_any_element();
        expander(for_expander.clone(), tr(s::HdrToningEditor_ToningCurveAndHistogram), content, cx)
    }));
    // Exposure and Gamma.
    form.section(4);
    let global_exposure = add_slider(form, s::AdjustmentEditor_ExposureColon, "globalExposure", -20.0, 20.0, 0.0, 0.01, "0.00", window, cx);
    let global_gamma = add_slider(form, s::AdjustmentEditor_GammaColon, "globalGamma", 0.01, 9.99, 1.0, 0.01, "0.00", window, cx);
    form.section(0);
    // The others: `TextBlock.dim`.
    let none = form.full(|_, _, _| div().text_color(hsla(sharex_theme::photo_editor::colors::TEXT_DIM)).child(tr(s::HdrToningEditor_NoOptions)).into_any_element());
    let groups = vec![local, vec![none], vec![global_exposure, global_gamma], vec![none]];
    show_groups(form, &groups, shown_group, cx);
    let groups = Rc::new(groups);
    {
        let (settings, changed, groups, open) = (settings.clone(), changed.clone(), groups.clone(), open.clone());
        form.on_change(method_row, move |form, _, cx| {
            let chosen = method.get();
            settings.borrow_mut().set("method", chosen as f32);
            // `Rebuild`: a new expander, closed, and a new curve control.
            open.set(false);
            if chosen == 0 {
                curve_points(&mut settings.borrow_mut(), 0);
            }
            show_groups(form, &groups, chosen, cx);
            changed(cx);
        });
    }
    // A preset sets Local Adaptation's sliders and resets the curve; the method stays.
    let sliders: Vec<(usize, &'static str)> = vec![(radius, "radius"), (strength, "strength"), (gamma, "gamma"), (exposure, "exposure"), (detail, "detail"), (shadow, "shadow"), (highlight, "highlight"), (vibrance, "vibrance"), (saturation, "saturation")];
    form.on_change(preset_row, move |form, window, cx| {
        hdr_toning::apply_preset(&mut settings.borrow_mut(), preset.get());
        for (row, key) in &sliders {
            let value = settings.borrow().get(key, 0.0) as f64;
            form.set_decimal(*row, value, window, cx);
        }
        smooth.set(settings.borrow().get("smoothEdges", 0.0) > 0.0);
        open.set(false);
        cx.notify();
        changed(cx);
    });
}

/// Shows the rows of group `chosen` and hides the other groups' rows (a row in several groups shows when one of them
/// is chosen).
fn show_groups(form: &mut FormView, groups: &[Vec<usize>], chosen: usize, cx: &mut Context<FormView>) {
    let shown = groups.get(chosen).cloned().unwrap_or_default();
    for rows in groups {
        for r in rows {
            form.set_visible(*r, shown.contains(r), cx);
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
        let match_color = if kind == AdjustmentKind::MatchColor { self.match_context(false) } else { None };
        let mut host = Host { editor: handle, foreground: self.foreground, background: self.background, source: None, match_color };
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
            host.source = Some(Rc::new(smart.source.pixmap().clone()));
            let (for_form, host2) = (settings.clone(), host.clone());
            // The smart object the dialog was opened on (C#'s captured `smart`), whichever document is active at OK.
            let (doc_id, layer_id) = (self.active.map(|i| self.docs[i].id), layer.map(|l| l.id()));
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
                        let Some(entry) = v.docs.iter_mut().find(|e| Some(e.id) == doc_id) else { return };
                        let doc = &mut entry.doc;
                        let Some(LayerContent::SmartObject(smart)) = layer_id.and_then(|id| doc.find_layer_mut(id)).map(|l| &mut l.content) else { return };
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
        host.source = Some(Rc::new(source));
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
                    // `StackPanelWith(editor, preview)`: the Preview check 10 under the editor (and the room it leaves).
                    form.gap_before_next(10.0 + trailing_gap(kind));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curves_start_as_the_identity_and_own_editors_leave_room() {
        use sharex_photo_editor::geometry::Point;
        let mut s = AdjustmentSettings::new(AdjustmentKind::Curves);
        s.curves[2] = Some(vec![Point::new(10.0, 20.0)]);
        // A missing curve, or one of fewer than two points, is the identity (`CurveControl`'s constructor).
        assert_eq!(*curve_points(&mut s, 2), vec![Point::new(0.0, 0.0), Point::new(255.0, 255.0)]);
        assert_eq!(curve_points(&mut s, 0).len(), 2);
        assert_eq!(trailing_gap(AdjustmentKind::Levels), 8.0);
        assert_eq!(trailing_gap(AdjustmentKind::HueSaturation), 0.0);
        assert_eq!(dialog_kind("image.adjust.Curves"), Some(AdjustmentKind::Curves));
        assert_eq!(dialog_kind("image.adjust.Invert"), None);
    }

    #[test]
    fn the_panels_match_color_editor_keeps_the_layers_target_statistics() {
        let context = |live_target| MatchContext { target_doc: 1, target_layer: None, label: String::new(), target_has_selection: false, live_target, docs: Vec::new() };
        let mut s = AdjustmentSettings::new(AdjustmentKind::MatchColor);
        // A layer with no target statistics yet is measured, as C# measures it.
        assert!(measures_target_when_made(Some(&context(true)), &s));
        color_match::store(&mut s, "target", color_match::Statistics::default());
        assert!(measures_target_when_made(None, &s));
        assert!(measures_target_when_made(Some(&context(false)), &s));
        assert!(!measures_target_when_made(Some(&context(true)), &s));
    }

    #[test]
    fn the_match_color_source_preview_fits_in_128() {
        assert_eq!(thumbnail_size(640, 480), (128, 96));
        assert_eq!(thumbnail_size(100, 40), (100, 40));
        assert_eq!(thumbnail_size(1000, 3), (128, 1));
        assert_eq!(thumbnail_size(3, 129), (2, 128));
        assert_eq!(dialog_kind("image.adjust.MatchColor"), Some(AdjustmentKind::MatchColor));
    }

    #[test]
    fn match_color_measures_the_target_over_its_selection_only_at_the_documents_size() {
        let mut target = tiny_skia::Pixmap::new(2, 1).unwrap();
        target.pixels_mut()[0] = tiny_skia::PremultipliedColorU8::from_rgba(255, 0, 0, 255).unwrap();
        target.pixels_mut()[1] = tiny_skia::PremultipliedColorU8::from_rgba(0, 0, 255, 255).unwrap();
        let selection = sharex_photo_editor::surface::Mask::from_data(2, 1, vec![255, 0]);
        let measured = |size, on| {
            let mut s = AdjustmentSettings::new(AdjustmentKind::MatchColor);
            measure_target(&mut s, Some(&target), Some(&selection), size, on);
            (s.get("target.meanA", 0.0), s.get("target.deviationA", 0.0))
        };
        let whole = measured((2, 1), false);
        // Over the selection: the red pixel alone, so no spread.
        let selected = measured((2, 1), true);
        assert!(whole.1 > 1.0 && selected.1 < 0.1 && selected.0 > whole.0, "{whole:?} {selected:?}");
        // An image of another size than the document (a smart object's source) is measured whole.
        assert_eq!(measured((4, 4), true), whole);
    }

    #[test]
    fn a_dragged_curve_point_stays_between_close_neighbours() {
        assert_eq!(drag_x(50.0, 1.0, 254.0), 50.0);
        assert_eq!(drag_x(-3.0, 1.0, 254.0), 1.0);
        // Neighbours less than 2 apart, where C# throws (D089): the upper bound.
        assert_eq!(drag_x(10.0, 0.0, -1.0), -1.0);
        assert_eq!(drag_x(10.0, 256.0, 255.0), 255.0);
    }
}
