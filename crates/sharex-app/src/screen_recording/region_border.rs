//! 1px dashed recording region outline (`RecordingRegionBorder.cs`) and standalone setup preview window.

use gpui::{
    canvas, div, fill, point, px, size, App, AppContext, Bounds, Context, IntoElement,
    ParentElement, Pixels, Render, SharedString, Styled, Window, WindowBackgroundAppearance,
    WindowBounds, WindowHandle, WindowKind, WindowOptions,
};
use sharex_record::PixelRect;
use sharex_theme::Rgba8;
use sharex_ui::hsla;

/// Width in physical pixels of the dashed border drawn around the capture region.
pub const BORDER_PIXELS: i32 = 1;

/// Dash and gap length (px) matching `new DashStyle([5, 5], 0)` and `new DashStyle([5, 5], 5)`.
pub const DASH_LENGTH: f32 = 5.0;

/// Semi-opaque dark backdrop behind the accent dashes (`Color.FromArgb(220, 20, 20, 20)`).
pub const BACKDROP_COLOR: Rgba8 = Rgba8::argb(0xDC14_1414);

/// Goldenrod accent used while waiting, paused, or configuring (`Brushes.Goldenrod`).
pub const GOLDENROD: Rgba8 = Rgba8::rgb(0xDAA520);

/// Red accent used while actively recording (`Brushes.Red`).
pub const RECORDING_RED: Rgba8 = Rgba8::rgb(0xFF0000);

/// Lime accent of the Scrolling capture region (`ScrollingCaptureRegionWindow`, `AccentBrush="Lime"`).
pub const LIME: Rgba8 = Rgba8::rgb(0x00FF00);

/// Which accent color the region border and status dot display.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BorderAccent {
    #[default]
    Waiting,
    Recording,
    /// Scrolling capture's region while it captures.
    Scrolling,
}

impl BorderAccent {
    pub const fn color(self) -> Rgba8 {
        match self {
            Self::Waiting => GOLDENROD,
            Self::Recording => RECORDING_RED,
            Self::Scrolling => LIME,
        }
    }
}

/// Computes `[start, end]` intervals along a span of `length` pixels for a repeating dash pattern
/// `(dash, gap)` starting at `phase` pixels into the cycle.
pub fn dash_segments(length: f32, dash: f32, gap: f32, phase: f32) -> Vec<(f32, f32)> {
    if !length.is_finite() || length <= 0.0 || dash <= 0.0 || gap <= 0.0 {
        return Vec::new();
    }
    let period = dash + gap;
    let mut pos = -(phase.rem_euclid(period));
    let mut out = Vec::new();
    while pos < length {
        let start = pos.max(0.0);
        let end = (pos + dash).min(length);
        if end > start {
            out.push((start, end));
        }
        pos += period;
    }
    out
}

/// Paints a 1px alternating two-color dashed rectangle around `bounds`, matching `RecordingRegionBorder.Render`.
pub fn paint_dashed_rect(bounds: Bounds<Pixels>, accent: Rgba8, window: &mut Window) {
    let w = f32::from(bounds.size.width);
    let h = f32::from(bounds.size.height);
    if w <= 1.0 || h <= 1.0 {
        return;
    }
    let stroke = (1.0 / window.scale_factor().max(1.0)).max(0.5);
    let x0 = f32::from(bounds.origin.x);
    let y0 = f32::from(bounds.origin.y);
    let x1 = x0 + w - stroke;
    let y1 = y0 + h - stroke;

    let passes = [(BACKDROP_COLOR, 0.0), (accent, DASH_LENGTH)];
    for (color, phase) in passes {
        let paint_color = hsla(color);
        for (a, b) in dash_segments(w, DASH_LENGTH, DASH_LENGTH, phase) {
            let top = Bounds::new(point(px(x0 + a), px(y0)), size(px(b - a), px(stroke)));
            window.paint_quad(fill(top, paint_color));
            let bottom = Bounds::new(point(px(x0 + a), px(y1)), size(px(b - a), px(stroke)));
            window.paint_quad(fill(bottom, paint_color));
        }
        for (a, b) in dash_segments(h, DASH_LENGTH, DASH_LENGTH, phase) {
            let left = Bounds::new(point(px(x0), px(y0 + a)), size(px(stroke), px(b - a)));
            window.paint_quad(fill(left, paint_color));
            let right = Bounds::new(point(px(x1), px(y0 + a)), size(px(stroke), px(b - a)));
            window.paint_quad(fill(right, paint_color));
        }
    }
}

/// Reusable GPUI element for the 1px dashed recording border.
pub struct RecordingRegionBorder {
    accent: BorderAccent,
}

impl RecordingRegionBorder {
    pub const fn new(accent: BorderAccent) -> Self {
        Self { accent }
    }

    pub fn into_element(self) -> impl IntoElement {
        let accent = self.accent.color();
        canvas(
            |_, _, _| (),
            move |bounds: Bounds<Pixels>, _, window: &mut Window, _: &mut App| {
                paint_dashed_rect(bounds, accent, window);
            },
        )
        .size_full()
    }
}

/// Matched monitor geometry and GPUI display ID for a screen recording overlay.
#[derive(Clone, Copy, Debug)]
pub(crate) struct LayerMonitor {
    pub bounds: PixelRect,
    pub logical: (f32, f32, f32, f32),
    pub scale: f32,
    pub display_id: Option<gpui::DisplayId>,
}

/// Finds the monitor and matching GPUI display for `region`.
pub(crate) fn match_layer_monitor(region: PixelRect, cx: &App) -> Option<LayerMonitor> {
    let monitors = sharex_capture::monitors().ok()?;
    if monitors.is_empty() {
        return None;
    }
    let center = (
        region.x + region.width as i32 / 2,
        region.y + region.height as i32 / 2,
    );
    let idx = monitors
        .iter()
        .position(|m| m.bounds.contains(center.0, center.1))
        .or_else(|| monitors.iter().position(|m| m.primary))
        .unwrap_or(0);
    let mon = &monitors[idx];
    let displays = cx.displays();
    let monitor_rects: Vec<(f32, f32, f32, f32)> = monitors.iter().map(|m| m.logical).collect();
    let display_rects: Vec<(f32, f32, f32, f32)> = displays
        .iter()
        .map(|d| {
            let b = d.bounds();
            (
                f32::from(b.origin.x),
                f32::from(b.origin.y),
                f32::from(b.size.width),
                f32::from(b.size.height),
            )
        })
        .collect();
    let matched = sharex_region::match_displays(&monitor_rects, &display_rects);
    let display_id = matched
        .get(idx)
        .and_then(|d| *d)
        .map(|di| displays[di].id());
    Some(LayerMonitor {
        bounds: PixelRect::new(mon.bounds.x, mon.bounds.y, mon.bounds.width, mon.bounds.height),
        logical: mon.logical,
        scale: mon.scale_factor.max(0.5),
        display_id,
    })
}

/// Converts a physical desktop `region` (with 1px outer border) into monitor-local logical
/// coordinates clamped within the monitor's logical bounds.
pub fn monitor_local_border_rect(
    region: PixelRect,
    monitor_bounds: PixelRect,
    monitor_logical: (f32, f32),
    scale: f32,
) -> Bounds<Pixels> {
    let scale = scale.max(0.5);
    let mon_w = monitor_bounds.width as i32;
    let mon_h = monitor_bounds.height as i32;
    let left_px = (region.x - BORDER_PIXELS - monitor_bounds.x).clamp(0, (mon_w - 2).max(0));
    let top_px = (region.y - BORDER_PIXELS - monitor_bounds.y).clamp(0, (mon_h - 2).max(0));
    let right_px =
        (region.right() + BORDER_PIXELS - monitor_bounds.x).clamp(left_px + 2, mon_w.max(2));
    let bottom_px =
        (region.bottom() + BORDER_PIXELS - monitor_bounds.y).clamp(top_px + 2, mon_h.max(2));

    let max_w = monitor_logical.0.max(2.0);
    let max_h = monitor_logical.1.max(2.0);
    let x = (left_px as f32 / scale).clamp(0.0, (max_w - 2.0).max(0.0));
    let y = (top_px as f32 / scale).clamp(0.0, (max_h - 2.0).max(0.0));
    let w = ((right_px - left_px) as f32 / scale).clamp(2.0, (max_w - x).max(2.0));
    let h = ((bottom_px - top_px) as f32 / scale).clamp(2.0, (max_h - y).max(2.0));
    Bounds::new(point(px(x), px(y)), size(px(w), px(h)))
}

/// Borderless transparent window that draws the region outline behind the pre-recording setup bar
/// (`ScrollingCaptureRegionWindow` in `ScreenRecorderBarWindow.ShowRegion`).
pub struct RegionOutlineWindow {
    accent: BorderAccent,
    overlay_rect: Option<Bounds<Pixels>>,
}

impl RegionOutlineWindow {
    /// Opens a transparent border window 1px outside `region` (in desktop pixels).
    pub fn open(
        region: PixelRect,
        title: impl Into<SharedString>,
        accent: BorderAccent,
        cx: &mut App,
    ) -> anyhow::Result<WindowHandle<Self>> {
        let title = title.into();
        if crate::sys::layer_record::use_layer_shell()
            && let Some(lm) = match_layer_monitor(region, cx)
            && let Some(kind) =
                crate::sys::layer_record::fullscreen_overlay_kind("sharex-record-border", false)
        {
            let rect = monitor_local_border_rect(
                region,
                lm.bounds,
                (lm.logical.2, lm.logical.3),
                lm.scale,
            );
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                    point(px(0.0), px(0.0)),
                    size(px(lm.logical.2.max(1.0)), px(lm.logical.3.max(1.0))),
                ))),
                display_id: lm.display_id,
                titlebar: None,
                focus: false,
                show: true,
                kind,
                is_movable: false,
                is_resizable: false,
                is_minimizable: false,
                window_background: WindowBackgroundAppearance::Transparent,
                app_id: Some("ShareX".into()),
                ..Default::default()
            };
            let title_layer = title.clone();
            match cx.open_window(options, move |window, cx| {
                window.set_window_title(&title_layer);
                crate::sys::layer_record::set_input_region(window, Some(&[]));
                cx.new(|_| Self {
                    accent,
                    overlay_rect: Some(rect),
                })
            }) {
                Ok(handle) => return Ok(handle),
                Err(e) if crate::sys::layer_record::unsupported(&e) => {}
                Err(e) => return Err(e),
            }
        }

        let frame_x = region.x.saturating_sub(BORDER_PIXELS);
        let frame_y = region.y.saturating_sub(BORDER_PIXELS);
        let frame_w = region.width.saturating_add((BORDER_PIXELS * 2) as u32) as i32;
        let frame_h = region.height.saturating_add((BORDER_PIXELS * 2) as u32) as i32;
        let screens = crate::actions_toolbar::screens();
        let scale = crate::actions_toolbar::screen_at(&screens, (frame_x, frame_y))
            .map_or(1.0, |s| s.scale);
        let logical_size = size(px(frame_w as f32 / scale), px(frame_h as f32 / scale));
        let (bounds, display_id) =
            crate::actions_toolbar::placement((frame_x, frame_y), logical_size, cx)
                .unwrap_or_else(|| {
                    (
                        Bounds::new(point(px(frame_x as f32), px(frame_y as f32)), logical_size),
                        None,
                    )
                });
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            display_id,
            titlebar: None,
            focus: false,
            show: true,
            kind: WindowKind::PopUp,
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            window_background: WindowBackgroundAppearance::Transparent,
            app_id: Some("ShareX".into()),
            ..Default::default()
        };
        let handle = cx.open_window(options, move |window, cx| {
            window.set_window_title(&title);
            crate::platform::make_menu_popup(
                window,
                false,
                Some((frame_x, frame_y, frame_w, frame_h)),
                cx,
            );
            // Only the 1px frame is drawn, so the window keeps only it and the pointer goes through to the region
            // under it (`ApplyNativeFrameRegion`, `WS_EX_TRANSPARENT`).
            crate::sys::make_frame_only(
                crate::platform::native_handle(window),
                frame_w,
                frame_h,
                BORDER_PIXELS,
                cx,
            );
            cx.new(|_| Self {
                accent,
                overlay_rect: None,
            })
        })?;
        Ok(handle)
    }

    pub fn set_accent(&mut self, accent: BorderAccent, cx: &mut Context<Self>) {
        if self.accent != accent {
            self.accent = accent;
            cx.notify();
        }
    }
}

impl Render for RegionOutlineWindow {
    fn render(&mut self, window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        sharex_ui::border::set_scale(window);
        if let Some(rect) = self.overlay_rect {
            div().relative().size_full().child(
                div()
                    .absolute()
                    .left(rect.origin.x)
                    .top(rect.origin.y)
                    .w(rect.size.width)
                    .h(rect.size.height)
                    .child(RecordingRegionBorder::new(self.accent).into_element()),
            )
        } else {
            div()
                .size_full()
                .child(RecordingRegionBorder::new(self.accent).into_element())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dash_segments_alternate_and_clip_to_length() {
        let phase0 = dash_segments(20.0, 5.0, 5.0, 0.0);
        assert_eq!(phase0, vec![(0.0, 5.0), (10.0, 15.0)]);

        let phase5 = dash_segments(20.0, 5.0, 5.0, 5.0);
        assert_eq!(phase5, vec![(5.0, 10.0), (15.0, 20.0)]);

        let clipped = dash_segments(12.0, 5.0, 5.0, 0.0);
        assert_eq!(clipped, vec![(0.0, 5.0), (10.0, 12.0)]);

        assert!(dash_segments(0.0, 5.0, 5.0, 0.0).is_empty());
        assert!(dash_segments(-10.0, 5.0, 5.0, 0.0).is_empty());
    }

    #[test]
    fn border_accent_colors_match_reference() {
        assert_eq!(BorderAccent::Waiting.color(), GOLDENROD);
        assert_eq!(BorderAccent::Recording.color(), RECORDING_RED);
    }

    #[test]
    fn monitor_local_border_rect_handles_fullscreen_and_secondary_monitors() {
        // Fullscreen 3840x2160 at 1.25x clamps cleanly to monitor's 3072x1728 logical bounds.
        let full = monitor_local_border_rect(
            PixelRect::new(0, 0, 3840, 2160),
            PixelRect::new(0, 0, 3840, 2160),
            (3072.0, 1728.0),
            1.25,
        );
        assert_eq!(
            full,
            Bounds::new(point(px(0.0), px(0.0)), size(px(3072.0), px(1728.0)))
        );

        // Sub-region on primary monitor expands by 1px on each edge.
        let sub = monitor_local_border_rect(
            PixelRect::new(100, 200, 640, 360),
            PixelRect::new(0, 0, 3840, 2160),
            (3072.0, 1728.0),
            1.25,
        );
        assert_eq!(
            sub,
            Bounds::new(
                point(px(99.0 / 1.25), px(199.0 / 1.25)),
                size(px(642.0 / 1.25), px(362.0 / 1.25))
            )
        );

        // Second monitor offset to x=3840 maps into monitor-local coordinates starting at x=0.
        let second = monitor_local_border_rect(
            PixelRect::new(3940, 100, 400, 300),
            PixelRect::new(3840, 0, 1920, 1080),
            (1920.0, 1080.0),
            1.0,
        );
        assert_eq!(
            second,
            Bounds::new(point(px(99.0), px(99.0)), size(px(402.0), px(302.0)))
        );
    }
}
