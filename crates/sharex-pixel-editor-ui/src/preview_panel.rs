//! The Preview panel (`PreviewPanel`): the animation playing at a fixed zoom (or fitted to the panel) while you draw,
//! with play and pause and the zoom buttons below.

use sharex_ui::tooltip::TooltipExt as _;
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
pub(crate) fn preview_zoom(fixed: i32, panel: (f64, f64), sprite: (i32, i32)) -> f64 {
    let available = ((panel.0 - 12.0) / sprite.0 as f64).min((panel.1 - 38.0) / sprite.1 as f64);
    if fixed > 0 {
        fixed as f64
    } else if available >= 1.0 {
        available.floor()
    } else {
        available.max(0.05)
    }
}

/// Where the panel shows the sprite and what its footer says.
pub(crate) struct PreviewFit {
    /// The footer's text: `{zoom}%`, inside `Preview_Fit` when fitted.
    pub percent: String,
    pub fitted: bool,
    /// The picture's rectangle in the room above the footer (x, y, width, height in logical pixels), which can reach
    /// past the room's edges at 5%; the room clips it.
    pub image: (f64, f64, f64, f64),
}

/// Avalonia's `RoundLayoutValueUp` in whole device pixels: the device pixels a length takes.
fn device_up(v: f64, scale: f64) -> f64 {
    if scale == 1.0 { v.ceil() } else { ((v * 1e8).trunc() / 1e8 * scale).ceil() }
}

/// The footer's height as Avalonia arranges it: 26 rounded up to whole device pixels (33 at 125%).
pub(crate) fn footer_height(scale: f32) -> f64 {
    device_up(FOOTER, scale as f64) / scale as f64
}

/// `Layout` and Avalonia's arrange pass: the picture is `sprite × zoom`, its size rounded up to whole device pixels
/// (`RoundLayoutSizeUp`), centred in the room above the footer (the `Border` that clips it), and its origin rounded
/// half to even (`RoundLayoutPoint`, .NET `Math.Round`). An explicit size wins over a smaller room, so a picture
/// larger than the room stays centred and is cut on both sides. `panel` is the panel's size as laid out, which is
/// already whole device pixels. The arithmetic is Avalonia's, in logical `f64` pixels, so its rounding of halves
/// that land a hair off (163.49999999999997 at 125%) comes out the same.
pub(crate) fn preview_fit(fixed: i32, panel: (f32, f32), sprite: (i32, i32), scale: f32) -> PreviewFit {
    let scale = scale as f64;
    // The panel's `Bounds`: its whole device pixels over the scale (GPUI's `f32` is a little off at scales like 125%:
    // 369 / 1.25 is 295.20001).
    let panel = ((panel.0 as f64 * scale).round().max(0.0) / scale, (panel.1 as f64 * scale).round().max(0.0) / scale);
    let zoom = preview_zoom(fixed, panel, sprite);
    let up = |v: f64| device_up(v, scale) / scale;
    let round = |v: f64| (v * scale).round_ties_even() / scale;
    let (w, h) = (up(sprite.0 as f64 * zoom), up(sprite.1 as f64 * zoom));
    // The DockPanel gives the footer its rounded-up height and the clipping border the rest, which its arrange
    // rounds up again.
    let room = (up(panel.0), up((panel.1 - up(FOOTER)).max(0.0)));
    let (x, y) = (round((room.0 - w) / 2.0), round((room.1 - h) / 2.0));
    let percent = format!("{}%", crate::documents::format_number(zoom * 100.0, 0));
    PreviewFit { percent, fitted: fixed <= 0, image: (x, y, w, h) }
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
                    .children(image.map(|i| gpui::img(gpui::ImageSource::Render(i)).absolute().top_0().left_0().w(px(w)).h(px(h))))
                    .into_any_element(),
            );
        } else {
            self.preview_panel.timer = None;
        }
        let paused = self.preview_panel.paused;
        let button = |id: &'static str, key: &'static str, tip: &'static str| controls::icon_button(id, tip, key, 16.0, (28.0, 26.0), false).tip_styled(tip, chrome::tooltip_style());
        let bar = div()
            .flex_none()
            .h(px(footer_height(scale) as f32))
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
        type Case = ((f32, f32), (i32, i32), (f64, f64, f64, f64), &'static str);
        #[rustfmt::skip]
        let cases: &[Case] = &[
            // The default window (1400 × 880) and dock: the panel is 290 × 133, its room 290 × 107.
            ((290.0, 133.0), (32, 24), (97.0, 18.0, 96.0, 72.0), "300%"),
            ((290.0, 133.0), (256, 256), (98.0, 6.0, 95.0, 95.0), "37%"),
            // At 5% the picture is larger than the room: centred (−10.5 and −74.5 round to even) and cut.
            ((290.0, 133.0), (2560, 2560), (81.0, -10.0, 128.0, 128.0), "5%"),
            ((290.0, 133.0), (5120, 5120), (17.0, -74.0, 256.0, 256.0), "5%"),
            // 2000 × 40 at 13.9%: 5.56 rounds up to 6, and 50.5 to 50.
            ((290.0, 133.0), (2000, 40), (6.0, 50.0, 278.0, 6.0), "14%"),
            ((290.0, 133.0), (40, 2000), (144.0, 4.0, 2.0, 100.0), "5%"),
            // A narrower dock: the panel is 220 × 133.
            ((220.0, 133.0), (32, 24), (62.0, 18.0, 96.0, 72.0), "300%"),
            ((220.0, 133.0), (2000, 40), (6.0, 51.0, 208.0, 5.0), "10%"),
            ((220.0, 133.0), (5120, 5120), (-18.0, -74.0, 256.0, 256.0), "5%"),
            // A taller preview group: the panel is 290 × 395, its room 290 × 369.
            ((290.0, 395.0), (32, 24), (17.0, 88.0, 256.0, 192.0), "800%"),
            ((290.0, 395.0), (256, 256), (17.0, 56.0, 256.0, 256.0), "100%"),
            ((290.0, 395.0), (2560, 2560), (6.0, 46.0, 278.0, 278.0), "11%"),
            ((290.0, 395.0), (40, 2000), (141.0, 6.0, 8.0, 357.0), "18%"),
        ];
        for &(panel, sprite, image, percent) in cases {
            let fit = preview_fit(0, panel, sprite, 1.0);
            assert_eq!((fit.image, fit.percent.as_str(), fit.fitted), (image, percent, true), "{panel:?} {sprite:?}");
        }
    }

    #[test]
    fn a_fixed_zoom_is_shown_without_fit() {
        let fit = preview_fit(2, (290.0, 133.0), (256, 256), 1.0);
        assert_eq!((fit.percent.as_str(), fit.fitted), ("200%", false));
        // 512 in 290 × 107: centred and cut (−111 and −202.5, which rounds to −202).
        assert_eq!(fit.image, (-111.0, -202.0, 512.0, 512.0));
    }

    #[test]
    fn the_percentage_is_formatted_as_dotnet_formats_it() {
        // 0.575 × 100 is 57.49999999999999, which .NET's custom format reads at 15 significant digits: 57.5, so 58%.
        let fit = preview_fit(0, (290.0, 107.0), (120, 120), 1.0);
        assert_eq!((preview_zoom(0, (290.0, 107.0), (120, 120)) * 100.0, fit.percent.as_str()), (57.49999999999999, "58%"));
    }

    #[test]
    fn the_room_at_125_percent_leaves_avalonias_footer() {
        // 369 × 165 device pixels: the footer takes 33 (32.5 rounded up), so the room is 369 × 132; a 32 × 24 sprite
        // at 300% is 120 × 90, at (124.5 → 124, 21).
        let scale = 1.25;
        let fit = preview_fit(0, (369.0 / scale, 165.0 / scale), (32, 24), scale);
        let device = |v: f64| (v * scale as f64).round();
        assert_eq!((device(fit.image.0), device(fit.image.1), device(fit.image.2), device(fit.image.3)), (124.0, 21.0, 120.0, 90.0));
        assert_eq!(device(footer_height(scale)), 33.0);
        // Limited by the width: (295.2 − 12) / 2000 makes 2000 px 354 device pixels wide, at (369 − 354) / 2 = 7.5 → 8.
        let fit = preview_fit(0, (369.0 / scale, 165.0 / scale), (2000, 40), scale);
        assert_eq!((device(fit.image.0), device(fit.image.2)), (8.0, 354.0));
        // 33 px at 100% is 42 device pixels; Avalonia centres in logical pixels, (295.2 − 33.6) / 2 = 130.79999999999998,
        // 163.49999999999997 device pixels, which rounds to 163 (not the 164 an exact 163.5 would give).
        let fit = preview_fit(1, (369.0 / scale, 165.0 / scale), (33, 33), scale);
        assert_eq!((device(fit.image.0), device(fit.image.2)), (163.0, 42.0));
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
