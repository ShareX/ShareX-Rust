//! Cascading menus in ShareX's compact style (`MenuItem.compact-menu-item` in a `ContextMenu`), used by the
//! main window navigation, the tray menu and the task menus.
//!
//! Layout of an item (Fluent `MenuItem` template, measured against the reference): a 16px toggle column and a
//! 16px icon column, each followed by 12px; the header; the input gesture 24px after it; the 8px submenu
//! chevron 24px after that. Items are 28px tall with padding 7,2; the menu has a 1px border, radius 6,
//! padding 6,2 and a 4px scroller margin above and below.

use crate::{controls::disabled_foreground, hsla, icon, Theme};
use gpui::{
    div, prelude::FluentBuilder, px, AnyElement, App, Context, Entity, FontWeight, InteractiveElement, IntoElement,
    ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Window,
};
use std::rc::Rc;

pub type Action = Rc<dyn Fn(&mut App)>;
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
    pub children: Option<Builder>,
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
            children: Some(Rc::new(children)),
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
        self.map_item(|i| i.children = Some(Rc::new(children)))
    }

    pub fn image_icon(self, image: std::sync::Arc<gpui::RenderImage>) -> Self {
        self.map_item(|i| i.icon = EntryIcon::Image(image))
    }
}

const ITEM_HEIGHT: f32 = 28.0;

/// One level of a cascading menu. The root level's `on_close` closes the whole menu.
pub struct FlyoutMenu {
    source: Builder,
    open_child: Option<(usize, Entity<FlyoutMenu>)>,
    on_close: CloseAction,
    id: SharedString,
    /// The standard `ContextMenu` item style (padding 12,8, accent hover) instead of `compact-menu-item`.
    full: bool,
}

impl FlyoutMenu {
    pub fn new(id: impl Into<SharedString>, source: impl Fn(&App) -> Vec<FlyoutEntry> + 'static, on_close: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        Self { source: Rc::new(source), open_child: None, on_close: Rc::new(on_close), id: id.into(), full: false }
    }

    /// A menu in the standard `ContextMenu` style: 34px items with padding 12,8 and the accent gradient on hover,
    /// the toggle column only when an item has a toggle.
    pub fn context(id: impl Into<SharedString>, source: impl Fn(&App) -> Vec<FlyoutEntry> + 'static, on_close: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        Self { full: true, ..Self::new(id, source, on_close) }
    }

    fn open_submenu(&mut self, index: usize, builder: Builder, cx: &mut Context<Self>) {
        if self.open_child.as_ref().is_some_and(|(i, _)| *i == index) {
            return;
        }
        let on_close = self.on_close.clone();
        let id = SharedString::from(format!("{}-{index}", self.id));
        let full = self.full;
        let child = cx.new(|_| FlyoutMenu { source: builder.clone(), open_child: None, on_close, id, full });
        self.open_child = Some((index, child));
        cx.notify();
    }

    fn close_submenu(&mut self, cx: &mut Context<Self>) {
        if self.open_child.take().is_some() {
            cx.notify();
        }
    }
}

use gpui::AppContext as _;

impl Render for FlyoutMenu {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::get(cx).clone();
        let p = theme.palette.clone();
        let entries = (self.source)(cx);
        let any_children = entries.iter().any(|e| matches!(e, FlyoutEntry::Item(i) if i.children.is_some()));
        let open_index = self.open_child.as_ref().map(|(i, _)| *i);
        let full = self.full;
        let any_toggles = entries.iter().any(|e| matches!(e, FlyoutEntry::Item(i) if i.toggle != Toggle::None));

        let mut list = div().flex().flex_col().py(px(4.0));
        for (index, entry) in entries.into_iter().enumerate() {
            let row: AnyElement = match entry {
                FlyoutEntry::Separator if full => div().mb(px(1.0)).h(px(1.0)).bg(hsla(p.separator)).into_any_element(),
                FlyoutEntry::Separator => div().mx(px(6.0)).my(px(2.0)).h(px(1.0)).bg(hsla(p.separator)).into_any_element(),
                FlyoutEntry::Item(item) => {
                    let fg = if item.enabled { p.text } else { disabled_foreground(&p) };
                    let accent = if !item.enabled { disabled_foreground(&p) } else if full { p.text } else { p.accent_icon };
                    let checked = item.toggle.checked();
                    let is_open = open_index == Some(index);
                    let mut label = div().flex_1().flex().items_center().whitespace_nowrap();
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
                        .h(px(if full { 34.0 } else { ITEM_HEIGHT }))
                        .px(px(if full { 12.0 } else { 7.0 }))
                        .py(px(2.0))
                        .rounded(px(4.0))
                        .flex()
                        .items_center()
                        .text_color(hsla(fg))
                        .when(full, |d| d.font_weight(FontWeight::NORMAL))
                        .when(item.bold_when_checked && checked, |d| d.font_weight(FontWeight::BOLD))
                        .when(is_open && !full, |d| d.bg(hover))
                        .when(is_open && full, |d| d.bg(accent_bg).text_color(accent_fg))
                        .when(item.enabled && !full, |d| d.hover(move |s| s.bg(hover)))
                        .when(item.enabled && full, |d| d.hover(move |s| s.bg(accent_bg).text_color(accent_fg)))
                        .when(!full || any_toggles, |d| {
                            d.child(div().w(px(16.0)).mr(px(12.0)).flex().justify_center().children(checked.then(|| icon(sharex_icons::app::CHECK, 16.0, accent))))
                        })
                        .child(div().w(px(16.0)).mr(px(12.0)).flex().justify_center().child(icon_el))
                        .child(label)
                        // The input gesture TextBlock keeps its 24px margin even when empty.
                        .child(div().ml(px(24.0)).text_color(hsla(p.text_secondary)).when(full, |d| d.font_weight(FontWeight::SEMIBOLD)).children(item.gesture.clone()))
                        .when(any_children, |d| {
                            d.child(div().ml(px(if full { 12.0 } else { 24.0 })).w(px(8.0)).flex().justify_center().children(item.children.is_some().then(|| {
                                icon(sharex_icons::app::CHEVRON_RIGHT, 16.0, fg)
                            })))
                        });
                    if item.enabled {
                        row = row.on_hover(cx.listener(move |this: &mut FlyoutMenu, hovered: &bool, _, cx| {
                            if !*hovered {
                                return;
                            }
                            match &has_children {
                                Some(b) => this.open_submenu(index, b.clone(), cx),
                                None => this.close_submenu(cx),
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
                                entity.update(cx, |this, cx| this.open_submenu(index, b, cx));
                            }
                        });
                    }
                    let mut wrapper = div().relative().child(row);
                    if let Some((open, child)) = &self.open_child {
                        if *open == index {
                            // The submenu opens at the item's right edge, aligned with the menu's top padding.
                            wrapper = wrapper.child(
                                div().absolute().top(px(-7.0)).right(px(-14.0)).child(
                                    gpui::deferred(gpui::anchored().snap_to_window_with_margin(px(4.0)).child(child.clone())).with_priority(3 + self.id.len()),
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
            .occlude()
            .font_family(theme.font_family)
            .text_size(px(13.0))
            .line_height(gpui::relative(theme.line_height))
            .bg(hsla(p.background_menu))
            .border_1()
            .border_color(hsla(p.border))
            .rounded(px(6.0))
            .px(px(6.0))
            .py(px(2.0))
            .shadow(vec![gpui::BoxShadow {
                color: hsla(sharex_theme::Rgba8::argb(0x40000000)),
                offset: gpui::point(px(0.0), px(8.0)),
                blur_radius: px(16.0),
                spread_radius: px(0.0),
                inset: false,
            }])
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(list)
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
