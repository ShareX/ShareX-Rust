//! The toolbar customization dialog (`ToolbarCustomizationDialogView`): the toolbar as it will look, the palette of
//! spacers and hidden items, the hotkeys of the selected item or the width of the selected spacer, Reset, OK and
//! Cancel. Items and spacers are dragged onto the toolbar, within it and off it; a palette tile can also be double
//! clicked onto it. Delete removes the selected slot, Ctrl+Left/Right moves the selected item and Shift+Left/Right
//! changes the selected spacer's width.

use crate::toolbar_customize::{CustomizeModel, Slot};
use crate::toolbar_items::{Hotkey, ToolbarLayout, MAX_SPACER_WIDTH};
use sharex_ui::scroll_bar::ScrollBarExt as _;
use gpui::{
    div, prelude::FluentBuilder, px, AnyElement, App, AppContext, Context, FocusHandle, Focusable, InteractiveElement, IntoElement, KeyDownEvent, ParentElement,
    Render, SharedString, StatefulInteractiveElement, Styled, Window,
};
use sharex_annotate::{Rgba8, ToolbarItemOptions};
use sharex_l10n::{image_editor as s, tr};
use sharex_ui::{hsla, icon, Theme};
use std::rc::Rc;

/// Shift+Left/Right changes a spacer's width by this much.
const SPACER_STEP: i32 = 4;
/// A spacer slot without extra width (`BaseSpacerSlotWidth`).
const BASE_SPACER_WIDTH: f32 = 15.0;

#[derive(Clone, Debug, PartialEq)]
enum Selected {
    None,
    Item(String),
    /// The spacer before this item.
    Spacer(String),
}

/// What is being dragged: a slot of the toolbar (its index) or of the palette.
#[derive(Clone, Debug)]
struct DragSlot {
    slot: Slot,
    from_toolbar: Option<usize>,
}

/// What a drag shows under the pointer.
struct DragPreview(Slot);

impl Render for DragPreview {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        sharex_ui::border::set_scale(window);
        let p = Theme::get(cx).palette.clone();
        let content: AnyElement = match &self.0 {
            Slot::Item(id) => match crate::toolbar_items::ToolbarLayout::editor(&[]).items.iter().find(|i| i.id == *id) {
                Some(item) => icon(item.icon, 20.0, p.text).into_any_element(),
                None => div().into_any_element(),
            },
            Slot::Spacer { .. } => div().w(px(1.0)).h(px(26.0)).bg(hsla(p.separator)).into_any_element(),
        };
        div().size(px(40.0)).rounded(px(4.0)).border_1().border_color(hsla(p.accent_start)).bg(hsla(p.background_toolbar)).flex().items_center().justify_center().opacity(0.85).child(content)
    }
}

pub type SaveCallback = Rc<dyn Fn(Vec<ToolbarItemOptions>, &mut Window, &mut App)>;
pub type CancelCallback = Rc<dyn Fn(&mut Window, &mut App)>;

pub struct ToolbarCustomizationDialog {
    model: CustomizeModel,
    selected: Selected,
    /// Which hotkey box takes the next key: primary (false) or secondary (true).
    capturing: Option<bool>,
    focus: FocusHandle,
    on_save: SaveCallback,
    on_cancel: CancelCallback,
}

impl ToolbarCustomizationDialog {
    /// `layout` is the toolbar to edit and `defaults` the toolbar Reset goes back to.
    pub fn new(layout: &ToolbarLayout, defaults: &ToolbarLayout, on_save: SaveCallback, on_cancel: CancelCallback, cx: &mut Context<Self>) -> Self {
        let model = CustomizeModel::new(layout, defaults);
        let selected = model.items.iter().find(|i| i.visible).map_or(Selected::None, |i| Selected::Item(i.id.clone()));
        Self { model, selected, capturing: None, focus: cx.focus_handle(), on_save, on_cancel }
    }

    fn slot_index(&self, id: &str) -> Option<usize> {
        self.model.toolbar_slots().iter().position(|s| *s == Slot::Item(id.to_string()))
    }

    /// A drop at toolbar position `index` (the end when `None`).
    fn drop_on_toolbar(&mut self, drag: &DragSlot, index: Option<usize>, cx: &mut Context<Self>) {
        let index = index.unwrap_or(usize::MAX);
        match &drag.slot {
            Slot::Item(id) => {
                self.model.place_item(id, index);
                self.selected = Selected::Item(id.clone());
            }
            Slot::Spacer { line, .. } => {
                if let Some(next) = self.model.place_spacer(index, drag.from_toolbar, *line) {
                    self.selected = Selected::Spacer(next);
                }
            }
        }
        self.capturing = None;
        cx.notify();
    }

    /// A toolbar slot dropped on the palette leaves the toolbar.
    fn drop_on_palette(&mut self, drag: &DragSlot, cx: &mut Context<Self>) {
        if let Some(i) = drag.from_toolbar {
            self.model.remove_slot(i);
            cx.notify();
        }
    }

    fn on_key_down(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &e.keystroke;
        if let Some(secondary) = self.capturing {
            if let Selected::Item(id) = self.selected.clone() {
                if matches!(k.key.as_str(), "backspace" | "delete") {
                    self.set_hotkey(&id, secondary, String::new());
                } else if k.key == "escape" {
                    self.capturing = None;
                } else if let Some(h) = Hotkey::from_keystroke(&k.key, (&k.modifiers).into()) {
                    self.set_hotkey(&id, secondary, h.format());
                    self.capturing = None;
                }
                cx.stop_propagation();
                cx.notify();
            }
            return;
        }
        match (k.key.as_str(), k.modifiers.control, k.modifiers.shift) {
            ("escape", false, false) => (self.on_cancel.clone())(window, cx),
            ("delete", false, false) => {
                let index = match &self.selected {
                    Selected::Item(id) => self.slot_index(id),
                    Selected::Spacer(id) => self.slot_index(id).and_then(|i| i.checked_sub(1)),
                    Selected::None => None,
                };
                if let Some(i) = index {
                    self.model.remove_slot(i);
                    cx.notify();
                }
            }
            ("left" | "right", true, false) => {
                if let Selected::Item(id) = self.selected.clone() {
                    if let Some(i) = self.slot_index(&id) {
                        let to = if k.key == "left" { i.saturating_sub(1) } else { i + 2 };
                        self.model.place_item(&id, to);
                        cx.notify();
                    }
                }
            }
            ("left" | "right", false, true) => {
                if let Selected::Spacer(id) = self.selected.clone() {
                    let w = self.model.item(&id).map_or(0, |i| i.spacer_width);
                    let step = if k.key == "left" { -SPACER_STEP } else { SPACER_STEP };
                    self.model.set_spacer_width(&id, w + step);
                    cx.notify();
                }
            }
            _ => {}
        }
    }

    fn set_hotkey(&mut self, id: &str, secondary: bool, value: String) {
        if let Some(item) = self.model.item_mut(id) {
            if secondary {
                item.secondary_hotkey = value;
            } else {
                item.hotkey = value;
            }
        }
    }

    fn toolbar_slot(&self, index: usize, slot: &Slot, p: &sharex_theme::Palette, cx: &mut Context<Self>) -> AnyElement {
        let hover = hsla(p.control_background_hover);
        let selected = match (slot, &self.selected) {
            (Slot::Item(id), Selected::Item(sel)) => id == sel,
            (Slot::Spacer { .. }, Selected::Spacer(sel)) => self.slot_index(sel) == Some(index + 1),
            _ => false,
        };
        let (width, content, tip): (f32, AnyElement, String) = match slot {
            Slot::Item(id) => {
                let item = self.model.item(id);
                let is_file = id == "File";
                let content = div()
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .children(item.map(|i| icon(i.icon, 20.0, p.text)))
                    .when(is_file, |d| d.child(icon(sharex_icons::app::CHEVRON_DOWN, 10.0, p.text_secondary)))
                    .into_any_element();
                (if is_file { 54.0 } else { 40.0 }, content, item.map(|i| tr(i.name).to_string()).unwrap_or_default())
            }
            Slot::Spacer { width, line } => {
                let mark = if *line {
                    div().w(px(1.0)).h(px(26.0)).bg(hsla(p.separator))
                } else {
                    // A blank spacer has no line on the real toolbar; a dashed one here keeps it easy to find.
                    dashed_mark(26.0, p.text_secondary)
                };
                (BASE_SPACER_WIDTH + *width as f32, mark.into_any_element(), tr(s::ToolbarCustomizationDialogView_SpacerToolTip).to_string())
            }
        };
        let drag = DragSlot { slot: slot.clone(), from_toolbar: Some(index) };
        let slot_c = slot.clone();
        div()
            .id(("toolbar-slot", index))
            .w(px(width))
            .h(px(40.0))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(4.0))
            .border_1()
            .border_color(if selected { hsla(p.accent_start) } else { gpui::transparent_black() })
            .when(selected, |d| d.bg(hover))
            .hover(move |s| s.bg(hover))
            .cursor_pointer()
            .tooltip(move |w, cx| sharex_ui::tooltip::Tooltip::view(tip.clone().into(), w, cx))
            .child(content)
            .on_click(cx.listener(move |this, _, window, cx| {
                this.capturing = None;
                this.selected = match &slot_c {
                    Slot::Item(id) => Selected::Item(id.clone()),
                    Slot::Spacer { .. } => match this.model.toolbar_slots().get(index + 1) {
                        Some(Slot::Item(id)) => Selected::Spacer(id.clone()),
                        _ => Selected::None,
                    },
                };
                window.focus(&this.focus, cx);
                cx.notify();
            }))
            .on_drag(drag, |d: &DragSlot, _, _, cx| cx.new(|_| DragPreview(d.slot.clone())))
            .drag_over::<DragSlot>(move |s, _, _, _| s.border_color(hsla(Rgba8::rgb(0x0078D7))))
            .on_drop(cx.listener(move |this, d: &DragSlot, _, cx| this.drop_on_toolbar(d, Some(index), cx)))
            .into_any_element()
    }

    fn palette_tile(&self, index: usize, slot: &Slot, p: &sharex_theme::Palette, cx: &mut Context<Self>) -> AnyElement {
        let hover = hsla(p.control_background_hover);
        let (top, name): (AnyElement, String) = match slot {
            Slot::Item(id) => {
                let item = self.model.item(id);
                (item.map_or(div().into_any_element(), |i| icon(i.icon, 20.0, p.text).into_any_element()), item.map(|i| tr(i.name).to_string()).unwrap_or_default())
            }
            Slot::Spacer { line: true, .. } => (div().w(px(1.0)).h(px(24.0)).bg(hsla(p.separator)).into_any_element(), tr(s::ToolbarCustomizationDialogView_Spacer).to_string()),
            Slot::Spacer { line: false, .. } => (
                dashed_mark(24.0, p.text_secondary).into_any_element(),
                tr(s::ToolbarCustomizationDialogView_BlankSpacer).to_string(),
            ),
        };
        let selected = matches!((slot, &self.selected), (Slot::Item(id), Selected::Item(sel)) if id == sel);
        let drag = DragSlot { slot: slot.clone(), from_toolbar: None };
        let add = drag.clone();
        let slot_c = slot.clone();
        let tip: SharedString = name.clone().into();
        div()
            .id(("palette-slot", index))
            .w(px(84.0))
            .h(px(72.0))
            .p(px(4.0))
            .flex()
            .flex_col()
            .items_center()
            .rounded(px(4.0))
            .border_1()
            .border_color(if selected { hsla(p.accent_start) } else { gpui::transparent_black() })
            .when(selected, |d| d.bg(hover))
            .hover(move |s| s.bg(hover))
            .cursor_pointer()
            .tooltip(move |w, cx| sharex_ui::tooltip::Tooltip::view(tip.clone(), w, cx))
            .child(div().h(px(30.0)).flex().items_center().justify_center().child(top))
            .child(div().text_size(px(12.0)).text_center().line_clamp(2).child(name))
            .on_click(cx.listener(move |this, e: &gpui::ClickEvent, window, cx| {
                // A double click puts the tile at the end of the toolbar (`OnPaletteTileDoubleTapped`).
                if e.click_count() >= 2 {
                    this.drop_on_toolbar(&add, None, cx);
                    return;
                }
                if let Slot::Item(id) = &slot_c {
                    this.selected = Selected::Item(id.clone());
                    this.capturing = None;
                }
                window.focus(&this.focus, cx);
                cx.notify();
            }))
            .on_drag(drag, |d: &DragSlot, _, _, cx| cx.new(|_| DragPreview(d.slot.clone())))
            .into_any_element()
    }
}

impl Focusable for ToolbarCustomizationDialog {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for ToolbarCustomizationDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        sharex_ui::border::set_scale(window);
        let p = Theme::get(cx).palette.clone();
        let caption = |text: String| div().text_size(px(12.0)).text_color(hsla(p.text_secondary)).child(sharex_ui::line_text::wrapping(text));
        let hover = hsla(p.control_background_hover);
        let button = |id: &'static str, label: &'static str, h: f32| {
            div()
                .id(id)
                .h(px(h))
                .px(px(if h < 40.0 { 10.0 } else { 20.0 }))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(4.0))
                .border_1()
                .border_color(hsla(p.border))
                .bg(hsla(p.control_background))
                .hover(move |s| s.bg(hover))
                .cursor_pointer()
                .child(label)
        };

        let toolbar_slots = self.model.toolbar_slots();
        let mut row = div().flex().items_center().gap(px(1.0));
        for (i, slot) in toolbar_slots.iter().enumerate() {
            row = row.child(self.toolbar_slot(i, slot, &p, cx));
        }
        // The slots' `ItemsControl` has no sideways scroller in C#; Shift and the wheel move this one 50px a notch, and
        // the plain wheel goes on to the dialog's `LayoutScrollViewer`.
        let strip_scroll = sharex_ui::focus::keyed_scroll("toolbar-drop", window, cx);
        let body_scroll = sharex_ui::focus::keyed_scroll("toolbar-customization-body", window, cx);
        let toolbar = div()
            .id("toolbar-drop")
            .min_h(px(50.0))
            .p(px(4.0))
            .rounded(px(4.0))
            .border_1()
            .border_color(hsla(p.border))
            .bg(hsla(p.background_toolbar))
            .overflow_x_scroll()
            .track_scroll(&strip_scroll)
            .child(sharex_ui::scroll_bar::horizontal(&strip_scroll).wheel_only())
            .drag_over::<DragSlot>(move |s, _, _, _| s.border_color(hsla(Rgba8::rgb(0x0078D7))).bg(hover))
            .on_drop(cx.listener(|this, d: &DragSlot, _, cx| this.drop_on_toolbar(d, None, cx)))
            .child(row);

        let palette_slots = self.model.palette_slots();
        let has_hidden = palette_slots.iter().any(|s| !s.is_spacer());
        let mut tiles = div().flex().flex_wrap().gap(px(4.0)).items_center();
        for (i, slot) in palette_slots.iter().enumerate() {
            tiles = tiles.child(self.palette_tile(i, slot, &p, cx));
        }
        if !has_hidden {
            tiles = tiles.child(caption(tr(s::ToolbarCustomizationDialogView_AllItemsOnToolbar).to_string()).mx(px(8.0)));
        }
        let palette = div()
            .id("palette-drop")
            .min_h(px(82.0))
            .p(px(4.0))
            .rounded(px(4.0))
            .border_1()
            .border_color(hsla(p.border))
            .bg(hsla(p.background_main))
            .drag_over::<DragSlot>(move |s, _, _, _| s.border_color(hsla(Rgba8::rgb(0x0078D7))).bg(hover))
            .on_drop(cx.listener(|this, d: &DragSlot, _, cx| this.drop_on_palette(d, cx)))
            .child(tiles);

        // The selected item's hotkeys, or the selected spacer's width.
        let details: Option<AnyElement> = match self.selected.clone() {
            Selected::Item(id) => self.model.item(&id).cloned().map(|item| {
                let hotkey_box = |secondary: bool, value: String, cx: &mut Context<Self>| {
                    let capturing = self.capturing == Some(secondary);
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(caption(tr(if secondary { s::ToolbarCustomizationDialogView_Secondary } else { s::ToolbarCustomizationDialogView_Primary }).to_string()))
                        .child(
                            sharex_ui::form::text_box_frame(item.hotkey_editable, &p)
                                .id(if secondary { "hotkey-secondary" } else { "hotkey-primary" })
                                .w(px(100.0))
                                .justify_center()
                                .when(capturing, |d| d.border_color(hsla(p.accent_start)))
                                .when(item.hotkey_editable, |d| {
                                    d.cursor_pointer().on_click(cx.listener(move |this, _, window, cx| {
                                        this.capturing = Some(secondary);
                                        window.focus(&this.focus, cx);
                                        cx.notify();
                                    }))
                                })
                                .tooltip(|w, cx| sharex_ui::tooltip::Tooltip::view(tr(s::ToolbarCustomizationDialogView_ClickandpressashortcutBackspaceorDeleteclearsit).into(), w, cx))
                                .child(if item.hotkey_editable { sharex_ui::keys::shortcut_text(&value).into_owned() } else { String::new() }),
                        )
                };
                div()
                    .border_t_1()
                    .border_color(hsla(p.border))
                    .px(px(14.0))
                    .py(px(10.0))
                    .flex()
                    .items_center()
                    .gap(px(16.0))
                    .child(div().flex_1().flex().items_center().gap(px(10.0)).child(icon(item.icon, 20.0, p.text)).child(tr(item.name)))
                    .child(div().flex().gap(px(8.0)).child(hotkey_box(false, item.hotkey.clone(), cx)).child(hotkey_box(true, item.secondary_hotkey.clone(), cx)))
                    .into_any_element()
            }),
            Selected::Spacer(id) => self.model.item(&id).cloned().map(|item| {
                let name = if item.show_spacer_line { s::ToolbarCustomizationDialogView_Spacer } else { s::ToolbarCustomizationDialogView_BlankSpacer };
                let entity = cx.entity();
                let step = move |delta: i32, _cx: &mut Context<Self>| {
                    let (id, entity) = (id.clone(), entity.clone());
                    move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut App| {
                        entity.update(cx, |this, cx| {
                            let w = this.model.item(&id).map_or(0, |i| i.spacer_width);
                            this.model.set_spacer_width(&id, w + delta);
                            cx.notify();
                        })
                    }
                };
                div()
                    .border_t_1()
                    .border_color(hsla(p.border))
                    .px(px(14.0))
                    .py(px(10.0))
                    .flex()
                    .items_center()
                    .gap(px(16.0))
                    .child(div().flex_1().child(tr(name)))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(caption(tr(s::ToolbarCustomizationDialogView_SpacerWidth).to_string()))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(4.0))
                                    .child(button("spacer-less", "−", 32.0).on_click(step(-SPACER_STEP, cx)))
                                    .child(div().w(px(40.0)).text_center().child(format!("{} / {MAX_SPACER_WIDTH}", item.spacer_width)))
                                    .child(button("spacer-more", "+", 32.0).on_click(step(SPACER_STEP, cx))),
                            ),
                    )
                    .into_any_element()
            }),
            Selected::None => None,
        };

        let validation = self.model.validation();
        let can_save = validation.is_none();
        let on_cancel = self.on_cancel.clone();
        div()
            .id("toolbar-customization")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key_down))
            // The dialog fills its window (720 x 640 in C#), in the theme font.
            .size_full()
            .font_family(Theme::get(cx).font_family)
            .text_size(px(13.0))
            .line_height(gpui::relative(Theme::get(cx).line_height))
            .text_color(hsla(p.text))
            .bg(hsla(p.background_panel))
            .border_1()
            .border_color(hsla(p.border))
            .rounded(px(4.0))
            .overflow_hidden()
            .flex()
            .flex_col()
            .child(
                div()
                    .bg(hsla(p.background_toolbar))
                    .border_b_1()
                    .border_color(hsla(p.border))
                    .px(px(14.0))
                    .py(px(8.0))
                    .flex()
                    .items_center()
                    .gap(px(12.0))
                    .child(div().flex_1().text_size(px(15.0)).child(tr(s::ToolbarCustomizationDialogView_CustomizeToolbar)))
                    .child(button("toolbar-reset", tr(s::ToolbarCustomizationDialogView_Resettoolbartodefault), 32.0).on_click(cx.listener(|this, _, _, cx| {
                        this.model.reset();
                        this.selected = this.model.items.iter().find(|i| i.visible).map_or(Selected::None, |i| Selected::Item(i.id.clone()));
                        this.capturing = None;
                        cx.notify();
                    }))),
            )
            .child(
                div()
                    .id("toolbar-customization-body")
                    .flex_1()
                    .overflow_y_scroll()
                    .track_scroll(&body_scroll)
                    .child(
                        div()
                            .m(px(14.0))
                            .flex()
                            .flex_col()
                            .gap(px(10.0))
                            .child(caption(tr(s::ToolbarCustomizationDialogView_DragHint).to_string()))
                            .child(toolbar)
                            .child(caption(tr(s::ToolbarCustomizationDialogView_AvailableItems).to_string()).mt(px(4.0)))
                            .child(palette),
                    )
                    // `LayoutScrollViewer`: vertical bar `Auto`, a wheel notch 50px.
                    .vertical_scroll_bar(&body_scroll, cx),
            )
            .children(details)
            .child(
                div()
                    .bg(hsla(p.background_toolbar))
                    .border_t_1()
                    .border_color(hsla(p.border))
                    .p(px(10.0))
                    .flex()
                    .items_center()
                    .gap(px(5.0))
                    .child(div().flex_1().text_color(hsla(Rgba8::rgb(0xE81123))).children(validation.map(sharex_ui::line_text::wrapping)))
                    .child(
                        button("toolbar-ok", tr(s::ToolbarCustomizationDialogView_OK), 40.0)
                            .when(!can_save, |d| d.opacity(0.35))
                            .when(can_save, |d| {
                                d.on_click(cx.listener(|this, _, window, cx| {
                                    let options = this.model.finished().to_options();
                                    (this.on_save.clone())(options, window, cx);
                                }))
                            }),
                    )
                    .child(button("toolbar-cancel", tr(s::ToolbarCustomizationDialogView_Cancel), 40.0).on_click(move |_, window, cx| on_cancel(window, cx))),
            )
    }
}

/// A vertical 1px line of 2px dashes with 3px gaps (`Line.spacer-dash`, `StrokeDashArray="2,3"`).
fn dashed_mark(height: f32, color: Rgba8) -> gpui::Div {
    let count = ((height + 3.0) / 5.0).floor() as usize;
    div().h(px(height)).flex().flex_col().gap(px(3.0)).children((0..count).map(move |_| div().w(px(1.0)).h(px(2.0)).bg(hsla(color))))
}
