//! `RunBusyAsync`: long work (exporting) runs on a background thread while a dark layer over the whole window shows
//! what it does and how far it got (`_busy`: the text and a 260 wide `ProgressBar`). While it shows, the window takes
//! no clicks, keys or commands and doesn't close (`IsBusy`).

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use gpui::{AnyElement, AppContext, Context, InteractiveElement, IntoElement, ParentElement, Styled, Window, div, px, relative};
use sharex_l10n::{pixel_editor as s, tr};
use sharex_theme::Rgba8;
use sharex_ui::hsla;

use crate::window::PixelEditorWindow;

/// `_busy`'s background: black at 120 of 255.
/// The busy message's line box: 14px text in the theme's line height, rounded up as Avalonia rounds a `TextBlock`.
fn busy_text_height(line_height: f32) -> f32 {
    (14.0 * line_height).ceil()
}

/// Where the centred message and bar start in a window `height` tall: Avalonia centres the stack (text line, 10,
/// the 4px bar) and rounds a half pixel to even, where GPUI's centring rounds it down (measured: 1px higher in a
/// window 880 high).
fn busy_top(height: f32, line_height: f32) -> f32 {
    let free = (height - (busy_text_height(line_height) + 10.0 + 4.0)) / 2.0;
    let floor = free.floor();
    if free - floor == 0.5 { if floor % 2.0 == 0.0 { floor } else { floor + 1.0 } } else { free.round() }.max(0.0)
}

const DIM: Rgba8 = Rgba8 { r: 0, g: 0, b: 0, a: 120 };
/// Fluent's `ProgressBar` track (`SystemControlBackgroundBaseLowBrush` in the dark theme).
const TRACK: Rgba8 = Rgba8 { r: 255, g: 255, b: 255, a: 0x33 };
/// How often the layer redraws the progress while work runs.
const TICK: Duration = Duration::from_millis(50);

/// The work in progress: how many runs (`_busyCount`), the text of the last one and its progress (0 to 1, as `f32`
/// bits, written by the worker).
#[derive(Default)]
pub(crate) struct BusyState {
    count: usize,
    text: String,
    progress: Arc<AtomicU32>,
}

/// Reports progress, 0 to 1, from the worker thread (`IProgress<float>`).
#[derive(Clone)]
pub(crate) struct Progress(Arc<AtomicU32>);

impl Progress {
    pub(crate) fn report(&self, value: f32) {
        self.0.store(value.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
    }
}

impl PixelEditorWindow {
    /// `IsBusy`.
    pub(crate) fn is_busy(&self) -> bool {
        self.busy.count > 0
    }

    /// `RunBusyAsync`: runs `work` on a background thread with the layer showing `text`, then `done` on the window with
    /// what it returned; an error is shown as "The operation failed".
    pub(crate) fn run_busy<T: Send + 'static>(
        &mut self,
        text: String,
        work: impl FnOnce(Progress) -> anyhow::Result<T> + Send + 'static,
        done: impl FnOnce(&mut Self, T, &mut Window, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.busy.count += 1;
        self.busy.text = text;
        self.busy.progress = Arc::new(AtomicU32::new(0));
        let progress = Progress(self.busy.progress.clone());
        if self.busy.count == 1 {
            // The bar moves as the worker reports.
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(TICK).await;
                    let busy = this.update(cx, |v, cx| {
                        cx.notify();
                        v.is_busy()
                    });
                    if !matches!(busy, Ok(true)) {
                        break;
                    }
                }
            })
            .detach();
        }
        // `RunBusyAsync` catches whatever the work throws: a panic is an error too, so the count always goes down.
        let task = cx.background_spawn(async move {
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(progress))).unwrap_or_else(|panic| {
                let text = panic.downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| panic.downcast_ref::<String>().cloned()).unwrap_or_default();
                Err(anyhow::anyhow!("{text}"))
            })
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, |v, window, cx| {
                v.busy.count -= 1;
                match result {
                    Ok(value) => done(v, value, window, cx),
                    Err(e) => v.show_message(tr(s::Message_OperationFailed).replace("{0}", &format!("{e:#}")), window, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The layer over the window while work runs: the text and the bar, centred, 10 apart. `height` is the window's.
    pub(crate) fn busy_layer(&self, accent: Rgba8, line_height: f32, height: f32) -> Option<AnyElement> {
        if !self.is_busy() {
            return None;
        }
        let value = f32::from_bits(self.busy.progress.load(Ordering::Relaxed));
        let bar = div()
            .w(px(260.0))
            .h(px(4.0))
            .rounded(px(3.0))
            .bg(hsla(TRACK))
            .overflow_hidden()
            .child(div().h_full().w(relative(value)).rounded(px(3.0)).bg(hsla(accent)));
        Some(
            div()
                .id("px-busy")
                .absolute()
                .inset_0()
                .occlude()
                .bg(hsla(DIM))
                .flex()
                .justify_center()
                .pt(px(busy_top(height, line_height)))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(10.0))
                        .child(div().h(px(busy_text_height(line_height))).text_size(px(14.0)).text_color(gpui::white()).child(self.busy.text.clone()))
                        .child(bar),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_busy_message_line_rounds_up_as_avalonia_does() {
        // Segoe UI: 1.33 x 14 = 18.67, which Avalonia lays out 19 high.
        assert_eq!(super::busy_text_height(1.3333), 19.0);
        assert_eq!(super::busy_text_height(1.0), 14.0);
    }

    #[test]
    fn the_busy_message_starts_where_avalonia_centres_it() {
        // 880 - 33 = 847: half is 423.5, rounded to even.
        assert_eq!(super::busy_top(880.0, 1.3333), 424.0);
        assert_eq!(super::busy_top(878.0, 1.3333), 422.0);
        assert_eq!(super::busy_top(881.0, 1.3333), 424.0);
        assert_eq!(super::busy_top(10.0, 1.3333), 0.0);
    }
}
