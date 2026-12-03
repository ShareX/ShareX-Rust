//! The properties dialogs (`UI/Dialogs/SpriteDialogs.cs`: `LayerPropertiesAsync`, `FramePropertiesAsync`,
//! `CelPropertiesAsync`, `TagAsync`, and `SliceDialog`) on the shared form kit, and the dialogs the tools ask for.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui::{Context, SharedString, Window};
use sharex_l10n::{pixel_editor as s, tr};
use sharex_photo_editor_ui::dialogs;
use sharex_photo_editor_ui::form::FormView;
use sharex_pixel_editor::commands::{LayerProperties, SliceProperties, TAG_COLORS, TagProperties};
use sharex_pixel_editor::editor::EditorRequest;
use sharex_pixel_editor::layers::{BlendMode, TagDirection};
use sharex_pixel_editor::Sprite;

use crate::window::PixelEditorWindow;

/// `Form.Number`'s box: 124 wide with the spinner.
const NUMBER_WIDTH: f32 = 124.0;

/// A command's text without its "...".
fn title(key: sharex_l10n::Key) -> String {
    tr(key).replace("...", "")
}

/// `EnumNames.Directions`.
fn directions() -> Vec<(SharedString, TagDirection)> {
    vec![
        (tr(s::Direction_Forward).into(), TagDirection::Forward),
        (tr(s::Direction_Reverse).into(), TagDirection::Reverse),
        (tr(s::Direction_PingPong).into(), TagDirection::PingPong),
        (tr(s::Direction_PingPongReverse).into(), TagDirection::PingPongReverse),
    ]
}

/// `Math.Round(opacity * 100 / 255.0)`, ties to even.
fn percent_of(opacity: i32) -> i32 {
    (opacity as f64 * 100.0 / 255.0).round_ties_even() as i32
}

impl PixelEditorWindow {
    /// A form dialog over this window: `done` runs on the window when OK is pressed, `cancelled` otherwise.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn properties_dialog(
        &mut self,
        title: String,
        width: f32,
        build: impl FnOnce(&mut FormView, &mut Window, &mut Context<FormView>) + 'static,
        done: impl FnOnce(&mut PixelEditorWindow, &mut Window, &mut Context<PixelEditorWindow>) + 'static,
        cancelled: impl FnOnce(&mut PixelEditorWindow, &mut Window, &mut Context<PixelEditorWindow>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let owner = window.window_handle();
        let view = cx.entity().downgrade();
        dialogs::show(
            owner,
            title,
            move |window, cx| FormView::build(window, cx, build).into(),
            width,
            None,
            move |ok, cx| {
                let _ = owner.update(cx, |_, window, cx| {
                    let _ = view.update(cx, |v, cx| {
                        if ok { done(v, window, cx) } else { cancelled(v, window, cx) }
                        cx.notify();
                    });
                });
            },
            cx,
        );
    }

    /// `LayerPropertiesAsync`: the active layer's name, opacity, blend mode, visibility and lock.
    pub(crate) fn layer_properties_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(sprite) = self.editor.sprite() else { return };
        let Some(layer) = sprite.active_layer().and_then(|l| sprite.find_layer(l)) else { return };
        let (id, view_id) = (layer.id, self.editor.view().map(|v| v.id()));
        let name = Rc::new(RefCell::new(layer.name.clone()));
        let opacity = Rc::new(Cell::new(percent_of(layer.opacity)));
        let blend = Rc::new(Cell::new(BlendMode::ALL.iter().position(|&b| b == layer.blend).unwrap_or(0)));
        let (visible, locked) = (Rc::new(Cell::new(layer.visible)), Rc::new(Cell::new(layer.locked)));
        let (n, o, b, vi, lo) = (name.clone(), opacity.clone(), blend.clone(), visible.clone(), locked.clone());
        let build = move |form: &mut FormView, window: &mut Window, cx: &mut Context<FormView>| {
            form.text(tr(s::Dialog_Name), n, window, cx);
            form.slider(tr(s::Options_Opacity), 0, 100, o, window, cx);
            form.combo(tr(s::Dialog_BlendMode), crate::layers_panel::BLEND_NAMES.iter().map(|&k| SharedString::from(tr(k))).collect(), b);
            form.check(tr(s::Command_LayerVisible), vi);
            form.check(tr(s::Command_LayerLock), lo);
        };
        self.properties_dialog(title(s::Command_LayerProperties), 380.0, build, move |v, _, cx| {
            if v.editor.view().map(|v| v.id()) != view_id {
                return;
            }
            let p = LayerProperties {
                name: name.borrow().clone(),
                opacity: opacity.get(),
                blend: BlendMode::ALL.get(blend.get()).copied().unwrap_or(BlendMode::Normal),
                visible: visible.get(),
                locked: locked.get(),
            };
            sharex_pixel_editor::commands::set_layer_properties(&mut v.editor, id, &p);
            v.after_tool(cx);
        }, |_, _, _| {}, window, cx);
    }

    /// `FramePropertiesAsync`: the selected frames' duration, or every frame's.
    pub(crate) fn frame_properties_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(sprite) = self.editor.sprite() else { return };
        let (from, to) = (sprite.range_from(), sprite.range_to());
        let view_id = self.editor.view().map(|v| v.id());
        let duration = Rc::new(Cell::new(sprite.frames[sprite.active_frame() as usize].duration));
        let all = Rc::new(Cell::new(false));
        let note = if from == to {
            tr(s::Dialog_FrameNumber).replace("{0}", &(from + 1).to_string())
        } else {
            tr(s::Dialog_FrameRange).replace("{0}", &(from + 1).to_string()).replace("{1}", &(to + 1).to_string())
        };
        let (d, a) = (duration.clone(), all.clone());
        let build = move |form: &mut FormView, window: &mut Window, cx: &mut Context<FormView>| {
            form.note(note);
            form.number(tr(s::Dialog_DurationMs), 1, 65535, d, 10, NUMBER_WIDTH, true, window, cx);
            form.check(tr(s::Dialog_AllFrames), a);
        };
        self.properties_dialog(title(s::Command_FrameProperties), 340.0, build, move |v, _, cx| {
            if v.editor.view().map(|v| v.id()) != view_id {
                return;
            }
            let count = v.editor.sprite().map_or(1, |s| s.frame_count());
            let (from, to) = if all.get() { (0, count - 1) } else { (from, to) };
            sharex_pixel_editor::commands::set_frame_duration(&mut v.editor, from, to, duration.get());
            v.after_tool(cx);
        }, |_, _, _| {}, window, cx);
    }

    /// `CelPropertiesAsync`: the active cel's opacity, drawn as it changes; OK records it, Cancel puts it back
    /// (`RevertEdit`).
    pub(crate) fn cel_properties_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(sprite) = self.editor.sprite() else { return };
        let (Some(layer), frame) = (sprite.active_layer(), sprite.active_frame()) else { return };
        let Some(cel) = sprite.get_cel(layer, frame) else { return };
        let view_id = self.editor.view().map(|v| v.id());
        let opacity = Rc::new(Cell::new(percent_of(cel.opacity)));
        let (o, preview) = (opacity.clone(), opacity.clone());
        let owner = cx.entity().downgrade();
        let build = move |form: &mut FormView, window: &mut Window, cx: &mut Context<FormView>| {
            form.slider(tr(s::Options_Opacity), 0, 100, o, window, cx);
            // `Changed`: the cel is drawn at the new opacity.
            form.on_any_change(move |_, _, cx| {
                let percent = preview.get();
                let _ = owner.update(cx, |v, cx| {
                    if let Some(id) = view_id {
                        sharex_pixel_editor::commands::preview_cel_opacity(&mut v.editor, id, layer, frame, percent);
                        cx.notify();
                    }
                });
            });
        };
        let name = title(s::Command_CelProperties);
        // On the sprite the dialog was opened for, even when another is active by now: the preview is recorded on
        // OK and taken back on Cancel.
        self.properties_dialog(name.clone(), 360.0, build, move |v, _, cx| {
            if let Some(id) = view_id {
                v.editor.commit_in(id, &name);
                v.after_tool(cx);
            }
        }, move |v, _, cx| {
            if let Some(id) = view_id {
                v.editor.revert_in(id);
                v.after_tool(cx);
            }
        }, window, cx);
    }

    /// `TagAsync`: a new tag over the selected frames, or the tag at the active frame edited.
    pub(crate) fn tag_dialog(&mut self, edit: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(sprite) = self.editor.sprite() else { return };
        let index = if edit { sprite.tag_at(sprite.active_frame()).and_then(|t| sprite.tags.iter().position(|x| x == t)) } else { None };
        if edit && index.is_none() {
            return;
        }
        let existing = index.map(|i| sprite.tags[i].clone());
        let frames = sprite.frame_count();
        let view_id = self.editor.view().map(|v| v.id());
        let name = Rc::new(RefCell::new(existing.as_ref().map_or_else(|| tr(s::Tag_DefaultName).replace("{0}", &(sprite.tags.len() + 1).to_string()), |t| t.name.clone())));
        let from = Rc::new(Cell::new(existing.as_ref().map_or(sprite.range_from(), |t| t.from) + 1));
        let to = Rc::new(Cell::new(existing.as_ref().map_or(sprite.range_to(), |t| t.to) + 1));
        let direction = Rc::new(Cell::new(directions().iter().position(|(_, d)| Some(*d) == existing.as_ref().map(|t| t.direction)).unwrap_or(0)));
        let repeat = Rc::new(Cell::new(existing.as_ref().map_or(1, |t| t.repeat.max(1))));
        let color = Rc::new(Cell::new(existing.as_ref().map_or(TAG_COLORS[sprite.tags.len() % TAG_COLORS.len()], |t| t.color)));
        let (n, f, t, d, r, c) = (name.clone(), from.clone(), to.clone(), direction.clone(), repeat.clone(), color.clone());
        let build = move |form: &mut FormView, window: &mut Window, cx: &mut Context<FormView>| {
            form.text(tr(s::Dialog_Name), n, window, cx);
            form.number(tr(s::Dialog_FromFrame), 1, frames, f, 1, NUMBER_WIDTH, true, window, cx);
            form.number(tr(s::Dialog_ToFrame), 1, frames, t, 1, NUMBER_WIDTH, true, window, cx);
            form.combo(tr(s::Dialog_Direction), directions().into_iter().map(|(t, _)| t).collect(), d);
            form.number(tr(s::Dialog_Repeat), 1, 99, r, 1, NUMBER_WIDTH, true, window, cx);
            form.color(tr(s::Dialog_Color), c);
        };
        let name_of = if edit { title(s::Command_TagProperties) } else { title(s::Command_NewTag) };
        let history = name_of.clone();
        self.properties_dialog(name_of, 380.0, build, move |v, _, cx| {
            if v.editor.view().map(|v| v.id()) != view_id {
                return;
            }
            let p = TagProperties {
                name: name.borrow().clone(),
                from: from.get(),
                to: to.get(),
                direction: directions().get(direction.get()).map_or(TagDirection::Forward, |(_, d)| *d),
                repeat: repeat.get(),
                color: color.get(),
            };
            sharex_pixel_editor::commands::set_tag(&mut v.editor, index, &p, &history);
            v.after_tool(cx);
        }, |_, _, _| {}, window, cx);
    }

    /// `SliceDialog`: slice `index`'s name, colour, bounds, 9-slice centre and pivot, applied while the sprite's
    /// slice list is still `list`.
    pub(crate) fn slice_dialog(&mut self, index: usize, list: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(sprite) = self.editor.sprite() else { return };
        if sprite.slice_list_id() != list {
            return;
        }
        let Some(slice) = sprite.slices.get(index).cloned() else { return };
        let view_id = self.editor.view().map(|v| v.id());
        let b = slice.bounds;
        let (bw, bh) = (b.width(), b.height());
        let center = slice.center.map(|c| (c.left, c.top, c.width(), c.height())).unwrap_or(((bw / 3).max(0), (bh / 3).max(0), (bw - bw / 3 * 2).max(1), (bh - bh / 3 * 2).max(1)));
        let pivot = slice.pivot.map(|p| (p.x, p.y)).unwrap_or((bw / 2, bh));
        let name = Rc::new(RefCell::new(slice.name.clone()));
        let color = Rc::new(Cell::new(slice.color));
        let cell = |v: i32| Rc::new(Cell::new(v));
        let (x, y, w, h) = (cell(b.left), cell(b.top), cell(bw), cell(bh));
        let nine = Rc::new(Cell::new(slice.center.is_some()));
        let (cx_, cy_, cw, ch) = (cell(center.0), cell(center.1), cell(center.2), cell(center.3));
        let has_pivot = Rc::new(Cell::new(slice.pivot.is_some()));
        let (px_, py_) = (cell(pivot.0), cell(pivot.1));
        let rows = (name.clone(), color.clone(), x.clone(), y.clone(), w.clone(), h.clone(), nine.clone(), cx_.clone(), cy_.clone(), cw.clone(), ch.clone(), has_pivot.clone(), px_.clone(), py_.clone());
        let build = move |form: &mut FormView, window: &mut Window, cx: &mut Context<FormView>| {
            let (n, c, x, y, w, h, nine, cx_, cy_, cw, ch, hp, px_, py_) = rows;
            let max = Sprite::MAX_SIZE;
            form.text(tr(s::Dialog_Name), n, window, cx);
            form.color(tr(s::Dialog_Color), c);
            form.number("X", -max, max, x, 1, NUMBER_WIDTH, true, window, cx);
            form.number("Y", -max, max, y, 1, NUMBER_WIDTH, true, window, cx);
            form.number(tr(s::Options_Width), 1, max, w, 1, NUMBER_WIDTH, true, window, cx);
            form.number(tr(s::Options_Height), 1, max, h, 1, NUMBER_WIDTH, true, window, cx);
            form.check(tr(s::Slice_NineSlice), nine);
            form.number(tr(s::Slice_CenterX), 0, max, cx_, 1, NUMBER_WIDTH, true, window, cx);
            form.number(tr(s::Slice_CenterY), 0, max, cy_, 1, NUMBER_WIDTH, true, window, cx);
            form.number(tr(s::Slice_CenterWidth), 1, max, cw, 1, NUMBER_WIDTH, true, window, cx);
            form.number(tr(s::Slice_CenterHeight), 1, max, ch, 1, NUMBER_WIDTH, true, window, cx);
            form.check(tr(s::Slice_Pivot), hp);
            form.number(tr(s::Slice_PivotX), -max, max, px_, 1, NUMBER_WIDTH, true, window, cx);
            form.number(tr(s::Slice_PivotY), -max, max, py_, 1, NUMBER_WIDTH, true, window, cx);
            form.note(tr(s::Slice_Note));
        };
        self.properties_dialog(tr(s::Slice_Properties).to_owned(), 380.0, build, move |v, _, cx| {
            if v.editor.view().map(|v| v.id()) != view_id {
                return;
            }
            let p = SliceProperties {
                name: name.borrow().clone(),
                color: color.get(),
                bounds: (x.get(), y.get(), w.get(), h.get()),
                center: nine.get().then(|| (cx_.get(), cy_.get(), cw.get(), ch.get())),
                pivot: has_pivot.get().then(|| (px_.get(), py_.get())),
            };
            sharex_pixel_editor::commands::set_slice_properties(&mut v.editor, index, list, &p);
            v.after_tool(cx);
        }, |_, _, _| {}, window, cx);
    }

    /// The dialogs the tools asked for since the last frame (`EditorRequest`), opened from the window.
    pub(crate) fn open_requested_dialogs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for request in std::mem::take(&mut self.requests) {
            match request {
                EditorRequest::SliceProperties { slice, list } => cx.defer_in(window, move |v, window, cx| v.slice_dialog(slice, list, window, cx)),
                EditorRequest::TextDialog { x, y } => cx.defer_in(window, move |v, window, cx| v.text_dialog(x, y, window, cx)),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opacity_shows_as_a_rounded_percent() {
        assert_eq!(percent_of(255), 100);
        assert_eq!(percent_of(128), 50);
        assert_eq!(percent_of(0), 0);
    }
}
