//! The Palette panel (`PalettePanel`): the sprite's palette as 20px swatches (left press: foreground, right press:
//! background, drag: reorder, Ctrl+right or middle press: the swatch's menu), the count and the buttons below; and the
//! History panel (`HistoryPanel`): the undo history, a press on a state going back to it.

use sharex_ui::border::ScaledBorder;
use sharex_ui::tooltip::TooltipExt as _;
use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    AnyElement, AppContext, Bounds, Context, Entity, InteractiveElement, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels,
    Point, StatefulInteractiveElement, Styled, Window, anchored, canvas, div, point, prelude::FluentBuilder, px,
};
use sharex_icons::pixel_editor as icons;
use sharex_l10n::{pixel_editor as s, tr};
use sharex_photo_editor_ui::{chrome, controls};
use sharex_pixel_editor::palettes;
use sharex_theme::Rgba8;
use sharex_theme::photo_editor::colors as c;
use sharex_theme::pixel_editor::colors as pc;
use sharex_ui::flyout::{FlyoutEntry, FlyoutMenu, Toggle};
use sharex_ui::hsla;
use sharex_ui::scroll_bar::ScrollBarExt as _;

use crate::commands;
use crate::window::PixelEditorWindow;

/// A menu's entries, made when it shows.
type Entries = Rc<dyn Fn(&gpui::App) -> Vec<FlyoutEntry>>;

/// `SwatchSize`.
const SWATCH: f32 = 20.0;

/// The panel's state: a swatch being dragged and where it would drop, and the open menu.
#[derive(Default)]
pub(crate) struct PaletteState {
    drag: Option<Drag>,
    swatches: Rc<RefCell<Vec<Bounds<Pixels>>>>,
    area: Rc<RefCell<Bounds<Pixels>>>,
    pub(crate) menu: Option<(Point<Pixels>, Entity<FlyoutMenu>)>,
}

#[derive(Clone, Copy)]
struct Drag {
    from: usize,
    start: Point<Pixels>,
    drop: Option<usize>,
}

/// `DropIndex`: the palette index under a point while a swatch is dragged: the column and row of the 20px grid that
/// starts at the first swatch, as many columns as fit across.
pub(crate) fn drop_index(first: Point<f32>, area_width: f32, count: usize, at: Point<f32>) -> Option<usize> {
    if count == 0 {
        return None;
    }
    let columns = ((area_width / SWATCH).floor() as i64).max(1);
    let column = (((at.x - first.x) / SWATCH).floor() as i64).clamp(0, columns - 1);
    let row = (((at.y - first.y) / SWATCH).floor() as i64).max(0);
    Some((row * columns + column).clamp(0, count as i64 - 1) as usize)
}

/// Whether a swatch drag goes on at a move: only while the left button is still down.
fn drag_goes_on(pressed: Option<MouseButton>) -> bool {
    pressed == Some(MouseButton::Left)
}

/// The palette after moving colour `from` to `to` (`reordered.Insert(Clamp(to, 0, Count), moved)`).
pub(crate) fn reorder(colors: &[u32], from: usize, to: usize) -> Vec<u32> {
    let mut out = colors.to_vec();
    let moved = out.remove(from);
    out.insert(to.min(out.len()), moved);
    out
}

impl PixelEditorWindow {
    /// The palette shown: the sprite's, or the default one without a sprite.
    fn palette_colors(&self) -> Vec<u32> {
        self.editor.sprite().map_or_else(|| palettes::default_palette().to_vec(), |s| s.palette.clone())
    }

    fn close_palette_menu(&mut self) {
        self.palette_panel.menu = None;
    }

    /// Opens a menu of `entries` at `at` (a `ContextMenu` at the pointer).
    fn open_palette_menu(&mut self, at: Point<Pixels>, entries: Entries, cx: &mut Context<Self>) {
        let close = cx.entity().downgrade();
        let look = chrome::menu_look(cx);
        let menu = cx.new(move |_| {
            FlyoutMenu::new("px-palette-menu", move |cx| entries(cx), move |_, cx| {
                let _ = close.update(cx, |v, cx| {
                    v.close_palette_menu();
                    cx.notify();
                });
            })
            .look(look)
            .priority(4)
        });
        self.palette_panel.menu = Some((at, menu));
        cx.notify();
    }

    /// Runs `f` on the window after the menu's own update.
    fn palette_action(&self, cx: &Context<Self>, window: &Window, f: impl Fn(&mut PixelEditorWindow, &mut Window, &mut Context<PixelEditorWindow>) + 'static) -> impl Fn(&mut gpui::App) + 'static {
        let view = cx.entity().downgrade();
        let handle = window.window_handle();
        let f = Rc::new(f);
        move |cx| {
            let (view, f) = (view.clone(), f.clone());
            cx.defer(move |cx| {
                let _ = handle.update(cx, |_, window, cx| {
                    let _ = view.update(cx, |v, cx| {
                        v.close_palette_menu();
                        f(v, window, cx);
                        cx.notify();
                    });
                });
            });
        }
    }

    /// `BuildMenu`: the presets, then the palette commands (enabled and checked as they are now).
    fn open_palette_bar_menu(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let presets: Vec<FlyoutEntry> = palettes::presets()
            .iter()
            .map(|p| {
                let colors = p.colors.clone();
                FlyoutEntry::item(
                    format!("{} ({})", p.name, p.colors.len()),
                    "",
                    self.palette_action(cx, window, move |v, _, _| sharex_pixel_editor::commands::set_palette(&mut v.editor, colors.clone(), tr(s::History_LoadPalette))),
                )
            })
            .collect();
        let presets = Rc::new(presets);
        let host = self.command_host();
        let mut items: Vec<FlyoutEntry> = Vec::new();
        let presets_parent = presets.clone();
        items.push(FlyoutEntry::parent(tr(s::Palette_Presets), "", move |_| presets_parent.iter().cloned().collect()));
        for group in [&["palette.load", "palette.save"][..], &["palette.fromSprite", "palette.remapSprite"], &["palette.sortHue", "palette.sortBrightness", "palette.sortSaturation", "palette.reverse"], &[
            "palette.ramp",
            "palette.lock",
            "palette.removeUnused",
        ]] {
            if items.len() > 1 {
                items.push(FlyoutEntry::Separator);
            }
            for &id in group {
                let Some(command) = commands::get(id) else { continue };
                let mut entry = FlyoutEntry::item(command.text(), "", self.palette_action(cx, window, move |v, window, cx| v.execute(id, window, cx)))
                    .enabled(commands::can_execute(id, &self.editor, host));
                if let Some(checked) = commands::is_checked(id, &self.editor) {
                    entry = entry.toggle(Toggle::CheckBox(checked));
                }
                items.push(entry);
            }
        }
        let items = Rc::new(items);
        self.open_palette_menu(at, Rc::new(move |_| items.iter().cloned().collect()), cx);
    }

    /// `SwatchMenu`: edit, replace with the foreground, select its pixels, remove (all with a sprite).
    fn open_swatch_menu(&mut self, index: usize, color: u32, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let has_sprite = self.editor.sprite().is_some();
        let items = vec![
            FlyoutEntry::item(tr(s::Palette_EditColor), "", self.palette_action(cx, window, move |v, window, cx| v.edit_palette_color(index, window, cx)))
                .enabled(has_sprite),
            FlyoutEntry::item(tr(s::Palette_ReplaceWithForeground), "", self.palette_action(cx, window, move |v, _, _| {
                let fg = v.editor.foreground();
                sharex_pixel_editor::commands::replace_palette_color(&mut v.editor, index, fg);
            }))
            .enabled(has_sprite),
            FlyoutEntry::item(tr(s::Palette_SelectPixels), "", self.palette_action(cx, window, move |v, _, _| sharex_pixel_editor::commands::select_by_color(&mut v.editor, color)))
                .enabled(has_sprite),
            FlyoutEntry::Separator,
            FlyoutEntry::item(tr(s::Palette_RemoveColor), "", self.palette_action(cx, window, move |v, _, _| sharex_pixel_editor::commands::remove_palette_color(&mut v.editor, index)))
                .enabled(has_sprite),
        ];
        let items = Rc::new(items);
        self.open_palette_menu(at, Rc::new(move |_| items.iter().cloned().collect()), cx);
    }

    /// A press on swatch `index`.
    fn press_swatch(&mut self, index: usize, color: u32, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let has_sprite = self.editor.sprite().is_some();
        match e.button {
            MouseButton::Left if e.click_count == 2 && has_sprite => self.edit_palette_color(index, window, cx),
            MouseButton::Left => {
                self.editor.set_foreground(color);
                // Dragging a swatch moves the colour to another place in the palette.
                if has_sprite {
                    self.palette_panel.drag = Some(Drag { from: index, start: e.position, drop: None });
                }
            }
            MouseButton::Right if e.modifiers.control => self.open_swatch_menu(index, color, e.position, window, cx),
            MouseButton::Right => self.editor.set_background(color),
            MouseButton::Middle => self.open_swatch_menu(index, color, e.position, window, cx),
            _ => {}
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn drag_swatch(&mut self, at: Point<Pixels>, pressed: Option<MouseButton>, cx: &mut Context<Self>) {
        let Some(mut drag) = self.palette_panel.drag else { return };
        if !drag_goes_on(pressed) {
            // The release came before this listener was added (a click whose press and release arrive in one frame,
            // as a trackpad tap gives them on macOS): the press was a click, not a drag.
            self.palette_panel.drag = None;
            cx.notify();
            return;
        }
        if drag.drop.is_none() && (at.x - drag.start.x).abs() < px(4.0) && (at.y - drag.start.y).abs() < px(4.0) {
            return;
        }
        let swatches = self.palette_panel.swatches.borrow();
        let Some(first) = swatches.first().map(|b| point(f32::from(b.origin.x), f32::from(b.origin.y))) else { return };
        let width = f32::from(self.palette_panel.area.borrow().size.width) - 12.0;
        let target = drop_index(first, width, swatches.len(), point(f32::from(at.x), f32::from(at.y)));
        drop(swatches);
        if target != drag.drop {
            drag.drop = target;
            self.palette_panel.drag = Some(drag);
            cx.notify();
        }
    }

    fn release_swatch(&mut self, cx: &mut Context<Self>) {
        let Some(drag) = self.palette_panel.drag.take() else { return };
        if let Some(to) = drag.drop.filter(|&to| to != drag.from)
            && self.editor.sprite().is_some()
        {
            let reordered = reorder(&self.palette_colors(), drag.from, to);
            sharex_pixel_editor::commands::set_palette(&mut self.editor, reordered, tr(s::History_ReorderPalette));
        }
        cx.notify();
    }

    /// The Palette panel's body: the swatches (margin 6, scrolling) over the 26 high bar.
    pub(crate) fn palette_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let swatch_scroll = sharex_ui::focus::keyed_scroll("px-palette-swatches", window, cx);
        let colors = self.palette_colors();
        let (fg, bg) = (self.editor.foreground(), self.editor.background());
        let accent = sharex_theme::photo_editor::palette(&sharex_ui::Theme::get(cx).palette).accent_border;
        let drop = self.palette_panel.drag.and_then(|d| d.drop);
        self.palette_panel.swatches.borrow_mut().resize(colors.len(), Bounds::default());
        let swatches = colors.iter().enumerate().map(|(i, &color)| {
            let opaque = color >> 24 == 255;
            // `RefreshSelection`: a white frame round the foreground, a dark one with white corners round the background.
            let (outer, inner) = if color == fg {
                (Rgba8::rgb(0xFFFFFF), Some(Rgba8::rgb(0x000000)))
            } else if color == bg {
                (Rgba8::rgb(0x000000), Some(Rgba8::rgb(0xFFFFFF)))
            } else {
                (c::GUTTER, None)
            };
            let outer = if drop == Some(i) { accent } else { outer };
            let store = self.palette_panel.swatches.clone();
            let tip = format!("{i}: #{}\n{}", sharex_pixel_editor::argb::to_hex(color), tr(s::Palette_SwatchTip));
            div()
                .id(("px-swatch", i))
                .relative()
                .size(px(SWATCH))
                .scaled_border(1.0)
                .border_color(hsla(outer))
                .when(opaque, |d| d.bg(hsla(Rgba8::argb(color))))
                .when(!opaque, |d| {
                    d.child(canvas(|_, _, _| (), |b, _, window, _| crate::color_panel::paint_checker(window, b, 4.0)).absolute().inset_0())
                })
                .child(canvas(move |b, _, _| store.borrow_mut()[i] = b, |_, _, _, _| {}).absolute().inset_0())
                .child(div().absolute().inset_0().scaled_border(1.0).when_some(inner, |d, c| d.border_color(hsla(c))).when(inner.is_none(), |d| d.border_color(gpui::transparent_black())).when(!opaque, |d| d.bg(hsla(Rgba8::argb(color)))))
                .tip_styled(tip, chrome::tooltip_style())
                .on_any_mouse_down(cx.listener(move |v, e: &MouseDownEvent, window, cx| v.press_swatch(i, color, e, window, cx)))
        });
        let area = self.palette_panel.area.clone();
        let count = tr(s::Palette_Count).replace("{0}", &colors.len().to_string()) + &if self.editor.settings.lock_to_palette { format!("  \u{b7}  {}", tr(s::Palette_Locked)) } else { String::new() };
        let button = |id: &'static str, key: &'static str, tip: &'static str| controls::icon_button(id, tip, key, 12.0, (24.0, 22.0), false).tip_styled(tip, chrome::tooltip_style());
        let bar = div()
            .flex_none()
            .h(px(26.0))
            .bg(hsla(c::DEEP))
            .flex()
            .items_center()
            .child(div().flex_1().min_w_0().mx(px(6.0)).text_size(px(11.0)).text_color(hsla(pc::DIM_BRUSH)).whitespace_nowrap().overflow_hidden().child(count))
            .child(
                div()
                    .flex_none()
                    .flex()
                    .gap(px(1.0))
                    .child(button("px-palette-add", icons::PLUS, tr(s::Palette_AddColor)).on_click(cx.listener(|v, _, window, cx| v.execute("palette.addForeground", window, cx))))
                    .child(button("px-palette-remove", icons::MINUS, tr(s::Palette_RemoveColor)).on_click(cx.listener(|v, _, window, cx| v.execute("palette.removeForeground", window, cx))))
                    .child(button("px-palette-ramp", icons::RAMP, tr(s::Palette_Ramp)).on_click(cx.listener(|v, _, window, cx| v.execute("palette.ramp", window, cx))))
                    .child(button("px-palette-menu", icons::PANEL_MENU, tr(s::Palette_Menu)).on_click(cx.listener(|v, e: &gpui::ClickEvent, window, cx| v.open_palette_bar_menu(e.position(), window, cx)))),
            );
        let dragging = self.palette_panel.drag.is_some().then(|| {
            let view = cx.entity().downgrade();
            canvas(
                |_, _, _| (),
                move |_, _, window, _| {
                    let (moves, ups) = (view.clone(), view.clone());
                    window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                        if phase == gpui::DispatchPhase::Bubble {
                            let _ = moves.update(cx, |v, cx| v.drag_swatch(e.position, e.pressed_button, cx));
                        }
                    });
                    window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                        if phase == gpui::DispatchPhase::Bubble {
                            let _ = ups.update(cx, |v, cx| v.release_swatch(cx));
                        }
                    });
                },
            )
            .absolute()
            .size_0()
        });
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .id("px-palette-swatches")
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&swatch_scroll)
                    .child(canvas(move |b, _, _| *area.borrow_mut() = b, |_, _, _, _| {}).absolute().inset_0())
                    .child(div().m(px(6.0)).flex().flex_wrap().children(swatches))
                    .vertical_scroll_bar(&swatch_scroll, cx),
            )
            .child(bar)
            .children(dragging)
            .when_some(self.palette_panel.menu.clone(), |d, (at, menu)| d.child(div().absolute().top_0().left_0().child(sharex_ui::dismiss::popup(anchored().position(at).snap_to_window_with_margin(px(4.0)).child(menu)).with_priority(4))))
            .into_any_element()
    }

    /// The History panel's body (`HistoryPanel.Refresh`): a 22 high row per state, the current one selected, the ones
    /// after it grey and slanted; a press goes back or forward to that state.
    pub(crate) fn history_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let history_scroll = sharex_ui::focus::keyed_scroll("px-history-list", window, cx);
        let Some(sprite) = self.editor.sprite() else { return div().into_any_element() };
        let current = sprite.history().index();
        let rows = sprite.history().names().enumerate().map(|(i, name)| {
            let i = i as i32;
            let is_current = i == current;
            div()
                .id(("px-history", i as usize))
                .flex_none()
                .h(px(22.0))
                .px(px(10.0))
                .flex()
                .items_center()
                .whitespace_nowrap()
                .when(is_current, |d| d.bg(hsla(c::ROW_SELECTED)))
                .when(!is_current, |d| d.hover(|s| s.bg(hsla(c::HOVER))))
                .text_color(hsla(if i > current { Rgba8::rgb(0x707070) } else { c::TEXT }))
                .when(i > current, |d| d.italic())
                .on_mouse_down(MouseButton::Left, cx.listener(move |v, _, _, cx| {
                    v.editor.commit_floating();
                    let moved = v.editor.sprite_mut().is_some_and(|s| s.jump_to(i));
                    if moved {
                        // `AfterHistoryChange`: the canvas drops its stroke, the tools start again.
                        v.abort_tool(cx);
                        v.tools.after_history_change(&mut v.editor);
                        v.after_tool(cx);
                    }
                    cx.notify();
                }))
                .child(name.to_owned())
        });
        div()
            .id("px-history-list")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&history_scroll)
            .flex()
            .flex_col()
            .children(rows.collect::<Vec<_>>())
            .vertical_scroll_bar(&history_scroll, cx)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_move_without_the_button_ends_a_swatch_drag() {
        assert!(drag_goes_on(Some(MouseButton::Left)));
        assert!(!drag_goes_on(None));
        assert!(!drag_goes_on(Some(MouseButton::Right)));
    }

    #[test]
    fn a_dragged_swatch_drops_in_the_grid_cell_under_the_pointer() {
        let first = point(6.0, 6.0);
        // 5 columns fit in 100.
        assert_eq!(drop_index(first, 100.0, 12, point(47.0, 7.0)), Some(2));
        assert_eq!(drop_index(first, 100.0, 12, point(7.0, 27.0)), Some(5));
        // Past the last colour: the last.
        assert_eq!(drop_index(first, 100.0, 12, point(90.0, 90.0)), Some(11));
        // Left of the first column: the first column.
        assert_eq!(drop_index(first, 100.0, 12, point(-30.0, 7.0)), Some(0));
        assert_eq!(drop_index(first, 100.0, 0, point(7.0, 7.0)), None);
        assert_eq!(reorder(&[1, 2, 3, 4], 0, 2), [2, 3, 1, 4]);
        assert_eq!(reorder(&[1, 2, 3, 4], 3, 0), [4, 1, 2, 3]);
        assert_eq!(reorder(&[1, 2, 3], 0, 9), [2, 3, 1]);
    }
}
