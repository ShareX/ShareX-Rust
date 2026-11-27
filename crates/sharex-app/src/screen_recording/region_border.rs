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

/// Which accent color the region border and status dot display.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BorderAccent {
    #[default]
    Waiting,
    Recording,
}

impl BorderAccent {
    pub const fn color(self) -> Rgba8 {
        match self {
            Self::Waiting => GOLDENROD,
            Self::Recording => RECORDING_RED,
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

/// Borderless transparent window that draws the region outline behind the pre-recording setup bar
/// (`ScrollingCaptureRegionWindow` in `ScreenRecorderBarWindow.ShowRegion`).
pub struct RegionOutlineWindow {
    accent: BorderAccent,
}

impl RegionOutlineWindow {
    /// Opens a transparent border window 1px outside `region` (in desktop pixels).
    pub fn open(
        region: PixelRect,
        title: impl Into<SharedString>,
        accent: BorderAccent,
        cx: &mut App,
    ) -> anyhow::Result<WindowHandle<Self>> {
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
                .unwrap_or_else(|| (Bounds::new(point(px(frame_x as f32), px(frame_y as f32)), logical_size), None));
        let title = title.into();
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
            cx.new(|_| Self { accent })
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
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .child(RecordingRegionBorder::new(self.accent).into_element())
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
}
