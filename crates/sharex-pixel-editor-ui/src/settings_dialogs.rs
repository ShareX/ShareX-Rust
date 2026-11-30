//! The settings dialogs (`UI/Dialogs/SpriteDialogs.cs`: `OnionSettingsAsync`, `GridSettingsAsync`, `SymmetryAxisAsync`,
//! and `PreferencesDialog`) on the shared form kit. The first three show their changes as they're made and put the old
//! values back on Cancel.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{Context, SharedString, WeakEntity, Window};
use sharex_l10n::{pixel_editor as s, tr};
use sharex_photo_editor_ui::form::FormView;
use sharex_pixel_editor::argb;
use sharex_pixel_editor::settings::EditorSettings;

use crate::window::PixelEditorWindow;

/// `Form.Number`'s box: 124 wide with the spinner.
const NUMBER_WIDTH: f32 = 124.0;

/// `PreferencesDialog.Checkers`: the checker presets' colours.
const CHECKERS: [(&str, &str); 5] = [("#8C8C8C", "#A6A6A6"), ("#FFFFFF", "#CCCCCC"), ("#3A3A3A", "#4A4A4A"), ("#000000", "#1A1A1A"), ("#FFFFFF", "#FFFFFF")];

/// A command's text without its "...".
fn title(key: sharex_l10n::Key) -> String {
    tr(key).replace("...", "")
}

/// The onion skin's settings (`(OnionSkin, OnionPrevious, OnionNext, OnionOpacity, OnionTint, OnionTagOnly, OnionLoop)`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Onion {
    pub on: bool,
    pub previous: i32,
    pub next: i32,
    pub opacity: i32,
    pub tint: bool,
    pub tag_only: bool,
    pub looped: bool,
}

impl Onion {
    pub(crate) fn of(s: &EditorSettings) -> Onion {
        Onion { on: s.onion_skin, previous: s.onion_previous, next: s.onion_next, opacity: s.onion_opacity, tint: s.onion_tint, tag_only: s.onion_tag_only, looped: s.onion_loop }
    }

    pub(crate) fn apply(self, s: &mut EditorSettings) {
        (s.onion_skin, s.onion_previous, s.onion_next, s.onion_opacity, s.onion_tint, s.onion_tag_only, s.onion_loop) = (self.on, self.previous, self.next, self.opacity, self.tint, self.tag_only, self.looped);
    }
}

/// Runs `f` on the editor window from a dialog's change, and redraws it.
fn on_editor(owner: &WeakEntity<PixelEditorWindow>, cx: &mut gpui::App, f: impl FnOnce(&mut PixelEditorWindow)) {
    let _ = owner.update(cx, |v, cx| {
        f(v);
        cx.notify();
    });
}

impl PixelEditorWindow {
    /// `OnionSettingsAsync`: the onion skin's settings, shown as they change; Cancel puts them back.
    pub(crate) fn onion_settings_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let before = Onion::of(&self.editor.settings);
        let on = Rc::new(Cell::new(before.on));
        let (previous, next, opacity) = (Rc::new(Cell::new(before.previous)), Rc::new(Cell::new(before.next)), Rc::new(Cell::new(before.opacity)));
        let (tint, tag_only, looped) = (Rc::new(Cell::new(before.tint)), Rc::new(Cell::new(before.tag_only)), Rc::new(Cell::new(before.looped)));
        let owner = cx.entity().downgrade();
        let build = move |form: &mut FormView, window: &mut Window, cx: &mut Context<FormView>| {
            form.check(tr(s::Command_OnionSkin), on.clone());
            form.number(tr(s::Dialog_OnionPrevious), 0, 5, previous.clone(), 1, NUMBER_WIDTH, true, window, cx);
            form.number(tr(s::Dialog_OnionNext), 0, 5, next.clone(), 1, NUMBER_WIDTH, true, window, cx);
            form.slider(tr(s::Options_Opacity), 5, 100, opacity.clone(), window, cx);
            form.check(tr(s::Dialog_OnionTint), tint.clone());
            form.check(tr(s::Dialog_OnionTagOnly), tag_only.clone());
            form.check(tr(s::Dialog_OnionLoop), looped.clone());
            form.on_any_change(move |_, _, cx| {
                let now = Onion { on: on.get(), previous: previous.get(), next: next.get(), opacity: opacity.get(), tint: tint.get(), tag_only: tag_only.get(), looped: looped.get() };
                on_editor(&owner, cx, |v| {
                    now.apply(&mut v.editor.settings);
                    v.editor.invalidate_canvas(None);
                });
            });
        };
        self.properties_dialog(title(s::Command_OnionSettings), 380.0, build, |_, _, _| {}, move |v, _, _| {
            before.apply(&mut v.editor.settings);
            v.editor.invalidate_canvas(None);
        }, window, cx);
    }

    /// `GridSettingsAsync`: the grid shown while the dialog is open, its size and colour as they change; Cancel puts
    /// them back.
    pub(crate) fn grid_settings_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let set = &self.editor.settings;
        let before = (set.show_grid, set.grid_width, set.grid_height, set.grid_color.clone());
        let show = Rc::new(Cell::new(true));
        let (width, height) = (Rc::new(Cell::new(set.grid_width)), Rc::new(Cell::new(set.grid_height)));
        let color = Rc::new(Cell::new(EditorSettings::parse_color(&set.grid_color, 0xFF00_A0FF)));
        // `Apply((true, ...))`: the grid shows from the start.
        self.editor.settings.show_grid = true;
        self.editor.invalidate_overlay();
        let owner = cx.entity().downgrade();
        let build = move |form: &mut FormView, window: &mut Window, cx: &mut Context<FormView>| {
            form.check(tr(s::Command_Grid), show.clone());
            form.number(tr(s::Options_Width), 1, 1024, width.clone(), 1, NUMBER_WIDTH, true, window, cx);
            form.number(tr(s::Options_Height), 1, 1024, height.clone(), 1, NUMBER_WIDTH, true, window, cx);
            form.color(tr(s::Dialog_Color), color.clone());
            form.on_any_change(move |_, _, cx| {
                let (sh, w, h, c) = (show.get(), width.get(), height.get(), color.get());
                on_editor(&owner, cx, |v| {
                    let set = &mut v.editor.settings;
                    (set.show_grid, set.grid_width, set.grid_height, set.grid_color) = (sh, w, h, format!("#{}", argb::to_hex(c)));
                    v.editor.invalidate_overlay();
                });
            });
        };
        self.properties_dialog(title(s::Command_GridSettings), 340.0, build, |_, _, _| {}, move |v, _, _| {
            let set = &mut v.editor.settings;
            (set.show_grid, set.grid_width, set.grid_height, set.grid_color) = before.clone();
            v.editor.invalidate_overlay();
        }, window, cx);
    }

    /// `SymmetryAxisAsync`: the view's axes in half pixels, shown as they change; Cancel puts them back.
    pub(crate) fn symmetry_axis_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = self.editor.view() else { return };
        let view_id = view.id();
        let before = (view.axis_x2, view.axis_y2);
        let (w, h) = (view.sprite.width(), view.sprite.height());
        let (x, y) = (Rc::new(Cell::new(before.0)), Rc::new(Cell::new(before.1)));
        let owner = cx.entity().downgrade();
        let build = move |form: &mut FormView, window: &mut Window, cx: &mut Context<FormView>| {
            form.note(tr(s::Dialog_SymmetryAxis_Note));
            // Half pixels, so an axis runs through a column of pixels or between two.
            form.number(tr(s::Dialog_AxisX), 0, w * 2, x.clone(), 1, NUMBER_WIDTH, true, window, cx);
            form.number(tr(s::Dialog_AxisY), 0, h * 2, y.clone(), 1, NUMBER_WIDTH, true, window, cx);
            form.on_any_change(move |_, _, cx| {
                let (ax, ay) = (x.get(), y.get());
                on_editor(&owner, cx, |v| {
                    if let Some(view) = v.editor.view_by_id_mut(view_id) {
                        (view.axis_x2, view.axis_y2) = (ax, ay);
                    }
                    v.editor.invalidate_overlay();
                });
            });
        };
        self.properties_dialog(title(s::Command_SymmetryAxis), 360.0, build, |_, _, _| {}, move |v, _, _| {
            if let Some(view) = v.editor.view_by_id_mut(view_id) {
                (view.axis_x2, view.axis_y2) = before;
            }
            v.editor.invalidate_overlay();
        }, window, cx);
    }

    /// `PreferencesDialog`: the checker, its size, the pixel grid's zoom, history states, the timeline's cell size,
    /// the brush preview, auto save and remembering the window; saved on OK.
    pub(crate) fn preferences_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let set = &self.editor.settings;
        let current = CHECKERS.iter().position(|(a, b)| *a == set.checker_color1 && *b == set.checker_color2).unwrap_or(0);
        let checker = Rc::new(Cell::new(current));
        let cell = |v: i32| Rc::new(Cell::new(v));
        let (size, grid_zoom, history, timeline, auto_save) = (cell(set.checker_size), cell(set.pixel_grid_zoom), cell(set.history_states), cell(set.timeline_cell_size), cell(set.auto_save_minutes));
        let (preview, remember) = (Rc::new(Cell::new(set.show_brush_preview)), Rc::new(Cell::new(set.remember_window_state)));
        let rows = (checker.clone(), size.clone(), grid_zoom.clone(), history.clone(), timeline.clone(), preview.clone(), auto_save.clone(), remember.clone());
        let build = move |form: &mut FormView, window: &mut Window, cx: &mut Context<FormView>| {
            let (checker, size, grid_zoom, history, timeline, preview, auto_save, remember) = rows;
            let names: Vec<SharedString> = [s::Checker_Medium, s::Checker_Light, s::Checker_Dark, s::Checker_Black, s::Checker_White].iter().map(|&k| tr(k).into()).collect();
            form.combo(tr(s::Preferences_Checker), names, checker);
            form.number(tr(s::Preferences_CheckerSize), 1, 64, size, 1, NUMBER_WIDTH, true, window, cx);
            form.number(tr(s::Preferences_PixelGridZoom), 2, 64, grid_zoom, 1, NUMBER_WIDTH, true, window, cx);
            form.number(tr(s::Preferences_HistoryStates), 10, 1000, history, 10, NUMBER_WIDTH, true, window, cx);
            form.number(tr(s::Preferences_TimelineCell), 16, 48, timeline, 1, NUMBER_WIDTH, true, window, cx);
            form.check(tr(s::Command_BrushPreview), preview);
            form.number(tr(s::Preferences_AutoSave), 0, 60, auto_save, 1, NUMBER_WIDTH, true, window, cx);
            form.check(tr(s::Preferences_RememberWindow), remember);
        };
        self.properties_dialog(title(s::Command_Preferences), 420.0, build, move |v, _, cx| {
            let set = &mut v.editor.settings;
            let (c1, c2) = CHECKERS[checker.get().min(CHECKERS.len() - 1)];
            (set.checker_color1, set.checker_color2) = (c1.to_owned(), c2.to_owned());
            set.checker_size = size.get();
            set.pixel_grid_zoom = grid_zoom.get();
            set.history_states = history.get();
            set.timeline_cell_size = timeline.get();
            set.show_brush_preview = preview.get();
            set.remember_window_state = remember.get();
            set.auto_save_minutes = auto_save.get();
            let states = set.history_states;
            for i in 0..v.editor.views().len() {
                if let Some(id) = v.editor.views().get(i).map(|view| view.id())
                    && let Some(view) = v.editor.view_by_id_mut(id)
                {
                    view.sprite.history_mut().set_max_states(states);
                }
            }
            v.save_settings();
            v.restart_auto_save(cx);
            v.editor.invalidate_canvas(None);
        }, |_, _, _| {}, window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_onion_settings_round_trip() {
        let mut s = EditorSettings::default();
        let o = Onion { on: true, previous: 2, next: 3, opacity: 40, tint: false, tag_only: true, looped: true };
        o.apply(&mut s);
        assert_eq!(Onion::of(&s), o);
    }
}
