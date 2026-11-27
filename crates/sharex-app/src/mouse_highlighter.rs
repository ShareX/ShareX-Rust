//! The Mouse highlighter while it runs (`MouseHighlighterManager`, `MouseHighlighterService`): the mouse hook, an
//! overlay per monitor and a 60 fps frame loop on the UI thread that reads the hook's input, ages the effects and
//! redraws the overlays. The effects and their drawing are `sharex_tools::mouse_highlighter`.

use gpui::{App, Global, Task};
use sharex_core::settings::{MouseHighlightMode, MouseHighlighterOptions};
use sharex_l10n::{tools as t, tr};
use sharex_tools::mouse_highlighter::{self as mh, ButtonEvent, Highlighter, MouseInput, Overlay, Rect};
use std::time::{Duration, Instant};

/// `new DispatcherTimer { Interval = 1000 / 60 }`.
const FRAME: Duration = Duration::from_micros(16_667);
/// How often the monitors are checked for a change (`Screens.Changed`), in frames.
const MONITOR_CHECK_FRAMES: u32 = 60;

/// The options of the tools crate from the settings.
pub fn to_options(o: &MouseHighlighterOptions) -> mh::Options {
    let c = |c: &sharex_core::drawing::DColor| [c.0.r, c.0.g, c.0.b, c.0.a];
    mh::Options {
        mode: match o.mode {
            MouseHighlightMode::Circle => mh::Mode::Circle,
            MouseHighlightMode::Ripple => mh::Mode::Ripple,
        },
        highlight_primary_clicks: o.highlight_primary_clicks,
        primary_color: c(&o.primary_color),
        show_primary_release_crosshairs: o.show_primary_release_crosshairs,
        highlight_secondary_clicks: o.highlight_secondary_clicks,
        secondary_color: c(&o.secondary_color),
        show_secondary_release_crosshairs: o.show_secondary_release_crosshairs,
        highlight_middle_clicks: o.highlight_middle_clicks,
        middle_color: c(&o.middle_color),
        show_middle_release_crosshairs: o.show_middle_release_crosshairs,
        always_color: c(&o.always_color),
        radius: o.radius,
        fade_delay: o.fade_delay,
        fade_duration: o.fade_duration,
        ripple_size: o.ripple_size,
        ripple_intensity: o.ripple_intensity,
        ripple_duration: o.ripple_duration,
        follow_cursor_while_held: o.follow_cursor_while_held,
    }
}

/// The running highlighter (`MouseHighlighterService`).
struct Service {
    highlighter: Highlighter,
    input: MouseInput,
    overlays: Vec<Overlay>,
    monitors: Vec<Rect>,
    start: Instant,
    frames: u32,
}

impl Service {
    fn start(options: &MouseHighlighterOptions) -> anyhow::Result<Service> {
        let input = MouseInput::start()?;
        let highlighter = Highlighter::new(to_options(options), input.position());
        let monitors = monitor_rects()?;
        let overlays = monitors.iter().map(|m| Overlay::new(*m)).collect::<anyhow::Result<Vec<_>>>()?;
        Ok(Service { highlighter, input, overlays, monitors, start: Instant::now(), frames: 0 })
    }

    fn time(&self, at: Instant) -> f64 {
        at.saturating_duration_since(self.start).as_secs_f64() * 1000.0
    }

    /// `OnTick`: the input since the last frame, the effects aged, every overlay redrawn.
    fn frame(&mut self) -> anyhow::Result<()> {
        if let Some(failure) = self.input.failure() {
            anyhow::bail!("{failure}");
        }
        let now = self.time(Instant::now());
        let (overflow, events) = self.input.drain();
        if overflow {
            // `ConsumeOverflow`: start over from the buttons held now.
            self.highlighter.reset(self.input.position(), self.input.pressed(), now);
        } else {
            for e in events {
                let time = self.time(e.at);
                self.highlighter.input(ButtonEvent { button: e.button, pressed: e.pressed, position: e.position, time });
            }
        }
        self.highlighter.move_cursor(self.input.position());
        self.highlighter.tick(now);
        self.frames = self.frames.wrapping_add(1);
        if self.frames.is_multiple_of(MONITOR_CHECK_FRAMES) {
            // A failed check keeps the overlays as they are; the next one tries again.
            if let Ok(monitors) = monitor_rects()
                && monitors != self.monitors
            {
                // `OnScreensChanged`: an overlay per monitor again.
                self.overlays.clear();
                self.overlays = monitors.iter().map(|m| Overlay::new(*m)).collect::<anyhow::Result<Vec<_>>>()?;
                self.monitors = monitors;
            }
        }
        for overlay in &mut self.overlays {
            let frame = self.highlighter.effect_bounds(overlay.screen()).and_then(|b| self.highlighter.render(b, now).map(|p| (b, p)));
            overlay.show(frame.as_ref().map(|(b, p)| (*b, p)))?;
        }
        Ok(())
    }
}

/// The monitors in desktop pixels; an error when there are none to draw on.
fn monitor_rects() -> anyhow::Result<Vec<Rect>> {
    let rects: Vec<Rect> = sharex_capture::monitors()?.iter().map(|m| Rect::new(m.bounds.x, m.bounds.y, m.bounds.width as i32, m.bounds.height as i32)).collect();
    anyhow::ensure!(!rects.is_empty(), "no monitors were found");
    Ok(rects)
}

#[derive(Default)]
struct MouseHighlighterGlobal {
    service: Option<Service>,
    frames: Option<Task<()>>,
}

impl Global for MouseHighlighterGlobal {}

/// Whether it is on (`IsManuallyActive`).
pub fn is_active(cx: &App) -> bool {
    cx.try_global::<MouseHighlighterGlobal>().is_some_and(|g| g.service.is_some())
}

/// `MouseHighlighterManager.Toggle`: starts it with `options`, or stops it. A failure to start says why.
pub fn toggle(options: &MouseHighlighterOptions, cx: &mut App) {
    if is_active(cx) {
        stop(cx);
        return;
    }
    match Service::start(options) {
        Ok(service) => {
            let frames = cx.spawn(async move |cx| loop {
                cx.background_executor().timer(FRAME).await;
                let alive = cx.update(|cx| {
                    let result = match cx.default_global::<MouseHighlighterGlobal>().service.as_mut() {
                        Some(service) => service.frame(),
                        None => return false,
                    };
                    if let Err(e) = result {
                        // `StopOnError`.
                        log::warn!("mouse highlighting failed: {e:#}");
                        stop(cx);
                        start_failed(&e, cx);
                        return false;
                    }
                    true
                });
                if !alive {
                    break;
                }
            });
            let global = cx.default_global::<MouseHighlighterGlobal>();
            global.service = Some(service);
            global.frames = Some(frames);
        }
        Err(e) => {
            log::warn!("could not start mouse highlighting: {e:#}");
            start_failed(&e, cx);
        }
    }
}

/// `RefreshOptions`: new options for a running highlighter.
pub fn refresh_options(options: &MouseHighlighterOptions, cx: &mut App) {
    if let Some(service) = cx.default_global::<MouseHighlighterGlobal>().service.as_mut() {
        service.highlighter.update_options(to_options(options));
        // `DiscardPendingEvents`: presses from before the change don't come back with the new options.
        let _ = service.input.drain();
    }
}

/// Stops it: the hook is removed and the overlays closed (`Shutdown`).
pub fn stop(cx: &mut App) {
    let global = cx.default_global::<MouseHighlighterGlobal>();
    global.service = None;
    global.frames = None;
}

/// `ActivateOnStartup`: on at startup with Auto activate.
pub fn activate_on_startup(options: &MouseHighlighterOptions, cx: &mut App) {
    if options.auto_activate {
        toggle(options, cx);
    }
}

fn start_failed(e: &anyhow::Error, cx: &mut App) {
    let text = format!("{} {e}", tr(t::MouseHighlighter_StartFailed));
    sharex_ui::message_box::show_error(text, "ShareX".into(), |_| {}, cx);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_map_to_the_effects_options() {
        let s = MouseHighlighterOptions { mode: MouseHighlightMode::Circle, radius: 33, ..Default::default() };
        let o = to_options(&s);
        assert_eq!(o.mode, mh::Mode::Circle);
        assert_eq!(o.radius, 33);
        assert_eq!(o.primary_color, [0x36, 0xA9, 0xE1, 0xA6]);
        assert_eq!(o.always_color[3], 0);
        assert_eq!(to_options(&MouseHighlighterOptions::default()), mh::Options::default());
    }
}
