//! The Tools grid (`MainWindow.BuildGridMenuContent`): the tools in categories, each a centered accent header over
//! a three-column grid of buttons, with separators between the categories and an Edit button at the top right that
//! switches to choosing which tools are shown. It opens from Tools in the main window navigation (a
//! `Flyout.tool-grid-flyout`) and as the Tools submenu of the tray menu.
//!
//! Sizes are `ShareX.Density.ToolGrid.*` (normal density) and the `tool-grid-*` styles in `ControlStyles.axaml`:
//! padding 10, 34px buttons with padding 8,4 and 8px between icon, label and badge, 16px headers with margins
//! 7,1,7,3 (first) and 7,3,7,3, separators with margins 7,9,7,7. All columns are as wide as the widest button.

use crate::form::switch_pill;
use crate::{hsla, icon, Theme};
use gpui::{
    div, prelude::FluentBuilder, px, App, Context, FontWeight, InteractiveElement, IntoElement, ParentElement, Pixels, Render,
    SharedString, StatefulInteractiveElement, Styled, Window,
};
use std::rc::Rc;

const PADDING: f32 = 10.0;
const BUTTON_HEIGHT: f32 = 34.0;
const BUTTON_PADDING_X: f32 = 8.0;
const ITEM_SPACING: f32 = 8.0;
const HEADER_SIZE: f32 = 16.0;
const COLUMNS: usize = 3;

/// A tool of the grid.
#[derive(Clone)]
pub struct ToolEntry {
    /// The setting name of the tool in `HiddenTools`.
    pub id: &'static str,
    pub label: SharedString,
    pub icon: &'static str,
    pub badge: Option<SharedString>,
    /// Not in `HiddenTools`.
    pub visible: bool,
    pub enabled: bool,
    pub action: Rc<dyn Fn(&mut App)>,
}

/// A category of tools (`MainMenuCategory`): its entries are sorted by label, as there.
#[derive(Clone)]
pub struct ToolCategory {
    pub header: SharedString,
    pub entries: Vec<ToolEntry>,
}

impl ToolCategory {
    pub fn new(header: impl Into<SharedString>, mut entries: Vec<ToolEntry>) -> Self {
        entries.sort_by_key(|e| e.label.to_lowercase());
        Self { header: header.into(), entries }
    }
}

/// Where the grid gets its tools, and how it shows or hides one (`SetToolVisibility`).
#[derive(Clone)]
pub struct ToolGridSource {
    pub categories: Rc<dyn Fn(&App) -> Vec<ToolCategory>>,
    pub set_visible: Rc<dyn Fn(&'static str, bool, &mut App)>,
}

pub struct ToolGrid {
    source: ToolGridSource,
    editing: bool,
    radius: f32,
    on_close: Rc<dyn Fn(&mut Window, &mut App)>,
    scroll: gpui::ScrollHandle,
    /// The column width measured with shaped text (kerning included) in the last frame.
    column: std::cell::Cell<Option<f32>>,
}

impl ToolGrid {
    /// `radius` is the corner radius of the frame: 8 for the navigation flyout, 6 as a menu's submenu.
    pub fn new(source: ToolGridSource, radius: f32, on_close: Rc<dyn Fn(&mut Window, &mut App)>) -> Self {
        Self { source, editing: false, radius, on_close, scroll: gpui::ScrollHandle::new(), column: Default::default() }
    }

    /// The categories with the tools shown: all of them while editing, otherwise the visible ones.
    fn shown(&self, cx: &App) -> Vec<ToolCategory> {
        let editing = self.editing;
        (self.source.categories)(cx)
            .into_iter()
            .map(|c| ToolCategory { entries: c.entries.into_iter().filter(|e| editing || e.visible).collect(), ..c })
            .filter(|c| !c.entries.is_empty())
            .collect()
    }

    /// The grid's size with its frame.
    pub fn size(&self, cx: &App) -> gpui::Size<Pixels> {
        let categories = self.shown(cx);
        let column = self.column.get().unwrap_or_else(|| column_width(&categories, self.editing, |s, size, weight| char_width(s, size, weight, cx), cx));
        let header = header_height(cx);
        let mut height = 0.0;
        for (index, category) in categories.iter().enumerate() {
            if index > 0 {
                height += 9.0 + 1.0 + 7.0;
            }
            height += if index == 0 { 1.0 } else { 3.0 } + header + 3.0;
            height += category.entries.len().div_ceil(COLUMNS) as f32 * BUTTON_HEIGHT;
        }
        let frame = 2.0 + PADDING * 2.0;
        gpui::size(px(column * COLUMNS as f32 + frame), px(height + frame))
    }
}

fn header_height(cx: &App) -> f32 {
    (HEADER_SIZE * Theme::get(cx).line_height).ceil()
}

/// A text's width from its characters' advances (without kerning), before the grid is laid out.
fn char_width(s: &str, size: f32, weight: FontWeight, cx: &App) -> f32 {
    let text = cx.text_system();
    let font = gpui::Font { weight, ..gpui::font(Theme::get(cx).font_family) };
    let id = text.resolve_font(&font);
    s.chars().map(|c| text.advance(id, px(size), c).map(|a| f32::from(a.width)).unwrap_or(0.0)).sum::<f32>().ceil()
}

/// A text's shaped width (with kerning), rounded to whole pixels like Avalonia's layout rounding.
fn shaped_width(s: &str, size: f32, weight: FontWeight, window: &Window, cx: &App) -> f32 {
    let font = gpui::Font { weight, ..gpui::font(Theme::get(cx).font_family) };
    let run = gpui::TextRun { len: s.len(), font, color: gpui::black(), background_color: None, underline: None, strikethrough: None };
    f32::from(window.text_system().layout_line(s, px(size), &[run], None).width).round()
}

/// The width of a column: the widest button (`UniformGrid` makes every cell as wide as its widest child).
fn column_width(categories: &[ToolCategory], editing: bool, width_of: impl Fn(&str, f32, FontWeight) -> f32, _cx: &App) -> f32 {
    categories
        .iter()
        .flat_map(|c| c.entries.iter())
        .map(|e| {
            let badge = e.badge.as_ref().map(|b| ITEM_SPACING + 12.0 + width_of(b, 10.0, FontWeight::SEMIBOLD)).unwrap_or(0.0);
            let switch = if editing { 40.0 + 2.0 } else { 0.0 };
            BUTTON_PADDING_X * 2.0 + switch + 16.0 + ITEM_SPACING + width_of(&e.label, 13.0, FontWeight::NORMAL) + badge
        })
        .fold(0.0f32, f32::max)
}

impl Render for ToolGrid {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::get(cx).clone();
        let p = theme.palette.clone();
        let categories = self.shown(cx);
        let column = column_width(&categories, self.editing, |s, size, weight| shaped_width(s, size, weight, window, cx), cx);
        self.column.set(Some(column));
        let header_h = header_height(cx);
        let editing = self.editing;
        let hover = hsla(p.control_background_hover);

        let mut content = div().flex().flex_col();
        for (index, category) in categories.into_iter().enumerate() {
            if index > 0 {
                content = content.child(div().mx(px(7.0)).mt(px(9.0)).mb(px(7.0)).h(px(1.0)).bg(hsla(p.separator)));
            }
            content = content.child(
                div()
                    .mx(px(7.0))
                    .mt(px(if index == 0 { 1.0 } else { 3.0 }))
                    .mb(px(3.0))
                    .h(px(header_h))
                    .text_size(px(HEADER_SIZE))
                    .font_weight(FontWeight::NORMAL)
                    .text_color(hsla(p.accent_text))
                    .text_center()
                    .child(category.header.clone()),
            );
            let mut grid = div().flex().flex_wrap().w(px(column * COLUMNS as f32));
            for (n, entry) in category.entries.into_iter().enumerate() {
                let fg = p.text;
                let mut cell = div()
                    .id(SharedString::from(format!("tool-{index}-{n}")))
                    .w(px(column))
                    .h(px(BUTTON_HEIGHT))
                    .px(px(BUTTON_PADDING_X))
                    .rounded(px(5.0))
                    .flex()
                    .items_center()
                    .when(entry.enabled || editing, |d| d.hover(move |s| s.bg(hover)))
                    .when(!entry.enabled && !editing, |d| d.opacity(0.35));
                if editing {
                    cell = cell.child(div().mr(px(2.0)).child(switch_pill(entry.visible, &p)));
                }
                cell = cell
                    .child(div().flex_none().mr(px(ITEM_SPACING)).child(icon(entry.icon, 16.0, p.accent_icon)))
                    .child(div().min_w_0().flex_shrink(1.0).whitespace_nowrap().overflow_hidden().text_ellipsis().text_color(hsla(fg)).child(entry.label.clone()))
                    .children(entry.badge.clone().map(|b| {
                        div()
                            .flex_none()
                            .ml(px(ITEM_SPACING))
                            .px(px(6.0))
                            .py(px(1.0))
                            .rounded_full()
                            .bg(crate::accent_gradient(&p))
                            .text_size(px(10.0))
                            // Avalonia rounds the line up to whole pixels: 14px for 10px Segoe UI.
                            .line_height(px((10.0 * theme.line_height).ceil()))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(hsla(p.accent_foreground))
                            .child(b)
                    }));
                if editing {
                    let set_visible = self.source.set_visible.clone();
                    let (id, visible) = (entry.id, entry.visible);
                    cell = cell.on_click(cx.listener(move |_, _, _, cx| {
                        set_visible(id, !visible, cx);
                        cx.notify();
                    }));
                } else if entry.enabled {
                    let action = entry.action.clone();
                    let on_close = self.on_close.clone();
                    cell = cell.on_click(move |_, window, cx| {
                        on_close(window, cx);
                        action(cx);
                    });
                }
                grid = grid.child(cell);
            }
            content = content.child(grid);
        }

        // `Button.tool-grid-edit-button`: 22px tall at the top right (margin 2,0), a 14px accent icon and the text.
        let edit = div()
            .id("tool-grid-edit")
            .absolute()
            .top_0()
            .right(px(2.0))
            .h(px(22.0))
            .px(px(5.0))
            .rounded(px(5.0))
            .flex()
            .items_center()
            .gap(px(6.0))
            .hover(move |s| s.bg(hover))
            .child(icon(if editing { sharex_icons::app::CHECK } else { sharex_icons::app::EDIT }, 14.0, p.accent_icon))
            .child(div().text_color(hsla(p.text)).child(if editing {
                sharex_l10n::tr(sharex_l10n::main::MainMenuBuilder_FinishEditingTools)
            } else {
                sharex_l10n::tr(sharex_l10n::main::MainMenuBuilder_EditTools)
            }))
            .on_click(cx.listener(|this, _, _, cx| {
                this.editing = !this.editing;
                cx.notify();
            }));

        div()
            .id("tool-grid")
            .occlude()
            .font_family(theme.font_family)
            .text_size(px(13.0))
            .line_height(gpui::relative(theme.line_height))
            // The labels inside the grid's buttons are drawn Regular (measured on the reference).
            .font_weight(FontWeight::NORMAL)
            .bg(hsla(p.background_menu))
            .border_1()
            .border_color(hsla(p.border))
            .rounded(px(self.radius))
            .p(px(PADDING))
            .shadow(vec![gpui::BoxShadow {
                color: hsla(sharex_theme::Rgba8::argb(0x40000000)),
                offset: gpui::point(px(0.0), px(8.0)),
                blur_radius: px(16.0),
                spread_radius: px(0.0),
                inset: false,
            }])
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            // Taller than the window, it scrolls (keeping 4px from the window's edges).
            .max_h(window.viewport_size().height - px(8.0))
            .flex()
            .flex_col()
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(div().id("tool-grid-scroll").flex_1().min_h_0().overflow_y_scroll().track_scroll(&self.scroll).child(div().relative().child(content).child(edit)))
                    .child(gpui::component::scroll::Scrollbar::vertical(&self.scroll)),
            )
    }
}

/// The tools as a plain menu, one section per category (for native menus that cannot show the grid).
pub fn as_menu(source: &ToolGridSource, cx: &App) -> Vec<crate::flyout::FlyoutEntry> {
    let mut items = Vec::new();
    for category in (source.categories)(cx) {
        let entries: Vec<ToolEntry> = category.entries.into_iter().filter(|e| e.visible).collect();
        if entries.is_empty() {
            continue;
        }
        if !items.is_empty() {
            items.push(crate::flyout::FlyoutEntry::Separator);
        }
        for e in entries {
            let action = e.action.clone();
            let mut item = crate::flyout::FlyoutEntry::item(e.label, e.icon, move |cx| action(cx)).enabled(e.enabled);
            if let Some(b) = e.badge {
                item = item.badge(b);
            }
            items.push(item);
        }
    }
    items
}