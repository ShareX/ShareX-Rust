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

    /// `Rebuild`: after a change of the layout, the rows take their stars again (a splitter's move doesn't last), and
    /// a right press on a tab that may be gone is forgotten.
    pub fn changed(&mut self) {
        self.live = None;
        self.right_press = None;
        // The rows are new: a splitter's drag ends with the splitter it was on, which takes the keyboard with it, and
        // the old rows' measurements aren't the new ones' (a new row has none until it is laid out).
        self.drag = None;
        // Before the dock's first frame there are no splitters yet.
        if self.focus.len() > 1 {
            self.retired.extend(self.focus.drain(1..));
        }
        self.heights.borrow_mut().clear();
        self.measured.set(false);
    }

    /// The splitters' drags end, keeping what they did.
    pub fn end_drags(&mut self) {
        self.drag = None;
        self.width_drag = None;
    }

    /// Whether the keyboard was on a row splitter a rebuild replaced; those are forgotten.
    pub fn focus_on_retired_splitter(&mut self, window: &Window) -> bool {
        let focused = self.retired.iter().any(|f| f.is_focused(window));
        self.retired.clear();
        focused
    }

    /// `SaveLayout`: each group in a star row gets its share of the dock now, in the layout (for the next rebuild),
    /// and that layout is what's saved; the row definitions drawn now stay as they are until then.
    pub fn saved_layout(&mut self) -> Vec<crate::settings::PanelGroupLayout> {
        let heights = self.heights.borrow().clone();
        // Only rows laid out since the last rebuild have heights (`ActualHeight`).
        if self.measured.get() && heights.len() == self.layout.len() {
            let rows = dock::start_rows(&self.layout, self.live.as_deref());
            dock::saved_heights(&mut self.layout, &rows, &heights, self.dock_height.get());
            self.live = Some(rows);
        }
        self.layout.clone()
    }

    /// Whether the keyboard is on a splitter that isn't drawn: of the dock's own and its row splitters, the first
    /// `drawn` are.
    pub fn focus_on_hidden_splitter(&self, drawn: usize, window: &Window) -> bool {
        self.focus.iter().skip(drawn).any(|f| f.is_focused(window))
    }

    /// A right release away from the window: the tab's press is over.
    pub fn forget_right_press(&mut self) {
        self.right_press = None;
    }

    /// The centre column's drawn width, the dock splitter's budget with the dock's own width.
    pub fn center_width(&self) -> Rc<std::cell::Cell<f32>> {
        self.center_width.clone()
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
    /// Whether the rows were laid out since the last rebuild, so `heights` are theirs.
    measured: Rc<std::cell::Cell<bool>>,
    /// The rows as splitters left them, until the next change of the layout (`GridSplitter` sets the row
    /// definitions, not the groups' `Height`).
    live: Option<Vec<dock::Row>>,
    /// The centre column's drawn width.
    center_width: Rc<std::cell::Cell<f32>>,
    /// The splitters' focus (`GridSplitter` is focusable): the dock's own, then one per row splitter.
    focus: Vec<gpui::FocusHandle>,
    /// The row splitters' focus a rebuild replaced, until the next frame gives the window the keyboard if one had it.
    retired: Vec<gpui::FocusHandle>,
    /// The tab a right press went to: its release opens that tab's menu (the press captures the pointer).
    right_press: Option<(usize, String)>,
    /// The dock's own width while its splitter is dragged, until visibility is applied again (`ApplyVisibility`
    /// sets the column back to the clamped setting).
    pub live_width: Option<f32>,
    /// The dock splitter being dragged: where the press was, the width then and the budget (that width and the
    /// centre column's), and the width to go back to on Escape.
    width_drag: Option<(f32, f32, f32, Option<f32>)>,
    /// The History list's scroll position.
    history_scroll: gpui::ScrollHandle,
    /// A row splitter being dragged: which, where the press was, the heights and rows it started from, and the rows
    /// to go back to on Escape.
    drag: Option<(usize, f32, Vec<f32>, Vec<dock::Row>, Option<Vec<dock::Row>>)>,
    /// The tab menu open, where it opens.
    pub menu: Option<(Point<Pixels>, Entity<FlyoutMenu>)>,
    /// The menu is a button's flyout (`Popup` light dismiss) rather than a context menu.
    pub menu_is_flyout: bool,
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
    pub(crate) fn dock_view(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let count = self.dock.layout.len();
        let heights = self.dock.heights.clone();
        {
            let mut h = heights.borrow_mut();
            h.resize(count, 0.0);
        }
        let (dock_height, measured) = (self.dock.dock_height.clone(), self.dock.measured.clone());
        // The rows' own measuring canvases run in the same frame.
        let mut column = div().relative().flex().flex_col().size_full().bg(hsla(c::CHROME)).child(
            canvas(
                move |b, _, _| {
                    dock_height.set(f32::from(b.size.height));
                    measured.set(true);
                },
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0(),
        );
        for i in 0..count {
            if i > 0 {
                column = column.child(self.splitter(i - 1, cx));
            }
            let group = self.group_view(i, window, cx);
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

    /// A splitter's focus handle (`index` 0 is the dock's own splitter, then the row splitters).
    fn splitter_focus(&mut self, index: usize, cx: &mut Context<Self>) -> gpui::FocusHandle {
        while self.dock.focus.len() <= index {
            self.dock.focus.push(cx.focus_handle().tab_stop(true));
        }
        self.dock.focus[index].clone()
    }

    /// Starts moving the row splitter `above` (`InitializeData`).
    fn begin_rows(&mut self, above: usize, at: f32) {
        let heights = self.dock.heights.borrow().clone();
        let start = dock::start_rows(&self.dock.layout, self.dock.live.as_deref());
        self.dock.drag = Some((above, at, heights, start, self.dock.live.clone()));
    }

    /// A splitter between group `above` and the next (`GridSplitter`, 6px, #1E1E1E): a drag, or the Up and Down keys
    /// by 10 (`KeyboardIncrement`), move the rows as [`dock::move_rows`] does; Escape during a drag puts them back.
    fn splitter(&mut self, above: usize, cx: &mut Context<Self>) -> AnyElement {
        let dragging = self.dock.drag.as_ref().is_some_and(|d| d.0 == above);
        let focus = self.splitter_focus(above + 1, cx);
        let to_focus = focus.clone();
        div()
            .id(("pe-dock-splitter", above))
            .track_focus(&focus)
            .flex_none()
            .h(px(dock::SPLITTER))
            .bg(hsla(c::GUTTER))
            .cursor(gpui::CursorStyle::ResizeRow)
            .on_mouse_down(MouseButton::Left, cx.listener(move |v, e: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                window.focus(&to_focus, cx);
                v.begin_rows(above, f32::from(e.position.y));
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
            .on_key_down(cx.listener(move |v, e: &gpui::KeyDownEvent, _, cx| {
                match e.keystroke.key.as_str() {
                    "escape" if v.dock.drag.is_some() => {
                        if let Some((_, _, _, _, before)) = v.dock.drag.take() {
                            v.dock.live = before;
                        }
                    }
                    "up" | "down" if v.dock.drag.is_none() => {
                        let d = if e.keystroke.key == "up" { -10.0 } else { 10.0 };
                        let heights = v.dock.heights.borrow().clone();
                        let start = dock::start_rows(&v.dock.layout, v.dock.live.as_deref());
                        v.dock.live = Some(dock::move_rows(&start, &heights, above, d));
                    }
                    _ => return,
                }
                cx.stop_propagation();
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
        let Some((above, start, heights, rows, _)) = self.dock.drag.clone() else { return };
        if e.pressed_button != Some(MouseButton::Left) {
            self.dock.drag = None;
            cx.notify();
            return;
        }
        self.dock.live = Some(dock::move_rows(&rows, &heights, above, f32::from(e.position.y) - start));
        cx.notify();
    }

    /// `BuildGroup`: the 26px tab strip (#282828) with the tabs and the panel menu button, and under it the selected
    /// panel on the panel colour while the group is expanded.
    fn group_view(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) -> gpui::Div {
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
                // `PointerPressed`: every button but the right one selects or collapses; the right press opens the
                // tab's menu on its release, wherever that is (the press captures the pointer, `ContextRequested`).
                .on_any_mouse_down(cx.listener(move |v, e: &MouseDownEvent, _, cx| {
                    if e.button == MouseButton::Right {
                        v.dock.right_press = Some((index, menu_id.clone()));
                        return;
                    }
                    if let Some(g) = v.dock.layout.get_mut(index) {
                        dock::press_tab(g, &pressed, e.click_count >= 2);
                    }
                    v.dock.changed();
                    cx.notify();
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
        let body = (!group.collapsed).then(|| group.selected.clone()).flatten().map(|id| self.panel_body(&id, window, cx));
        let mut d = div().relative().flex().flex_col().overflow_hidden().bg(hsla(c::CHROME)).child(header).children(body);
        match self.row(index) {
            dock::Row::Auto => d = d.flex_none(),
            dock::Row::Px(h) => d = d.flex_none().h(px(h)),
            dock::Row::Star(star) => {
                // `GridLength(Height, Star)` with `MinHeight = 60`. The star rows share all the room left (a flex
                // factor sum under 1 would leave some), so the factors are scaled to sum to the number of star rows.
                let stars: Vec<f64> = (0..self.dock.layout.len())
                    .filter_map(|i| match self.row(i) {
                        dock::Row::Star(v) => Some(v),
                        _ => None,
                    })
                    .collect();
                let sum: f64 = stars.iter().sum();
                let factor = if sum > 0.0 { star / sum * stars.len() as f64 } else { 1.0 };
                d.style().flex_grow = Some(factor as f32);
                d = d.flex_basis(px(0.0)).min_h(px(60.0));
            }
        }
        d
    }

    /// A row as drawn: as a splitter left it, else from its group (`Height` stars, at least 0.2; collapsed:
    /// automatic).
    fn row(&self, index: usize) -> dock::Row {
        if let Some(r) = self.dock.live.as_ref().and_then(|l| l.get(index)) {
            return *r;
        }
        match self.dock.layout.get(index) {
            Some(g) if g.collapsed => dock::Row::Auto,
            Some(g) => dock::Row::Star(g.height.max(0.2)),
            None => dock::Row::Auto,
        }
    }

    /// The splitter left of the dock (`_dockSplitter`, 6px #1E1E1E): a drag, or Left and Right by 10, set the dock's
    /// width, at least 200 (`MinWidth`) and at most the width it had and the centre column's together; Escape during
    /// a drag puts it back.
    pub(crate) fn dock_gutter(&mut self, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let dragging = self.dock.width_drag.is_some();
        let focus = self.splitter_focus(0, cx);
        let to_focus = focus.clone();
        let center = self.dock.center_width.clone();
        let key_center = center.clone();
        div()
            .id("pe-dock-gutter")
            .track_focus(&focus)
            .flex_none()
            .w(px(sharex_theme::photo_editor::metrics::DOCK_SPLITTER_WIDTH))
            .h_full()
            .bg(hsla(c::GUTTER))
            .cursor(gpui::CursorStyle::ResizeColumn)
            .on_mouse_down(MouseButton::Left, cx.listener(move |v, e: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                window.focus(&to_focus, cx);
                v.dock.width_drag = Some((f32::from(e.position.x), width, width + center.get(), v.dock.live_width));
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
            .on_key_down(cx.listener(move |v, e: &gpui::KeyDownEvent, _, cx| {
                match e.keystroke.key.as_str() {
                    "escape" if v.dock.width_drag.is_some() => {
                        if let Some((_, _, _, before)) = v.dock.width_drag.take() {
                            v.dock.live_width = before;
                        }
                    }
                    "left" | "right" if v.dock.width_drag.is_none() => {
                        let d = if e.keystroke.key == "left" { -10.0 } else { 10.0 };
                        v.dock.live_width = Some(dock::dock_width(width, d, width + key_center.get()));
                    }
                    _ => return,
                }
                cx.stop_propagation();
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
                                    let Some((start, from, budget, _)) = v.dock.width_drag else { return };
                                    if e.pressed_button != Some(MouseButton::Left) {
                                        v.dock.width_drag = None;
                                    } else {
                                        v.dock.live_width = Some(dock::dock_width(from, f32::from(e.position.x) - start, budget));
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

    /// A right release anywhere (`ContextRequested` on the tab that took the press): that tab's menu.
    pub(crate) fn right_release(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((index, id)) = self.dock.right_press.take() {
            if self.dock.layout.get(index).is_some_and(|g| g.panels.contains(&id)) {
                self.open_dock_menu(index, id, at, window, cx);
            }
        }
    }

    /// A panel's body; the panels other than History come with their parts of #122.
    fn panel_body(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        match id {
            "history" => self.history_panel(cx).into_any_element(),
            "layers" => self.layers_panel(window, cx),
            "channels" => self.channels_panel(window, cx),
            "paths" => self.paths_panel(cx),
            "navigator" => self.navigator_panel(window, cx),
            "info" => self.info_panel(cx),
            "color" => self.color_panel(window, cx),
            "swatches" => self.swatches_panel(window, cx),
            "adjustments" => self.adjustments_panel(cx),
            "brushes" => self.brushes_panel(cx),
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
        let kind = if self.dock.menu_is_flyout { sharex_ui::dismiss::Kind::Popup } else { sharex_ui::dismiss::Kind::ContextMenu };
        Some(
            div()
                .absolute()
                .inset_0()
                .child(sharex_ui::flyout::dismiss_layer(kind, move |_, cx| {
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
    fn a_rebuild_before_the_dock_was_drawn_has_no_splitters_to_drop() {
        let mut dock = DockState::new(&[]);
        dock.changed();
        assert!(dock.retired.is_empty());
        assert_eq!(dock.saved_layout().len(), dock.layout.len());
    }

    #[test]
    fn history_icons_follow_the_operation() {
        assert_eq!(history_icon("Open"), icons::NEW_DOCUMENT);
        assert_eq!(history_icon("Brush Tool"), icons::BRUSH);
        assert_eq!(history_icon("Deselect"), icons::RECTANGULAR_MARQUEE);
        assert_eq!(history_icon("Merge Down"), icons::NEW_LAYER);
        assert_eq!(history_icon("Invert"), icons::ADJUSTMENT);
    }
}
