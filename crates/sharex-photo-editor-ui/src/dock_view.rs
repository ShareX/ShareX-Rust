//! The dock as the window draws it (`PanelDock.BuildGroup`, `Rebuild`) and the panels in it: the History panel
//! (`HistoryPanel.cs`); the other panels' bodies come with their parts of #122.

use crate::dock;
use crate::window::PhotoEditorWindow;
use gpui::prelude::FluentBuilder;
use gpui::{
    canvas, div, px, AnyElement, AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement, MouseButton, MouseDownEvent,
    MouseMoveEvent, ParentElement, Pixels, Point, StatefulInteractiveElement, Styled, Window,
};
use sharex_icons::photo_editor as icons;
use sharex_l10n::{photo_editor as s, tr};
use sharex_theme::photo_editor::colors as c;
use sharex_theme::Rgba8;
use sharex_ui::flyout::{FlyoutEntry, FlyoutMenu};
use sharex_ui::{hsla, icon};
use std::cell::RefCell;
use std::rc::Rc;

/// The tab strip (`strip`) and an inactive tab under the pointer.
const STRIP: Rgba8 = Rgba8::rgb(0x282828);
const TAB_HOVER: Rgba8 = Rgba8::rgb(0x2E2E2E);
/// `Brushes.Gray`: the line under the History panel's snapshots.
const SNAPSHOT_LINE: Rgba8 = Rgba8::rgb(0x808080);
/// The History rows' source column border.
const SOURCE_BORDER: Rgba8 = Rgba8::rgb(0x282828);

impl DockState {
    /// The dock with the layout the settings saved, else the default.
    pub fn new(saved: &[crate::settings::PanelGroupLayout]) -> Self {
        DockState { layout: dock::from_settings(saved), ..Default::default() }
    }

    /// `Rebuild`: after a change of the layout, the rows take their stars again (a splitter's drag doesn't last).
    pub fn changed(&mut self) {
        self.live = None;
        self.live_px.clear();
    }

    /// `SaveLayout`: each expanded group's height becomes its share of the dock now, in the layout itself (so a
    /// later rebuild keeps it), and that layout is what's saved.
    pub fn saved_layout(&mut self) -> Vec<crate::settings::PanelGroupLayout> {
        let heights = self.heights.borrow().clone();
        if heights.len() == self.layout.len() {
            dock::saved_heights(&mut self.layout, &heights, self.dock_height.get());
            self.live = None;
        }
        self.layout.clone()
    }
}

/// What the dock keeps between frames.
#[derive(Default)]
pub struct DockState {
    /// The groups, as `PhotoEditor.json`'s `Panels`.
    pub layout: Vec<crate::settings::PanelGroupLayout>,
    /// The groups' drawn heights, for the splitters and `SaveLayout`.
    heights: Rc<RefCell<Vec<f32>>>,
    /// The dock's drawn height.
    dock_height: Rc<std::cell::Cell<f32>>,
    /// The stars a splitter's drag gave the rows, until the next change of the layout (`GridSplitter` moves the rows
    /// without touching the groups' `Height`).
    live: Option<Vec<f64>>,
    /// A collapsed row a splitter's drag gave a height (an `Auto` row becomes a pixel one), until the next change.
    live_px: std::collections::HashMap<usize, f32>,
    /// The tab a right press went to: its release opens that tab's menu (the press captures the pointer).
    right_press: Option<(usize, String)>,
    /// The dock's own width while its splitter is dragged, until visibility is applied again (`ApplyVisibility`
    /// sets the column back to the clamped setting).
    pub live_width: Option<f32>,
    /// The dock splitter being dragged: where the press was and the width then.
    width_drag: Option<(f32, f32)>,
    /// The History list's scroll position.
    history_scroll: gpui::ScrollHandle,
    /// A splitter being dragged: which, where the press was, the heights and stars then.
    drag: Option<(usize, f32, Vec<f32>, Vec<f64>)>,
    /// The tab menu open, where it opens.
    pub menu: Option<(Point<Pixels>, Entity<FlyoutMenu>)>,
}

/// `HistoryIcon`: an icon for a history state from its operation's (English) name.
pub fn history_icon(name: &str) -> &'static str {
    let n = name.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| n.contains(w));
    if has(&["open", "new document", "duplicate image"]) {
        icons::NEW_DOCUMENT
    } else if has(&["brush", "pencil", "paint", "stamp", "healing", "smudge", "blur", "dodge", "burn", "sponge"]) {
        icons::BRUSH
    } else if has(&["eras"]) {
        icons::ERASER
    } else if has(&["select", "marquee", "lasso", "wand", "deselect"]) {
        icons::RECTANGULAR_MARQUEE
    } else if has(&["type", "text"]) {
        icons::HORIZONTAL_TYPE
    } else if has(&["move", "nudge", "align"]) {
        icons::MOVE
    } else if has(&["crop", "trim"]) {
        icons::CROP
    } else if has(&["transform", "rotate", "flip", "scale"]) {
        icons::FREE_TRANSFORM
    } else if has(&["gradient"]) {
        icons::GRADIENT
    } else if has(&["fill", "bucket"]) {
        icons::PAINT_BUCKET
    } else if has(&["layer", "merge", "flatten", "group"]) {
        icons::NEW_LAYER
    } else if has(&["shape", "rectangle", "ellipse", "polygon"]) {
        icons::RECTANGLE
    } else if has(&["path", "pen", "anchor"]) {
        icons::PEN
    } else {
        icons::ADJUSTMENT
    }
}

/// `Button.icon` (`IconButton`): 28 x 26, the 16px icon, the hover fill with radius 3.
fn icon_button(id: impl Into<gpui::ElementId>, key: &'static str, tip: &'static str) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .w(px(28.0))
        .h(px(26.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(3.0))
        .hover(|s| s.bg(hsla(c::HOVER)))
        .child(icon(key, 16.0, c::TEXT))
        .tooltip(crate::window::tooltip(tip))
}

impl PhotoEditorWindow {
    /// The dock: the groups stacked by their heights (`Height` stars, at least 60 each; a collapsed group is its 26px
    /// header) with splitters between them.
    pub(crate) fn dock_view(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let count = self.dock.layout.len();
        let heights = self.dock.heights.clone();
        {
            let mut h = heights.borrow_mut();
            h.resize(count, 0.0);
        }
        let dock_height = self.dock.dock_height.clone();
        let mut column = div().relative().flex().flex_col().size_full().bg(hsla(c::CHROME)).child(
            canvas(move |b, _, _| dock_height.set(f32::from(b.size.height)), |_, _, _, _| {}).absolute().inset_0(),
        );
        for i in 0..count {
            if i > 0 {
                column = column.child(self.splitter(i - 1, cx));
            }
            let group = self.group_view(i, cx);
            let store = heights.clone();
            let measured = group.child(
                canvas(
                    move |b, _, _| {
                        if let Some(h) = store.borrow_mut().get_mut(i) {
                            *h = f32::from(b.size.height);
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            );
            column = column.child(measured);
        }
        column
    }

    /// A splitter between group `above` and the next (`GridSplitter`, 6px, #1E1E1E): a drag trades their heights.
    fn splitter(&mut self, above: usize, cx: &mut Context<Self>) -> AnyElement {
        let dragging = self.dock.drag.as_ref().is_some_and(|d| d.0 == above);
        div()
            .id(("pe-dock-splitter", above))
            .flex_none()
            .h(px(dock::SPLITTER))
            .bg(hsla(c::GUTTER))
            .cursor(gpui::CursorStyle::ResizeRow)
            .on_mouse_down(MouseButton::Left, cx.listener(move |v, e: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                let heights = v.dock.heights.borrow().clone();
                let stars = v.dock.live.clone().unwrap_or_else(|| v.dock.layout.iter().map(|g| g.height).collect());
                v.dock.drag = Some((above, f32::from(e.position.y), heights, stars));
                cx.notify();
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|v, _, _, cx| {
                v.dock.drag = None;
                cx.notify();
            }))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|v, _, _, cx| {
                v.dock.drag = None;
                cx.notify();
            }))
            .when(dragging, |d| {
                // The drag follows the pointer anywhere until the button comes up.
                let view = cx.entity().downgrade();
                d.child(
                    canvas(
                        |_, _, _| (),
                        move |_, _, window, _| {
                            let view = view.clone();
                            window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                                if phase != gpui::DispatchPhase::Bubble {
                                    return;
                                }
                                let _ = view.update(cx, |v, cx| v.drag_splitter(e, cx));
                            });
                        },
                    )
                    .absolute()
                    .size_0(),
                )
            })
            .into_any_element()
    }

    fn drag_splitter(&mut self, e: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some((above, start, heights, stars)) = self.dock.drag.clone() else { return };
        if e.pressed_button != Some(MouseButton::Left) {
            self.dock.drag = None;
            cx.notify();
            return;
        }
        let below = above + 1;
        let collapsed = |i: usize| self.dock.layout.get(i).is_none_or(|g| g.collapsed);
        let dy = f32::from(e.position.y) - start;
        let (Some(&top), Some(&bottom)) = (heights.get(above), heights.get(below)) else { return };
        match (collapsed(above), collapsed(below)) {
            (false, false) => self.dock.live = Some(dock::drag_stars(&stars, &heights, above, dy)),
            // `GridSplitter` beside an `Auto` row gives that row a pixel height; the star row next to it takes the
            // rest (at least 60).
            (true, false) => {
                let h = (top + dy).clamp(26.0, (top + bottom - 60.0).max(26.0));
                self.dock.live_px.insert(above, h);
            }
            (false, true) => {
                let h = (bottom - dy).clamp(26.0, (top + bottom - 60.0).max(26.0));
                self.dock.live_px.insert(below, h);
            }
            (true, true) => {}
        }
        cx.notify();
    }

    /// `BuildGroup`: the 26px tab strip (#282828) with the tabs and the panel menu button, and under it the selected
    /// panel on the panel colour while the group is expanded.
    fn group_view(&mut self, index: usize, cx: &mut Context<Self>) -> gpui::Div {
        let group = self.dock.layout[index].clone();
        let tabs = group.panels.iter().enumerate().map(|(t, id)| {
            let selected = group.selected.as_deref() == Some(id.as_str()) && !group.collapsed;
            let (pressed, menu_id) = (id.clone(), id.clone());
            div()
                .id(("pe-dock-tab", index * 64 + t))
                .h(px(26.0))
                .px(px(10.0))
                .flex()
                .items_center()
                .whitespace_nowrap()
                .cursor_pointer()
                .when(selected, |d| d.bg(hsla(c::CHROME)).text_color(hsla(c::WHITE)).font_weight(FontWeight::SEMIBOLD))
                .when(!selected, |d| d.text_color(hsla(c::TAB_INACTIVE_TEXT)).hover(|s| s.bg(hsla(TAB_HOVER))))
                .child(dock::title(id).map(tr).unwrap_or_default().to_string())
                .on_mouse_down(MouseButton::Left, cx.listener(move |v, e: &MouseDownEvent, _, cx| {
                    if let Some(g) = v.dock.layout.get_mut(index) {
                        dock::press_tab(g, &pressed, e.click_count >= 2);
                    }
                    v.dock.changed();
                    cx.notify();
                }))
                // The context menu opens on the release (`ContextRequested`).
                .on_mouse_down(MouseButton::Right, cx.listener({
                    let id = menu_id.clone();
                    move |v, _: &MouseDownEvent, _, _| v.dock.right_press = Some((index, id.clone()))
                }))
                .on_mouse_up(MouseButton::Right, cx.listener(move |v, e: &gpui::MouseUpEvent, window, cx| {
                    // Only the tab the press went to.
                    if v.dock.right_press.take().is_some_and(|(i, id)| i == index && id == menu_id) {
                        v.open_dock_menu(index, menu_id.clone(), e.position, window, cx);
                    }
                }))
        });
        let menu_target = group.selected.clone();
        let menu_button = div()
            .id(("pe-dock-menu", index))
            .h(px(22.0))
            .px(px(6.0))
            .mr(px(4.0))
            .flex()
            .items_center()
            .rounded(px(3.0))
            .hover(|s| s.bg(hsla(c::HOVER)))
            .child(icon(icons::PANEL_MENU, 12.0, c::TEXT))
            .tooltip(crate::window::tooltip(tr(s::PanelDock_PanelMenuTip)))
            .when_some(menu_target, |d, id| {
                d.on_click(cx.listener(move |v, e: &gpui::ClickEvent, window, cx| {
                    v.open_dock_menu(index, id.clone(), e.position(), window, cx);
                }))
            });
        let header = div().flex_none().h(px(26.0)).bg(hsla(STRIP)).flex().items_center().child(div().flex_1().min_w_0().flex().overflow_hidden().children(tabs)).child(menu_button);
        let body = (!group.collapsed).then(|| group.selected.clone()).flatten().map(|id| self.panel_body(&id, cx));
        let mut d = div().relative().flex().flex_col().overflow_hidden().bg(hsla(c::CHROME)).child(header).children(body);
        if group.collapsed {
            d = d.flex_none();
            if let Some(h) = self.dock.live_px.get(&index) {
                d = d.h(px(*h));
            }
        } else {
            // `GridLength(Height, Star)` with `MinHeight = 60`, or the stars a splitter's drag gave the row. The star
            // rows share all the room left (a flex factor sum under 1 would leave some), so the factors are scaled
            // to sum to the number of star rows.
            let stars: Vec<f64> = self.dock.layout.iter().enumerate().filter(|(_, g)| !g.collapsed).map(|(i, g)| self.star(i, g)).collect();
            let sum: f64 = stars.iter().sum();
            let star = self.star(index, &group);
            let factor = if sum > 0.0 { star / sum * stars.len() as f64 } else { 1.0 };
            d.style().flex_grow = Some(factor as f32);
            d = d.flex_basis(px(0.0)).min_h(px(60.0));
        }
        d
    }

    /// A row's stars: the drag's while it lasts, else the group's `Height`, at least 0.2.
    fn star(&self, index: usize, group: &crate::settings::PanelGroupLayout) -> f64 {
        self.dock.live.as_ref().and_then(|l| l.get(index).copied()).unwrap_or(group.height).max(0.2)
    }

    /// The splitter left of the dock (`_dockSplitter`, 6px #1E1E1E): a drag sets the dock's width, at least 200
    /// (`MinWidth`) and leaving the canvas `room` wide at most.
    pub(crate) fn dock_gutter(&mut self, width: f32, room: f32, cx: &mut Context<Self>) -> AnyElement {
        let dragging = self.dock.width_drag.is_some();
        div()
            .id("pe-dock-gutter")
            .flex_none()
            .w(px(sharex_theme::photo_editor::metrics::DOCK_SPLITTER_WIDTH))
            .h_full()
            .bg(hsla(c::GUTTER))
            .cursor(gpui::CursorStyle::ResizeColumn)
            .on_mouse_down(MouseButton::Left, cx.listener(move |v, e: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                v.dock.width_drag = Some((f32::from(e.position.x), width));
                cx.notify();
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|v, _, _, cx| {
                v.dock.width_drag = None;
                cx.notify();
            }))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|v, _, _, cx| {
                v.dock.width_drag = None;
                cx.notify();
            }))
            .when(dragging, |d| {
                let view = cx.entity().downgrade();
                d.child(
                    canvas(
                        |_, _, _| (),
                        move |_, _, window, _| {
                            let view = view.clone();
                            window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                                if phase != gpui::DispatchPhase::Bubble {
                                    return;
                                }
                                let _ = view.update(cx, |v, cx| {
                                    let Some((start, from)) = v.dock.width_drag else { return };
                                    if e.pressed_button != Some(MouseButton::Left) {
                                        v.dock.width_drag = None;
                                    } else {
                                        let max = (from + room).max(200.0);
                                        v.dock.live_width = Some((from - (f32::from(e.position.x) - start)).clamp(200.0, max));
                                    }
                                    cx.notify();
                                });
                            });
                        },
                    )
                    .absolute()
                    .size_0(),
                )
            })
            .into_any_element()
    }

    /// A panel's body; the panels other than History come with their parts of #122.
    fn panel_body(&mut self, id: &str, cx: &mut Context<Self>) -> AnyElement {
        match id {
            "history" => self.history_panel(cx).into_any_element(),
            _ => div().flex_1().into_any_element(),
        }
    }

    /// `CreatePanelMenu`: move the panel to another group or a new one, collapse or expand the group, close the panel or
    /// the group.
    fn open_dock_menu(&mut self, group: usize, id: String, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let layout = self.dock.layout.clone();
        let Some(this) = layout.get(group) else { return };
        let view = cx.entity().downgrade();
        let handle = window.window_handle();
        let act = |f: Rc<dyn Fn(&mut PhotoEditorWindow)>| {
            let view = view.clone();
            move |cx: &mut gpui::App| {
                let (view, f) = (view.clone(), f.clone());
                cx.defer(move |cx| {
                    let _ = handle.update(cx, |_, _, cx| {
                        let _ = view.update(cx, |v, cx| {
                            f(v);
                            v.dock.changed();
                            cx.notify();
                        });
                    });
                });
            }
        };
        let mut entries: Vec<FlyoutEntry> = Vec::new();
        for (i, other) in layout.iter().enumerate().filter(|(i, _)| *i != group) {
            let titles: Vec<String> = other.panels.iter().map(|p| dock::title(p).map(tr).unwrap_or_default().to_string()).collect();
            let text = tr(s::PanelDock_MoveToGroupWith).replacen("{0}", &titles.join(", "), 1);
            let id = id.clone();
            entries.push(FlyoutEntry::item(text, "", act(Rc::new(move |v| dock::move_to(&mut v.dock.layout, &id, Some(i))))));
        }
        if !entries.is_empty() {
            entries.push(FlyoutEntry::Separator);
        }
        let (move_id, close_id) = (id.clone(), id.clone());
        let group_panels = this.panels.clone();
        entries.push(FlyoutEntry::item(tr(s::PanelDock_MoveToNewGroup).to_string(), "", act(Rc::new(move |v| dock::move_to(&mut v.dock.layout, &move_id, None)))));
        let collapse = if this.collapsed { tr(s::PanelDock_ExpandPanelGroup) } else { tr(s::PanelDock_CollapsePanelGroup) };
        entries.push(FlyoutEntry::item(collapse.to_string(), "", act(Rc::new(move |v| {
            if let Some(g) = v.dock.layout.get_mut(group) {
                g.collapsed = !g.collapsed;
            }
        }))));
        entries.push(FlyoutEntry::Separator);
        entries.push(FlyoutEntry::item(tr(s::EditorCommands_Close).to_string(), "", act(Rc::new(move |v| dock::close(&mut v.dock.layout, &close_id)))));
        entries.push(FlyoutEntry::item(tr(s::PanelDock_CloseTabGroup).to_string(), "", act(Rc::new(move |v| {
            for p in &group_panels {
                dock::close(&mut v.dock.layout, p);
            }
        }))));
        let entries = Rc::new(entries);
        let look = crate::menu_bar::menu_look(cx);
        let close_view = cx.entity().downgrade();
        let menu = cx.new(move |_| {
            FlyoutMenu::new(
                "pe-dock-tab-menu",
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
        cx.notify();
    }

    /// The open tab menu at its place, with the layer a press outside closes it on (`ContextMenu`).
    pub(crate) fn dock_menu_layer(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (at, menu) = self.dock.menu.clone()?;
        let view = cx.entity().downgrade();
        Some(
            div()
                .absolute()
                .inset_0()
                .child(sharex_ui::flyout::dismiss_layer(sharex_ui::dismiss::Kind::ContextMenu, move |_, cx| {
                    let _ = view.update(cx, |v, cx| {
                        v.dock.menu = None;
                        cx.notify();
                    });
                }))
                .child(gpui::deferred(gpui::anchored().position(at).snap_to_window_with_margin(px(4.0)).child(menu)).with_priority(4))
                .into_any_element(),
        )
    }

    /// `HistoryPanel`: the snapshots, a line, then the states (the current one selected, the ones after it dim), each
    /// with the history brush's source column; under them New Document, New Snapshot and Delete States.
    fn history_panel(&mut self, cx: &mut Context<Self>) -> gpui::Div {
        let mut rows: Vec<AnyElement> = Vec::new();
        if let Some(i) = self.active {
            let history = self.docs[i].doc.history();
            let source = history.source().map(|e| e.id());
            for (n, snap) in history.snapshots().iter().enumerate() {
                rows.push(Self::history_row(("pe-history-snapshot", n), snap.name.clone(), icons::SNAPSHOT, true, false, false, source == Some(snap.id()), HistoryTarget::Snapshot(n, snap.id()), cx));
            }
            if !history.snapshots().is_empty() {
                rows.push(div().h(px(1.0)).my(px(2.0)).bg(hsla(SNAPSHOT_LINE)).into_any_element());
            }
            let current = history.index();
            for (n, entry) in history.entries().iter().enumerate() {
                let future = n as i32 > current;
                rows.push(Self::history_row(
                    ("pe-history-entry", n),
                    entry.name.clone(),
                    history_icon(&entry.name),
                    false,
                    n as i32 == current,
                    future,
                    source == Some(entry.id()),
                    HistoryTarget::Entry(n as i32, entry.id()),
                    cx,
                ));
            }
        }
        let footer = div()
            .flex_none()
            .m(px(4.0))
            .flex()
            .justify_end()
            .gap(px(2.0))
            .child(icon_button("pe-history-new", icons::NEW_DOCUMENT, tr(s::HistoryPanel_NewDocumentTip)).on_click(cx.listener(|v, _, window, cx| v.execute("image.duplicate", window, cx))))
            .child(icon_button("pe-history-snapshot", icons::SNAPSHOT, tr(s::HistoryPanel_NewSnapshotTip)).on_click(cx.listener(|v, _, _, cx| {
                if let Some(i) = v.active {
                    v.docs[i].doc.create_snapshot(None);
                }
                cx.notify();
            })))
            .child(icon_button("pe-history-delete", icons::TRASH, tr(s::HistoryPanel_DeleteStatesTip)).on_click(cx.listener(|v, _, _, cx| {
                if let Some(i) = v.active {
                    v.docs[i].doc.history_mut().discard_redo();
                }
                cx.notify();
            })));
        let scroll = self.dock.history_scroll.clone();
        let list = div().id("pe-history-list").flex_1().min_h_0().overflow_y_scroll().track_scroll(&scroll).child(div().flex().flex_col().children(rows));
        // The `ScrollViewer`'s bar beside the list.
        let list = sharex_ui::scroll_bar::ScrollBarExt::vertical_scroll_bar(div().relative().flex_1().min_h_0().flex().child(list), &scroll, cx);
        div().flex_1().min_h_0().flex().flex_col().child(list).child(footer)
    }

    #[allow(clippy::too_many_arguments)]
    fn history_row(
        id: impl Into<gpui::ElementId>,
        name: String,
        key: &'static str,
        snapshot: bool,
        current: bool,
        future: bool,
        is_source: bool,
        target: HistoryTarget,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let dim = if future { 0.45 } else { 1.0 };
        // Left: the history brush's source, which a press sets.
        let source = div()
            .id(("pe-history-source", target.key()))
            .flex_none()
            .size(px(22.0))
            .flex()
            .items_center()
            .justify_center()
            .border_r_1()
            .border_color(hsla(SOURCE_BORDER))
            .cursor_pointer()
            .when(is_source, |d| d.child(icon(icons::HISTORY_BRUSH, 16.0, c::TEXT)))
            .tooltip(crate::window::tooltip(tr(s::HistoryPanel_HistoryBrushSourceTip)))
            // `PointerPressed` with any button, handled: the row under it doesn't hear it.
            .on_any_mouse_down(cx.listener(move |v, _, _, cx| {
                cx.stop_propagation();
                if let Some(i) = v.active {
                    v.docs[i].doc.history_mut().set_source(Some(target.id()));
                }
                cx.notify();
            }));
        div()
            .id(id)
            .flex_none()
            .h(px(if snapshot { 30.0 } else { 24.0 }))
            .when(current, |d| d.bg(hsla(c::ROW_SELECTED)))
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(source)
            .child(div().opacity(if future { 0.45 } else { 0.85 }).child(icon(key, 16.0, c::TEXT)))
            .child(div().ml(px(4.0)).opacity(dim).whitespace_nowrap().child(name))
            // `PointerPressed`: any button.
            .on_any_mouse_down(cx.listener(move |v, _, _, cx| {
                if let Some(i) = v.active {
                    let entry = &mut v.docs[i];
                    match target {
                        HistoryTarget::Snapshot(_, id) => entry.doc.restore_snapshot(id),
                        HistoryTarget::Entry(index, _) => entry.doc.jump_to(index),
                    }
                    // `AfterHistoryChange`.
                    let bounds = entry.doc.bounds();
                    entry.display.mark_dirty(None, bounds);
                }
                cx.notify();
            }))
            .into_any_element()
    }
}

/// What a History row stands for.
#[derive(Clone, Copy)]
enum HistoryTarget {
    Snapshot(usize, sharex_photo_editor::history::EntryId),
    Entry(i32, sharex_photo_editor::history::EntryId),
}

impl HistoryTarget {
    fn id(self) -> sharex_photo_editor::history::EntryId {
        match self {
            HistoryTarget::Snapshot(_, id) | HistoryTarget::Entry(_, id) => id,
        }
    }

    /// Unique among the panel's rows.
    fn key(self) -> usize {
        match self {
            HistoryTarget::Snapshot(n, _) => n * 2,
            HistoryTarget::Entry(i, _) => i as usize * 2 + 1,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_icons_follow_the_operation() {
        assert_eq!(history_icon("Open"), icons::NEW_DOCUMENT);
        assert_eq!(history_icon("Brush Tool"), icons::BRUSH);
        assert_eq!(history_icon("Deselect"), icons::RECTANGULAR_MARQUEE);
        assert_eq!(history_icon("Merge Down"), icons::NEW_LAYER);
        assert_eq!(history_icon("Invert"), icons::ADJUSTMENT);
    }
}
