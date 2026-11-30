//! Pressing and dragging in the timeline's grid (`TimelineGrid.OnPointerPressed`, `OnPointerMoved`,
//! `OnPointerReleased`): the layer names' visibility and lock, selecting layers and frames, the tags, dragging the
//! selected frames or cels to move or copy them, and the menus.

use std::rc::Rc;

use gpui::{AppContext, Context, MouseButton, MouseDownEvent, Pixels, Point, Window};
use sharex_photo_editor_ui::chrome;
use sharex_pixel_editor::layers::LayerKind;
use sharex_ui::flyout::{FlyoutEntry, FlyoutMenu};

use crate::commands;
use crate::timeline::{HEADER_WIDTH, TAG_HEIGHT, TOP_HEIGHT};
use crate::window::PixelEditorWindow;

/// How far the pointer moves before a press on the selected frames or cels drags them (`DragThreshold`).
const DRAG_THRESHOLD: f32 = 4.0;

/// What a press in the grid does as the pointer moves (`DragMode`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum DragMode {
    /// Extends the selected frames to the frame under the pointer.
    Range,
    /// Drags the selected frames (pressed on their numbers).
    Frames,
    /// Drags the active layer's selected cels.
    Cels,
}

/// A press being dragged: the mode, the button, where it was pressed (grid coordinates), whether it moved past the
/// threshold, the frame pressed and its place in the selection, and where the drop would go.
#[derive(Clone, Copy, Debug)]
pub(crate) struct GridDrag {
    pub mode: DragMode,
    pub button: MouseButton,
    pub press: (f32, f32),
    pub moved: bool,
    pub press_frame: i32,
    pub grab_offset: i32,
    pub drop_frame: i32,
    pub drop_row: i32,
}

/// `Hit`: the row and frame at a point of the grid, -1 over the frame numbers or the layer names (C#'s `(int)`
/// truncates toward zero).
pub(crate) fn hit(p: (f32, f32), scroll: (f32, f32), cell: f32) -> (i32, i32) {
    let row = if p.1 < TOP_HEIGHT { -1 } else { ((p.1 - TOP_HEIGHT + scroll.1) / cell) as i32 };
    let frame = if p.0 < HEADER_WIDTH { -1 } else { ((p.0 - HEADER_WIDTH + scroll.0) / cell) as i32 };
    (row, frame)
}

/// `ScrollToFrame`: the horizontal scroll that brings `frame` into a cells' viewport `view` wide.
pub(crate) fn scroll_to_frame(x: f32, max: f32, frame: i32, cell: f32, view: f32) -> f32 {
    let view = view.max(cell);
    let left = frame as f32 * cell;
    if left < x {
        left
    } else if left + cell > x + view {
        max.min(left + cell - view)
    } else {
        x
    }
}

/// `AutoScroll`: half a cell a move while a drag nears the grid's edges.
pub(crate) fn auto_scroll(p: (f32, f32), size: (f32, f32), cell: f32) -> (f32, f32) {
    let dx = if p.0 < HEADER_WIDTH + 8.0 {
        -cell / 2.0
    } else if p.0 > size.0 - 8.0 {
        cell / 2.0
    } else {
        0.0
    };
    let dy = if p.1 < TOP_HEIGHT + 4.0 && p.1 > TOP_HEIGHT - 2.0 {
        -cell / 2.0
    } else if p.1 > size.1 - 6.0 {
        cell / 2.0
    } else {
        0.0
    };
    (dx, dy)
}

impl PixelEditorWindow {
    /// A point of the window in the grid's coordinates.
    pub(crate) fn grid_point(&self, at: Point<Pixels>) -> (f32, f32) {
        let origin = self.timeline.scroll.bounds().origin;
        (f32::from(at.x - origin.x), f32::from(at.y - origin.y))
    }

    /// `OnPointerPressed`.
    pub(crate) fn grid_press(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(sprite) = self.editor.sprite() else { return };
        let p = self.grid_point(e.position);
        let cell = self.editor.settings.timeline_cell_size as f32;
        let (row, frame) = hit(p, self.timeline.scroll.get(), cell);
        let rows: Vec<_> = sprite.root().rows(false).iter().map(|l| l.id).collect();
        let layer = (row >= 0).then(|| rows.get(row as usize).copied()).flatten();
        let valid_frame = frame >= 0 && frame < sprite.frame_count();
        let right = e.button == MouseButton::Right;
        let shift = e.modifiers.shift;
        let double = e.click_count == 2;

        if p.0 < HEADER_WIDTH {
            let Some(layer) = layer else { return };
            if p.0 < 21.0 && !right {
                sharex_pixel_editor::commands::toggle_layer_visible(&mut self.editor, layer, false);
                cx.notify();
                return;
            }
            if p.0 < 38.0 && !right {
                sharex_pixel_editor::commands::toggle_layer_locked(&mut self.editor, layer);
                cx.notify();
                return;
            }
            self.editor.set_active_layer(layer);
            let is_group = self.editor.sprite().and_then(|s| s.find_layer(layer)).is_some_and(|l| l.is_group());
            if is_group && double {
                if let Some(LayerKind::Group(g)) = self.editor.sprite_mut().and_then(|s| s.find_layer_mut(layer)).map(|l| &mut l.kind) {
                    g.collapsed = !g.collapsed;
                }
            } else if double {
                cx.defer_in(window, |v, window, cx| v.execute("layer.properties", window, cx));
            } else if right {
                let ids = ["layer.properties", "", "layer.new", "layer.newGroup", "layer.duplicate", "layer.delete", "", "layer.mergeDown", "layer.flatten"];
                self.open_timeline_menu(e.position, &ids, window, cx);
            }
            cx.notify();
            return;
        }
        if !valid_frame {
            return;
        }

        if p.1 < TAG_HEIGHT {
            if !sharex_pixel_editor::commands::select_tag(&mut self.editor, frame) {
                return;
            }
            if double {
                cx.defer_in(window, |v, window, cx| v.execute("frame.tagProperties", window, cx));
            } else if right {
                self.open_timeline_menu(e.position, &["frame.tagProperties", "frame.removeTag", "", "frame.reverse", "file.export"], window, cx);
            }
            cx.notify();
            return;
        }

        let Some(sprite) = self.editor.sprite() else { return };
        let range_from = sprite.range_from();
        let inside_range = frame >= range_from && frame <= sprite.range_to();
        let on_header = p.1 < TOP_HEIGHT;
        // Pressing on the selected frames, or on a cel of them in the active layer, may start dragging them; a click
        // without a drag still selects.
        let cel_here = layer.is_some_and(|l| sprite.active_layer() == Some(l) && sprite.pixel_layer(l).is_some_and(|px| px.cels.get(frame as usize).is_some_and(Option::is_some)));
        let can_drag = !right && !shift && inside_range && (on_header || cel_here);
        if let Some(layer) = layer
            && !can_drag
        {
            self.editor.set_active_layer(layer);
        }
        if can_drag {
            let from = range_from;
            self.timeline.drag = Some(GridDrag {
                mode: if on_header { DragMode::Frames } else { DragMode::Cels },
                button: e.button,
                press: p,
                moved: false,
                press_frame: frame,
                grab_offset: frame - from,
                drop_frame: 0,
                drop_row: -1,
            });
            cx.notify();
            return;
        }
        // A right-click inside the selected range keeps the range for the menu.
        if !(right && inside_range) {
            self.editor.go_to_frame(frame, shift);
        }
        if right {
            let ids: &[&'static str] = if on_header {
                &["frame.new", "frame.newEmpty", "frame.delete", "", "frame.copy", "frame.paste", "", "frame.properties", "frame.reverse", "frame.moveLeft", "frame.moveRight", "", "frame.newTag"]
            } else {
                &["frame.new", "frame.newEmpty", "frame.delete", "", "cel.clear", "cel.link", "cel.unlink", "cel.properties", "", "frame.properties", "frame.newTag"]
            };
            self.open_timeline_menu(e.position, ids, window, cx);
            cx.notify();
            return;
        }
        if double && on_header {
            cx.defer_in(window, |v, window, cx| v.execute("frame.properties", window, cx));
            cx.notify();
            return;
        }
        self.timeline.drag = Some(GridDrag { mode: DragMode::Range, button: e.button, press: p, moved: false, press_frame: frame, grab_offset: 0, drop_frame: 0, drop_row: -1 });
        cx.notify();
    }

    /// `OnPointerMoved` while a press drags.
    pub(crate) fn grid_drag_move(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(mut drag) = self.timeline.drag else { return };
        let Some(sprite) = self.editor.sprite() else {
            self.timeline.drag = None;
            return;
        };
        let p = self.grid_point(at);
        let cell = self.editor.settings.timeline_cell_size as f32;
        let scroll = self.timeline.scroll.get();
        if drag.mode == DragMode::Range {
            let (_, frame) = hit(p, scroll, cell);
            let frame = frame.clamp(0, sprite.frame_count() - 1);
            if frame != sprite.active_frame() {
                self.editor.go_to_frame(frame, true);
                cx.notify();
            }
            return;
        }
        if !drag.moved && (p.0 - drag.press.0).abs() < DRAG_THRESHOLD && (p.1 - drag.press.1).abs() < DRAG_THRESHOLD {
            return;
        }
        drag.moved = true;
        if drag.mode == DragMode::Frames {
            // The gap between frames nearest to the pointer.
            drag.drop_frame = (((p.0 - HEADER_WIDTH + scroll.0) / cell).round() as i32).clamp(0, sprite.frame_count());
        } else {
            let (row, frame) = hit(p, scroll, cell);
            let count = sprite.range_to() - sprite.range_from() + 1;
            drag.drop_frame = (frame - drag.grab_offset).clamp(0, (sprite.frame_count() - count).max(0));
            drag.drop_row = row.clamp(0, (sprite.root().rows(false).len() as i32 - 1).max(0));
        }
        self.timeline.drag = Some(drag);
        let size = self.timeline.scroll.grid_size();
        let (dx, dy) = auto_scroll(p, size, cell);
        if dx != 0.0 || dy != 0.0 {
            self.timeline.scroll.scroll_by(dx, dy);
        }
        cx.notify();
    }

    /// `OnPointerReleased`: a press on the selected frames without a drag selects just that frame; a drag drops them,
    /// copying them with Ctrl.
    pub(crate) fn grid_release(&mut self, ctrl: bool, cx: &mut Context<Self>) {
        let Some(drag) = self.timeline.drag.take() else { return };
        cx.notify();
        if self.editor.sprite().is_none() || drag.mode == DragMode::Range {
            return;
        }
        if !drag.moved {
            self.editor.go_to_frame(drag.press_frame, false);
            return;
        }
        match drag.mode {
            DragMode::Frames => sharex_pixel_editor::commands::drop_frames(&mut self.editor, drag.drop_frame, ctrl),
            _ => {
                if drag.drop_row >= 0 {
                    sharex_pixel_editor::commands::drop_cels(&mut self.editor, drag.drop_row as usize, drag.drop_frame, ctrl);
                }
            }
        }
    }

    /// `OnPointerCaptureLost`: the button came up away from the window, or the grid went: a drag ends without its drop.
    pub(crate) fn grid_drag_lost(&mut self, cx: &mut Context<Self>) {
        if self.timeline.drag.take().is_some() {
            cx.notify();
        }
    }

    /// `OpenMenu`: the commands `ids` ("" a separator) with their gestures, enabled as they can run now, at the pointer.
    fn open_timeline_menu(&mut self, at: Point<Pixels>, ids: &[&'static str], window: &mut Window, cx: &mut Context<Self>) {
        let host = self.command_host();
        let view = cx.entity().downgrade();
        let handle = window.window_handle();
        let entries: Vec<FlyoutEntry> = ids
            .iter()
            .filter_map(|&id| {
                if id.is_empty() {
                    return Some(FlyoutEntry::Separator);
                }
                let command = commands::get(id)?;
                let view = view.clone();
                let run = move |cx: &mut gpui::App| {
                    let view = view.clone();
                    cx.defer(move |cx| {
                        let _ = handle.update(cx, |_, window, cx| {
                            let _ = view.update(cx, |v, cx| {
                                v.timeline.menu = None;
                                v.execute(id, window, cx);
                                cx.notify();
                            });
                        });
                    });
                };
                let mut entry = FlyoutEntry::item(command.text(), "", run).enabled(commands::can_execute(id, &self.editor, host));
                if let Some(gesture) = commands::menu_gesture(id, &self.editor.settings) {
                    entry = entry.gesture(sharex_photo_editor_ui::commands::display(&gesture));
                }
                Some(entry)
            })
            .collect();
        let entries = Rc::new(entries);
        let look = chrome::menu_look(cx);
        let close = cx.entity().downgrade();
        let menu = cx.new(move |_| {
            FlyoutMenu::new("px-timeline-menu", move |_| entries.iter().cloned().collect(), move |_, cx| {
                let _ = close.update(cx, |v, cx| {
                    v.timeline.menu = None;
                    cx.notify();
                });
            })
            .look(look)
            .priority(4)
        });
        self.timeline.menu = Some((at, menu));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_point_hits_a_row_and_frame_or_the_headers() {
        // Cells of 24 below the 36 high numbers and right of the 176 wide names.
        assert_eq!(hit((176.0, 36.0), (0.0, 0.0), 24.0), (0, 0));
        assert_eq!(hit((200.0, 59.9), (0.0, 0.0), 24.0), (0, 1));
        assert_eq!(hit((100.0, 20.0), (0.0, 0.0), 24.0), (-1, -1));
        // Scrolled by two cells.
        assert_eq!(hit((180.0, 40.0), (48.0, 24.0), 24.0), (1, 2));
    }

    #[test]
    fn scrolling_to_a_frame_brings_it_into_view() {
        assert_eq!(scroll_to_frame(0.0, 1000.0, 2, 24.0, 240.0), 0.0);
        assert_eq!(scroll_to_frame(0.0, 1000.0, 20, 24.0, 240.0), 21.0 * 24.0 - 240.0);
        assert_eq!(scroll_to_frame(300.0, 1000.0, 3, 24.0, 240.0), 72.0);
        // Never past the end.
        assert_eq!(scroll_to_frame(0.0, 100.0, 50, 24.0, 240.0), 100.0);
    }

    #[test]
    fn a_drag_near_the_edges_scrolls() {
        assert_eq!(auto_scroll((180.0, 100.0), (600.0, 200.0), 24.0), (-12.0, 0.0));
        assert_eq!(auto_scroll((595.0, 196.0), (600.0, 200.0), 24.0), (12.0, 12.0));
        assert_eq!(auto_scroll((300.0, 37.0), (600.0, 200.0), 24.0), (0.0, -12.0));
        assert_eq!(auto_scroll((300.0, 100.0), (600.0, 200.0), 24.0), (0.0, 0.0));
    }
}
