//! `ToolbarControl`: the vertical toolbar with the tool groups (a flyout of the group's tools on a right press or a
//! held press), one or two columns, and the foreground and background colours with their switch and default buttons.

use sharex_ui::tooltip::TooltipExt as _;
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    AnyElement, AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement, MouseButton, ParentElement, Render, StatefulInteractiveElement,
    Styled, Window, anchored, canvas, deferred, div, fill, point, prelude::FluentBuilder, px, size, Bounds,
};
use sharex_icons::pixel_editor as icons;
use sharex_l10n::{pixel_editor as s, tr};
use sharex_photo_editor_ui::chrome;
use sharex_pixel_editor::tools::ToolId;
use sharex_theme::Rgba8;
use sharex_theme::photo_editor::colors as c;
use sharex_ui::scroll_bar::ScrollBarExt as _;
use sharex_ui::{hsla, icon};

use crate::options_bar::tool_icon;
use crate::window::{PixelEditorWindow, toolbar_width};

/// A tool button's cell (`ItemWidth`, `ItemHeight`) and the button in it.
const CELL: (f32, f32) = (34.0, 31.0);
const BUTTON: (f32, f32) = (32.0, 29.0);
/// The gap between sections in one column, and before the colours.
const SECTION_GAP: f32 = 9.0;
/// The colour widget (`ColorWidgetWidth`, 45 high, 4 above and below).
const COLOR_WIDGET: (f32, f32) = (46.0, 45.0);
/// The small corner triangle of a group with a flyout (`Color.FromRgb(0xB8, 0xB8, 0xB8)`).
const GROUP_MARK: Rgba8 = Rgba8::rgb(0xB8B8B8);
/// The swatches' outline (`SwatchOutline`), the default colours icon's outline.
const SWATCH_OUTLINE: Rgba8 = Rgba8::rgb(0x181818);
const DEFAULT_ICON_OUTLINE: Rgba8 = Rgba8::rgb(0xB6B6B6);

/// The toolbar's state: whether it went to two columns because one didn't fit, its height, the open flyout and the
/// held-press timer.
#[derive(Default)]
pub(crate) struct ToolbarState {
    auto_two: bool,
    height: Rc<Cell<f32>>,
    flyout: Option<(usize, Entity<sharex_ui::flyout::FlyoutMenu>)>,
    hold: Option<gpui::Task<()>>,
}

/// A tool's tooltip (`UpdateTip`): its name and shortcut in semibold, then its hint, at most 300 wide.
struct ToolTip {
    title: String,
    hint: String,
}

impl Render for ToolTip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let style = chrome::tooltip_style();
        div()
            .max_w(px(300.0))
            .px(px(style.padding[0]))
            .py(px(style.padding[1]))
            .rounded(px(style.radius))
            .border_1()
            .border_color(hsla(style.border))
            .bg(hsla(style.background))
            .flex()
            .flex_col()
            .gap(px(2.0))
            .child(div().font_weight(FontWeight::SEMIBOLD).text_color(hsla(Rgba8::rgb(0x000000))).child(self.title.clone()))
            .when(!self.hint.is_empty(), |d| d.child(div().text_color(hsla(Rgba8::rgb(0x404040))).child(self.hint.clone())))
    }
}

/// The single column's height (`FitColumns`): the toggle, the buttons, the gaps between sections and before the
/// colours, the colours and the bottom margin.
pub(crate) fn single_column_height(groups: usize, sections: usize) -> f32 {
    36.0 + groups as f32 * CELL.1 + sections.saturating_sub(1) as f32 * SECTION_GAP + SECTION_GAP + COLOR_WIDGET.1 + 8.0 + 6.0
}

impl PixelEditorWindow {
    /// Two columns when chosen, or when one doesn't fit (`TwoColumns`).
    pub(crate) fn toolbar_two_columns(&self) -> bool {
        self.editor.settings.toolbar_two_columns || self.toolbar.auto_two
    }

    /// `FitColumns`: goes to two columns when one doesn't fit the toolbar's height, and back when it does.
    fn fit_columns(&mut self) {
        let height = self.toolbar.height.get();
        if self.editor.settings.toolbar_two_columns || height <= 0.0 {
            return;
        }
        let groups = self.tools.groups();
        let mut sections: Vec<i32> = groups.iter().map(|g| g.section).collect();
        sections.dedup();
        self.toolbar.auto_two = single_column_height(groups.len(), sections.len()) > height;
    }

    /// `ToggleColumns`.
    pub(crate) fn toggle_columns(&mut self, cx: &mut Context<Self>) {
        self.editor.settings.toolbar_two_columns = !self.toolbar_two_columns();
        self.toolbar.auto_two = false;
        cx.notify();
    }

    /// The toolbar, the width [`toolbar_width`] gives, on the chrome colour.
    pub(crate) fn toolbar(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let bar_scroll = sharex_ui::focus::keyed_scroll("px-toolbar", window, cx);
        self.fit_columns();
        let two = self.toolbar_two_columns();
        let tip = tr(if two { s::Toolbar_Collapse } else { s::Toolbar_Expand }).to_owned();
        let toggle = div().px(px(2.0)).py(px(1.0)).mb(px(4.0)).child(
            sharex_ui::a11y::button(div().id("px-toolbar-columns"), tip.clone())
                .w_full()
                .px(px(6.0))
                .py(px(2.0))
                .rounded(px(3.0))
                .hover(|s| s.bg(hsla(c::HOVER)))
                .active(|s| s.bg(hsla(c::PRESSED)))
                .tip_styled(tip, chrome::tooltip_style())
                .on_click(cx.listener(|v, _, _, cx| v.toggle_columns(cx)))
                .child(icon(if two { icons::TOOLBAR_COLLAPSE } else { icons::TOOLBAR_EXPAND }, 12.0, c::TEXT)),
        );
        // Two columns flow on without gaps; one column keeps a gap between sections.
        let mut sections: Vec<Vec<AnyElement>> = Vec::new();
        let mut last: Option<i32> = None;
        let groups: Vec<(i32, Vec<ToolId>, ToolId)> = self.tools.groups().iter().map(|g| (g.section, g.tools.clone(), g.current)).collect();
        for (i, (section, tools, current)) in groups.into_iter().enumerate() {
            let section = if two { 0 } else { section };
            if last != Some(section) {
                sections.push(Vec::new());
                last = Some(section);
            }
            let button = self.tool_button(i, &tools, current, cx);
            if let Some(current) = sections.last_mut() {
                current.push(button);
            }
        }
        let columns = if two { 2.0 } else { 1.0 };
        let body = div().flex().flex_col().items_center().children(sections.into_iter().enumerate().map(move |(i, buttons)| {
            div().when(i > 0, |d| d.mt(px(SECTION_GAP))).w(px(CELL.0 * columns)).flex().flex_wrap().children(buttons)
        }));
        let height = self.toolbar.height.clone();
        let measure = canvas(
            move |bounds, window, _| {
                // `SizeChanged`: the fit is made again on the next frame for the new height.
                let new = f32::from(bounds.size.height);
                if height.replace(new) != new {
                    window.on_next_frame(|window, _| window.refresh());
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full();
        div()
            .id("px-toolbar")
            .relative()
            .flex_none()
            .w(px(toolbar_width(two)))
            .h_full()
            .bg(hsla(c::CHROME))
            .overflow_y_scroll()
            .track_scroll(&bar_scroll)
            .child(measure)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .pb(px(6.0))
                    .child(toggle)
                    .child(body)
                    .child(div().h(px(SECTION_GAP)))
                    .child(self.color_widget(cx)),
            )
            // `VerticalScrollBarVisibility="Hidden"`: no bar, the wheel 50px a notch.
            .wheel_step(&bar_scroll)
    }

    /// `CreateToolButton`: the group's current tool (20px icon) in a 32 by 29 `Button.tool`, the corner mark when the
    /// group has more tools, checked while one of them is active. A click selects it; a right press, or a press held
    /// 450 ms, opens the group's flyout.
    fn tool_button(&mut self, index: usize, tools: &[ToolId], current: ToolId, cx: &mut Context<Self>) -> AnyElement {
        let checked = tools.contains(&self.tools.active_id());
        let several = tools.len() > 1;
        let title = format!("{} ({})", tr(current.title()), current.shortcut());
        let hint = tr(current.hint()).to_owned();
        let open = self.toolbar.flyout.as_ref().filter(|(i, _)| *i == index).map(|(_, m)| m.clone());
        let mark = several.then(|| {
            // "M3 0 H4 V4 H0 V3 H1 V2 H2 V1 H3 Z", 3 in from the bottom right.
            canvas(
                |_, _, _| (),
                |bounds, _, window, _| {
                    let o = bounds.origin;
                    for (row, from) in [(0.0, 3.0), (1.0, 2.0), (2.0, 1.0), (3.0, 0.0)] {
                        let b = Bounds::new(point(o.x + px(from), o.y + px(row)), size(px(4.0 - from), px(1.0)));
                        window.paint_quad(fill(b, hsla(GROUP_MARK)));
                    }
                },
            )
            .absolute()
            .right(px(3.0))
            .bottom(px(3.0))
            .size(px(4.0))
        });
        let button = sharex_ui::a11y::button(div().id(("px-tool", index)), tr(current.title()))
            .relative()
            .w(px(BUTTON.0))
            .h(px(BUTTON.1))
            .rounded(px(3.0))
            .flex()
            .items_center()
            .justify_center()
            .when(checked, |d| d.bg(hsla(c::SELECTED)))
            .when(!checked, |d| d.hover(|s| s.bg(hsla(c::HOVER))))
            .tooltip(move |_, cx| cx.new(|_| ToolTip { title: title.clone(), hint: hint.clone() }).into())
            .on_click(cx.listener(move |v, _, _, cx| {
                v.toolbar.hold = None;
                if v.toolbar.flyout.is_none() {
                    v.tools.select(&mut v.editor, current);
                    v.after_tool(cx);
                }
            }))
            .on_mouse_down(MouseButton::Right, cx.listener(move |v, _, _, cx| {
                v.open_tool_flyout(index, cx);
                cx.stop_propagation();
            }))
            .on_mouse_down(MouseButton::Left, cx.listener(move |v, _, _, cx| {
                // `holdTimer`: held 450 ms, the flyout opens.
                v.toolbar.hold = Some(cx.spawn(async move |w, cx| {
                    cx.background_executor().timer(Duration::from_millis(450)).await;
                    let _ = w.update(cx, |v, cx| v.open_tool_flyout(index, cx));
                }));
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|v, _, _, _| v.toolbar.hold = None))
            // The button has the pointer from the press on (C# captures it), so a release anywhere stops the hold.
            .on_mouse_up_out(MouseButton::Left, cx.listener(|v, _, _, _| v.toolbar.hold = None))
            .child(icon(tool_icon(current), 20.0, c::TEXT))
            .children(mark);
        div()
            .relative()
            .w(px(CELL.0))
            .h(px(CELL.1))
            .flex()
            .items_center()
            .justify_center()
            .child(button)
            .when_some(open, |d, menu| {
                // `PlacementMode.RightEdgeAlignedTop`.
                d.child(div().absolute().top_0().left(px(CELL.0)).child(deferred(anchored().snap_to_window_with_margin(px(4.0)).child(menu)).with_priority(4)))
            })
            .into_any_element()
    }

    /// `ShowFlyout`: the group's tools with their icons and shortcuts, the current one marked.
    fn open_tool_flyout(&mut self, index: usize, cx: &mut Context<Self>) {
        self.toolbar.hold = None;
        let Some((tools, current)) = self.tools.groups().get(index).map(|g| (g.tools.clone(), g.current)) else { return };
        if tools.len() < 2 {
            return;
        }
        let weak = cx.entity().downgrade();
        let close = weak.clone();
        let look = tool_flyout_look(cx);
        let menu = cx.new(move |_| {
            sharex_ui::flyout::FlyoutMenu::new(
                "px-tool-flyout",
                move |_| {
                    tools
                        .iter()
                        .map(|&tool| {
                            let weak = weak.clone();
                            sharex_ui::flyout::FlyoutEntry::item(tr(tool.title()), tool_icon(tool), move |cx| {
                                // The menu's window is being updated while the item runs.
                                let weak = weak.clone();
                                cx.defer(move |cx| {
                                    let _ = weak.update(cx, |v, cx| {
                                        v.toolbar.flyout = None;
                                        v.tools.select(&mut v.editor, tool);
                                        v.after_tool(cx);
                                    });
                                });
                            })
                            .gesture(tool.shortcut().to_string())
                            .toggle(sharex_ui::flyout::Toggle::Radio(tool == current))
                        })
                        .collect()
                },
                move |_, cx| {
                    let _ = close.update(cx, |v, cx| {
                        v.toolbar.flyout = None;
                        cx.notify();
                    });
                },
            )
            .look(look)
            .priority(4)
            // `ShowAt` focuses the flyout's first item, which shows highlighted (measured on the C# flyout).
            .focused(0)
        });
        self.toolbar.flyout = Some((index, menu));
        cx.notify();
    }

    /// Whether the toolbar's flyout is open, for the window's dismiss layer.
    pub(crate) fn toolbar_flyout_open(&self) -> bool {
        self.toolbar.flyout.is_some()
    }

    pub(crate) fn close_toolbar_flyout(&mut self) {
        self.toolbar.flyout = None;
    }

    /// `BuildColorWidget`: the background swatch at (17, 17) under the foreground one at (2, 1), the switch arrow at the
    /// top right and the default colours at the bottom left, in a 46 by 45 box.
    fn color_widget(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (fg, bg) = (self.editor.foreground(), self.editor.background());
        div()
            .relative()
            .self_center()
            .my(px(4.0))
            .w(px(COLOR_WIDGET.0))
            .h(px(COLOR_WIDGET.1))
            // A press on a swatch (any button) opens the picker for its colour.
            .child(swatch("px-bg-swatch", bg, tr(s::Toolbar_BackgroundColor).to_owned()).absolute().left(px(17.0)).top(px(17.0)).on_any_mouse_down(cx.listener(move |v, _, window, cx| {
                cx.stop_propagation();
                v.pick_color(bg, tr(s::Toolbar_BackgroundColor), |v, c, _, _| v.editor.set_background(c), window, cx);
            })))
            .child(swatch("px-fg-swatch", fg, tr(s::Toolbar_ForegroundColor).to_owned()).absolute().left(px(2.0)).top(px(1.0)).on_any_mouse_down(cx.listener(move |v, _, window, cx| {
                cx.stop_propagation();
                v.pick_color(fg, tr(s::Toolbar_ForegroundColor), |v, c, _, _| v.editor.set_foreground(c), window, cx);
            })))
            .child(
                widget_button("px-swap-colors", tr(s::Toolbar_SwitchColors).to_owned(), (11.0, 11.0), swap_icon())
                    .absolute()
                    .left(px(35.0))
                    .top_0()
                    .on_click(cx.listener(|v, _, window, cx| v.execute("color.swap", window, cx))),
            )
            .child(
                widget_button("px-default-colors", tr(s::Toolbar_DefaultColors).to_owned(), (12.0, 12.0), default_colors_icon())
                    .absolute()
                    .left_0()
                    .top(px(33.0))
                    .on_click(cx.listener(|v, _, window, cx| v.execute("color.default", window, cx))),
            )
    }
}

/// The tool flyout's look (`ShowFlyout`: a `MenuFlyout` whose items are a grid of a 10 wide column for the current
/// tool's 5px dot, a 22 wide one for its 16px icon, the name 6 after it and the shortcut 16 after that, at least 200
/// across, in 28 high rows with the presenter's 6,2 margins). Measured on the C# flyout: 258 wide.
fn tool_flyout_look(cx: &gpui::App) -> std::rc::Rc<sharex_ui::flyout::MenuLook> {
    let mut look = (*chrome::menu_look(cx)).clone();
    look.item_height = 28.0;
    look.item_margin = (6.0, 2.0);
    look.check_column = 10.0;
    look.check_gap = 0.0;
    look.radio_dot = 5.0;
    look.icon_column = 22.0;
    look.icon_size = 16.0;
    look.icon_gap = 6.0;
    look.gesture_margin = 16.0;
    look.min_width = 258.0;
    look.trailing_space = 24.0;
    // A `MenuFlyout`'s presenter has no padding of its own: the rows start after the 4px scroller margin.
    look.padding_y = 0.0;
    std::rc::Rc::new(look)
}

/// `CreateSwatch`: the colour (22 square) over a 4px checker, in a white 1px border inside a dark 1px outline.
fn swatch(id: &'static str, color: u32, tip: String) -> gpui::Stateful<gpui::Div> {
    let checker = canvas(
        |_, _, _| (),
        |bounds, _, window, _| {
            // The checker is the white-bordered box's background in C#, so its tiles start under the 1px border.
            let o = bounds.origin - point(px(1.0), px(1.0));
            for y in 0..7 {
                for x in 0..7 {
                    let c = if (x + y) % 2 == 0 { Rgba8::rgb(0xFFFFFF) } else { Rgba8::rgb(0xC8C8C8) };
                    let b = Bounds::new(point(o.x + px(x as f32 * 4.0), o.y + px(y as f32 * 4.0)), size(px(4.0), px(4.0)));
                    window.paint_quad(fill(b.intersect(&bounds), hsla(c)));
                }
            }
        },
    )
    .absolute()
    .inset_0();
    let rgba = Rgba8::argb(color);
    sharex_ui::a11y::button(div().id(id), tip.clone())
        .border_1()
        .border_color(hsla(SWATCH_OUTLINE))
        .cursor_pointer()
        .tip_styled(tip, chrome::tooltip_style())
        .child(
            div()
                .border_1()
                .border_color(hsla(Rgba8::rgb(0xFFFFFF)))
                .child(div().relative().size(px(22.0)).child(checker).child(div().absolute().inset_0().bg(hsla(rgba)))),
        )
}

/// `CreateWidgetButton`: just the glyph, no chrome (`Button.swatch-icon`).
fn widget_button(id: &'static str, tip: String, (w, h): (f32, f32), glyph: AnyElement) -> gpui::Stateful<gpui::Div> {
    sharex_ui::a11y::button(div().id(id), tip.clone()).w(px(w)).h(px(h)).tip_styled(tip, chrome::tooltip_style()).child(glyph)
}

/// `CreateSwapIcon`: two arrow heads and the curve between them on an 11px grid, in the text colour.
fn swap_icon() -> AnyElement {
    canvas(
        |_, _, _| (),
        |bounds, _, window, _| {
            let o = bounds.origin;
            let at = |x: f32, y: f32| point(o.x + px(x), o.y + px(y));
            let mut head = gpui::PathBuilder::fill();
            head.move_to(at(-0.4, 3.0));
            head.line_to(at(3.0, -0.2));
            head.line_to(at(3.0, 6.2));
            head.close();
            head.move_to(at(4.8, 8.0));
            head.line_to(at(11.2, 8.0));
            head.line_to(at(8.0, 11.4));
            head.close();
            if let Ok(path) = head.build() {
                window.paint_path(path, hsla(c::TEXT));
            }
            let mut curve = gpui::PathBuilder::stroke(px(1.8));
            curve.move_to(at(2.5, 3.0));
            curve.line_to(at(5.0, 3.0));
            curve.curve_to(at(8.0, 6.0), at(8.0, 3.0));
            curve.line_to(at(8.0, 8.5));
            if let Ok(path) = curve.build() {
                window.paint_path(path, hsla(c::TEXT));
            }
        },
    )
    .size(px(11.0))
    .into_any_element()
}

/// `CreateDefaultColorsIcon`: a black swatch over a white one sharing a grey outline, on a 12px grid.
fn default_colors_icon() -> AnyElement {
    canvas(
        |_, _, _| (),
        |bounds, _, window, _| {
            let o = bounds.origin;
            let rect = |window: &mut Window, x: f32, y: f32, side: f32, color: Rgba8| {
                window.paint_quad(fill(Bounds::new(point(o.x + px(x), o.y + px(y)), size(px(side), px(side))), hsla(color)));
            };
            rect(window, 0.0, 0.0, 9.0, DEFAULT_ICON_OUTLINE);
            rect(window, 3.0, 3.0, 9.0, DEFAULT_ICON_OUTLINE);
            rect(window, 4.0, 4.0, 7.0, Rgba8::rgb(0x000000));
            rect(window, 5.0, 5.0, 5.0, Rgba8::rgb(0xFFFFFF));
            rect(window, 1.0, 1.0, 7.0, Rgba8::rgb(0x000000));
        },
    )
    .size(px(12.0))
    .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_column_needs_its_buttons_gaps_and_colours() {
        // 9 groups in 4 sections: 36 + 9 * 31 + 3 * 9 + 9 + 45 + 8 + 6.
        assert_eq!(single_column_height(9, 4), 36.0 + 279.0 + 27.0 + 9.0 + 45.0 + 14.0);
    }
}
