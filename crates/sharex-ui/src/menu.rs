//! Menus in the `MenuFlyoutPresenter` / `ContextMenu` style of ShareX: `Background.Menu`, 1px border, items with an
//! icon column, 14px headers, the input gesture on the right and the accent gradient on hover.
//!
//! Built like the main window's cascading menus ([`crate::flyout`]): each panel takes the pointer and keeps presses
//! from reaching what is under it (the editor canvas), an open submenu is a layer of its own anchored to its row, and a
//! press outside the menu lands on a full-window layer under it that closes the menu.
//!
//! Screen readers see a `Menu` of `MenuItem`s named after their headers, a submenu's item expanded while it is open
//! ([`crate::a11y::MenuItemA11y`]).

use crate::{accent_gradient, hsla, icon, Theme};
use gpui::{
    div, prelude::FluentBuilder, px, AnyElement, App, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce,
    SharedString, StatefulInteractiveElement, Styled, Window,
};
use sharex_theme::Rgba8;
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

/// Which presenter style: flyout menus (`MenuFlyout`, items with 6,2 margins, Fluent's presenter frame) or context
/// menus (`ContextMenu`, radius 6).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MenuStyle {
    Flyout,
    Context,
}

/// Paint order of the menu layers: the outside-press layer, then the menu, then each level of submenus above it.
const DISMISS_PRIORITY: usize = 10;
const PANEL_PRIORITY: usize = 11;

/// How far a submenu reaches back over its row (as in the main window's menus), so the pointer never crosses a gap.
const SUBMENU_OVERLAP: f32 = 4.0;

/// A menu panel. The caller places it (anchored or positioned); the menu closes itself through `on_dismiss`, which
/// runs after an item was chosen and on a press outside the menu.
#[derive(IntoElement)]
pub struct Menu {
    id: ElementId,
    entries: Vec<MenuEntry>,
    style: MenuStyle,
    on_dismiss: Option<Handler>,
    /// How deep a submenu this is (0 for the menu itself).
    depth: usize,
    /// Pad the ends as much as the sides ([`Menu::uniform_padding`]).
    uniform_padding: bool,
}

/// Which submenu is open.
#[derive(Default)]
struct MenuState {
    open: Option<usize>,
}

impl Menu {
    pub fn new(id: impl Into<ElementId>, entries: Vec<MenuEntry>, style: MenuStyle) -> Self {
        Self { id: id.into(), entries, style, on_dismiss: None, depth: 0, uniform_padding: false }
    }

    /// Leaves the same gap between the frame and the rows' highlights on every side, in its submenus too: 6px at the
    /// default spacing, where a context menu has 2 at the ends and a flyout's submenu 12 at the sides.
    pub fn uniform_padding(mut self) -> Self {
        self.uniform_padding = true;
        self
    }

    pub fn on_dismiss(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_dismiss = Some(Rc::new(f));
        self
    }
}

/// The panel's padding: a top-level flyout 0,2, a flyout's submenu `MenuFlyoutPresenterThemePadding`, a context menu
/// `ShareX.Density.Menu.Padding`. A uniform menu leaves the same gap between its frame and its rows' highlights on every
/// side, at every level: a context menu's side padding, or a flyout's 6px item margin (its top-level side gap).
fn panel_padding(style: MenuStyle, depth: usize, uniform: bool, d: &sharex_theme::Density) -> sharex_theme::Thickness {
    let (item_mx, item_my) = item_margins(style);
    match (style, uniform) {
        (MenuStyle::Flyout, true) => sharex_theme::Thickness::hv(0.0, item_mx - item_my),
        (MenuStyle::Flyout, false) if depth == 0 => sharex_theme::Thickness::hv(0.0, 2.0),
        (MenuStyle::Flyout, false) => d.menu_flyout_padding,
        (MenuStyle::Context, true) => sharex_theme::Thickness::all(d.menu_padding.left),
        (MenuStyle::Context, false) => d.menu_padding,
    }
}

/// A row's margins inside the panel: 6,2 in a flyout (`MenuFlyoutPresenter MenuItem`), none in a context menu.
fn item_margins(style: MenuStyle) -> (f32, f32) {
    match style {
        MenuStyle::Flyout => (6.0, 2.0),
        MenuStyle::Context => (0.0, 0.0),
    }
}

/// Whether any row of a panel has an icon, so the panel keeps its icon column.
fn has_icons(entries: &[MenuEntry]) -> bool {
    entries.iter().any(|e| match e {
        MenuEntry::Item { icon, .. } | MenuEntry::Submenu { icon, .. } => icon.is_some(),
        MenuEntry::Separator => false,
    })
}

impl RenderOnce for Menu {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = window.use_keyed_state(SharedString::from(format!("{:?}-state", self.id)), cx, |_, _| MenuState::default());
        let open_sub = state.read(cx).open;
        let theme = Theme::get(cx);
        let p = theme.palette.clone();
        // Flyout menus (`MenuFlyoutPresenter`): padding 0,2 (`FlyoutBorderThemePadding`, which the Menus spacing does
        // not move), items with 6,2 margins (`MenuFlyoutPresenter MenuItem`) and separators 6,4. Their submenus
        // (`MenuItem`'s popup) are padded with `MenuFlyoutPresenterThemePadding` (6,2) instead; their items are still
        // the flyout's logical descendants, so they keep the 6,2 margins. Context menus (`ContextMenu`): padding
        // `ShareX.Density.Menu.Padding` (6,2), items and separators without margins. The two density paddings follow
        // the Menus spacing slider. The frame (radius, border, shadow) is the main window menus' ([`crate::flyout::chrome`]):
        // Fluent's presenter frame for a flyout and every submenu, ShareX's `ContextMenu` style for a context menu.
        let d = theme.density.clone();
        let chrome = crate::flyout::chrome(self.style == MenuStyle::Flyout, self.depth, &p);
        let (item_mx, item_my) = item_margins(self.style);
        let (sep_mx, sep_my) = match self.style {
            MenuStyle::Flyout => (6.0, 4.0),
            MenuStyle::Context => (0.0, 0.0),
        };
        let padding = panel_padding(self.style, self.depth, self.uniform_padding, &d);
        // Where a submenu starts, from its row's right edge: 4px back over a context menu's row; a flyout's
        // submenu starts 2px past the panel's edge (measured), which is the padding past the row.
        let submenu_right = match self.style {
            MenuStyle::Flyout => -(padding.right + 2.0),
            MenuStyle::Context => SUBMENU_OVERLAP,
        };
        let icon_gap = d.menu_icon_margin.right;
        // Headers are 14px (`AccessText`, which the TextBlock styles do not reach). The input gesture is a TextBlock: 13px,
        // semibold in context menus and normal in flyouts that open from a button (`Button TextBlock`). A disabled item
        // dims its header and gesture but not its icon.
        let gesture_weight = if self.style == MenuStyle::Context { gpui::FontWeight::SEMIBOLD } else { gpui::FontWeight::NORMAL };
        let disabled_fg = crate::controls::disabled_foreground(&p);
        // Fluent's input gesture foreground (`SystemControlForegroundBaseMediumBrush`, base at 60%).
        let gesture_fg = if p.is_dark() { Rgba8::argb(0x99FFFFFF) } else { Rgba8::argb(0x99000000) };
        // Hovering a row opens its submenu, or closes the open one.
        let hover_row = |i: Option<usize>| {
            let state = state.clone();
            move |hovered: &bool, _: &mut Window, cx: &mut App| {
                if *hovered {
                    state.update(cx, |s, cx| {
                        if s.open != i {
                            s.open = i;
                            cx.notify();
                        }
                    });
                }
            }
        };

        let mut panel = crate::a11y::menu(div().id(self.id.clone()))
            .occlude()
            // Presses on the menu stay on the menu.
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(gpui::MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .font_family(theme.font_family)
            .text_size(px(14.0))
            .line_height(px(18.0))
            .bg(hsla(p.background_menu))
            .border_1()
            .border_color(hsla(chrome.border))
            .rounded(px(chrome.radius))
            .map(|m| crate::flyout::thickness_padding(m, padding))
            .flex()
            .flex_col()
            .min_w(px(160.0))
            .when(chrome.shadow, |m| m.shadow_md());

        // The icon column: a 13px icon (the `IconPresenter` takes the item's font size) in a 16px column, then
        // `MenuIconPresenterMargin` (12px). A panel without any icon (Open recent's files) has no column, so its
        // labels are as far from the row's left edge as they are from its right.
        let with_icons = has_icons(&self.entries);
        let icon_column = |key: Option<&'static str>, color: Rgba8, hover: Option<(SharedString, Rgba8)>, open: bool| {
            div().w(px(16.0)).mr(px(icon_gap)).flex().items_center().justify_center().when(!with_icons, |d| d.hidden()).children(key.map(|k| {
                div().relative().child(icon(k, 13.0, color)).children(hover.map(|(group, c)| {
                    div().absolute().inset_0().invisible().group_hover(group, |s| s.visible()).when(open, |d| d.visible()).child(icon(k, 13.0, c))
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
                    crate::a11y::MenuItemA11y::new(label.clone(), None, None, gesture.clone(), false)
                        .apply(div().id(i))
                        .group(group.clone())
                        .mx(px(item_mx))
                        .my(px(item_my))
                        .px(px(12.0))
                        .py(px(8.0))
                        .rounded(px(4.0))
                        .flex()
                        .items_center()
                        .text_color(hsla(p.text))
                        .on_hover(hover_row(None))
                        .when(enabled, |d| {
                            d.hover(move |s| s.bg(hover_bg).text_color(fg_hover)).on_click(move |_, w, cx| {
                                if let Some(dm) = &dismiss {
                                    dm(w, cx);
                                }
                                action(w, cx);
                            })
                        })
                        .child(icon_column(icon_key, p.text, hover_icon, false))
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
                    let is_open = open_sub == Some(i);
                    let row = crate::a11y::MenuItemA11y::new(label.clone(), None, Some(is_open), None, false)
                        .apply(div().id(i))
                        .group(group.clone())
                        .mx(px(item_mx))
                        .my(px(item_my))
                        .px(px(12.0))
                        .py(px(8.0))
                        .rounded(px(4.0))
                        .flex()
                        .items_center()
                        .text_color(hsla(text))
                        .when(is_open, |d| d.bg(accent_gradient(&p)).text_color(fg_hover))
                        .hover(move |s| s.bg(hover_bg).text_color(fg_hover))
                        .on_hover(hover_row(Some(i)))
                        .child(icon_column(icon_key, text, Some((group.clone(), p.accent_foreground)), is_open))
                        .child(div().flex_1().child(label))
                        .child(div().ml(px(24.0)).child(icon(sharex_icons::app::CHEVRON_RIGHT, 12.0, if is_open { p.accent_foreground } else { text })));
                    let mut wrapper = div().relative().child(row);
                    if is_open {
                        // The submenu is a layer of its own: its top-left at the row's top-right, reaching back over the
                        // row, and up by the panel's padding so its first row lines up with this one.
                        let nested = Menu {
                            id: ElementId::Name(SharedString::from(format!("{:?}-sub-{i}", self.id))),
                            entries,
                            style: self.style,
                            on_dismiss: self.on_dismiss.clone(),
                            depth: self.depth + 1,
                            uniform_padding: self.uniform_padding,
                        };
                        wrapper = wrapper.child(
                            div().absolute().top(px(-(item_my + padding.top + 1.0))).right(px(submenu_right)).child(
                                gpui::deferred(gpui::anchored().snap_to_window_with_margin(px(4.0)).child(nested)).with_priority(PANEL_PRIORITY + 1 + self.depth),
                            ),
                        );
                    }
                    wrapper.into_any_element()
                }
            };
            panel = panel.child(child);
        }

        // The menu itself; the top level also brings the outside-press layer under it.
        let mut root = div().child(gpui::deferred(panel).with_priority(PANEL_PRIORITY + self.depth));
        if self.depth == 0 {
            if let Some(dismiss) = self.on_dismiss.clone() {
                let size = window.viewport_size();
                let right = dismiss.clone();
                root = root.child(
                    gpui::deferred(
                        gpui::anchored().position(gpui::point(px(0.0), px(0.0))).child(
                            div()
                                .id(SharedString::from(format!("{:?}-dismiss", self.id)))
                                .w(size.width)
                                .h(size.height)
                                .occlude()
                                .on_mouse_down(gpui::MouseButton::Left, move |_, w, cx| {
                                    cx.stop_propagation();
                                    dismiss(w, cx)
                                })
                                .on_mouse_down(gpui::MouseButton::Right, move |_, w, cx| {
                                    cx.stop_propagation();
                                    right(w, cx)
                                }),
                        ),
                    )
                    .with_priority(DISMISS_PRIORITY),
                );
            }
        }
        root
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sharex_theme::{Density, Thickness};

    #[test]
    fn a_panel_without_icons_has_no_icon_column() {
        let item = |icon| MenuEntry::item(icon, "x", None::<&str>, |_, _| {});
        assert!(!has_icons(&[item(None), MenuEntry::Separator, item(None)]));
        assert!(has_icons(&[item(None), item(Some("icon"))]));
    }

    #[test]
    fn a_uniform_menu_pads_its_ends_as_its_sides() {
        let d = Density::default();
        assert_eq!(panel_padding(MenuStyle::Context, 0, false, &d), Thickness::hv(6.0, 2.0));
        assert_eq!(panel_padding(MenuStyle::Context, 0, true, &d), Thickness::all(6.0));
        assert_eq!(panel_padding(MenuStyle::Flyout, 0, false, &d), Thickness::hv(0.0, 2.0));
    }

    #[test]
    fn a_uniform_flyout_leaves_the_same_gap_around_its_rows_at_every_level() {
        let d = Density::default();
        let (mx, my) = item_margins(MenuStyle::Flyout);
        for depth in [0, 1, 2] {
            let p = panel_padding(MenuStyle::Flyout, depth, true, &d);
            assert_eq!((p.left + mx, p.right + mx, p.top + my, p.bottom + my), (6.0, 6.0, 6.0, 6.0));
        }
    }
}
