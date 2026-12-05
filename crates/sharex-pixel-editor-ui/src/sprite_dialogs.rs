//! The sprite dialogs (`UI/Dialogs/SpriteDialogs.cs`) on the Photo editor's form kit ([`sharex_photo_editor_ui::form`],
//! as the C# `Form` wraps its `DialogBuilder`): New Sprite, Sprite Size, Canvas Size, Reduce Colours and Remap to
//! Palette. Each opens over the window and does its work when OK is pressed, on the sprite it was opened for.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{AnyElement, Context, IntoElement, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window, div, px};
use sharex_l10n::{pixel_editor as s, tr};
use sharex_photo_editor_ui::form::FormView;
use sharex_photo_editor_ui::{controls, dialogs};
use sharex_pixel_editor::effects::ResizeMethod;
use sharex_pixel_editor::palettes::{self, RemapDither};
use sharex_pixel_editor::Sprite;
use sharex_theme::photo_editor::colors as c;
use sharex_ui::hsla;

use crate::window::PixelEditorWindow;

/// `Form.Number`'s box: 124 wide with the spinner (`ShowButtonSpinner = true`).
const NUMBER_WIDTH: f32 = 124.0;

/// `NewSpriteDialog.Sizes`.
const PRESETS: [(i32, i32); 8] = [(16, 16), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256), (320, 180), (640, 360)];

/// `EnumNames.ResizeMethods`.
fn resize_methods() -> Vec<(SharedString, ResizeMethod)> {
    vec![(tr(s::Resize_Nearest).into(), ResizeMethod::Nearest), (tr(s::Resize_PixelArt).into(), ResizeMethod::PixelArtScale), (tr(s::Resize_Smooth).into(), ResizeMethod::Smooth)]
}

/// `EnumNames.RemapDithers`.
fn remap_dithers() -> Vec<(SharedString, RemapDither)> {
    vec![(tr(s::Dither_None).into(), RemapDither::None), (tr(s::Dither_Ordered).into(), RemapDither::Ordered), (tr(s::Dither_FloydSteinberg).into(), RemapDither::FloydSteinberg)]
}

/// A command's text without its "...", the title of the dialog it opens.
fn title(key: sharex_l10n::Key) -> String {
    tr(key).replace("...", "")
}

/// `ProportionalSize`: `value` scaled by `to / from`, rounded, within 1 and the most a sprite can be.
pub(crate) fn proportional(value: i32, to: i32, from: i32) -> i32 {
    ((value as f64 * to as f64 / from.max(1) as f64).round() as i32).clamp(1, Sprite::MAX_SIZE)
}

impl PixelEditorWindow {
    /// Opens a form dialog over this window and runs `done` on the window when OK is pressed.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn form_dialog(
        &mut self,
        title: String,
        width: f32,
        ok: Option<String>,
        build: impl FnOnce(&mut FormView, &mut Window, &mut Context<FormView>) + 'static,
        done: impl FnOnce(&mut PixelEditorWindow, &mut Window, &mut Context<PixelEditorWindow>) + 'static,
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
            ok,
            move |ok, cx| {
                if !ok {
                    return;
                }
                let _ = owner.update(cx, |_, window, cx| {
                    let _ = view.update(cx, |v, cx| {
                        done(v, window, cx);
                        cx.notify();
                    });
                });
            },
            cx,
        );
    }

    /// `NewSpriteDialog.ShowAsync`: the size (with the presets), frames, a transparent background and the palette,
    /// remembered for next time; Create opens the sprite.
    pub(crate) fn new_sprite_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let settings = &self.editor.settings;
        let width = Rc::new(Cell::new(settings.new_width));
        let height = Rc::new(Cell::new(settings.new_height));
        let frames = Rc::new(Cell::new(settings.new_frames.clamp(1, 999)));
        let transparent = Rc::new(Cell::new(settings.new_transparent));
        let presets: Vec<(SharedString, String)> = palettes::presets().iter().map(|p| (format!("{} ({})", p.name, p.colors.len()).into(), p.name.to_string())).collect();
        let chosen = presets.iter().position(|(_, name)| *name == settings.new_palette).unwrap_or(0);
        let palette = Rc::new(Cell::new(chosen));
        let (w, h, f, t, p) = (width.clone(), height.clone(), frames.clone(), transparent.clone(), palette.clone());
        let names: Vec<SharedString> = presets.iter().map(|(text, _)| text.clone()).collect();
        let build = move |form: &mut FormView, window: &mut Window, cx: &mut Context<FormView>| {
            let width_row = form.number(tr(s::Options_Width), 1, Sprite::MAX_SIZE, w, 1, NUMBER_WIDTH, true, window, cx);
            let height_row = form.number(tr(s::Options_Height), 1, Sprite::MAX_SIZE, h, 1, NUMBER_WIDTH, true, window, cx);
            // The presets: buttons that wrap, 4 apart, padding 7,2. Each label is as wide as Avalonia lays it out
            // (rounded up to device pixels, not to GPUI's whole logical pixels), or at 125% and 150% every button is
            // a device pixel wider than the reference's and the row drifts (#1407).
            // Each is a tab stop with the focus adorner, between Height and Frames, as the reference's buttons are.
            form.row(tr(s::Dialog_Presets), move |_, _, cx| {
                let palette = sharex_theme::photo_editor::palette(&sharex_ui::Theme::get(cx).palette);
                div()
                    .flex()
                    .flex_wrap()
                    .children(PRESETS.iter().enumerate().map(|(i, &(pw, ph))| {
                        let label = crate::start::template_label((pw, ph));
                        let button = controls::button_frame(("px-new-preset", i), label.clone(), None)
                            .child(sharex_ui::rounded_text::rounded_text(label))
                            .px(px(7.0))
                            .mr(px(4.0))
                            .mb(px(4.0))
                            .on_click(cx.listener(move |form, _, window, cx| {
                                form.set_number(width_row, pw, window, cx);
                                form.set_number(height_row, ph, window, cx);
                            }));
                        sharex_ui::focus::tab_stop(button, true, &palette)
                    }))
                    .into_any_element()
            });
            form.number(tr(s::Export_Frames), 1, 999, f, 1, NUMBER_WIDTH, true, window, cx);
            form.check(tr(s::Dialog_TransparentBackground), t);
            form.combo(tr(s::Panel_Palette), names, p);
        };
        self.form_dialog(tr(s::Dialog_NewSprite).to_owned(), 400.0, Some(tr(s::Dialog_Create).to_owned()), build, move |v, _, cx| {
            let name = presets.get(palette.get()).map(|(_, n)| n.clone()).unwrap_or_default();
            let set = &mut v.editor.settings;
            set.new_width = width.get();
            set.new_height = height.get();
            set.new_transparent = transparent.get();
            set.new_palette = name.clone();
            set.new_frames = frames.get();
            let number = v.editor.views().iter().filter(|view| view.sprite.file_path.is_none()).count() + 1;
            let title = tr(s::Sprite_Untitled).replace("{0}", &number.to_string());
            let layer = format!("{} 1", tr(s::Layer_DefaultName));
            let colors = palettes::presets().iter().find(|p| p.name == name).map(|p| p.colors.clone()).unwrap_or_default();
            let background = if transparent.get() { 0 } else { v.editor.background() };
            let sprite = sharex_pixel_editor::commands::new_sprite(width.get(), height.get(), &title, &layer, background, &colors, frames.get());
            v.open_sprite(sprite, Some(tr(s::History_New)));
            v.after_tool(cx);
        }, window, cx);
    }

    /// `SpriteSizeAsync`: the new size in pixels or percent, kept in proportion while asked, and the method.
    pub(crate) fn sprite_size_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(sprite) = self.editor.sprite() else { return };
        let (sw, sh) = (sprite.width(), sprite.height());
        let view_id = self.editor.view().map(|v| v.id());
        let width = Rc::new(Cell::new(sw));
        let height = Rc::new(Cell::new(sh));
        let percent = Rc::new(Cell::new(100));
        let keep = Rc::new(Cell::new(true));
        let method = Rc::new(Cell::new(0usize));
        let (w, h, p, k, m) = (width.clone(), height.clone(), percent.clone(), keep.clone(), method.clone());
        let build = move |form: &mut FormView, window: &mut Window, cx: &mut Context<FormView>| {
            let width_row = form.number(tr(s::Options_Width), 1, Sprite::MAX_SIZE, w, 1, NUMBER_WIDTH, true, window, cx);
            let height_row = form.number(tr(s::Options_Height), 1, Sprite::MAX_SIZE, h, 1, NUMBER_WIDTH, true, window, cx);
            let percent_row = form.number(tr(s::Dialog_Percent), 1, 6400, p, 100, NUMBER_WIDTH, true, window, cx);
            let keep_row = form.check(tr(s::Dialog_KeepProportions), k);
            form.combo(tr(s::Dialog_Method), resize_methods().into_iter().map(|(t, _)| t).collect(), m);
            form.note(tr(s::Dialog_ResizeNote));
            let syncing = Rc::new(Cell::new(false));
            let sync = syncing.clone();
            form.on_change(width_row, move |form, window, cx| {
                if sync.get() || !form.checked(keep_row) {
                    return;
                }
                sync.set(true);
                let width = form.number_value(width_row);
                form.set_number(height_row, proportional(width, sh, sw), window, cx);
                form.set_number(percent_row, ((width as f64 * 100.0 / sw as f64).round() as i32).clamp(1, 6400), window, cx);
                sync.set(false);
            });
            let sync = syncing.clone();
            form.on_change(height_row, move |form, window, cx| {
                if sync.get() || !form.checked(keep_row) {
                    return;
                }
                sync.set(true);
                let height = form.number_value(height_row);
                form.set_number(width_row, proportional(height, sw, sh), window, cx);
                form.set_number(percent_row, ((height as f64 * 100.0 / sh as f64).round() as i32).clamp(1, 6400), window, cx);
                sync.set(false);
            });
            let sync = syncing;
            form.on_change(percent_row, move |form, window, cx| {
                if sync.get() {
                    return;
                }
                sync.set(true);
                let percent = form.number_value(percent_row);
                form.set_number(width_row, proportional(sw, percent, 100), window, cx);
                form.set_number(height_row, proportional(sh, percent, 100), window, cx);
                sync.set(false);
            });
        };
        self.form_dialog(title(s::Command_SpriteSize), 400.0, None, build, move |v, _, cx| {
            if v.editor.view().map(|v| v.id()) != view_id {
                return;
            }
            let method = resize_methods().get(method.get()).map_or(ResizeMethod::Nearest, |(_, m)| *m);
            sharex_pixel_editor::commands::resize_sprite(&mut v.editor, width.get(), height.get(), method);
            v.after_tool(cx);
        }, window, cx);
    }

    /// `CanvasSizeAsync`: the new size and which part of the old canvas stays in place.
    pub(crate) fn canvas_size_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(sprite) = self.editor.sprite() else { return };
        let view_id = self.editor.view().map(|v| v.id());
        let width = Rc::new(Cell::new(sprite.width()));
        let height = Rc::new(Cell::new(sprite.height()));
        let anchor = Rc::new(Cell::new((1, 1)));
        let (w, h, a) = (width.clone(), height.clone(), anchor.clone());
        let build = move |form: &mut FormView, window: &mut Window, cx: &mut Context<FormView>| {
            form.number(tr(s::Options_Width), 1, Sprite::MAX_SIZE, w, 1, NUMBER_WIDTH, true, window, cx);
            form.number(tr(s::Options_Height), 1, Sprite::MAX_SIZE, h, 1, NUMBER_WIDTH, true, window, cx);
            form.row(tr(s::Dialog_Anchor), move |_, _, cx| anchors(&a, cx));
        };
        self.form_dialog(title(s::Command_CanvasSize), 360.0, None, build, move |v, _, cx| {
            if v.editor.view().map(|v| v.id()) != view_id {
                return;
            }
            sharex_pixel_editor::commands::resize_canvas(&mut v.editor, width.get(), height.get(), anchor.get());
            v.after_tool(cx);
        }, window, cx);
    }

    /// `ReduceColorsAsync`: how many colours, the dither and binary alpha.
    pub(crate) fn reduce_colors_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(sprite) = self.editor.sprite() else { return };
        let view_id = self.editor.view().map(|v| v.id());
        let count = Rc::new(Cell::new(16.min(2.max(sprite.palette.len() as i32))));
        let dither = Rc::new(Cell::new(0usize));
        let binary = Rc::new(Cell::new(true));
        let (n, d, b) = (count.clone(), dither.clone(), binary.clone());
        let build = move |form: &mut FormView, window: &mut Window, cx: &mut Context<FormView>| {
            form.number(tr(s::Dialog_ColorCount), 2, 256, n, 1, NUMBER_WIDTH, true, window, cx);
            form.combo(tr(s::Options_Dither), remap_dithers().into_iter().map(|(t, _)| t).collect(), d);
            form.check(tr(s::Dialog_BinaryAlpha), b);
            form.note(tr(s::Dialog_ReduceColors_Note));
        };
        self.form_dialog(title(s::Command_ReduceColors), 400.0, None, build, move |v, _, cx| {
            if v.editor.view().map(|v| v.id()) != view_id {
                return;
            }
            let mode = remap_dithers().get(dither.get()).map_or(RemapDither::None, |(_, m)| *m);
            sharex_pixel_editor::commands::reduce_colors(&mut v.editor, count.get(), mode, binary.get());
            v.after_tool(cx);
        }, window, cx);
    }

    /// `RemapToPaletteAsync`: the dither and binary alpha.
    pub(crate) fn remap_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.editor.sprite().is_none() {
            return;
        }
        let view_id = self.editor.view().map(|v| v.id());
        let dither = Rc::new(Cell::new(0usize));
        let binary = Rc::new(Cell::new(false));
        let (d, b) = (dither.clone(), binary.clone());
        let build = move |form: &mut FormView, _: &mut Window, _: &mut Context<FormView>| {
            form.combo(tr(s::Options_Dither), remap_dithers().into_iter().map(|(t, _)| t).collect(), d);
            form.check(tr(s::Dialog_BinaryAlpha), b);
            form.note(tr(s::Dialog_Remap_Note));
        };
        self.form_dialog(title(s::Palette_RemapSprite), 400.0, None, build, move |v, _, cx| {
            if v.editor.view().map(|v| v.id()) != view_id {
                return;
            }
            let mode = remap_dithers().get(dither.get()).map_or(RemapDither::None, |(_, m)| *m);
            sharex_pixel_editor::commands::remap_to_palette(&mut v.editor, mode, binary.get());
            v.after_tool(cx);
        }, window, cx);
    }
}

/// Canvas Size's anchors: nine 24px icon buttons, each with a 1px margin, holding an 8px square, the chosen one checked.
/// At 125% and 150% each length is rounded on its own, as Avalonia rounds a margin and a size: at 150% the buttons are
/// 36 device pixels with 2 round each, 40 apart.
fn anchors(anchor: &Rc<Cell<(i32, i32)>>, cx: &mut Context<FormView>) -> AnyElement {
    let chosen = anchor.get();
    let scale = sharex_ui::border::scale();
    let (button, margin, square) = (sharex_ui::layout_round::round_up(24.0, scale), sharex_ui::layout_round::round(1.0, scale), sharex_ui::layout_round::round_up(8.0, scale));
    let rows = (0..3).map(|ay| {
        div().flex().children((0..3).map(|ax| {
            let anchor = anchor.clone();
            controls::icon_button(("px-canvas-anchor", (ay * 3 + ax) as usize), "", sharex_icons::app::CHECK, 0.0, (button, button), (ax, ay) == chosen)
                .m(px(margin))
                .child(div().size(px(square)).bg(hsla(c::TEXT)))
                .on_click(cx.listener(move |_, _, _, cx| {
                    anchor.set((ax, ay));
                    cx.notify();
                }))
        }))
    });
    div().flex().flex_col().children(rows).into_any_element()
}

impl PixelEditorWindow {
    /// `Ui.PickColorAsync`: the Photo editor's colour picker (`ColorPickerDialog`) over this window, titled with
    /// `title`; `then` runs on the window with the colour when OK is pressed.
    pub(crate) fn pick_color(
        &mut self,
        initial: u32,
        title: &str,
        then: impl FnOnce(&mut PixelEditorWindow, u32, &mut Window, &mut Context<PixelEditorWindow>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let owner = window.window_handle();
        let view = cx.entity().downgrade();
        let color = sharex_photo_editor_ui::color_picker::Color::rgba((initial >> 16) as u8, (initial >> 8) as u8, initial as u8, (initial >> 24) as u8);
        sharex_photo_editor_ui::color_picker::pick_color(owner, color, title, move |picked, cx| {
            let Some(c) = picked else { return };
            let argb = (c.a as u32) << 24 | (c.r as u32) << 16 | (c.g as u32) << 8 | c.b as u32;
            let _ = owner.update(cx, |_, window, cx| {
                let _ = view.update(cx, |v, cx| {
                    then(v, argb, window, cx);
                    cx.notify();
                });
            });
        }, cx);
    }

    /// `EditPaletteColor`: the picker for palette colour `index`; the colour it gives recolours the pixels that used it
    /// (`ReplacePaletteColor`), on the sprite it was opened for.
    pub(crate) fn edit_palette_color(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(sprite) = self.editor.sprite() else { return };
        let Some(&color) = sprite.palette.get(index) else { return };
        let view_id = self.editor.view().map(|v| v.id());
        self.pick_color(color, &title(s::Palette_EditColor), move |v, picked, _, _| {
            if v.editor.view().map(|v| v.id()) != view_id || v.editor.sprite().is_none_or(|s| index >= s.palette.len()) {
                return;
            }
            sharex_pixel_editor::commands::replace_palette_color(&mut v.editor, index, picked);
        }, window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proportions_round_and_stay_in_range() {
        assert_eq!(proportional(50, 32, 64), 25);
        assert_eq!(proportional(1, 1, 1000), 1);
        assert_eq!(proportional(9000, 2, 1), Sprite::MAX_SIZE);
    }
}
