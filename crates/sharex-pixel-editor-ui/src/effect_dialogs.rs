//! The dialogs of the Effects menu, the selection's Grow, Shrink and Border, and the palette's colour ramp
//! (`EditorCommands.More.cs` `RunEffect` and `RegisterEffects`, `EditorCommands.Sprite.cs` `Modify`, `palette.ramp`).
//! An effect is drawn on the sprite as its values change; OK records it, Cancel takes it back.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{Context, SharedString, Window};
use sharex_l10n::{pixel_editor as s, tr};
use sharex_photo_editor_ui::form::FormView;
use sharex_pixel_editor::selection::SelectionMask;
use sharex_pixel_editor::sprite_ops::CelScope;
use sharex_pixel_editor::{PixelBuffer, effects};

use crate::window::PixelEditorWindow;

/// `Form.Number`'s box: 124 wide with the spinner.
const NUMBER_WIDTH: f32 = 124.0;

/// An effect on one cel's pixels, with the selection's mask.
type Effect = Rc<dyn Fn(&PixelBuffer, Option<&[bool]>) -> PixelBuffer>;

/// The rows an effect adds to its form.
type Rows = Box<dyn FnOnce(&mut FormView, &mut Window, &mut Context<FormView>)>;

/// `EnumNames.Scopes`.
pub(crate) fn scopes() -> [(sharex_l10n::Key, CelScope); 4] {
    [(s::Scope_Cel, CelScope::Cel), (s::Scope_SelectedFrames, CelScope::SelectedFrames), (s::Scope_Layer, CelScope::Layer), (s::Scope_Sprite, CelScope::Sprite)]
}

/// A command's text without its "...".
fn title(key: sharex_l10n::Key) -> String {
    tr(key).replace("...", "")
}

fn cell<T: Copy>(value: T) -> Rc<Cell<T>> {
    Rc::new(Cell::new(value))
}

impl PixelEditorWindow {
    /// `RunEffect`: the effect's rows and Apply to (the selected frames when more than one is selected, else the cel),
    /// drawn on the sprite at once and as anything changes; OK records it when it changed something, else the sprite
    /// goes back.
    fn run_effect(&mut self, key: sharex_l10n::Key, rows: Rows, effect: Effect, window: &mut Window, cx: &mut Context<Self>) {
        let Some(sprite) = self.editor.sprite() else { return };
        if sprite.active_pixel_layer().is_none() {
            self.set_status(Some(tr(s::Status_SelectPixelLayer).to_owned()));
            return;
        }
        let Some(view_id) = self.editor.view().map(|v| v.id()) else { return };
        let scope = cell(if sprite.range_to() > sprite.range_from() { 1 } else { 0 });
        let changed = cell(false);
        // The first preview runs here, on the window being updated; later ones come from the form's changes.
        let first = scopes()[scope.get()].1;
        changed.set(sharex_pixel_editor::commands::preview_effect(&mut self.editor, view_id, first, |b, m| effect(b, m)));
        let owner = cx.entity().downgrade();
        let preview = {
            let (scope, changed) = (scope.clone(), changed.clone());
            Rc::new(move |cx: &mut gpui::App| {
                let effect = effect.clone();
                let scope = scopes()[scope.get().min(3)].1;
                let _ = owner.update(cx, |v, cx| {
                    changed.set(sharex_pixel_editor::commands::preview_effect(&mut v.editor, view_id, scope, |b, m| effect(b, m)));
                    cx.notify();
                });
            })
        };
        let build = {
            let (scope, preview) = (scope.clone(), preview.clone());
            move |form: &mut FormView, window: &mut Window, cx: &mut Context<FormView>| {
                rows(form, window, cx);
                form.combo(tr(s::Dialog_ApplyTo), scopes().iter().map(|(k, _)| SharedString::from(tr(*k))).collect(), scope);
                form.on_any_change(move |_, _, cx| preview(cx));
            }
        };
        let name = title(key);
        self.properties_dialog(name.clone(), 400.0, build, move |v, _, cx| {
            if changed.get() {
                v.editor.commit_in(view_id, &name);
            } else {
                v.editor.revert_in(view_id);
            }
            v.after_tool(cx);
        }, move |v, _, cx| {
            v.editor.revert_in(view_id);
            v.after_tool(cx);
        }, window, cx);
    }

    /// The Effects menu's dialogs (`fx.*`).
    pub(crate) fn effect_dialog(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let (foreground, background) = (self.editor.foreground(), self.editor.background());
        let (key, rows, effect): (sharex_l10n::Key, Rows, Effect) = match id {
            "fx.hueSaturation" => {
                let (hue, saturation, lightness) = (cell(0), cell(0), cell(0));
                let (h, s_, l) = (hue.clone(), saturation.clone(), lightness.clone());
                (
                    s::Command_HueSaturation,
                    Box::new(move |form, window, cx| {
                        form.slider(tr(s::Dialog_Hue), -180, 180, h, window, cx);
                        form.slider(tr(s::Dialog_Saturation), -100, 100, s_, window, cx);
                        form.slider(tr(s::Dialog_Lightness), -100, 100, l, window, cx);
                    }),
                    Rc::new(move |b, m| effects::map(b, m, |c| effects::hue_saturation(c, hue.get() as f32, saturation.get() as f32, lightness.get() as f32))),
                )
            }
            "fx.brightnessContrast" => {
                let (brightness, contrast) = (cell(0), cell(0));
                let (b_, c_) = (brightness.clone(), contrast.clone());
                (
                    s::Command_BrightnessContrast,
                    Box::new(move |form, window, cx| {
                        form.slider(tr(s::Dialog_Brightness), -100, 100, b_, window, cx);
                        form.slider(tr(s::Dialog_Contrast), -100, 100, c_, window, cx);
                    }),
                    Rc::new(move |b, m| effects::map(b, m, |c| effects::brightness_contrast(c, brightness.get() as f32, contrast.get() as f32))),
                )
            }
            "fx.posterize" => {
                let levels = cell(4);
                let l = levels.clone();
                (
                    s::Command_Posterize,
                    Box::new(move |form, window, cx| {
                        form.slider(tr(s::Dialog_Levels), 2, 32, l, window, cx);
                    }),
                    Rc::new(move |b, m| effects::map(b, m, |c| effects::posterize(c, levels.get()))),
                )
            }
            "fx.replaceColor" => {
                let (from, to, tolerance) = (cell(foreground), cell(background), cell(0));
                let (f, t, tol) = (from.clone(), to.clone(), tolerance.clone());
                (
                    s::Command_ReplaceColor,
                    Box::new(move |form, window, cx| {
                        form.color(tr(s::Dialog_From), f);
                        form.color(tr(s::Dialog_To), t);
                        form.slider(tr(s::Options_Tolerance), 0, 255, tol, window, cx);
                    }),
                    Rc::new(move |b, m| effects::replace_color(b, m, from.get(), to.get(), tolerance.get())),
                )
            }
            "fx.outline" => {
                let (color, inside, corners) = (cell(foreground), cell(false), cell(false));
                let (c_, i, co) = (color.clone(), inside.clone(), corners.clone());
                (
                    s::Command_Outline,
                    Box::new(move |form, _, _| {
                        form.color(tr(s::Dialog_Color), c_);
                        form.check(tr(s::Dialog_OutlineInside), i);
                        form.check(tr(s::Dialog_OutlineCorners), co);
                    }),
                    Rc::new(move |b, m| effects::outline(b, m, color.get(), inside.get(), corners.get())),
                )
            }
            "fx.dropShadow" => {
                let (color, dx, dy) = (cell(0x8000_0000u32), cell(1), cell(1));
                let (c_, x, y) = (color.clone(), dx.clone(), dy.clone());
                (
                    s::Command_DropShadow,
                    Box::new(move |form, window, cx| {
                        form.color(tr(s::Dialog_Color), c_);
                        form.number(tr(s::Dialog_OffsetX), -64, 64, x, 1, NUMBER_WIDTH, true, window, cx);
                        form.number(tr(s::Dialog_OffsetY), -64, 64, y, 1, NUMBER_WIDTH, true, window, cx);
                    }),
                    Rc::new(move |b, m| effects::drop_shadow(b, m, color.get(), dx.get(), dy.get())),
                )
            }
            "fx.gradientMap" => {
                let palette = self.editor.sprite().map(|s| s.palette.clone()).unwrap_or_default();
                let (use_palette, dark, light, steps, reverse) = (cell(0usize), cell(foreground), cell(background), cell(6), cell(false));
                let (u, d, l, st, r) = (use_palette.clone(), dark.clone(), light.clone(), steps.clone(), reverse.clone());
                (
                    s::Command_GradientMap,
                    Box::new(move |form, window, cx| {
                        form.note(tr(s::Dialog_GradientMap_Note));
                        form.combo(tr(s::Dialog_GradientMapColors), vec![tr(s::Dialog_GradientMapColorsGradient).into(), tr(s::Dialog_GradientMapColorsPalette).into()], u);
                        form.color(tr(s::Dialog_GradientMapDark), d);
                        form.color(tr(s::Dialog_GradientMapLight), l);
                        form.slider(tr(s::Palette_Ramp_Steps), 2, 32, st, window, cx);
                        form.check(tr(s::Dialog_GradientMapReverse), r);
                    }),
                    Rc::new(move |b, m| {
                        let ramp = effects::gradient_ramp(&palette, use_palette.get() == 1, dark.get(), light.get(), steps.get(), reverse.get());
                        effects::gradient_map(b, m, &ramp)
                    }),
                )
            }
            "fx.alphaThreshold" => {
                let threshold = cell(128);
                let t = threshold.clone();
                (
                    s::Command_AlphaThreshold,
                    Box::new(move |form, window, cx| {
                        form.note(tr(s::Dialog_AlphaThreshold_Note));
                        form.slider(tr(s::Dialog_Threshold), 1, 255, t, window, cx);
                    }),
                    Rc::new(move |b, m| effects::alpha_threshold(b, m, threshold.get())),
                )
            }
            _ => return,
        };
        self.run_effect(key, rows, effect, window, cx);
    }

    /// `Modify`: Grow, Shrink or Border the selection by the pixels asked; a selection grown or shrunk to nothing is
    /// dropped.
    pub(crate) fn modify_selection_dialog(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let key = match id {
            "select.grow" => s::Command_GrowSelection,
            "select.shrink" => s::Command_ShrinkSelection,
            "select.border" => s::Command_BorderSelection,
            _ => return,
        };
        let id = id.to_owned();
        let amount = cell(1);
        let a = amount.clone();
        let build = move |form: &mut FormView, window: &mut Window, cx: &mut Context<FormView>| {
            form.number(tr(s::Dialog_Pixels), 1, 256, a, 1, NUMBER_WIDTH, true, window, cx);
        };
        self.form_dialog(title(key), 300.0, None, build, move |v, _, cx| {
            let Some(selection) = v.editor.sprite().and_then(|s| s.selection.clone()) else { return };
            v.editor.set_selection(modified(&selection, &id, amount.get()));
            v.after_tool(cx);
        }, window, cx);
    }

    /// `palette.ramp`: how many steps from the foreground to the background colour; their colours the palette hasn't
    /// got go on its end.
    pub(crate) fn palette_ramp_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let steps = cell(5);
        let st = steps.clone();
        let build = move |form: &mut FormView, window: &mut Window, cx: &mut Context<FormView>| {
            form.note(tr(s::Palette_Ramp_Note));
            form.number(tr(s::Palette_Ramp_Steps), 3, 32, st, 1, NUMBER_WIDTH, true, window, cx);
        };
        self.form_dialog(title(s::Palette_Ramp), 340.0, None, build, move |v, _, cx| {
            sharex_pixel_editor::commands::add_ramp(&mut v.editor, steps.get(), &title(s::Palette_Ramp));
            v.after_tool(cx);
        }, window, cx);
    }
}

/// The selection after Grow (`Grow(n)`), Shrink (`Grow(-n)`) or Border (`Border(n)`); `None` when nothing is left.
/// Border gives the same selection back when the band would be all of it.
pub(crate) fn modified(selection: &Arc<SelectionMask>, id: &str, amount: i32) -> Option<Arc<SelectionMask>> {
    match id {
        "select.grow" => selection.grow(amount, false).map(Arc::new),
        "select.shrink" => selection.grow(-amount, false).map(Arc::new),
        _ => selection.border(amount),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(size: i32, from: i32, to: i32) -> Arc<SelectionMask> {
        let data = (0..size * size).map(|i| (from..to).contains(&(i % size)) && (from..to).contains(&(i / size))).collect();
        Arc::new(SelectionMask::new(size, size, data))
    }

    #[test]
    fn grow_shrink_and_border_change_the_selection_as_csharp_does() {
        let sel = square(8, 2, 6);
        let count = |m: &Option<Arc<SelectionMask>>| m.as_ref().map_or(0, |m| (0..64).filter(|&i| m.get(i % 8, i / 8)).count());
        assert_eq!(count(&modified(&sel, "select.grow", 1)), 32);
        assert_eq!(count(&modified(&sel, "select.shrink", 1)), 4);
        assert!(modified(&sel, "select.shrink", 2).is_none());
        assert_eq!(count(&modified(&sel, "select.border", 1)), 12);
        // A band as wide as the selection: the same selection, which changes nothing.
        let same = modified(&sel, "select.border", 2).unwrap();
        assert!(Arc::ptr_eq(&same, &sel));
    }

    #[test]
    fn the_scopes_are_csharps_in_order() {
        let order: Vec<CelScope> = scopes().iter().map(|(_, s)| *s).collect();
        assert_eq!(order, [CelScope::Cel, CelScope::SelectedFrames, CelScope::Layer, CelScope::Sprite]);
    }
}
