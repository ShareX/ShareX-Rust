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
            let version = (self.editor.view().map_or(0, |v| v.id()), crate::layers_panel::key_of(&(sprite.version(), sprite.history().revision())));
            let fresh = !matches!(&self.preview_panel.shown, Some((v, f, _)) if *v == version && *f == frame);
            if fresh {
                self.preview_panel.shown = Some((version, frame, Arc::new(compositor::flatten(sprite, frame, false, None))));
            }
            let flat = self.preview_panel.shown.as_ref().map(|(_, _, b)| b.clone()).expect("shown");
            let zoom = preview_zoom(fixed, (pw, ph), (sprite.width(), sprite.height()));
            let (w, h) = ((sprite.width() as f64 * zoom) as f32, (sprite.height() as f64 * zoom) as f32);
            let percent = format!("{}%", (zoom * 100.0).round());
            info = if fixed > 0 { percent } else { tr(s::Preview_Fit).replace("{0}", &percent) };
            let image = self.thumbs.get(&flat, w, h, scale, crate::layers_panel::key_of(&(version, frame)));
            picture = Some(
                div()
                    .relative()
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
        div()
            .size_full()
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
            .child(div().flex_1().min_h_0().overflow_hidden().bg(hsla(Rgba8::rgb(0x282828))).flex().items_center().justify_center().children(picture))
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
}
