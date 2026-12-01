//! The Preview panel (`PreviewPanel`): the animation playing at a fixed zoom (or fitted to the panel) while you draw,
//! with play and pause and the zoom buttons below.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{AnyElement, Context, IntoElement, ParentElement, StatefulInteractiveElement, Styled, Task, Window, canvas, div, px};
use sharex_icons::pixel_editor as icons;
use sharex_l10n::{pixel_editor as s, tr};
use sharex_photo_editor_ui::{chrome, controls};
use sharex_pixel_editor::{PixelBuffer, compositor, sprite_ops};
use sharex_theme::Rgba8;
use sharex_theme::photo_editor::colors as c;
use sharex_theme::pixel_editor::colors as pc;
use sharex_ui::hsla;

use crate::window::PixelEditorWindow;

/// The panel's state: paused or not, the step of the playback sequence shown, the frame it shows, and the timer.
#[derive(Default)]
pub(crate) struct PreviewState {
    paused: bool,
    index: usize,
    shown: Option<((u64, u64), i32, Arc<PixelBuffer>)>,
    size: Rc<Cell<(f32, f32)>>,
    timer: Option<Task<()>>,
}

/// The footer's height (`bar`, 26).
const FOOTER: f64 = 26.0;

/// `Layout`'s zoom: a fixed whole zoom, or the largest whole zoom that fits (down to 5% below 100%).
pub(crate) fn preview_zoom(fixed: i32, panel: (f32, f32), sprite: (i32, i32)) -> f64 {
    let available = ((panel.0 as f64 - 12.0) / sprite.0 as f64).min((panel.1 as f64 - 38.0) / sprite.1 as f64);
    if fixed > 0 {
        fixed as f64
    } else if available >= 1.0 {
        available.floor()
    } else {
        available.max(0.05)
    }
}

/// Where the panel shows the sprite and what its footer says.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PreviewFit {
    pub zoom: f64,
    /// The footer's text: `{zoom}%`, inside `Preview_Fit` when fitted.
    pub percent: String,
    pub fitted: bool,
    /// The picture's rectangle in the room above the footer (x, y, width, height in logical pixels), which can reach
    /// past the room's edges at 5%; the room clips it.
    pub image: (f64, f64, f64, f64),
    /// The room above the footer (width, height).
    pub room: (f64, f64),
}

/// `Layout` and Avalonia's arrange pass: the picture is `sprite × zoom`, its size rounded up to whole device pixels
/// (`RoundLayoutSizeUp`), centred in the room above the footer (the `Border` that clips it), and its origin rounded
/// half to even (`RoundLayoutPoint`, .NET `Math.Round`). An explicit size wins over a smaller room, so a picture
/// larger than the room stays centred and is cut on both sides.
pub(crate) fn preview_fit(fixed: i32, panel: (f32, f32), sprite: (i32, i32), scale: f32) -> PreviewFit {
    let zoom = preview_zoom(fixed, panel, sprite);
    let scale = scale as f64;
    let up = |v: f64| if scale == 1.0 { v.ceil() } else { (to_8_digits(v) * scale).ceil() / scale };
    let round = |v: f64| if scale == 1.0 { v.round_ties_even() } else { (v * scale).round_ties_even() / scale };
    let (w, h) = (up(sprite.0 as f64 * zoom), up(sprite.1 as f64 * zoom));
    let room = (up((panel.0 as f64).max(0.0)), up((panel.1 as f64 - FOOTER).max(0.0)));
    let (x, y) = (round((room.0 - w) / 2.0), round((room.1 - h) / 2.0));
    // .NET's custom format `0` rounds half away from zero, as `f64::round` does.
    let percent = format!("{}%", (zoom * 100.0).round());
    PreviewFit { zoom, percent, fitted: fixed <= 0, image: (x, y, w, h), room }
}

/// Avalonia's `RoundTo8Digits`: `Math.Round(value, 8, MidpointRounding.ToZero)`.
fn to_8_digits(v: f64) -> f64 {
    (v * 1e8).trunc() / 1e8
}

impl PixelEditorWindow {
    /// The panel isn't shown: its playback stops (`Tick` stops when the dock is hidden).
    pub(crate) fn preview_panel_hidden(&mut self) {
        self.preview_panel.timer = None;
    }

    /// `Tick`: the next step of the sequence, scheduled after the shown frame's duration, while the panel shows.
    fn schedule_preview(&mut self, cx: &mut Context<Self>) {
        let Some(sprite) = self.editor.sprite() else {
            self.preview_panel.timer = None;
            return;
        };
        let sequence = sprite_ops::playback_sequence(sprite, self.editor.settings.play_tag_only);
        if self.preview_panel.paused || sprite.frame_count() < 2 || sequence.is_empty() {
            self.preview_panel.timer = None;
            return;
        }
        if self.preview_panel.timer.is_some() {
            return;
        }
        if self.preview_panel.index >= sequence.len() {
            self.preview_panel.index = 0;
        }
        let frame = sequence[self.preview_panel.index].clamp(0, sprite.frame_count() - 1);
        let duration = sprite.frames[frame as usize].duration.max(10) as u64;
        self.preview_panel.timer = Some(cx.spawn(async move |v, cx| {
            cx.background_executor().timer(Duration::from_millis(duration)).await;
            let _ = v.update(cx, |v, cx| {
                v.preview_panel.timer = None;
                v.preview_panel.index += 1;
                cx.notify();
            });
        }));
    }

    /// The Preview panel's body.
    pub(crate) fn preview_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        self.schedule_preview(cx);
        let scale = window.scale_factor();
        let fixed = self.editor.settings.preview_zoom;
        let (pw, ph) = self.preview_panel.size.get();
        let mut picture: Option<AnyElement> = None;
        let mut info = String::new();
        if let Some(sprite) = self.editor.sprite() {
            let sequence = sprite_ops::playback_sequence(sprite, self.editor.settings.play_tag_only);
            let frame = if self.preview_panel.paused || sprite.frame_count() < 2 || sequence.is_empty() {
                sprite.active_frame()
            } else {
                sequence[self.preview_panel.index.min(sequence.len() - 1)]
            }
            .clamp(0, sprite.frame_count() - 1);
            let version = (self.editor.view().map_or(0, |v| v.id()), crate::thumbs::key_of(&(sprite.version(), sprite.history().revision())));
            let fresh = !matches!(&self.preview_panel.shown, Some((v, f, _)) if *v == version && *f == frame);
            if fresh {
                self.preview_panel.shown = Some((version, frame, Arc::new(compositor::flatten(sprite, frame, false, None))));
            }
            let flat = self.preview_panel.shown.as_ref().map(|(_, _, b)| b.clone()).expect("shown");
            let fit = preview_fit(fixed, (pw, ph), (sprite.width(), sprite.height()), scale);
            let (x, y, w, h) = (fit.image.0 as f32, fit.image.1 as f32, fit.image.2 as f32, fit.image.3 as f32);
            info = if fit.fitted { tr(s::Preview_Fit).replace("{0}", &fit.percent) } else { fit.percent };
            let image = self.thumbs.get(&flat, w, h, scale, crate::thumbs::key_of(&(version, frame)));
            // Placed where Avalonia arranges it rather than by flex centring, which rounds halves the other way and
            // shrinks a picture wider than the room.
            picture = Some(
                div()
                    .absolute()
                    .left(px(x))
                    .top(px(y))
                    .w(px(w))
                    .h(px(h))
                    .overflow_hidden()
                    .child(canvas(|_, _, _| (), |b, _, window, _| crate::tiles_panel::paint_checker_dark(window, b)).absolute().inset_0())
                    .children(image.map(|i| gpui::img(gpui::ImageSource::Render(i)).absolute().inset_0()))
                    .into_any_element(),
            );
        } else {
            self.preview_panel.timer = None;
        }
        let paused = self.preview_panel.paused;
        let button = |id: &'static str, key: &'static str, tip: &'static str| controls::icon_button(id, tip, key, 16.0, (28.0, 26.0), false).tooltip(chrome::tooltip(tip));
        let bar = div()
            .flex_none()
            .h(px(26.0))
            .bg(hsla(c::DEEP))
            .flex()
            .items_center()
            .child(div().flex_1().min_w_0().mx(px(6.0)).text_size(px(11.0)).text_color(hsla(pc::DIM_BRUSH)).whitespace_nowrap().overflow_hidden().child(info))
            .child(
                div()
                    .flex_none()
                    .flex()
                    .gap(px(1.0))
                    .child(button("px-preview-play", if paused { icons::PLAY } else { icons::PAUSE }, tr(s::Preview_PlayPause)).on_click(cx.listener(|v, _, _, cx| {
                        v.preview_panel.paused = !v.preview_panel.paused;
                        v.preview_panel.timer = None;
                        cx.notify();
                    })))
                    .child(button("px-preview-out", icons::ZOOM_OUT, tr(s::Command_ZoomOut)).on_click(cx.listener(|v, _, _, cx| {
                        v.editor.settings.preview_zoom = (v.editor.settings.preview_zoom - 1).clamp(0, 16);
                        cx.notify();
                    })))
                    .child(button("px-preview-in", icons::ZOOM_IN, tr(s::Command_ZoomIn)).on_click(cx.listener(|v, _, _, cx| {
                        v.editor.settings.preview_zoom = (v.editor.settings.preview_zoom + 1).clamp(0, 16);
                        cx.notify();
                    }))),
            );
        let size = self.preview_panel.size.clone();
        // The panel takes the room under the group's tab strip and no more (`Bounds` in C#): sized by its percentage
        // height alone, a picture taller than that room raised the panel's minimum height, so it grew past the group
        // and the group cut its footer off (#974).
        div()
            .flex_1()
            .min_h_0()
            .w_full()
            .relative()
            .flex()
            .flex_col()
            .child(
                canvas(
                    move |b, window, _| {
                        let new = (f32::from(b.size.width), f32::from(b.size.height));
                        if size.replace(new) != new {
                            window.on_next_frame(|window, _| window.refresh());
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .child(div().flex_1().min_h_0().relative().overflow_hidden().bg(hsla(Rgba8::rgb(0x282828))).children(picture))
            .child(bar)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_preview_fits_by_whole_steps_or_shrinks() {
        // 200 by 150 less the margins: 188 by 112; a 16px sprite fits 7 times.
        assert_eq!(preview_zoom(0, (200.0, 150.0), (16, 16)), 7.0);
        assert_eq!(preview_zoom(3, (200.0, 150.0), (16, 16)), 3.0);
        // Larger than the panel: shrunk, at least 5%.
        assert!((preview_zoom(0, (200.0, 150.0), (400, 400)) - 0.28).abs() < 1e-9);
        assert_eq!(preview_zoom(0, (20.0, 40.0), (4000, 4000)), 0.05);
    }

    /// The picture's rectangle (in the room above the footer) and the footer's percentage the C# panel shows, measured
    /// on screen at 100% (#974): panel size, sprite size, then x, y, width, height and the percentage.
    #[test]
    fn the_preview_places_the_sprite_as_the_csharp_panel_does() {
        #[rustfmt::skip]
        let cases: &[((f32, f32), (i32, i32), (f64, f64, f64, f64), &str)] = &[
            // The default window (1400 × 880) and dock: the panel is 290 × 133, its room 290 × 107.
            ((290.0, 133.0), (32, 24), (97.0, 18.0, 96.0, 72.0), "300%"),
            ((290.0, 133.0), (256, 256), (98.0, 6.0, 95.0, 95.0), "37%"),
            // At 5% the picture is larger than the room: centred (−10.5 and −74.5 round to even) and cut.
            ((290.0, 133.0), (2560, 2560), (81.0, -10.0, 128.0, 128.0), "5%"),
            ((290.0, 133.0), (5120, 5120), (17.0, -74.0, 256.0, 256.0), "5%"),
            // 2000 × 40 at 13.9%: 5.56 rounds up to 6, and 50.5 to 50.
            ((290.0, 133.0), (2000, 40), (6.0, 50.0, 278.0, 6.0), "14%"),
            ((290.0, 133.0), (40, 2000), (144.0, 4.0, 2.0, 100.0), "5%"),
        ];
        for &(panel, sprite, image, percent) in cases {
            let fit = preview_fit(0, panel, sprite, 1.0);
            assert_eq!((fit.image, fit.percent.as_str(), fit.fitted), (image, percent, true), "{panel:?} {sprite:?}");
            assert_eq!(fit.room, (panel.0 as f64, panel.1 as f64 - 26.0));
        }
    }

    #[test]
    fn a_fixed_zoom_is_shown_without_fit() {
        let fit = preview_fit(2, (290.0, 133.0), (256, 256), 1.0);
        assert_eq!((fit.zoom, fit.percent.as_str(), fit.fitted), (2.0, "200%", false));
        // 512 in 290 × 107: centred and cut (−111 and −202.5, which rounds to −202).
        assert_eq!(fit.image, (-111.0, -202.0, 512.0, 512.0));
    }

    #[test]
    fn device_pixels_round_at_other_scales() {
        // At 150% a 13.9% picture of 40 rows is 5.56 high: 8.34 device pixels round up to 9, so 6 logical pixels.
        let fit = preview_fit(0, (290.0, 133.0), (2000, 40), 1.5);
        assert_eq!(fit.image.3, 6.0);
        // (107 − 6) / 2 = 50.5, 75.75 device pixels, rounds to 76.
        assert!((fit.image.1 - 76.0 / 1.5).abs() < 1e-12);
    }
}
