//! Cascading menus in ShareX's compact style (`MenuItem.compact-menu-item` in a `ContextMenu`), used by the
//! main window navigation, the tray menu and the task menus.
//!
//! Layout of an item (Fluent `MenuItem` template, measured against the reference): a 16px toggle column (only
//! when an item of the menu has a check mark) and a 16px icon column (only when an item has an icon), each followed by
//! `MenuIconPresenterMargin` (12px); the header; the input gesture 24px after it; the 8px submenu chevron 12px after
//! that. Items are 28px tall with padding 7,2 and separators have margins 6,2 (`ShareX.Density.Menu.*`); the menu has
//! a 1px border, radius 6, padding 6,2 (`ShareX.Density.Menu.Padding`) and a 4px scroller margin above and below.
//! The sizes in parentheses are the default spacing; they follow the Menus spacing slider.

use crate::tool_grid::{ToolGrid, ToolGridSource};
use crate::{controls::disabled_foreground, hsla, icon, Theme};
use gpui::{
    div, prelude::FluentBuilder, px, AnyElement, App, Bounds, Context, Entity, Pixels, FontWeight, InteractiveElement, IntoElement,
    ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Window,
};
use std::rc::Rc;

pub type Action = Rc<dyn Fn(&mut App)>;

/// How far a submenu starts inside its item (measured on the reference: 11px into the menu, past its 1px border
/// and 6px padding).
const SUBMENU_OVERLAP: f32 = 4.0;
type CloseAction = Rc<dyn Fn(&mut Window, &mut App)>;
pub type Builder = Rc<dyn Fn(&App) -> Vec<FlyoutEntry>>;

/// How an item shows a checked state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Toggle {
    None,
    CheckBox(bool),
    Radio(bool),
}

impl Toggle {
    fn checked(self) -> bool {
        matches!(self, Toggle::CheckBox(true) | Toggle::Radio(true))
    }
}

/// An icon: an icon key, or a decoded bitmap (window icons).
#[derive(Clone)]
pub enum EntryIcon {
    None,
    Key(&'static str),
    Image(std::sync::Arc<gpui::RenderImage>),
}

#[derive(Clone)]
pub struct FlyoutItem {
    pub label: SharedString,
    /// Part of the label drawn in the accent text color (the selected destination in "Image uploader: Imgur").
    pub accent_text: Option<SharedString>,
    pub icon: EntryIcon,
    pub toggle: Toggle,
    pub bold_when_checked: bool,
    pub enabled: bool,
    pub gesture: Option<SharedString>,
    pub badge: Option<SharedString>,
    pub stays_open: bool,
    pub action: Option<Action>,
    pub children: Option<SubmenuSource>,
}

/// What an item opens: a cascading menu, or the Tools grid.
#[derive(Clone)]
pub enum SubmenuSource {
    Menu(Builder),
    Grid(ToolGridSource),
}

impl FlyoutItem {
    /// Whether the header is a `TextBlock` with an accent run (`MainWindow.CreateMenuHeader`) instead of a string.
    fn has_accent_header(&self) -> bool {
        self.accent_text.as_ref().is_some_and(|a| !a.is_empty() && self.label.contains(a.as_ref()))
    }
}

#[derive(Clone)]
pub enum FlyoutEntry {
    Item(FlyoutItem),
    Separator,
}

impl FlyoutEntry {
    pub fn item(label: impl Into<SharedString>, icon: &'static str, action: impl Fn(&mut App) + 'static) -> Self {
        FlyoutEntry::Item(FlyoutItem {
            label: label.into(),
            accent_text: None,
            icon: if icon.is_empty() { EntryIcon::None } else { EntryIcon::Key(icon) },
            toggle: Toggle::None,
            bold_when_checked: false,
            enabled: true,
            gesture: None,
            badge: None,
            stays_open: false,
            action: Some(Rc::new(action)),
            children: None,
        })
    }

    pub fn parent(label: impl Into<SharedString>, icon: &'static str, children: impl Fn(&App) -> Vec<FlyoutEntry> + 'static) -> Self {
        FlyoutEntry::Item(FlyoutItem {
            label: label.into(),
            accent_text: None,
            icon: if icon.is_empty() { EntryIcon::None } else { EntryIcon::Key(icon) },
            toggle: Toggle::None,
            bold_when_checked: false,
            enabled: true,
            gesture: None,
            badge: None,
            stays_open: false,
            action: None,
            children: Some(SubmenuSource::Menu(Rc::new(children))),
        })
    }

    /// A disabled placeholder item ("No windows found").
    pub fn disabled(label: impl Into<SharedString>, icon: &'static str) -> Self {
        Self::item(label, icon, |_| {}).enabled(false)
    }

    fn map_item(self, f: impl FnOnce(&mut FlyoutItem)) -> Self {
        match self {
            FlyoutEntry::Item(mut i) => {
                f(&mut i);
                FlyoutEntry::Item(i)
            }
            s => s,
        }
    }

    pub fn enabled(self, enabled: bool) -> Self {
        self.map_item(|i| i.enabled = enabled)
    }

    pub fn toggle(self, toggle: Toggle) -> Self {
        self.map_item(|i| i.toggle = toggle)
    }

    /// Checked items are bold and the menu stays open when clicked (destination and task pickers).
    pub fn bold_when_checked(self) -> Self {
        self.map_item(|i| {
            i.bold_when_checked = true;
            i.stays_open = true;
        })
    }

    pub fn stays_open(self) -> Self {
        self.map_item(|i| i.stays_open = true)
    }

    pub fn gesture(self, gesture: impl Into<SharedString>) -> Self {
        let g = gesture.into();
        self.map_item(|i| i.gesture = Some(g))
    }

    pub fn accent_text(self, text: impl Into<SharedString>) -> Self {
        let t = text.into();
        self.map_item(|i| i.accent_text = Some(t))
    }

    pub fn badge(self, text: impl Into<SharedString>) -> Self {
        let t = text.into();
        self.map_item(|i| i.badge = Some(t))
    }

    pub fn with_children(self, children: impl Fn(&App) -> Vec<FlyoutEntry> + 'static) -> Self {
        self.map_item(|i| i.children = Some(SubmenuSource::Menu(Rc::new(children))))
    }

    /// An item that opens the Tools grid (`CategoryParent`).
    pub fn grid_parent(label: impl Into<SharedString>, icon: &'static str, source: ToolGridSource) -> Self {
        Self::parent(label, icon, |_| Vec::new()).map_item(|i| i.children = Some(SubmenuSource::Grid(source)))
    }

    pub fn image_icon(self, image: std::sync::Arc<gpui::RenderImage>) -> Self {
        self.map_item(|i| i.icon = EntryIcon::Image(image))
    }
}

/// An open submenu.
#[derive(Clone)]
enum OpenSubmenu {
    Menu(Entity<FlyoutMenu>),
    Grid(Entity<ToolGrid>),
}

impl OpenSubmenu {
    fn size(&self, cx: &App) -> gpui::Size<Pixels> {
        match self {
            OpenSubmenu::Menu(m) => m.read(cx).size(cx),
            OpenSubmenu::Grid(g) => g.read(cx).size(cx),
        }
    }

    fn view(&self) -> gpui::AnyView {
        match self {
            OpenSubmenu::Menu(m) => m.clone().into(),
            OpenSubmenu::Grid(g) => g.clone().into(),
        }
    }
}

/// One level of a cascading menu. The root level's `on_close` closes the whole menu.
pub struct FlyoutMenu {
    source: Builder,
    open_child: Option<(usize, OpenSubmenu)>,
    on_close: CloseAction,
    id: SharedString,
    /// The standard `ContextMenu` item style (padding 12,8, accent hover) instead of `compact-menu-item`.
    full: bool,
    /// Leaves out the check mark column when no item of this menu has a check mark (always, for now).
    trim_toggle: bool,
    /// Where each row was in the window in the last frame, to place submenus.
    row_bounds: Rc<std::cell::RefCell<Vec<Bounds<Pixels>>>>,
    /// Submenus open to the left of this menu first (it is itself a submenu that opened to the left).
    prefer_left: bool,
    scroll: gpui::ScrollHandle,
    /// Drawn only (the spacing preview): it neither blocks the pointer nor scrolls.
    passive: bool,
    /// Where the menu was in the window in the last frame.
    bounds: Rc<std::cell::Cell<Option<Bounds<Pixels>>>>,
}

impl FlyoutMenu {
    pub fn new(id: impl Into<SharedString>, source: impl Fn(&App) -> Vec<FlyoutEntry> + 'static, on_close: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        Self {
            source: Rc::new(source),
            open_child: None,
            on_close: Rc::new(on_close),
            id: id.into(),
            full: false,
            trim_toggle: true,
            row_bounds: Default::default(),
            prefer_left: false,
            scroll: gpui::ScrollHandle::new(),
            passive: false,
            bounds: Default::default(),
        }
    }

    /// The menu only drawn, as the spacing preview shows it: the pointer and the wheel go through it.
    pub fn passive(mut self) -> Self {
        self.passive = true;
        self
    }

    /// A menu in the standard `ContextMenu` style: 34px items with padding 12,8 and the accent gradient on hover,
    /// the toggle column only when an item has a toggle.
    pub fn context(id: impl Into<SharedString>, source: impl Fn(&App) -> Vec<FlyoutEntry> + 'static, on_close: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        Self { full: true, ..Self::new(id, source, on_close) }
    }

    fn open_submenu(&mut self, index: usize, source: SubmenuSource, _window: &mut Window, cx: &mut Context<Self>) {
        if self.open_child.as_ref().is_some_and(|(i, _)| *i == index) {
            return;
        }
        let on_close = self.on_close.clone();
        let id = SharedString::from(format!("{}-{index}", self.id));
        let full = self.full;
        let trim_toggle = self.trim_toggle;
        let child = match source {
            SubmenuSource::Menu(builder) => OpenSubmenu::Menu(cx.new(|_| FlyoutMenu {
                source: builder,
                open_child: None,
                on_close,
                id,
                full,
                trim_toggle,
                row_bounds: Default::default(),
                prefer_left: false,
                scroll: gpui::ScrollHandle::new(),
                passive: false,
                bounds: Default::default(),
            })),
            SubmenuSource::Grid(grid) => OpenSubmenu::Grid(cx.new(|_| ToolGrid::new(grid, 6.0, on_close))),
        };
        self.open_child = Some((index, child));
        cx.notify();
    }

    /// This menu's size.
    fn size(&self, cx: &App) -> gpui::Size<Pixels> {
        measure(&(self.source)(cx), self.full, self.trim_toggle, cx)
    }

    /// Whether the submenu of row `index` opens to the left: when it does not fit right of this menu (or this menu
    /// already opened to the left) and it fits on the left.
    fn submenu_opens_left(&self, index: usize, child: &OpenSubmenu, window: &Window, cx: &App) -> bool {
        let Some(row) = self.row_bounds.borrow().get(index).copied() else { return self.prefer_left };
        let width = child.size(cx).width;
        let viewport = window.viewport_size().width;
        let margin = px(4.0);
        let fits_right = row.right() - px(SUBMENU_OVERLAP) + width <= viewport - margin;
        let fits_left = row.left() + px(SUBMENU_OVERLAP) - width >= margin;
        if self.prefer_left { fits_left || !fits_right } else { !fits_right && fits_left }
    }

    /// Whether `point` is on this menu or one of its open submenus (for menus that close on a press outside them).
    pub fn contains(&self, point: gpui::Point<Pixels>, cx: &App) -> bool {
        self.bounds.get().is_some_and(|b| b.contains(&point))
            || matches!(&self.open_child, Some((_, OpenSubmenu::Menu(m))) if m.read(cx).contains(point, cx))
    }

    fn close_submenu(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if self.open_child.take().is_some() {
            cx.notify();
        }
    }
}

use gpui::AppContext as _;

impl Render for FlyoutMenu {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::get(cx).clone();
        let p = theme.palette.clone();
        let d = theme.density.clone();
        let icon_gap = d.menu_icon_margin.right;
        let entries = (self.source)(cx);
        let any_children = entries.iter().any(|e| matches!(e, FlyoutEntry::Item(i) if i.children.is_some()));
        let open_index = self.open_child.as_ref().map(|(i, _)| *i);
        let full = self.full;
        let any_toggles = entries.iter().any(|e| matches!(e, FlyoutEntry::Item(i) if i.toggle != Toggle::None));
        let any_icons = has_icons(&entries);
        let gesture_width = gesture_column_width(&entries, full, cx);

        let mut list = div().flex().flex_col().py(px(4.0));
        for (index, entry) in entries.into_iter().enumerate() {
            let row: AnyElement = match entry {
                FlyoutEntry::Separator if full => div().mb(px(1.0)).h(px(1.0)).bg(hsla(p.separator)).into_any_element(),
                FlyoutEntry::Separator => div()
                    .ml(px(d.menu_separator_margin.left))
                    .mr(px(d.menu_separator_margin.right))
                    .mt(px(d.menu_separator_margin.top))
                    .mb(px(d.menu_separator_margin.bottom))
                    .h(px(1.0))
                    .bg(hsla(p.separator))
                    .into_any_element(),
                FlyoutEntry::Item(item) => {
                    let fg = if item.enabled { p.text } else { disabled_foreground(&p) };
                    let accent = if !item.enabled { disabled_foreground(&p) } else if full { p.text } else { p.accent_icon };
                    let checked = item.toggle.checked();
                    let is_open = open_index == Some(index);
                    // A plain header is drawn by the `ContentPresenter` (Inter); one with accent text is a `TextBlock`
                    // (`CreateMenuHeader`), in the TextBlock font and weight.
                    let weight = if item.bold_when_checked && checked { FontWeight::BOLD } else { FontWeight::NORMAL };
                    let mut label = div().flex_1().flex().items_center().whitespace_nowrap();
                    label = if item.has_accent_header() {
                        label.font_family(theme.font_family).font_weight(FontWeight::SEMIBOLD)
                    } else {
                        label.font_family(theme.content_font_family).line_height(gpui::relative(theme.content_line_height)).font_weight(weight)
                    };
                    match &item.accent_text {
                        Some(a) if item.label.contains(a.as_ref()) => {
                            let (before, after) = item.label.split_once(a.as_ref()).unwrap_or((&item.label, ""));
                            label = label
                                .child(before.to_string())
                                .child(div().text_color(hsla(if item.enabled { p.accent_text } else { fg })).child(a.clone()))
                                .child(after.to_string());
                        }
                        _ => label = label.child(item.label.clone()),
                    }
                    if let Some(b) = &item.badge {
                        label = label.child(
                            div()
                                .ml(px(8.0))
                                .px(px(5.0))
                                .rounded(px(4.0))
                                .bg(hsla(p.accent_start))
                                .text_color(hsla(p.accent_foreground))
                                .text_size(px(10.0))
                                .child(b.clone()),
                        );
                    }
                    let group = SharedString::from(format!("{}-item-{index}", self.id));
                    let icon_el: AnyElement = match &item.icon {
                        // In the full style the hovered item's icon takes the accent foreground.
                        EntryIcon::Key(k) if full => div()
                            .relative()
                            .child(icon(k, 14.0, accent))
                            .child(div().absolute().inset_0().invisible().group_hover(group.clone(), |s| s.visible()).when(is_open, |d| d.visible()).child(icon(k, 14.0, p.accent_foreground)))
                            .into_any_element(),
                        EntryIcon::Key(k) => icon(k, 16.0, accent).into_any_element(),
                        EntryIcon::Image(img) => gpui::img(gpui::ImageSource::Render(img.clone())).size(px(16.0)).into_any_element(),
                        EntryIcon::None => div().into_any_element(),
                    };
                    let hover = hsla(p.control_background_hover);
                    let has_children = item.children.clone();
                    let entity = cx.entity();
                    let accent_bg = crate::accent_gradient(&p);
                    let accent_fg = hsla(p.accent_foreground);
                    let mut row = div()
                        .id(index)
                        .group(group)
                        .h(px(if full { 34.0 } else { d.menu_item_height }))
                        .map(|r| if full { r.px(px(12.0)).py(px(2.0)) } else { thickness_padding(r, d.menu_item_padding) })
                        .rounded(px(4.0))
                        .flex()
                        .items_center()
                        .text_color(hsla(fg))
                        .font_weight(FontWeight::NORMAL)
                        .when(is_open && !full, |d| d.bg(hover))
                        .when(is_open && full, |d| d.bg(accent_bg).text_color(accent_fg))
                        .when(item.enabled && !full, |d| d.hover(move |s| s.bg(hover)))
                        .when(item.enabled && full, |d| d.hover(move |s| s.bg(accent_bg).text_color(accent_fg)))
                        .when((!full && !self.trim_toggle) || any_toggles, |d| {
                            d.child(div().w(px(16.0)).mr(px(icon_gap)).flex().justify_center().children(checked.then(|| icon(sharex_icons::app::CHECK, 16.0, accent))))
                        })
                        .when(any_icons, |d| d.child(div().w(px(16.0)).mr(px(icon_gap)).flex().justify_center().child(icon_el)))
                        .child(label)
                        // The input gesture TextBlock keeps its 24px margin even when empty. Its column is as wide as the
                        // menu's widest gesture (`SharedSizeGroup="MenuItemIGT"`), the text on the right.
                        .child(
                            div()
                                .ml(px(24.0))
                                .min_w(px(gesture_width))
                                .flex()
                                .justify_end()
                                .text_color(hsla(p.text_secondary))
                                .when(full, |d| d.font_weight(FontWeight::SEMIBOLD))
                                .children(item.gesture.clone()),
                        )
                        .when(any_children, |d| {
                            d.child(div().ml(px(12.0)).w(px(8.0)).flex().justify_center().children(item.children.is_some().then(|| {
                                icon(sharex_icons::app::CHEVRON_RIGHT, 16.0, fg)
                            })))
                        });
                    if item.enabled {
                        row = row.on_hover(cx.listener(move |this: &mut FlyoutMenu, hovered: &bool, window, cx| {
                            if !*hovered {
                                return;
                            }
                            match &has_children {
                                Some(b) => this.open_submenu(index, b.clone(), window, cx),
                                None => this.close_submenu(window, cx),
                            }
                        }));
                        let action = item.action.clone();
                        let stays_open = item.stays_open;
                        let on_close = self.on_close.clone();
                        let children = item.children.clone();
                        row = row.on_click(move |_, window, cx| {
                            if let Some(a) = &action {
                                if !stays_open {
                                    on_close(window, cx);
                                }
                                a(cx);
                                if stays_open {
                                    entity.update(cx, |_, cx| cx.notify());
                                }
                            } else if let Some(b) = &children {
                                let b = b.clone();
                                entity.update(cx, |this, cx| this.open_submenu(index, b, window, cx));
                            }
                        });
                    }
                    let bounds_store = self.row_bounds.clone();
                    let mut wrapper = div().relative().child(row).child(
                        gpui::canvas(
                            move |bounds, _, _| {
                                let mut rows = bounds_store.borrow_mut();
                                if rows.len() <= index {
                                    rows.resize(index + 1, Bounds::default());
                                }
                                rows[index] = bounds;
                            },
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .inset_0(),
                    );
                    if let Some((open, child)) = &self.open_child {
                        if *open == index {
                            // As measured on the reference: the submenu's top edge is level with the item, and it
                            // overlaps the menu by 11px (it starts 4px before the item's right edge). Without room
                            // on the right it opens to the left, mirrored.
                            let left = self.submenu_opens_left(index, child, window, cx);
                            if let OpenSubmenu::Menu(m) = child {
                                m.update(cx, |c, _| c.prefer_left = left);
                            }
                            let anchor = div().absolute().top_0();
                            let anchor = if left {
                                let width = f32::from(child.size(cx).width);
                                anchor.left(px(SUBMENU_OVERLAP - width))
                            } else {
                                anchor.right(px(SUBMENU_OVERLAP))
                            };
                            wrapper = wrapper.child(
                                anchor.child(
                                    gpui::deferred(gpui::anchored().snap_to_window_with_margin(px(4.0)).child(child.view())).with_priority(3 + self.id.len()),
                                ),
                            );
                        }
                    }
                    wrapper.into_any_element()
                }
            };
            list = list.child(row);
        }

        div()
            .id(self.id.clone())
            .when(!self.passive, |d| d.occlude())
            .font_family(theme.font_family)
            .text_size(px(13.0))
            .line_height(gpui::relative(theme.line_height))
            .bg(hsla(p.background_menu))
            .border_1()
            .border_color(hsla(p.border))
            .rounded(px(6.0))
            .map(|m| thickness_padding(m, d.menu_padding))
            .shadow(vec![gpui::BoxShadow {
                color: hsla(sharex_theme::Rgba8::argb(0x40000000)),
                offset: gpui::point(px(0.0), px(8.0)),
                blur_radius: px(16.0),
                spread_radius: px(0.0),
                inset: false,
            }])
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            // A menu taller than the window scrolls (the presenter's `ScrollViewer`), keeping 4px from its edges.
            .max_h(window.viewport_size().height - px(8.0))
            .child({
                let store = self.bounds.clone();
                gpui::canvas(move |bounds, _, _| store.set(Some(bounds)), |_, _, _, _| {}).absolute().inset_0()
            })
            .flex()
            .flex_col()
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(div().id("flyout-scroll").flex_1().min_h_0().when(!self.passive, |d| d.overflow_y_scroll()).track_scroll(&self.scroll).child(list))
                    .child(gpui::component::scroll::Scrollbar::vertical(&self.scroll)),
            )
    }
}

/// A full-window layer that closes the menu when clicked outside it; render it with the menu.
pub fn dismiss_layer(on_close: impl Fn(&mut Window, &mut App) + 'static) -> impl IntoElement {
    gpui::deferred(
        div()
            .id("flyout-dismiss")
            .absolute()
            .inset_0()
            .occlude()
            .on_mouse_down(gpui::MouseButton::Left, move |_, w, cx| on_close(w, cx))
            .on_mouse_down(gpui::MouseButton::Right, |_, _, cx| cx.stop_propagation()),
    )
    .with_priority(2)
}

/// Whether an item of the menu has an icon. Without any, the icon column is left out, as the `MenuItem` template's
/// shared icon column collapses when no item shows an icon (the destination menus).
fn has_icons(entries: &[FlyoutEntry]) -> bool {
    entries.iter().any(|e| matches!(e, FlyoutEntry::Item(i) if !matches!(i.icon, EntryIcon::None)))
}

/// Padding from a XAML `Thickness`.
pub(crate) fn thickness_padding<E: Styled>(e: E, t: sharex_theme::Thickness) -> E {
    e.pl(px(t.left)).pt(px(t.top)).pr(px(t.right)).pb(px(t.bottom))
}

/// The height of a menu row: items, or separators.
fn entry_height(entry: &FlyoutEntry, full: bool, d: &sharex_theme::Density) -> f32 {
    match (entry, full) {
        (FlyoutEntry::Separator, true) => 2.0,
        (FlyoutEntry::Separator, false) => d.menu_separator_margin.top + 1.0 + d.menu_separator_margin.bottom,
        (_, true) => 34.0,
        (_, false) => d.menu_item_height,
    }
}


/// The width of the menu's input gesture column: its widest gesture.
fn gesture_column_width(entries: &[FlyoutEntry], full: bool, cx: &App) -> f32 {
    let theme = Theme::get(cx);
    let text = cx.text_system();
    let font = gpui::Font { weight: if full { FontWeight::SEMIBOLD } else { FontWeight::NORMAL }, ..gpui::font(theme.font_family) };
    let id = text.resolve_font(&font);
    entries
        .iter()
        .filter_map(|e| match e {
            FlyoutEntry::Item(i) => i.gesture.as_ref(),
            FlyoutEntry::Separator => None,
        })
        .map(|g| g.chars().map(|c| text.advance(id, px(13.0), c).map(|a| f32::from(a.width)).unwrap_or(0.0)).sum::<f32>())
        .fold(0.0, f32::max)
}

/// The size a menu takes, measured with the theme's font: the widest item and the height of all rows.
pub fn measure(entries: &[FlyoutEntry], full: bool, trim_toggle: bool, cx: &App) -> gpui::Size<gpui::Pixels> {
    let theme = Theme::get(cx);
    let d = &theme.density;
    let text = cx.text_system();
    let width_of = |s: &str, size: f32, weight: FontWeight| -> f32 {
        let font = gpui::Font { weight, ..gpui::font(theme.font_family) };
        let id = text.resolve_font(&font);
        s.chars().map(|c| text.advance(id, px(size), c).map(|a| f32::from(a.width)).unwrap_or(0.0)).sum()
    };
    let content_width_of = |s: &str, size: f32, weight: FontWeight| -> f32 {
        let font = gpui::Font { weight, ..gpui::font(theme.content_font_family) };
        let id = text.resolve_font(&font);
        s.chars().map(|c| text.advance(id, px(size), c).map(|a| f32::from(a.width)).unwrap_or(0.0)).sum()
    };
    let any_children = entries.iter().any(|e| matches!(e, FlyoutEntry::Item(i) if i.children.is_some()));
    let any_toggles = entries.iter().any(|e| matches!(e, FlyoutEntry::Item(i) if i.toggle != Toggle::None));
    // The header column is as wide as the widest header, and the input gesture column, which the items share
    // (`SharedSizeGroup="MenuItemIGT"`), as wide as the widest gesture.
    let header = entries
        .iter()
        .filter_map(|e| match e {
            FlyoutEntry::Item(i) => {
                let weight = if i.bold_when_checked && i.toggle.checked() { FontWeight::BOLD } else { FontWeight::NORMAL };
                let badge = i.badge.as_ref().map(|b| 8.0 + 10.0 + width_of(b, 10.0, FontWeight::NORMAL)).unwrap_or(0.0);
                let label = if i.has_accent_header() { width_of(&i.label, 13.0, FontWeight::SEMIBOLD) } else { content_width_of(&i.label, 13.0, weight) };
                Some(label + badge)
            }
            FlyoutEntry::Separator => None,
        })
        .fold(0.0f32, f32::max);
    let content = header + gesture_column_width(entries, full, cx);
    let padding = if full { 24.0 } else { d.menu_item_padding.left + d.menu_item_padding.right };
    let column = 16.0 + d.menu_icon_margin.right;
    let toggle = if (!full && !trim_toggle) || any_toggles { column } else { 0.0 };
    let icon = if has_icons(entries) { column } else { 0.0 };
    let chevron = if any_children { 12.0 + 8.0 } else { 0.0 };
    let menu_padding = (d.menu_padding.left + d.menu_padding.right, d.menu_padding.top + d.menu_padding.bottom);
    let width = 2.0 + menu_padding.0 + padding + toggle + icon + content + 24.0 + chevron + 2.0;
    let height = 2.0 + menu_padding.1 + 8.0 + entries.iter().map(|e| entry_height(e, full, d)).sum::<f32>();
    gpui::size(px(width.ceil()), px(height))
}
