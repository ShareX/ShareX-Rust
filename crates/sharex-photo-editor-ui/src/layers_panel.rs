//! The Layers panel (`UI/Panels/LayersPanel.cs`): the active layer's blending, opacity, fill and locks over the list
//! of layers (visibility, thumbnails, masks, names and badges), which selects, renames, reorders by dragging and opens
//! the layer menu, and the buttons under it (link, style, mask, fill or adjustment layer, group, new layer, delete).

use crate::controls;
use crate::thumbnails::ThumbCache;
use crate::window::{tooltip, PhotoEditorWindow};
use gpui::component::input::{InputEvent, InputState};
use gpui::prelude::FluentBuilder;
use gpui::{
    canvas, div, img, px, AnyElement, AppContext, Bounds, Context, Entity, Focusable, ImageSource, InteractiveElement, IntoElement, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, ObjectFit, ParentElement, Pixels, Point, RenderImage, ScrollHandle, StatefulInteractiveElement, Styled, StyledImage,
    Subscription, Window,
};
use sharex_icons::photo_editor as icons;
use sharex_l10n::{photo_editor as s, tr, Key};
use sharex_photo_editor::blend::{self, LayerBlendMode};
use sharex_photo_editor::commands::{CommandOutcome, DropPosition};
use sharex_photo_editor::document::PhotoDocument;
use sharex_photo_editor::imaging::{image_ops, mask_ops::{self, SelectionMode}};
use sharex_photo_editor::layer::{Layer, LayerContent, LayerId};
use sharex_theme::photo_editor::colors as c;
use sharex_theme::Rgba8;
use sharex_ui::flyout::{FlyoutEntry, FlyoutMenu};
use sharex_ui::{hsla, icon};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

/// `SelectedBrush`: a selected row.
const ROW_SELECTED: Rgba8 = Rgba8::rgb(0x4B4B4B);
/// The rows' and the eye column's separators.
const ROW_LINE: Rgba8 = Rgba8::rgb(0x242424);
/// `ThumbFrame`: a thumbnail's frame when it isn't the one being edited.
const THUMB_FRAME: Rgba8 = Rgba8::rgb(0x1A1A1A);
/// The header's and the footer's separators.
const EDGE: Rgba8 = Rgba8::rgb(0x282828);
/// The list's `ScrollViewer`.
const LIST: Rgba8 = Rgba8::rgb(0x2B2B2B);
/// A name that isn't selected.
const NAME: Rgba8 = Rgba8::rgb(0xD0D0D0);

/// Each row's layer and bounds as drawn, top to bottom.
type RowBounds = Rc<RefCell<Vec<(LayerId, Bounds<Pixels>)>>>;

/// Which number box.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Percent {
    Opacity,
    Fill,
}

/// A press on a row that may become a drag to reorder (`_dragLayer`, `_dragStart`, `_dragging`, `_drop`,
/// `_overTrash`).
#[derive(Clone, Debug)]
struct LayerDrag {
    /// The document the press was in: a drag ends with it (another document activated, the panel hidden).
    doc: u64,
    layer: LayerId,
    start_y: f32,
    dragging: bool,
    drop: Option<(LayerId, DropPosition)>,
    over_trash: bool,
}

/// What the panel keeps between frames.
pub(crate) struct LayersPanel {
    opacity: Entity<InputState>,
    fill: Entity<InputState>,
    _subscriptions: Vec<Subscription>,
    /// The document and layer the boxes were last set for (`RefreshHeader`).
    shown_for: Option<(u64, LayerId)>,
    blend_open: bool,
    drag: Option<LayerDrag>,
    /// Each row's bounds as last drawn, top to bottom (read by the drag and the drop line), the ones this frame's layout
    /// measures (they become `rows` at the next render), and the list content's.
    rows: RowBounds,
    next_rows: RowBounds,
    /// Whether the panel was drawn this frame: a drag or an open list ends when it isn't.
    pub(crate) drawn: bool,
    content: Rc<Cell<Bounds<Pixels>>>,
    trash: Rc<Cell<Bounds<Pixels>>>,
    adjust: Rc<Cell<Bounds<Pixels>>>,
    /// The blend combo's drawn width: its list is at least as wide.
    blend_width: Rc<Cell<f32>>,
    scroll: ScrollHandle,
}

impl LayersPanel {
    /// The panel with its two number boxes (`DialogsNumber`: 0 to 100 by 1, whole numbers shown, 42 wide).
    pub(crate) fn new(window: &mut Window, cx: &mut Context<PhotoEditorWindow>) -> Self {
        let opacity = cx.new(|cx| InputState::new(window, cx));
        let fill = cx.new(|cx| InputState::new(window, cx));
        let subscriptions = [(opacity.clone(), Percent::Opacity), (fill.clone(), Percent::Fill)]
            .into_iter()
            .map(|(state, which)| {
                cx.subscribe_in(&state, window, move |v, state, e: &InputEvent, window, cx| match e {
                    // `NumericUpDown`: text that is a number in the range is the value at once.
                    InputEvent::Change => {
                        if let Ok(n) = state.read(cx).value().trim().parse::<f64>()
                            && (0.0..=100.0).contains(&n)
                        {
                            v.set_layer_percent(which, n, cx);
                        }
                    }
                    // `OnLostFocus` shows the value again.
                    InputEvent::Blur => {
                        v.layers.shown_for = None;
                        let _ = window;
                        cx.notify();
                    }
                    _ => {}
                })
            })
            .collect();
        LayersPanel {
            opacity,
            fill,
            _subscriptions: subscriptions,
            shown_for: None,
            blend_open: false,
            drag: None,
            rows: Default::default(),
            next_rows: Default::default(),
            drawn: false,
            content: Default::default(),
            trash: Default::default(),
            adjust: Default::default(),
            blend_width: Default::default(),
            scroll: ScrollHandle::new(),
        }
    }

    /// The panel wasn't drawn this frame: a drag in it ends (its release goes nowhere) and the blend list closes.
    pub(crate) fn hidden(&mut self) {
        self.drag = None;
        self.blend_open = false;
    }

    /// Whether the blend list is open.
    pub(crate) fn blend_open(&self) -> bool {
        self.blend_open
    }

    /// Whether one of the panel's number boxes has the keyboard (typing there isn't a shortcut).
    pub(crate) fn typing(&self, window: &Window, cx: &gpui::App) -> bool {
        self.opacity.read(cx).focus_handle(cx).is_focused(window) || self.fill.read(cx).focus_handle(cx).is_focused(window)
    }
}

/// `SelectLayer`: Ctrl adds or takes away the layer (the active one stays selected), Shift adds the rows from the
/// active one to it, otherwise the layer alone; it becomes the active layer, its pixels (not its mask) edited.
pub fn select_layer(doc: &mut PhotoDocument, id: LayerId, ctrl: bool, shift: bool) {
    if ctrl {
        if !doc.selected_layer_ids.insert(id) {
            doc.selected_layer_ids.remove(&id);
        }
        if let Some(active) = doc.active_layer {
            doc.selected_layer_ids.insert(active);
        }
    } else if shift && let Some(active) = doc.active_layer {
        let order: Vec<LayerId> = doc.layer_list_top_down().into_iter().map(|(l, _)| l).collect();
        if let (Some(a), Some(b)) = (order.iter().position(|l| *l == active), order.iter().position(|l| *l == id)) {
            doc.selected_layer_ids.extend(order[a.min(b)..=a.max(b)].iter().copied());
        }
    } else {
        doc.selected_layer_ids.clear();
        doc.selected_layer_ids.insert(id);
    }
    doc.active_layer = Some(id);
    doc.editing_mask = false;
    doc.active_channel = None;
}

/// Whether the layer is the active one or selected (`IsSelected`).
pub fn is_selected(doc: &PhotoDocument, id: LayerId) -> bool {
    doc.active_layer == Some(id) || doc.selected_layer_ids.contains(&id)
}

/// A press on the eye: shows or hides the layer; with Alt, shows only it among its siblings, or all of them again
/// when it already was the only one shown. Returns whether the layer shows now.
pub fn press_eye(doc: &mut PhotoDocument, id: LayerId, alt: bool) -> bool {
    if alt {
        let parent = doc.parent_of(id);
        let siblings: Vec<LayerId> = doc.all_layers().into_iter().filter(|l| l.id() != id && doc.parent_of(l.id()) == parent).map(|l| l.id()).collect();
        let visible = doc.find_layer(id).is_some_and(|l| l.visible);
        let solo = visible && siblings.iter().all(|s| doc.find_layer(*s).is_some_and(|l| !l.visible));
        for s in siblings {
            if let Some(l) = doc.find_layer_mut(s) {
                l.visible = solo;
            }
        }
        if let Some(l) = doc.find_layer_mut(id) {
            l.visible = true;
        }
    } else if let Some(l) = doc.find_layer_mut(id) {
        l.visible = !l.visible;
    }
    doc.find_layer(id).is_some_and(|l| l.visible)
}

/// Where a drag over a row at `t` (0 at its top, 1 at its bottom) drops: into a group in its middle 40%, else above
/// or below its middle (`UpdateDrop`).
pub fn drop_position(t: f32, group: bool) -> DropPosition {
    if group && t > 0.3 && t < 0.7 {
        DropPosition::Inside
    } else if t < 0.5 {
        DropPosition::Above
    } else {
        DropPosition::Below
    }
}

/// `LoadLayerTransparency`: the layer as drawn (with its mask) becomes the selection, added to it with Shift, taken
/// from it with Alt.
pub fn load_layer_transparency(doc: &mut PhotoDocument, id: LayerId, mode: SelectionMode) -> CommandOutcome {
    let Some(layer) = doc.find_layer(id).cloned() else { return CommandOutcome::Nothing };
    let rendered = sharex_photo_editor::compositor::render_layer(doc, &layer, true);
    let mask = image_ops::to_mask(&rendered, true);
    let selection = mask_ops::combine(doc.selection(), &mask, mode);
    doc.set_selection(selection);
    doc.commit(tr(s::EditorCommands_LoadSelection));
    CommandOutcome::Committed(s::EditorCommands_LoadSelection)
}

/// The blend modes the combo lists (`BlendModes.LayerModes.Prepend(PassThrough)`).
fn blend_items() -> Vec<LayerBlendMode> {
    std::iter::once(LayerBlendMode::PassThrough).chain(blend::layer_modes()).collect()
}

/// A layer's thumbnail when it is an icon (`GroupLayer`, `TextLayer`, `AdjustmentLayer`): the icon and its size.
fn icon_thumb(layer: &Layer) -> Option<(&'static str, f32)> {
    match &layer.content {
        LayerContent::Group(g) if g.is_artboard() => Some((icons::ARTBOARD, 20.0)),
        LayerContent::Group(_) => Some((icons::FOLDER, 16.0)),
        LayerContent::Text(_) => Some((icons::HORIZONTAL_TYPE, 20.0)),
        LayerContent::Adjustment(_) => Some((icons::ADJUSTMENT, 16.0)),
        _ => None,
    }
}

/// The context menu's items (`ShowContextMenu`): `None` is a separator.
fn context_items(background: bool) -> Vec<Option<(Key, &'static str)>> {
    let mut items = Vec::new();
    if background {
        items.extend([Some((s::EditorCommands_LayerFromBackground, "layer.fromBackground")), None]);
    }
    items.extend([
        Some((s::LayersPanel_LayerPropertiesEllipsis, "layer.rename")),
        Some((s::LayersPanel_BlendingOptionsEllipsis, "layer.style")),
        None,
        Some((s::LayersPanel_DuplicateLayerEllipsis, "layer.duplicate")),
        Some((s::EditorCommands_DeleteLayer, "layer.delete")),
        Some((s::LayersPanel_GroupFromLayersEllipsis, "layer.group")),
        None,
        Some((s::EditorCommands_ConvertToSmartObject, "layer.smart.convert")),
        Some((s::EditorCommands_RasterizeLayer, "layer.rasterize")),
        Some((s::EditorCommands_RasterizeLayerStyle, "layer.rasterizeStyle")),
        None,
        Some((s::EditorCommands_AddLayerMask, "layer.mask.revealAll")),
        Some((s::EditorCommands_ApplyLayerMask, "layer.mask.apply")),
        Some((s::EditorCommands_DeleteLayerMask, "layer.mask.delete")),
        Some((s::EditorCommands_CreateClippingMask, "layer.clip")),
        None,
        Some((s::EditorCommands_CopyLayerStyle, "layer.style.copy")),
        Some((s::EditorCommands_PasteLayerStyle, "layer.style.paste")),
        Some((s::EditorCommands_ClearLayerStyle, "layer.style.clear")),
        None,
        Some((s::EditorCommands_LinkUnlinkLayers, "layer.link")),
        None,
        Some((s::EditorCommands_MergeDown, "layer.mergeDown")),
        Some((s::EditorCommands_MergeVisible, "layer.mergeVisible")),
        Some((s::EditorCommands_FlattenImage, "layer.flatten")),
    ]);
    items
}

/// A text of the header (`Text`): 12px, centred.
fn label(text: impl Into<gpui::SharedString>) -> gpui::Div {
    div().flex_none().whitespace_nowrap().child(text.into())
}

/// A measuring child: `store` gets the parent's bounds each frame.
fn measure(store: Rc<Cell<Bounds<Pixels>>>) -> impl IntoElement {
    canvas(move |b, _, _| store.set(b), |_, _, _, _| {}).absolute().inset_0()
}

impl PhotoEditorWindow {
    /// The active document's entry.
    fn active_entry_mut(&mut self) -> Option<&mut crate::documents::DocumentEntry> {
        self.active.map(|i| &mut self.docs[i])
    }

    /// `Editor.Commit(name)`: a history state recorded and the canvas redrawn.
    fn commit_layers(&mut self, name: Key, cx: &mut Context<Self>) {
        if let Some(entry) = self.active_entry_mut() {
            entry.doc.commit(tr(name));
            entry.doc.invalidate(None);
        }
        cx.notify();
    }

    /// The opacity or fill box changed to `value` percent.
    fn set_layer_percent(&mut self, which: Percent, value: f64, cx: &mut Context<Self>) {
        let Some(entry) = self.active_entry_mut() else { return };
        let Some(layer) = entry.doc.active_mut() else { return };
        let field = match which {
            Percent::Opacity => &mut layer.opacity,
            Percent::Fill => &mut layer.fill_opacity,
        };
        // `ValueChanged` fires when the value differs from the one shown (the rounded percentage).
        if (*field as f64 * 100.0).round() == value {
            return;
        }
        *field = (value / 100.0) as f32;
        self.commit_layers(if which == Percent::Opacity { s::LayersPanel_OpacityChange } else { s::LayersPanel_FillOpacityChange }, cx);
    }

    /// Up and Down in a number box: the value by 1 within 0 to 100 (`Increment`).
    fn step_layer_percent(&mut self, which: Percent, up: bool, window: &mut Window, cx: &mut Context<Self>) {
        let state = if which == Percent::Opacity { self.layers.opacity.clone() } else { self.layers.fill.clone() };
        // `NumericUpDown` doesn't spin while its text isn't a value in its range (`SetValidSpinDirection`).
        let Some(now) = state.read(cx).value().trim().parse::<f64>().ok().filter(|n| (0.0..=100.0).contains(n)) else { return };
        if self.active_doc().and_then(|d| d.active()).is_none() {
            return;
        }
        let next = (now + if up { 1.0 } else { -1.0 }).clamp(0.0, 100.0);
        state.update(cx, |s, cx| s.set_value(format!("{next}"), window, cx));
        self.set_layer_percent(which, next, cx);
    }

    /// `RefreshHeader`'s boxes: the active layer's values, unless a box is being typed in for the same layer.
    fn sync_layer_boxes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.active.and_then(|i| self.docs[i].doc.active_layer.map(|l| (self.docs[i].id, l)));
        let values = self.active_doc().and_then(|d| d.active()).map(|l| ((l.opacity * 100.0).round(), (l.fill_opacity * 100.0).round()));
        let same_layer = now == self.layers.shown_for;
        for (state, value) in [(self.layers.opacity.clone(), values.map(|v| v.0)), (self.layers.fill.clone(), values.map(|v| v.1))] {
            let text = value.map(|v| format!("{v}")).unwrap_or_default();
            let typing = state.read(cx).focus_handle(cx).is_focused(window);
            if (!typing || !same_layer) && state.read(cx).value().trim() != text {
                state.update(cx, |s, cx| s.set_value(text, window, cx));
            }
        }
        self.layers.shown_for = now;
    }

    /// The panel.
    pub(crate) fn layers_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        self.layers.drawn = true;
        self.sync_layer_boxes(window, cx);
        if self.layers.drag.as_ref().is_some_and(|d| self.active.map(|i| self.docs[i].id) != Some(d.doc)) {
            self.layers.drag = None;
        }
        let header = self.layers_header(window, cx);
        let list = self.layers_list(cx);
        let footer = self.layers_footer(cx);
        // After the list: thumbnails it replaced or no longer shows leave the GPU atlas this frame.
        if let Some(i) = self.active {
            for image in self.docs[i].thumbs.take_stale() {
                let _ = window.drop_image(image);
            }
        }
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(div().flex_none().border_b_1().border_color(hsla(EDGE)).child(header))
            .child(list)
            .child(div().flex_none().border_t_1().border_color(hsla(EDGE)).child(footer))
            .into_any_element()
    }

    /// The header (`header`): the blend combo, Opacity and its box over Lock with its buttons, Fill and its box.
    fn layers_header(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let has_doc = self.active.is_some();
        let active = self.active_doc().and_then(|d| d.active()).map(|l| (l.blend_mode, l.is_group(), [l.lock_transparency, l.lock_pixels, l.lock_position, l.lock_all]));
        let blend = self.blend_combo(active.map(|a| a.0), active.is_some_and(|a| a.1), window, cx);
        let opacity = self.percent_box(Percent::Opacity, has_doc, window, cx);
        let fill = self.percent_box(Percent::Fill, has_doc, window, cx);
        let percent = || label("%").text_color(hsla(c::TEXT_DIM));
        // `RefreshHeader` adds the lock buttons only for an active layer.
        let locks = active.map(|a| a.2).map(|on| {
            let buttons = [
                (s::LayersPanel_LockTransparentPixels, icons::LOCK_TRANSPARENCY),
                (s::LayersPanel_LockImagePixels, icons::LOCK_PIXELS),
                (s::LayersPanel_LockPosition, icons::LOCK_POSITION),
                (s::LayersPanel_LockAll, icons::LOCK),
            ];
            buttons.into_iter().enumerate().map(move |(n, (tip, key))| (n, tr(tip), key, on[n]))
        });
        let locks = div().flex_1().min_w_0().flex().items_center().children(locks.into_iter().flatten().map(|(n, tip, key, checked)| {
            controls::icon_button(("pe-layer-lock", n), tip, key, 16.0, (24.0, 22.0), checked)
                .tooltip(tooltip(tip))
                .on_click(cx.listener(move |v, _, _, cx| {
                    let Some(entry) = v.active_entry_mut() else { return };
                    let Some(layer) = entry.doc.active_mut() else { return };
                    let field = match n {
                        0 => &mut layer.lock_transparency,
                        1 => &mut layer.lock_pixels,
                        2 => &mut layer.lock_position,
                        _ => &mut layer.lock_all,
                    };
                    *field = !*field;
                    v.commit_layers(s::LayersPanel_ChangeLayerLock, cx);
                }))
        }));
        // `StackPanel { Spacing = 5, Margin = 8,6 }` of two grids with `ColumnSpacing = 4`.
        div()
            .mx(px(8.0))
            .my(px(6.0))
            .flex()
            .flex_col()
            .gap(px(5.0))
            .when(!has_doc, |d| d.text_color(hsla(c::TEXT_DISABLED)))
            .child(div().flex().items_center().gap(px(4.0)).child(blend).child(label(tr(s::EditorCommands_OpacityColon))).child(opacity).child(percent()))
            .child(div().flex().items_center().gap(px(4.0)).child(label(tr(s::LayersPanel_LockColon))).child(locks).child(label(tr(s::PropertiesPanel_FillColon))).child(fill).child(percent()))
            .into_any_element()
    }

    /// The blend combo (`_blend`, at least 110 wide, stretched) and its list when open.
    fn blend_combo(&mut self, mode: Option<LayerBlendMode>, group: bool, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let items = blend_items();
        let selected = mode.and_then(|m| items.iter().position(|i| *i == m));
        let text = mode.map(|m| tr(m.name_key()).to_string()).unwrap_or_default();
        let open = self.layers.blend_open && mode.is_some();
        // The editor is always dark: its own palette, whatever ShareX's theme is.
        let mut palette = sharex_theme::photo_editor::palette(&sharex_ui::Theme::get(cx).palette);
        let (accent, accent_text) = (palette.accent, palette.accent_foreground);
        // The keyboard as every combo box has it (`sharex_ui::combo`): Enter, Space, F4 and Alt+arrows open and close
        // it, the arrows select or move the highlight, Escape closes it, Tab closes it and moves on, typing finds an
        // item; its focus fill over the editor's field colours.
        palette.control_background = c::FIELD;
        palette.border = c::FIELD_BORDER;
        let nav = sharex_ui::combo::state("pe-layer-blend-keys", window, cx);
        let names: Vec<gpui::SharedString> = items.iter().map(|m| tr(m.name_key()).into()).collect();
        let set_open = sharex_ui::fields::by_value(cx, |v: &mut Self, open: bool, _, cx| {
            v.layers.blend_open = open;
            cx.notify();
        });
        let select = Rc::new(sharex_ui::fields::by_value(cx, move |v: &mut Self, j: usize, _, cx| {
            v.layers.blend_open = false;
            if let Some(m) = blend_items().get(j).copied() {
                v.set_blend_mode(m, group, cx);
            }
            cx.notify();
        }));
        let keys = sharex_ui::combo::ComboKeys::new(open, names, selected, set_open, {
            let select = select.clone();
            move |j, w, cx| select(j, w, cx)
        })
        .enabled(mode.is_some());
        let trigger = controls::combo_box_fluent("pe-layer-blend", text, 110.0).w_full().when(mode.is_some(), |d| {
            d.on_click(cx.listener(|v, e, _, cx| {
                if sharex_ui::dismiss::just_closed("pe-layer-blend-keys", e) {
                    return;
                }
                v.layers.blend_open = !v.layers.blend_open;
                cx.notify();
            }))
        });
        let trigger = sharex_ui::combo::keyboard(trigger, &nav, keys, &palette, window, cx);
        let focus_palette = palette.clone();
        let list_keys = nav.read(cx).list();
        let width_store = self.layers.blend_width.clone();
        let width = width_store.get().max(110.0);
        let list = open.then(|| {
            let rows = items.iter().enumerate().map(|(j, _)| {
                let select = select.clone();
                // Fluent's focus look only once the keyboard has moved the highlight.
                let highlighted = list_keys.ring && list_keys.highlight == Some(j);
                div()
                    .id(("pe-blend-item", j))
                    .min_h(px(22.0))
                    .px(px(10.0))
                    .py(px(2.0))
                    .flex()
                    .items_center()
                    .whitespace_nowrap()
                    .when(Some(j) == selected, |d| d.bg(hsla(c::PRESSED)).text_color(hsla(c::WHITE)).font_weight(gpui::FontWeight::SEMIBOLD))
                    // Fluent's focus rectangle on the item the keyboard moved to.
                    .when(highlighted, |d| d.relative().child(sharex_ui::combo::focus_ring(&focus_palette)))
                    .hover(move |s| s.bg(hsla(accent)).text_color(hsla(accent_text)))
                    .on_click(move |_, window, cx| select(j, window, cx))
                    .child(tr(items[j].name_key()).to_string())
            });
            // Under the box from its outer left edge, as wide as the box at least; the theme's `MaxDropDownHeight` 420,
            // with the `ScrollViewer`'s bar. The reference's list is a window of its own that may go past the editor's;
            // drawn inside it here, a list with no room below moves up to fit.
            let scroll = list_keys.scroll.clone();
            let items = div().id("pe-blend-list").flex_1().max_h(px(418.0)).overflow_y_scroll().track_scroll(&scroll).py(px(3.0)).flex().flex_col().children(rows);
            let list = sharex_ui::scroll_bar::ScrollBarExt::vertical_scroll_bar(div().relative().w_full().flex().child(items), &scroll, cx);
            div().absolute().top(px(21.0)).left(px(-1.0)).child(
                gpui::deferred(
                    gpui::anchored().snap_to_window_with_margin(px(4.0)).child(
                        div()
                            .id("pe-blend-popup")
                            .occlude()
                            .min_w(px(width))
                            .rounded(px(3.0))
                            .border_1()
                            .border_color(hsla(c::GUTTER))
                            .bg(hsla(c::MENU))
                            .text_size(px(12.0))
                            .text_color(hsla(c::TEXT))
                            .child(list),
                    ),
                )
                .with_priority(4),
            )
        });
        let measured = canvas(move |b, _, _| width_store.set(f32::from(b.size.width)), |_, _, _, _| {}).absolute().inset_0();
        // `OnKeyDownTunnel` runs before the combo's own keys: while its list is closed, Space, Tab and the editor's
        // gestures are the window's (a closed `ComboBox` isn't text input), and only the rest reach the combo.
        div()
            .flex_1()
            .min_w(px(110.0))
            .relative()
            .capture_key_down(cx.listener(|v, e: &gpui::KeyDownEvent, window, cx| {
                // The editor takes no keys while a dialog of its is open.
                if Self::dialog_open(window, cx) {
                    cx.stop_propagation();
                    return;
                }
                if !v.layers.blend_open && v.open_menu_is_none() && v.run_shortcut(e, window, cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|v, _: &sharex_ui::focus::FocusNextControl, window, cx| {
                if Self::dialog_open(window, cx) {
                    cx.stop_propagation();
                    return;
                }
                if !v.layers.blend_open && v.open_menu_is_none() {
                    cx.stop_propagation();
                    v.toggle_panels(cx);
                }
            }))
            .child(measured)
            .child(trigger.children(list))
            .into_any_element()
    }

    /// A blend mode picked in the list: Pass Through is for groups only; a change is recorded.
    fn set_blend_mode(&mut self, mode: LayerBlendMode, group: bool, cx: &mut Context<Self>) {
        if mode == LayerBlendMode::PassThrough && !group {
            return;
        }
        let Some(entry) = self.active_entry_mut() else { return };
        let Some(layer) = entry.doc.active_mut() else { return };
        if layer.blend_mode == mode {
            return;
        }
        layer.blend_mode = mode;
        self.commit_layers(s::LayersPanel_BlendingChange, cx);
    }

    /// A number box (`DialogsNumber`): 42 wide, at least 22 high, padding 5,1; Up and Down step it.
    fn percent_box(&mut self, which: Percent, enabled: bool, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let state = if which == Percent::Opacity { self.layers.opacity.clone() } else { self.layers.fill.clone() };
        let focus = state.read(cx).focus_handle(cx);
        sharex_ui::focus::skip_input(&state, !enabled, cx);
        let name = tr(if which == Percent::Opacity { s::EditorCommands_OpacityColon } else { s::PropertiesPanel_FillColon });
        let step = cx.listener(move |v, e: &gpui::KeyDownEvent, window, cx| {
            let up = match e.keystroke.key.as_str() {
                "up" => true,
                "down" => false,
                _ => return,
            };
            cx.stop_propagation();
            v.step_layer_percent(which, up, window, cx);
        });
        controls::field(&focus, window, cx)
            .id(("pe-layer-percent", which as usize))
            .flex_none()
            .w(px(42.0))
            .h(px(22.0))
            .px(px(5.0))
            .overflow_hidden()
            .capture_key_down(step)
            .on_scroll(cx.listener(move |v, e: &gpui::ScrollEvent, window, cx| {
                // The wheel spins the box that has the keyboard.
                let focused = if which == Percent::Opacity { &v.layers.opacity } else { &v.layers.fill };
                if !focused.read(cx).focus_handle(cx).is_focused(window) {
                    return;
                }
                let (_, dy) = sharex_ui::wheel::notches(e.delta, e.modifiers.shift);
                if dy != 0.0 {
                    cx.stop_propagation();
                    v.step_layer_percent(which, dy > 0.0, window, cx);
                }
            }))
            .child(sharex_ui::text_menu::input(
                sharex_ui::a11y::text_input(gpui::component::input::Input::new(&state).appearance(false).px_0().h(px(20.0)).text_size(px(12.0)).disabled(!enabled), name),
                &state,
            ))
            .into_any_element()
    }

    /// The list: a row per layer, top first, groups' children under them when expanded; the drop line over it while
    /// a drag is on.
    fn layers_list(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let mut rows: Vec<AnyElement> = Vec::new();
        let measured = std::mem::take(&mut *self.layers.next_rows.borrow_mut());
        *self.layers.rows.borrow_mut() = measured;
        if let Some(i) = self.active {
            let entry = &mut self.docs[i];
            let (doc, thumbs) = (&entry.doc, &mut entry.thumbs);
            let list = doc.layer_list_top_down();
            let shown: std::collections::HashSet<LayerId> = list.iter().map(|(l, _)| *l).collect();
            let masked: std::collections::HashSet<LayerId> = list.iter().filter(|(l, _)| doc.find_layer(*l).is_some_and(|l| l.mask.is_some())).map(|(l, _)| *l).collect();
            thumbs.retain(&shown, &masked);
            for (n, (id, depth)) in list.into_iter().enumerate() {
                if let Some(layer) = doc.find_layer(id) {
                    rows.push(layer_row(doc, thumbs, layer, n, depth, self.layers.next_rows.clone(), cx));
                }
            }
        }
        let indicator = self.drop_indicator(cx);
        let view = cx.entity().downgrade();
        let dragging = self.layers.drag.is_some();
        let scroll = self.layers.scroll.clone();
        let list = div()
            .id("pe-layers-list")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&scroll)
            .bg(hsla(LIST))
            .child(div().relative().flex().flex_col().child(measure(self.layers.content.clone())).children(rows).children(indicator));
        // The `ScrollViewer`'s bar beside the rows.
        sharex_ui::scroll_bar::ScrollBarExt::vertical_scroll_bar(div().relative().flex_1().min_h_0().flex().child(list), &scroll, cx)
            // The row a press went to keeps the pointer (`Pointer.Capture`): the window's moves and release drive the drag.
            .when(dragging, |d| {
                d.child(
                    canvas(
                        |_, _, _| (),
                        move |_, _, window, _| {
                            let (moved, released) = (view.clone(), view.clone());
                            window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                                if phase == gpui::DispatchPhase::Bubble {
                                    let _ = moved.update(cx, |v, cx| v.drag_layer(e, cx));
                                }
                            });
                            window.on_mouse_event(move |e: &MouseUpEvent, phase, window, cx| {
                                if phase == gpui::DispatchPhase::Bubble && e.button == MouseButton::Left {
                                    let _ = released.update(cx, |v, cx| v.end_layer_drag(true, window, cx));
                                }
                            });
                        },
                    )
                    .absolute()
                    .size_0(),
                )
            })
            .into_any_element()
    }

    /// The 2px accent line where the drag would drop (`_dropIndicator`): over the row, under it, or across its
    /// middle for into a group.
    fn drop_indicator(&self, cx: &gpui::App) -> Option<AnyElement> {
        let (target, position) = self.layers.drag.as_ref()?.drop?;
        let rows = self.layers.rows.borrow();
        let (_, b) = rows.iter().find(|(id, _)| *id == target)?;
        let top = f32::from(b.origin.y - self.layers.content.get().origin.y);
        let h = f32::from(b.size.height);
        let y = match position {
            DropPosition::Above => top - 1.0,
            DropPosition::Below => top + h - 1.0,
            DropPosition::Inside => top + h / 2.0,
        };
        let accent = sharex_theme::photo_editor::palette(&sharex_ui::Theme::get(cx).palette).accent_border;
        Some(div().absolute().left_0().top(px(y)).w(b.size.width).h(px(2.0)).bg(hsla(accent)).into_any_element())
    }

    /// A press on a row (`row.PointerPressed`): the right button selects it if it isn't and opens the menu; a double
    /// click renames it; otherwise it is selected and may be dragged.
    fn press_row(&mut self, id: LayerId, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(i) = self.active else { return };
        if e.button == MouseButton::Right {
            if !is_selected(&self.docs[i].doc, id) {
                select_layer(&mut self.docs[i].doc, id, false, false);
            }
            self.open_layer_menu(e.position, window, cx);
            cx.notify();
            return;
        }
        if e.button != MouseButton::Left {
            return;
        }
        if e.click_count >= 2 {
            self.rename_layer(Some(id), s::EditorCommands_RenameLayer, window, cx);
            return;
        }
        let m = e.modifiers;
        select_layer(&mut self.docs[i].doc, id, m.control, m.shift);
        self.layers.drag = Some(LayerDrag { doc: self.docs[i].id, layer: id, start_y: f32::from(e.position.y), dragging: false, drop: None, over_trash: false });
        cx.notify();
    }

    /// `row.PointerMoved` while the press lasts: past 6px it's a drag, over the delete button or a row.
    fn drag_layer(&mut self, e: &MouseMoveEvent, cx: &mut Context<Self>) {
        if e.pressed_button != Some(MouseButton::Left) {
            // `PointerCaptureLost`.
            self.layers.drag = None;
            cx.notify();
            return;
        }
        // The bounds the last layout measured.
        let (rows, trash) = (self.layers.next_rows.borrow().clone(), self.layers.trash.get());
        let Some(drag) = self.layers.drag.as_mut() else { return };
        let y = f32::from(e.position.y);
        if !drag.dragging && (y - drag.start_y).abs() < 6.0 {
            return;
        }
        drag.dragging = true;
        drag.over_trash = trash.contains(&e.position);
        drag.drop = None;
        if !drag.over_trash {
            let groups: std::collections::HashSet<LayerId> = self
                .active
                .map(|i| self.docs[i].doc.all_layers().into_iter().filter(|l| l.is_group()).map(|l| l.id()).collect())
                .unwrap_or_default();
            let drag = self.layers.drag.as_mut().expect("the drag");
            for (id, b) in rows.iter().filter(|(id, _)| *id != drag.layer) {
                let (top, bottom) = (f32::from(b.origin.y), f32::from(b.origin.y + b.size.height));
                if y < top || y > bottom {
                    continue;
                }
                let t = (y - top) / f32::from(b.size.height).max(1.0);
                drag.drop = Some((*id, drop_position(t, groups.contains(id))));
                break;
            }
        }
        cx.notify();
    }

    /// `row.PointerReleased`: a drag to the delete button deletes the selected layers (the dragged one is among
    /// them), one to a row moves the layer there.
    fn end_layer_drag(&mut self, released: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(drag) = self.layers.drag.take() else { return };
        cx.notify();
        if !released || !drag.dragging || self.active.map(|i| self.docs[i].id) != Some(drag.doc) {
            return;
        }
        let Some(entry) = self.active_entry_mut() else { return };
        let outcome = if drag.over_trash {
            entry.doc.delete_layers()
        } else if let Some((target, position)) = drag.drop {
            entry.doc.move_layer(drag.layer, target, position)
        } else {
            return;
        };
        self.layer_outcome(outcome, window, cx);
    }

    /// What a layer command of the core did: a message, or the canvas redrawn after the recorded state.
    fn layer_outcome(&mut self, outcome: CommandOutcome, window: &mut Window, cx: &mut Context<Self>) {
        match outcome {
            CommandOutcome::Message(key) => self.show_message(tr(key).to_string(), window, cx),
            CommandOutcome::Committed(_) => {
                if let Some(entry) = self.active_entry_mut() {
                    entry.doc.invalidate(None);
                }
            }
            CommandOutcome::Nothing => {}
        }
        cx.notify();
    }

    /// `ShowContextMenu` at the pointer: the layer commands, each enabled as the command is.
    fn open_layer_menu(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let background = self.active_doc().and_then(|d| d.active()).is_some_and(|l| l.is_background && l.is_raster());
        let entries: Vec<FlyoutEntry> = context_items(background)
            .into_iter()
            .map(|item| match item {
                None => FlyoutEntry::Separator,
                Some((text, id)) => {
                    let enabled = self.can_execute(id);
                    FlyoutEntry::item(tr(text).to_string(), "", self.run_later(id, window)).enabled(enabled)
                }
            })
            .collect();
        self.open_flyout(at, entries, true, cx);
    }

    /// `CreateAdjustmentFlyout` under its button: the fill layers, then the adjustment layers by group.
    fn open_adjustment_flyout(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut entries = Vec::new();
        for (id, text) in [
            ("layer.fill.solid", s::EditorCommands_SolidColorEllipsis),
            ("layer.fill.gradient", s::EditorCommands_GradientEllipsis),
            ("layer.fill.pattern", s::EditorCommands_PatternEllipsis),
        ] {
            entries.push(FlyoutEntry::item(tr(text).to_string(), "", self.run_later(id, window)).enabled(self.can_execute(id)));
        }
        entries.push(FlyoutEntry::Separator);
        for (n, group) in crate::commands::ADJUSTMENT_LAYER_GROUPS.iter().enumerate() {
            if n > 0 {
                entries.push(FlyoutEntry::Separator);
            }
            for kind in group.iter() {
                let id = format!("layer.adjust.{}", crate::commands::kind_id(*kind));
                let enabled = self.can_execute(&id);
                entries.push(FlyoutEntry::item(format!("{}...", kind.name()), "", self.run_later(&id, window)).enabled(enabled));
            }
        }
        let b = self.layers.adjust.get();
        self.open_flyout(gpui::point(b.origin.x, b.origin.y + b.size.height), entries, false, cx);
    }

    /// An item's action: the command runs after the menu has closed.
    fn run_later(&self, id: &str, window: &Window) -> impl Fn(&mut gpui::App) + 'static {
        let (handle, id) = (window.window_handle(), id.to_string());
        move |cx: &mut gpui::App| {
            let id = id.clone();
            cx.defer(move |cx| {
                let _ = handle.update(cx, |root, window, cx| {
                    if let Ok(view) = root.downcast::<PhotoEditorWindow>() {
                        view.update(cx, |v, cx| v.execute(&id, window, cx));
                    }
                });
            });
        }
    }

    /// Opens a menu at `at` in the dock's menu slot: a context menu, or a button's flyout (`Popup` light dismiss).
    fn open_flyout(&mut self, at: Point<Pixels>, entries: Vec<FlyoutEntry>, context: bool, cx: &mut Context<Self>) {
        let entries = Rc::new(entries);
        let look = crate::menu_bar::menu_look(cx);
        let close_view = cx.entity().downgrade();
        let menu = cx.new(move |_| {
            FlyoutMenu::new(
                "pe-layers-menu",
                move |_| entries.as_ref().clone(),
                move |_, cx| {
                    let _ = close_view.update(cx, |v, cx| {
                        v.dock.menu = None;
                        cx.notify();
                    });
                },
            )
            .look(look)
            .priority(4)
        });
        self.dock.menu = Some((at, menu));
        self.dock.menu_is_flyout = !context;
        cx.notify();
    }

    /// `RenameLayerAsync` (`layer.rename`, the active layer) or `Rename(layer)` from a double click: the prompt, then
    /// the new name recorded unless it is blank.
    pub(crate) fn rename_layer(&mut self, id: Option<LayerId>, title: Key, window: &mut Window, cx: &mut Context<Self>) {
        let Some(i) = self.active else { return };
        let doc_id = self.docs[i].id;
        let Some(layer) = id.or(self.docs[i].doc.active_layer).and_then(|l| self.docs[i].doc.find_layer(l)) else { return };
        let (layer_id, name) = (layer.id(), layer.name.clone());
        let Some(handle) = window.window_handle().downcast::<PhotoEditorWindow>() else { return };
        crate::dialogs::prompt(
            window.window_handle(),
            tr(title).to_string(),
            tr(s::EditorCommands_NameColon).to_string(),
            name,
            move |text, cx| {
                let Some(text) = text.filter(|t| !t.trim().is_empty()) else { return };
                let _ = handle.update(cx, |v, _, cx| {
                    let Some(entry) = v.docs.iter_mut().find(|e| e.id == doc_id) else { return };
                    let Some(layer) = entry.doc.find_layer_mut(layer_id) else { return };
                    layer.name = text;
                    entry.doc.commit(tr(s::EditorCommands_RenameLayer));
                    cx.notify();
                });
            },
            cx,
        );
    }

    /// The footer (`footer`): right-aligned, 2 apart, margin 4,2.
    fn layers_footer(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let has_selection = self.active_doc().is_some_and(|d| d.has_selection());
        let over_trash = self.layers.drag.as_ref().is_some_and(|d| d.over_trash);
        let mask = if has_selection { "layer.mask.revealSelection" } else { "layer.mask.revealAll" };
        let button = |n: usize, key: &'static str, tip: Key, id: &'static str, checked: bool, cx: &mut Context<Self>| {
            let tip = tr(tip);
            // `IconButton`: `Button.icon`, padding 5, 28 by 26, a 16px icon.
            controls::icon_button(("pe-layers-button", n), tip, key, 16.0, (28.0, 26.0), checked)
                .relative()
                .tooltip(tooltip(tip))
                .on_click(cx.listener(move |v, _, window, cx| v.execute(id, window, cx)))
        };
        let adjust_store = self.layers.adjust.clone();
        let adjust = controls::icon_button(("pe-layers-button", 3usize), tr(s::LayersPanel_NewFillOrAdjustmentTip), icons::ADJUSTMENT, 16.0, (28.0, 26.0), false)
            .relative()
            .tooltip(tooltip(tr(s::LayersPanel_NewFillOrAdjustmentTip)))
            .child(measure(adjust_store))
            .on_click(cx.listener(|v, _, window, cx| v.open_adjustment_flyout(window, cx)));
        let trash_store = self.layers.trash.clone();
        div()
            .mx(px(4.0))
            .my(px(2.0))
            .flex()
            .justify_end()
            .gap(px(2.0))
            .child(button(0, icons::LINK, s::LayersPanel_LinkTip, "layer.link", false, cx))
            .child(button(1, icons::EFFECTS, s::LayersPanel_AddLayerStyleTip, "layer.style", false, cx))
            .child(button(2, icons::MASK, s::LayersPanel_AddLayerMaskTip, mask, false, cx))
            .child(adjust)
            .child(button(4, icons::FOLDER, s::LayersPanel_NewGroupTip, "layer.newGroup", false, cx))
            .child(button(5, icons::NEW_LAYER, s::LayersPanel_NewLayerTip, "layer.new", false, cx))
            // Highlighted while a dragged layer is over it (`SetOverTrash`).
            .child(button(6, icons::TRASH, s::LayersPanel_DeleteLayerTip, "layer.delete", over_trash, cx).child(measure(trash_store)))
            .into_any_element()
    }
}

/// One row (`CreateRow`), 38 high with a line under it: the eye column, the thumbnails indented by depth, the name and
/// the badges.
fn layer_row(
    doc: &PhotoDocument,
    thumbs: &mut ThumbCache,
    layer: &Layer,
    n: usize,
    depth: usize,
    store: RowBounds,
    cx: &mut Context<PhotoEditorWindow>,
) -> AnyElement {
    let id = layer.id();
    let selected = is_selected(doc, id);
    let editing_mask = doc.editing_mask && doc.active_layer == Some(id);
    // The eye (`eye`): 28 wide with a line on its right (drawn by the row, the full height), a hand cursor; any button.
    let eye = div()
        .id(("pe-layer-eye", n))
        .flex_none()
        .w(px(28.0))
        .h_full()
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .tooltip(tooltip(tr(s::LayersPanel_ToggleVisibilityTip)))
        .when(layer.visible, |d| d.child(icon(icons::EYE, 16.0, c::TEXT)))
        .on_any_mouse_down(cx.listener(move |v, e: &MouseDownEvent, _, cx| {
            cx.stop_propagation();
            let Some(entry) = v.active_entry_mut() else { return };
            let shown = press_eye(&mut entry.doc, id, e.modifiers.alt);
            v.commit_layers(if shown { s::LayersPanel_ShowLayer } else { s::LayersPanel_HideLayer }, cx);
        }));

    // The thumbnails' `StackPanel` is as tall as its tallest child and centred in the 37 above the row's line, the
    // half pixel rounded to even as Avalonia does (26 sits 6 down, 32 sits 2); the row centres in 36, which rounds
    // the other way for 26.
    let tallest = if layer.mask.is_some() || icon_thumb(layer).is_none() { 32.0 } else { 26.0 };
    let top = ((37.0_f32 - tallest) / 2.0).round_ties_even();
    let mut thumbs_row = div()
        .flex_none()
        .self_start()
        .mt(px(top))
        .h(px(tallest))
        .ml(px(6.0 + depth as f32 * 16.0))
        .flex()
        .items_center()
        .gap(px(4.0));
    if layer.is_clipped {
        thumbs_row = thumbs_row.child(icon(icons::CLIPPING_MASK, 12.0, c::TEXT));
    }
    if let Some(group) = layer.as_group() {
        let expanded = group.expanded;
        // `Button.icon` with padding 2 round a 10px chevron.
        thumbs_row = thumbs_row.child(
            div()
                .id(("pe-layer-expander", n))
                .flex_none()
                .p(px(2.0))
                .rounded(px(3.0))
                .hover(|s| s.bg(hsla(c::HOVER)))
                .active(|s| s.bg(hsla(c::PRESSED)))
                .child(icon(if expanded { icons::CHEVRON_DOWN } else { icons::CHEVRON_RIGHT }, 10.0, c::TEXT))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |v, _, _, cx| {
                    if let Some(entry) = v.active_entry_mut()
                        && let Some(g) = entry.doc.find_layer_mut(id).and_then(Layer::as_group_mut)
                    {
                        g.expanded = !g.expanded;
                    }
                    cx.notify();
                })),
        );
    }
    let frame = if selected && !editing_mask { c::WHITE } else { THUMB_FRAME };
    let thumbnail = match icon_thumb(layer) {
        Some((key, size)) => div().size(px(26.0)).flex().items_center().justify_center().child(icon(key, size, c::TEXT)),
        None => {
            let image: Arc<RenderImage> = thumbs.layer(doc, layer);
            div().size(px(32.0)).border_1().border_color(hsla(frame)).child(img(ImageSource::Render(image)).size(px(30.0)).object_fit(ObjectFit::Contain))
        }
    };
    thumbs_row = thumbs_row.child(
        thumbnail
            .id(("pe-layer-thumb", n))
            .flex_none()
            .cursor_pointer()
            .tooltip(tooltip("Ctrl-click loads the layer transparency as a selection"))
            .on_mouse_down(MouseButton::Left, cx.listener(move |v, e: &MouseDownEvent, window, cx| {
                if e.modifiers.control {
                    cx.stop_propagation();
                    let mode = if e.modifiers.shift { SelectionMode::Add } else if e.modifiers.alt { SelectionMode::Subtract } else { SelectionMode::Replace };
                    let Some(entry) = v.active_entry_mut() else { return };
                    let outcome = load_layer_transparency(&mut entry.doc, id, mode);
                    v.layer_outcome(outcome, window, cx);
                    return;
                }
                // The row hears the press too and selects the layer.
                if let Some(entry) = v.active_entry_mut() {
                    entry.doc.editing_mask = false;
                }
            })),
    );
    if let Some(mask) = &layer.mask {
        let image = thumbs.mask(doc, layer, mask);
        thumbs_row = thumbs_row.child(icon(icons::LINK, 12.0, c::TEXT)).child(
            div()
                .id(("pe-layer-mask", n))
                .flex_none()
                .size(px(32.0))
                .border_1()
                .border_color(hsla(if editing_mask { c::WHITE } else { THUMB_FRAME }))
                .when(!layer.mask_enabled, |d| d.opacity(0.4))
                .tooltip(tooltip(tr(s::LayersPanel_MaskThumbnailTip)))
                .child(img(ImageSource::Render(image)).size(px(30.0)).object_fit(ObjectFit::Contain))
                .on_any_mouse_down(cx.listener(move |v, e: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    let Some(entry) = v.active_entry_mut() else { return };
                    let doc = &mut entry.doc;
                    if e.modifiers.shift {
                        let Some(layer) = doc.find_layer_mut(id) else { return };
                        layer.mask_enabled = !layer.mask_enabled;
                        let on = layer.mask_enabled;
                        v.commit_layers(if on { s::EditorCommands_EnableLayerMask } else { s::EditorCommands_DisableLayerMask }, cx);
                    } else if e.modifiers.control {
                        let Some(mask) = doc.find_layer(id).and_then(|l| l.mask.as_ref()).map(|m| m.deep_clone()) else { return };
                        doc.set_selection(Some(mask));
                        v.commit_layers(s::EditorCommands_LoadSelection, cx);
                    } else {
                        doc.active_layer = Some(id);
                        doc.editing_mask = true;
                        cx.notify();
                    }
                })),
        );
    }

    let name = div()
        .flex_1()
        .min_w_0()
        .ml(px(8.0))
        .mr(px(4.0))
        .overflow_hidden()
        .whitespace_nowrap()
        .text_ellipsis()
        .text_color(hsla(if selected { c::WHITE } else { NAME }))
        .when(layer.is_background, |d| d.italic())
        .when(!doc.is_effectively_visible(id), |d| d.opacity(0.55))
        .child(layer.name.clone());

    let locked = layer.lock_all || layer.lock_pixels || layer.lock_position || layer.lock_transparency;
    let background = layer.is_background && layer.is_raster();
    let lock_tip = tr(if layer.lock_all { s::LayersPanel_FullyLockedTip } else { s::LayersPanel_PartiallyLockedTip });
    let badges = div()
        .flex_none()
        .mr(px(10.0))
        .flex()
        .items_center()
        .gap(px(6.0))
        .when(layer.link_id != 0, |d| d.child(icon(icons::LINK, 12.0, c::TEXT)))
        .when(layer.style.as_ref().is_some_and(|s| s.has_any()), |d| d.child(icon(icons::EFFECTS, 12.0, c::TEXT)))
        .when(matches!(layer.content, LayerContent::SmartObject(_)), |d| d.child(icon(icons::SMART_OBJECT, 12.0, c::TEXT)))
        .when(locked, |d| {
            d.child(
                div()
                    .id(("pe-layer-lock-badge", n))
                    .tooltip(tooltip(lock_tip))
                    .child(icon(icons::LOCK, 16.0, c::TEXT))
                    // On the background layer a click makes it a normal layer (`layer.fromBackground`).
                    .when(background, |d| {
                        d.cursor_pointer().on_mouse_down(MouseButton::Left, cx.listener(move |v, _, window, cx| {
                            cx.stop_propagation();
                            if let Some(entry) = v.active_entry_mut() {
                                select_layer(&mut entry.doc, id, false, false);
                            }
                            v.execute("layer.fromBackground", window, cx);
                        }))
                    }),
            )
        });

    let measured = canvas(move |b, _, _| store.borrow_mut().push((id, b)), |_, _, _, _| {}).absolute().inset_0();
    div()
        .id(("pe-layer-row", n))
        .relative()
        .flex_none()
        .h(px(38.0))
        .border_b_1()
        .border_color(hsla(ROW_LINE))
        .when(selected, |d| d.bg(hsla(ROW_SELECTED)))
        // Avalonia centres in the 37 above the line rounding halves to even (a 32 thumbnail 2 down, not 3): centring
        // in 36 gives the same rows.
        .pb(px(1.0))
        .flex()
        .items_center()
        .child(measured)
        .child(div().absolute().left(px(27.0)).top_0().w(px(1.0)).h(px(37.0)).bg(hsla(ROW_LINE)))
        .child(eye)
        .child(thumbs_row)
        .child(name)
        .child(badges)
        .on_any_mouse_down(cx.listener(move |v, e: &MouseDownEvent, window, cx| {
            cx.stop_propagation();
            v.press_row(id, e, window, cx);
        }))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sharex_photo_editor::geometry::PointI;
    use sharex_photo_editor::surface::Surface;

    fn doc_with(names: &[&str]) -> (PhotoDocument, Vec<LayerId>) {
        let mut doc = PhotoDocument::new(10, 10);
        let mut ids = vec![doc.root().children()[0].id()];
        for name in names {
            let layer = Layer::raster(*name, Surface::new(10, 10), PointI::default());
            ids.push(layer.id());
            let above = doc.active_layer;
            doc.add_layer(layer, above);
        }
        (doc, ids)
    }

    #[test]
    fn a_click_selects_one_ctrl_toggles_and_shift_takes_the_range() {
        let (mut doc, ids) = doc_with(&["a", "b", "c"]);
        select_layer(&mut doc, ids[1], false, false);
        assert_eq!(doc.selected_layer_ids.len(), 1);
        select_layer(&mut doc, ids[3], false, true);
        assert!(ids[1..].iter().all(|l| doc.selected_layer_ids.contains(l)));
        assert_eq!(doc.active_layer, Some(ids[3]));
        select_layer(&mut doc, ids[2], true, false);
        assert!(!doc.selected_layer_ids.contains(&ids[2]));
        assert!(is_selected(&doc, ids[2]), "the active layer counts as selected");
        doc.editing_mask = true;
        select_layer(&mut doc, ids[0], false, false);
        assert!(!doc.editing_mask);
    }

    #[test]
    fn alt_on_the_eye_shows_only_that_layer_and_again_shows_all() {
        let (mut doc, ids) = doc_with(&["a", "b"]);
        assert!(press_eye(&mut doc, ids[1], true));
        assert!(!doc.find_layer(ids[0]).unwrap().visible && !doc.find_layer(ids[2]).unwrap().visible);
        press_eye(&mut doc, ids[1], true);
        assert!(ids.iter().all(|l| doc.find_layer(*l).unwrap().visible));
        assert!(!press_eye(&mut doc, ids[2], false));
    }

    #[test]
    fn a_drop_goes_into_a_group_only_in_its_middle() {
        assert_eq!(drop_position(0.2, true), DropPosition::Above);
        assert_eq!(drop_position(0.5, true), DropPosition::Inside);
        assert_eq!(drop_position(0.69, false), DropPosition::Below);
        assert_eq!(drop_position(0.49, false), DropPosition::Above);
    }

    #[test]
    fn the_blend_list_starts_with_pass_through() {
        let items = blend_items();
        assert_eq!(items[0], LayerBlendMode::PassThrough);
        assert_eq!(items.iter().filter(|m| **m == LayerBlendMode::PassThrough).count(), 1);
    }

    #[test]
    fn the_menu_offers_layer_from_background_only_on_the_background() {
        assert_eq!(context_items(true)[0], Some((s::EditorCommands_LayerFromBackground, "layer.fromBackground")));
        assert_eq!(context_items(false)[0], Some((s::LayersPanel_LayerPropertiesEllipsis, "layer.rename")));
    }

    #[test]
    fn a_layers_transparency_becomes_the_selection() {
        let (mut doc, ids) = doc_with(&["a"]);
        doc.commit("Open");
        let mut surface = Surface::new(10, 10);
        surface.make_mut().fill_rect(tiny_skia::Rect::from_xywh(0.0, 0.0, 5.0, 10.0).unwrap(), &tiny_skia::Paint::default(), tiny_skia::Transform::identity(), None);
        doc.find_layer_mut(ids[1]).unwrap().as_raster_mut().unwrap().surface = surface;
        load_layer_transparency(&mut doc, ids[1], SelectionMode::Replace);
        assert_eq!(doc.selection_at(1, 1), 1.0);
        assert_eq!(doc.selection_at(8, 1), 0.0);
    }
}
