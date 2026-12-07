//! The Layers panel (`LayersPanel`): the blend mode and opacity of the active layer, the layer rows (visibility, the
//! indent of nested layers, a thumbnail or a group's fold and folder, the name, badges, the lock), dragged to reorder
//! and with a menu on a right press, and the buttons below.

use sharex_ui::border::ScaledBorder;
use sharex_ui::tooltip::TooltipExt as _;
use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    AnyElement, AppContext, Context, Entity, InteractiveElement, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Point,
    StatefulInteractiveElement, Styled, Window, anchored, canvas, deferred, div, prelude::FluentBuilder, px,
};
use sharex_icons::pixel_editor as icons;
use sharex_l10n::{Key, pixel_editor as s, tr};
use sharex_photo_editor_ui::controls::{self, SliderState};
use sharex_photo_editor_ui::chrome;
use sharex_pixel_editor::layers::{BlendMode, LayerId, LayerKind};
use sharex_theme::Rgba8;
use sharex_theme::photo_editor::colors as c;
use sharex_ui::flyout::{FlyoutEntry, FlyoutMenu, Toggle};
use sharex_ui::scroll_bar::ScrollBarExt as _;
use sharex_ui::{hsla, icon};

use crate::commands;
use crate::window::PixelEditorWindow;

/// A row's height with its 1px line (`RowHeight`), and a thumbnail's box (`ThumbSize`).
const ROW: f32 = 37.0;
const THUMB: f32 = 28.0;

/// `EnumNames.BlendModes`: the names, in `BlendMode::ALL`'s order.
pub(crate) const BLEND_NAMES: [Key; 19] = [
    s::Blend_Normal,
    s::Blend_Darken,
    s::Blend_Multiply,
    s::Blend_ColorBurn,
    s::Blend_Lighten,
    s::Blend_Screen,
    s::Blend_ColorDodge,
    s::Blend_Addition,
    s::Blend_Overlay,
    s::Blend_SoftLight,
    s::Blend_HardLight,
    s::Blend_Difference,
    s::Blend_Exclusion,
    s::Blend_Subtract,
    s::Blend_Divide,
    s::Blend_Hue,
    s::Blend_Saturation,
    s::Blend_Color,
    s::Blend_Luminosity,
];

/// The panel's state: the slider, an opacity change not recorded yet, a row being dragged, the open menu or list.
#[derive(Default)]
pub(crate) struct LayersState {
    slider: SliderState,
    pub(crate) slider_focus: Option<gpui::FocusHandle>,
    /// `_opacity.LostFocus`: records a pending opacity change when the slider's focus goes (the Command Palette's
    /// search box, another window).
    slider_blur: Option<gpui::Subscription>,
    /// Whether a dialog or message box was open over the window at the last frame: the frame it opens records a
    /// pending opacity change, once.
    pub(crate) owner_blocked: bool,
    opacity_changed: bool,
    drag: Option<RowDrag>,
    list_top: Rc<Cell<f32>>,
    pub(crate) menu: Option<(Point<Pixels>, Entity<FlyoutMenu>)>,
}

#[derive(Clone, Copy)]
struct RowDrag {
    layer: LayerId,
    start_y: f32,
    dragging: bool,
    slot: usize,
}

/// `DropSlot`: the gap between rows nearest a point down the list.
pub(crate) fn drop_slot(y: f32, rows: usize) -> usize {
    ((y / ROW).round().max(0.0) as usize).min(rows)
}

/// `{opacity * 100 / 255}%`, with C#'s integer division.
fn percent(opacity: i32) -> String {
    format!("{}%", opacity * 100 / 255)
}

/// The slider's value: the active layer's opacity. `Refresh` leaves the Avalonia slider alone with no active layer, so
/// it keeps its default, 0 (thumb at the far left), and its text is empty.
fn slider_opacity(active: Option<(BlendMode, i32)>) -> i32 {
    active.map_or(0, |(_, opacity)| opacity)
}

impl PixelEditorWindow {
    /// `CommitOpacity`: one history state per opacity drag.
    /// Ends an opacity drag and records its change before the sprite changes or goes: later moves change nothing.
    pub(crate) fn commit_opacity(&mut self) {
        self.layers_panel.slider.end_drag();
        self.record_opacity();
    }

    /// Records the opacity change as a history step (a release, a key, a command), leaving a drag under way going.
    pub(crate) fn record_opacity(&mut self) {
        if std::mem::take(&mut self.layers_panel.opacity_changed) {
            self.editor.commit(tr(s::History_Opacity));
        }
    }

    fn open_layers_menu(&mut self, at: Point<Pixels>, entries: Vec<FlyoutEntry>, cx: &mut Context<Self>) {
        let close = cx.entity().downgrade();
        let look = chrome::menu_look(cx);
        let entries = Rc::new(entries);
        let menu = cx.new(move |_| {
            FlyoutMenu::new("px-layers-menu", move |_| entries.iter().cloned().collect(), move |_, cx| {
                let _ = close.update(cx, |v, cx| {
                    v.layers_panel.menu = None;
                    cx.notify();
                });
            })
            .look(look)
            .priority(4)
        });
        self.layers_panel.menu = Some((at, menu));
        cx.notify();
    }

    /// Runs `f` on the window after the menu's own update.
    fn layers_action(&self, cx: &Context<Self>, window: &Window, f: impl Fn(&mut PixelEditorWindow, &mut Window, &mut Context<PixelEditorWindow>) + 'static) -> impl Fn(&mut gpui::App) + 'static {
        let view = cx.entity().downgrade();
        let handle = window.window_handle();
        let f = Rc::new(f);
        move |cx| {
            let (view, f) = (view.clone(), f.clone());
            cx.defer(move |cx| {
                let _ = handle.update(cx, |_, window, cx| {
                    let _ = view.update(cx, |v, cx| {
                        v.layers_panel.menu = None;
                        f(v, window, cx);
                        cx.notify();
                    });
                });
            });
        }
    }

    /// `BuildMenu`: the layer commands, at the pointer.
    fn open_layer_row_menu(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let host = self.command_host();
        let ids: [Option<&'static str>; 13] = [
            Some("layer.properties"),
            None,
            Some("layer.new"),
            Some("layer.newGroup"),
            Some("layer.duplicate"),
            Some("layer.delete"),
            None,
            Some("layer.mergeDown"),
            Some("layer.flatten"),
            None,
            Some("layer.reference"),
            Some("layer.moveToTop"),
            Some("layer.moveToBottom"),
        ];
        let entries = ids
            .into_iter()
            .filter_map(|id| match id {
                None => Some(FlyoutEntry::Separator),
                Some(id) => {
                    let command = commands::get(id)?;
                    let mut entry = FlyoutEntry::item(command.text(), "", self.layers_action(cx, window, move |v, window, cx| v.execute(id, window, cx))).enabled(commands::can_execute(id, &self.editor, host));
                    if let Some(checked) = commands::is_checked(id, &self.editor) {
                        entry = entry.toggle(Toggle::CheckBox(checked));
                    }
                    Some(entry)
                }
            })
            .collect();
        self.open_layers_menu(at, entries, cx);
    }

    /// The blend mode list under its box.
    fn open_blend_list(&mut self, at: Point<Pixels>, current: BlendMode, window: &mut Window, cx: &mut Context<Self>) {
        let entries = BlendMode::ALL
            .iter()
            .zip(BLEND_NAMES)
            .map(|(&mode, name)| {
                FlyoutEntry::item(tr(name), "", self.layers_action(cx, window, move |v, _, _| {
                    let Some(sprite) = v.editor.sprite_mut() else { return };
                    let Some(layer) = sprite.active_layer().and_then(|l| sprite.find_layer_mut(l)) else { return };
                    if layer.blend == mode {
                        return;
                    }
                    layer.blend = mode;
                    sprite.touch();
                    v.editor.commit(tr(s::History_BlendMode));
                }))
                .toggle(Toggle::Radio(mode == current))
            })
            .collect();
        self.open_layers_menu(at, entries, cx);
    }

    /// A press on a layer row: it becomes active; a left press starts a drag, a double press opens its properties, a
    /// right press the menu.
    fn press_layer_row(&mut self, layer: LayerId, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.editor.set_active_layer(layer);
        let y = f32::from(e.position.y) - self.layers_panel.list_top.get();
        match e.button {
            MouseButton::Left if e.click_count == 2 => self.execute("layer.properties", window, cx),
            MouseButton::Left => self.layers_panel.drag = Some(RowDrag { layer, start_y: y, dragging: false, slot: 0 }),
            MouseButton::Right => self.open_layer_row_menu(e.position, window, cx),
            _ => {}
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn drag_layer_row(&mut self, at: Point<Pixels>, rows: usize, cx: &mut Context<Self>) {
        let Some(mut drag) = self.layers_panel.drag else { return };
        let y = f32::from(at.y) - self.layers_panel.list_top.get();
        if !drag.dragging && (y - drag.start_y).abs() < 6.0 {
            return;
        }
        let slot = drop_slot(y, rows);
        if drag.dragging && drag.slot == slot {
            return;
        }
        drag.dragging = true;
        drag.slot = slot;
        self.layers_panel.drag = Some(drag);
        cx.notify();
    }

    fn release_layer_row(&mut self, cx: &mut Context<Self>) {
        let Some(drag) = self.layers_panel.drag.take() else { return };
        if drag.dragging {
            sharex_pixel_editor::commands::drop_layer(&mut self.editor, drag.layer, drag.slot);
        }
        cx.notify();
    }

    /// The Layers panel's body.
    pub(crate) fn layers_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let scale = window.scale_factor();
        let accent = sharex_theme::photo_editor::palette(&sharex_ui::Theme::get(cx).palette);
        let active = self.editor.sprite().and_then(|s| s.active_layer().and_then(|l| s.find_layer(l)).map(|l| (l.blend, l.opacity)));
        // The top: the blend mode, the opacity slider and its percentage.
        let blend_name = active.map(|(b, _)| tr(BLEND_NAMES[BlendMode::ALL.iter().position(|&m| m == b).unwrap_or(0)])).unwrap_or(tr(s::Blend_Normal));
        let blend = controls::combo_box_fluent("px-layers-blend", blend_name, 96.0)
            .when(active.is_none(), |d| d.opacity(0.4))
            .when_some(active, |d, (current, _)| d.on_click(cx.listener(move |v, e: &gpui::ClickEvent, window, cx| v.open_blend_list(e.position(), current, window, cx))));
        let opacity = slider_opacity(active);
        let focus = self.layers_panel.slider_focus.get_or_insert_with(|| cx.focus_handle()).clone();
        if self.layers_panel.slider_blur.is_none() {
            self.layers_panel.slider_blur = Some(cx.on_blur(&focus, window, |v, _, _| v.record_opacity()));
        }
        let view = cx.entity().downgrade();
        let slider = controls::slider("px-layers-opacity", &focus, &self.layers_panel.slider, opacity as f32, 0.0, 255.0, move |value, _, cx| {
            let _ = view.update(cx, |v, cx| {
                let Some(sprite) = v.editor.sprite_mut() else { return };
                let Some(layer) = sprite.active_layer().and_then(|l| sprite.find_layer_mut(l)) else { return };
                // `ValueChanged`: only a new value counts (a drag on past the end changes nothing).
                let opacity = value.round() as i32;
                if layer.opacity == opacity {
                    return;
                }
                layer.opacity = opacity;
                sprite.touch();
                v.layers_panel.opacity_changed = true;
                v.editor.invalidate_canvas(None);
                cx.notify();
            });
        }, cx);
        let top = div()
            .flex_none()
            .mx(px(6.0))
            .my(px(5.0))
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(blend)
            .child(div().flex_1().min_w(px(60.0)).when(active.is_none(), |d| d.opacity(0.4)).child(slider))
            .child(div().flex_none().w(px(34.0)).flex().justify_end().text_color(hsla(c::TEXT_DIM)).children(active.map(|(_, o)| percent(o))));
        // The rows, top to bottom.
        let mut rows: Vec<AnyElement> = Vec::new();
        let mut count = 0;
        if let Some(sprite) = self.editor.sprite() {
            let frame = sprite.active_frame();
            // A stroke paints its buffer in place: its commit is a new history revision, which is in the key too.
            let version = crate::thumbs::key_of(&(sprite.version(), sprite.history().revision()));
            let active_id = sprite.active_layer();
            let listed: Vec<_> = sprite.root().rows(false).iter().map(|l| (l.id, l.name.clone(), l.visible, l.locked, l.opacity, matches!(&l.kind, LayerKind::Group(g) if g.collapsed), l.is_group())).collect();
            count = listed.len();
            for (id, name, visible, locked, layer_opacity, collapsed, is_group) in listed {
                let sprite = self.editor.sprite().expect("a sprite");
                let is_active = active_id == Some(id);
                let depth = sprite.depth(id);
                let pixel = sprite.pixel_layer(id);
                let reference = pixel.is_some_and(|p| p.is_reference);
                let tileset = pixel.and_then(|p| p.tileset.as_ref()).map(|t| (t.tile_width, t.tile_height));
                let linked = pixel.is_some() && sprite.is_linked(id, frame);
                let buffer = pixel.and_then(|_| sprite.get_buffer(id, frame)).cloned();
                let (sw, sh) = (sprite.width() as f32, sprite.height() as f32);
                let eye = controls::icon_button(("px-layer-eye", id.0 as usize), tr(s::Layers_ToggleVisibility), if visible { icons::EYE } else { icons::EYE_OFF }, 16.0, (28.0, 26.0), false)
                    .opacity(if visible { 1.0 } else { 0.45 })
                    .tip_styled(tr(s::Layers_ToggleVisibility), chrome::tooltip_style())
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |v, e: &gpui::ClickEvent, _, cx| {
                        sharex_pixel_editor::commands::toggle_layer_visible(&mut v.editor, id, e.modifiers().alt);
                        cx.notify();
                    }));
                let lock = controls::icon_button(("px-layer-lock", id.0 as usize), tr(s::Layers_ToggleLock), if locked { icons::LOCK } else { icons::LOCK_OPEN }, 12.0, (24.0, 22.0), false)
                    .opacity(if locked { 1.0 } else { 0.3 })
                    .tip_styled(tr(s::Layers_ToggleLock), chrome::tooltip_style())
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.editor.commit_floating();
                        let Some(sprite) = v.editor.sprite_mut() else { return };
                        let Some(layer) = sprite.find_layer_mut(id) else { return };
                        layer.locked = !layer.locked;
                        let now = layer.locked;
                        v.editor.commit(tr(if now { s::History_LockLayer } else { s::History_UnlockLayer }));
                        cx.notify();
                    }));
                let thumb: AnyElement = if is_group {
                    div()
                        .flex()
                        .items_center()
                        .child(
                            controls::icon_button(("px-layer-fold", id.0 as usize), tr(s::Layers_ToggleGroup), if collapsed { icons::CHEVRON_RIGHT } else { icons::CHEVRON_DOWN }, 10.0, (22.0, 20.0), false)
                                .tip_styled(tr(s::Layers_ToggleGroup), chrome::tooltip_style())
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .on_click(cx.listener(move |v, _, _, cx| {
                                    if let Some(sprite) = v.editor.sprite_mut()
                                        && let Some(LayerKind::Group(g)) = sprite.find_layer_mut(id).map(|l| &mut l.kind)
                                    {
                                        g.collapsed = !g.collapsed;
                                    }
                                    cx.notify();
                                })),
                        )
                        .child(icon(icons::FOLDER, 16.0, c::TEXT))
                        .into_any_element()
                } else {
                    // `Thumbnail`: the cel scaled into the 26px inside of the frame (`Stretch.Uniform`), crisp.
                    let fit = (THUMB - 2.0) / sw.max(sh);
                    let image = buffer.as_ref().and_then(|b| self.thumbs.get(b, sw * fit, sh * fit, scale, version));
                    div()
                        .relative()
                        .flex_none()
                        .size(px(THUMB))
                        .scaled_border(1.0)
                        .border_color(hsla(if is_active { Rgba8::rgb(0xFFFFFF) } else { c::GUTTER }))
                        .overflow_hidden()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(canvas(|_, _, _| (), |b, _, window, _| crate::tiles_panel::paint_checker_dark(window, b)).absolute().inset_0())
                        .children(image.map(|i| gpui::img(gpui::ImageSource::Render(i)).w(px(sw * fit)).h(px(sh * fit))))
                        .into_any_element()
                };
                let badge = |key: &'static str, tip: String| div().id(gpui::SharedString::from(format!("px-badge-{}-{key}", id.0))).tip_styled(tip, chrome::tooltip_style()).child(icon(key, 12.0, accent.accent_text));
                let mut badges: Vec<AnyElement> = Vec::new();
                if reference {
                    badges.push(badge(icons::REFERENCE, tr(s::Layers_ReferenceBadge).to_owned()).into_any_element());
                }
                if let Some((tw, th)) = tileset {
                    badges.push(badge(icons::GRID, tr(s::Layers_TilemapBadge).replace("{0}", &tw.to_string()).replace("{1}", &th.to_string())).into_any_element());
                }
                if linked {
                    badges.push(badge(icons::LINK, tr(s::Layers_LinkedBadge).to_owned()).into_any_element());
                }
                if layer_opacity < 255 {
                    badges.push(div().text_size(px(10.0)).text_color(hsla(c::TEXT_DIM)).child(percent(layer_opacity)).into_any_element());
                }
                rows.push(
                    div()
                        .id(("px-layer-row", id.0 as usize))
                        .flex_none()
                        .h(px(ROW))
                        .px(px(2.0))
                        .scaled_border_b(1.0)
                        .border_color(hsla(c::GUTTER))
                        .flex()
                        .items_center()
                        .when(is_active, |d| d.bg(hsla(c::ROW_SELECTED)))
                        .when(!is_active, |d| d.hover(|s| s.bg(hsla(c::HOVER))))
                        .on_any_mouse_down(cx.listener(move |v, e: &MouseDownEvent, window, cx| v.press_layer_row(id, e, window, cx)))
                        .child(eye)
                        .child(div().flex_none().w(px(depth as f32 * 14.0)))
                        .child(thumb)
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .ml(px(8.0))
                                .mr(px(4.0))
                                .whitespace_nowrap()
                                .overflow_hidden()
                                .text_ellipsis()
                                .text_color(if is_active { gpui::white() } else { hsla(c::TEXT) })
                                .when(reference, |d| d.italic())
                                .child(name),
                        )
                        .child(div().flex_none().mr(px(4.0)).flex().items_center().gap(px(2.0)).children(badges))
                        .child(lock)
                        .into_any_element(),
                );
            }
        }
        let drop_line = self.layers_panel.drag.filter(|d| d.dragging).map(|d| div().absolute().left_0().right_0().top(px(d.slot as f32 * ROW - 1.0)).h(px(2.0)).bg(hsla(accent.accent_border)));
        let list_top = self.layers_panel.list_top.clone();
        let list_scroll = sharex_ui::focus::keyed_scroll("px-layers-list", window, cx);
        let list = div()
            .id("px-layers-list")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&list_scroll)
            .bg(hsla(c::DEEP))
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .child(canvas(move |b, _, _| list_top.set(f32::from(b.origin.y)), |_, _, _, _| {}).absolute().inset_0())
                    .children(rows)
                    .children(drop_line),
            )
            .vertical_scroll_bar(&list_scroll, cx);
        let host = self.command_host();
        let button = |this: &Self, key: &'static str, id: &'static str, cx: &mut Context<Self>| {
            let text = commands::get(id).map(|c| c.text().replace("...", "")).unwrap_or_default();
            controls::icon_button(gpui::SharedString::from(format!("px-layers-{id}")), text.clone(), key, 16.0, (28.0, 26.0), false)
                .tip_styled(text, chrome::tooltip_style())
                .when(!commands::can_execute(id, &this.editor, host), |d| d.opacity(0.4))
                .on_click(cx.listener(move |v, _, window, cx| v.execute(id, window, cx)))
        };
        let bar = div()
            .flex_none()
            .h(px(28.0))
            .bg(hsla(c::DEEP))
            .flex()
            .items_center()
            .justify_end()
            .pr(px(4.0))
            .gap(px(1.0))
            .child(button(self, icons::NEW_LAYER, "layer.new", cx))
            .child(button(self, icons::NEW_GROUP, "layer.newGroup", cx))
            .child(button(self, icons::DUPLICATE, "layer.duplicate", cx))
            .child(button(self, icons::MERGE_DOWN, "layer.mergeDown", cx))
            .child(button(self, icons::ARROW_UP, "layer.moveUp", cx))
            .child(button(self, icons::ARROW_DOWN, "layer.moveDown", cx))
            .child(button(self, icons::TRASH, "layer.delete", cx));
        // While a row is dragged, or the opacity was changed, the window hears the pointer to end it.
        let tracking = (self.layers_panel.drag.is_some() || self.layers_panel.opacity_changed).then(|| {
            let view = cx.entity().downgrade();
            canvas(
                |_, _, _| (),
                move |_, _, window, _| {
                    let (moves, ups) = (view.clone(), view.clone());
                    window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                        if phase == gpui::DispatchPhase::Bubble {
                            let _ = moves.update(cx, |v, cx| v.drag_layer_row(e.position, count, cx));
                        }
                    });
                    window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                        if phase == gpui::DispatchPhase::Bubble {
                            let _ = ups.update(cx, |v, cx| {
                                v.release_layer_row(cx);
                                v.record_opacity();
                            });
                        }
                    });
                },
            )
            .absolute()
            .size_0()
        });
        div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .on_key_up(cx.listener(|v, _, _, _| v.record_opacity()))
            .child(top)
            .child(list)
            .child(bar)
            .children(tracking)
            .when_some(self.layers_panel.menu.clone(), |d, (at, menu)| d.child(div().absolute().top_0().left_0().child(deferred(anchored().position(at).snap_to_window_with_margin(px(4.0)).child(menu)).with_priority(4))))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drops_land_in_the_nearest_gap_and_percentages_truncate() {
        assert_eq!(drop_slot(0.0, 3), 0);
        assert_eq!(drop_slot(18.0, 3), 0);
        assert_eq!(drop_slot(19.0, 3), 1);
        assert_eq!(drop_slot(500.0, 3), 3);
        assert_eq!(drop_slot(-40.0, 3), 0);
        assert_eq!(percent(128), "50%");
        assert_eq!(percent(254), "99%");
    }

    #[test]
    fn the_slider_sits_at_zero_with_no_active_layer() {
        assert_eq!(slider_opacity(None), 0);
        assert_eq!(slider_opacity(Some((BlendMode::Normal, 255))), 255);
        assert_eq!(slider_opacity(Some((BlendMode::Multiply, 64))), 64);
    }
}
