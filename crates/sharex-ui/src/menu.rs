//! Menus in the `MenuFlyoutPresenter` / `ContextMenu` style of ShareX: `Background.Menu`, 1px border,
//! items with an icon column, 14px headers, the input gesture on the right and the accent gradient on hover.

use crate::{accent_gradient, hsla, icon, Theme};
use sharex_theme::Rgba8;
use gpui::{
    div, prelude::FluentBuilder, px, AnyElement, App, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce,
    SharedString, StatefulInteractiveElement, Styled, Window,
};
use std::rc::Rc;

type Handler = Rc<dyn Fn(&mut Window, &mut App)>;

/// An entry of a menu.
#[derive(Clone)]
pub enum MenuEntry {
    Item { icon: Option<&'static str>, label: SharedString, gesture: Option<SharedString>, enabled: bool, action: Handler },
    /// An item that opens a nested menu on the right while it is hovered (`MenuItem` with items).
    Submenu { icon: Option<&'static str>, label: SharedString, entries: Vec<MenuEntry> },
    Separator,
}

impl MenuEntry {
    pub fn item(icon: Option<&'static str>, label: impl Into<SharedString>, gesture: Option<&str>, action: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        MenuEntry::Item { icon, label: label.into(), gesture: gesture.map(|g| SharedString::from(g.to_string())), enabled: true, action: Rc::new(action) }
    }

    pub fn enabled(self, enabled: bool) -> Self {
        match self {
            MenuEntry::Item { icon, label, gesture, action, .. } => MenuEntry::Item { icon, label, gesture, enabled, action },
            s => s,
        }
    }
}

/// Which presenter style: flyout menus (items with 6,2 margins) or context menus (`ContextMenu`, radius 6).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MenuStyle {
    Flyout,
    Context,
}

/// A menu panel. Placing it (anchored, deferred) and closing it is up to the caller; `on_dismiss` runs after
/// an item was chosen.
#[derive(IntoElement)]
pub struct Menu {
    id: ElementId,
    entries: Vec<MenuEntry>,
    style: MenuStyle,
    on_dismiss: Option<Handler>,
}

impl Menu {
    pub fn new(id: impl Into<ElementId>, entries: Vec<MenuEntry>, style: MenuStyle) -> Self {
        Self { id: id.into(), entries, style, on_dismiss: None }
    }

    pub fn on_dismiss(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_dismiss = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for Menu {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = Theme::get(cx);
        let p = theme.palette.clone();
        // Flyout menus (`MenuFlyoutPresenter`): radius 8, padding 0,2, items with 6,2 margins and separators 6,4.
        // Context menus (`ContextMenu`): radius 6, padding 6,2, items and separators without margins.
        let (radius, pad_x, item_mx, item_my, sep_mx, sep_my) = match self.style {
            MenuStyle::Flyout => (8.0, 0.0, 6.0, 2.0, 6.0, 4.0),
            MenuStyle::Context => (6.0, 6.0, 0.0, 0.0, 0.0, 0.0),
        };
        // Headers are 14px (`AccessText`, which the TextBlock styles do not reach). The input gesture is a TextBlock: 13px,
        // semibold in context menus and normal in flyouts that open from a button (`Button TextBlock`). A disabled item
        // dims its header and gesture but not its icon.
        let gesture_weight = if self.style == MenuStyle::Context { gpui::FontWeight::SEMIBOLD } else { gpui::FontWeight::NORMAL };
        let disabled_fg = crate::controls::disabled_foreground(&p);
        // Fluent's input gesture foreground (`SystemControlForegroundBaseMediumBrush`, base at 60%).
        let gesture_fg = if p.is_dark() { Rgba8::argb(0x99FFFFFF) } else { Rgba8::argb(0x99000000) };
        let mut panel = div()
            .id(self.id)
            .font_family(theme.font_family)
            .text_size(px(14.0))
            .line_height(px(18.0))
            .bg(hsla(p.background_menu))
            .border_1()
            .border_color(hsla(p.border))
            .rounded(px(radius))
            .px(px(pad_x))
            .py(px(2.0))
            .flex()
            .flex_col()
            .min_w(px(160.0))
            .shadow_md()
            .on_mouse_down_out({
                let dismiss = self.on_dismiss.clone();
                move |_, w, cx| {
                    if let Some(d) = &dismiss {
                        d(w, cx)
                    }
                }
            });

        // The icon column: a 13px icon (the `IconPresenter` takes the item's font size) in a 16px column, then 12px.
        let icon_column = |key: Option<&'static str>, color: Rgba8, hover: Option<(SharedString, Rgba8)>| {
            div().w(px(16.0)).mr(px(12.0)).flex().items_center().justify_center().children(key.map(|k| {
                div().relative().child(icon(k, 13.0, color)).children(hover.map(|(group, c)| {
                    div().absolute().inset_0().invisible().group_hover(group, |s| s.visible()).child(icon(k, 13.0, c))
                }))
            }))
        };
        for (i, entry) in self.entries.into_iter().enumerate() {
            let child: AnyElement = match entry {
                MenuEntry::Separator => div().mx(px(sep_mx)).my(px(sep_my)).h(px(1.0)).bg(hsla(p.separator)).into_any_element(),
                MenuEntry::Item { icon: icon_key, label, gesture, enabled, action } => {
                    let hover_bg = accent_gradient(&p);
                    let fg_hover = hsla(p.accent_foreground);
                    let dismiss = self.on_dismiss.clone();
                    let group = SharedString::from(format!("menu-item-{i}"));
                    let hover_icon = enabled.then(|| (group.clone(), p.accent_foreground));
                    div()
                        .id(i)
                        .group(group.clone())
                        .mx(px(item_mx))
                        .my(px(item_my))
                        .px(px(12.0))
                        .py(px(8.0))
                        .rounded(px(4.0))
                        .flex()
                        .items_center()
                        .text_color(hsla(p.text))
                        .when(enabled, |d| {
                            d.hover(move |s| s.bg(hover_bg).text_color(fg_hover)).on_click(move |_, w, cx| {
                                if let Some(dm) = &dismiss {
                                    dm(w, cx);
                                }
                                action(w, cx);
                            })
                        })
                        .child(icon_column(icon_key, p.text, hover_icon))
                        .child(div().flex_1().when(!enabled, |d| d.text_color(hsla(disabled_fg))).child(label))
                        .children(gesture.map(|g| {
                            div()
                                .ml(px(24.0))
                                .text_size(px(13.0))
                                .font_weight(gesture_weight)
                                .text_color(hsla(if enabled { gesture_fg } else { disabled_fg }))
                                .when(enabled, |d| d.group_hover(group.clone(), move |s| s.text_color(fg_hover)))
                                .child(g)
                        }))
                        .into_any_element()
                }
                MenuEntry::Submenu { icon: icon_key, label, entries } => {
                    let hover_bg = accent_gradient(&p);
                    let text = p.text;
                    let fg_hover = hsla(p.accent_foreground);
                    let group = SharedString::from(format!("menu-sub-{i}"));
                    let mut nested = Menu::new(SharedString::from(format!("menu-sub-panel-{i}")), entries, self.style);
                    nested.on_dismiss = self.on_dismiss.clone();
                    div()
                        .id(i)
                        .group(group.clone())
                        .relative()
                        .mx(px(item_mx))
                        .my(px(item_my))
                        .px(px(12.0))
                        .py(px(8.0))
                        .rounded(px(4.0))
                        .flex()
                        .items_center()
                        .text_color(hsla(text))
                        .hover(move |s| s.bg(hover_bg).text_color(fg_hover))
                        .child(icon_column(icon_key, text, Some((group.clone(), p.accent_foreground))))
                        .child(div().flex_1().child(label))
                        .child(div().ml(px(24.0)).child(icon(sharex_icons::app::CHEVRON_RIGHT, 12.0, text)))
                        // The nested menu is part of the item, so moving onto it keeps it open.
                        .child(
                            div()
                                .absolute()
                                .top(px(-4.0))
                                .left_full()
                                .pl(px(4.0))
                                .invisible()
                                .group_hover(group, |s| s.visible())
                                .child(nested),
                        )
                        .into_any_element()
                }
            };
            panel = panel.child(child);
        }
        panel
    }
}
