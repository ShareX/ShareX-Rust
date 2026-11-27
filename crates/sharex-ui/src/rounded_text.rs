//! One line of text laid out as Avalonia lays out the `AccessText` of a control's string content (#575): shaped with
//! kerning, as HarfBuzz shapes it, and as wide as the text rounded up to whole device pixels, as Avalonia's layout
//! rounding rounds every desired size up (`LayoutHelper.RoundLayoutSizeUp`), its height as well as its width.
//!
//! GPUI's own text element rounds up to whole logical pixels, which is the same at 100% and up to a device pixel
//! wider at other scales, and on Windows it shapes without kerning (it hands DirectWrite its own list of features,
//! which leaves `kern` out). Either is enough to put a check box 1px off the reference's: "Date range" in Inter
//! SemiBold 13 is 69.15 unkerned and 68.94 kerned, and the reference's label is 69 wide.

use gpui::{
    px, App, Bounds, Element, ElementId, FontFeatures, GlobalElementId, InspectorElementId, IntoElement, LayoutId, Pixels, SharedString, ShapedLine,
    Style, TextAlign, Window,
};
use std::sync::Arc;

/// `text` (one line) in the inherited text style, kerned and as wide as Avalonia lays it out.
pub fn rounded_text(text: impl Into<SharedString>) -> RoundedText {
    let text: SharedString = text.into();
    // `shape_line` takes one line; a label never holds a line break, but keep one from tripping it.
    let text = if text.contains(['\n', '\r']) { SharedString::from(text.replace(['\r', '\n'], " ")) } else { text };
    RoundedText { text }
}

/// Avalonia's `LayoutHelper.RoundLayoutValueUp`: `value` (in logical pixels) rounded up to whole device pixels at
/// `scale`. At 100% that is a plain ceiling, as in Avalonia. At other scales a width that is a whole number of device
/// pixels stays: Avalonia cuts its doubles to 8 decimal places for that (`RoundTo8Digits`), which is finer than an
/// `f32` holds, so this lets the `f32` noise of the multiplication (1e-4 of a device pixel, under one Inter font unit
/// at 13px) through.
fn round_layout_up(value: f32, scale: f32) -> f32 {
    if scale == 1.0 {
        return value.ceil();
    }
    let device = value * scale;
    let whole = device.round();
    let device = if (device - whole).abs() < 1e-4 { whole } else { device.ceil() };
    device / scale
}

/// `features` with `kern` turned on, which HarfBuzz applies by default and GPUI's DirectWrite path doesn't.
fn kerned(features: &FontFeatures) -> FontFeatures {
    let mut list: Vec<(String, u32)> = features.0.iter().filter(|(tag, _)| tag != "kern").cloned().collect();
    list.push(("kern".into(), 1));
    FontFeatures(Arc::new(list))
}

/// See [`rounded_text`].
pub struct RoundedText {
    text: SharedString,
}

impl RoundedText {
    /// The text shaped in the current text style, that style's line height as GPUI's text paints it (whole logical
    /// pixels), and the line height as it is (for the layout, which rounds it up to device pixels as Avalonia does).
    fn shape(&self, window: &Window) -> (ShapedLine, Pixels, Pixels) {
        let mut style = window.text_style();
        style.font_features = kerned(&style.font_features);
        let rem = window.rem_size();
        let run = style.to_run(self.text.len());
        let line = window.text_system().shape_line(self.text.clone(), style.font_size.to_pixels(rem), &[run], None);
        (line, style.line_height_in_pixels(rem), style.line_height.to_pixels(style.font_size, rem))
    }
}

impl IntoElement for RoundedText {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for RoundedText {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        let (line, _, line_height) = self.shape(window);
        // Avalonia rounds the whole desired size up (`LayoutHelper.RoundLayoutSizeUp`): Inter 13's 15.73 line is 16,
        // Segoe UI 13's 17.29 is 18.
        let scale = window.scale_factor();
        let width = round_layout_up(f32::from(line.width), scale);
        let height = round_layout_up(f32::from(line_height), scale);
        let style = Style { size: gpui::size(px(width).into(), px(height).into()), flex_shrink: 0.0, ..Style::default() };
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), _: &mut Window, _: &mut App) {}

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), _: &mut (), window: &mut Window, cx: &mut App) {
        // Shaped again here, so a colour a hover or pressed style sets at paint time is used.
        let (line, line_height, _) = self.shape(window);
        if let Err(e) = line.paint(bounds.origin, line_height, TextAlign::Left, None, window, cx) {
            log::warn!("painting {:?} failed: {e:#}", self.text);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widths_round_up_to_whole_device_pixels_as_avalonia_rounds_them() {
        // Measured on the reference at 100% (#575): "Host" in Inter SemiBold 13 is 29.65 and its label 30 wide;
        // "Type" is 31.08 kerned and 32 wide.
        assert_eq!(round_layout_up(29.65, 1.0), 30.0);
        assert_eq!(round_layout_up(31.08, 1.0), 32.0);
        assert_eq!(round_layout_up(30.0, 1.0), 30.0);
        // At 100% any fraction rounds up, however small.
        assert_eq!(round_layout_up(11.000_488, 1.0), 12.0);
        // At 150% a device pixel is 2/3 of a logical one: 29.1 is 43.65 device pixels, so 44, which is 29.33.
        assert!((round_layout_up(29.1, 1.5) - 44.0 / 1.5).abs() < 1e-4);
        // 125%: 29.65 is 37.06 device pixels, so 38 (30.4); GPUI's own whole logical pixel would be 30.
        assert!((round_layout_up(29.65, 1.25) - 30.4).abs() < 1e-4);
        // A width already on a device pixel stays, though the `f32` holding it is a little over (31.2 is 31.20000076).
        assert!((round_layout_up(30.4, 1.25) - 30.4).abs() < 1e-4);
        assert!((round_layout_up(31.2, 1.25) - 31.2).abs() < 1e-4);
        assert!((round_layout_up(17.6, 1.25) - 17.6).abs() < 1e-4);
        // A line height: Inter 13 (15.73) is 16 at 100%, and 19 device pixels at 120%, not the 20 of a whole logical 16.
        assert_eq!(round_layout_up(13.0 * 2478.0 / 2048.0, 1.0), 16.0);
        assert!((round_layout_up(13.0 * 2478.0 / 2048.0, 1.2) - 19.0 / 1.2).abs() < 1e-4);
    }

    #[test]
    fn kerning_is_turned_on_and_other_features_kept() {
        let features = FontFeatures(Arc::new(vec![("calt".into(), 0), ("kern".into(), 0)]));
        assert_eq!(kerned(&features).0.as_slice(), &[("calt".to_string(), 0), ("kern".to_string(), 1)]);
        assert_eq!(kerned(&FontFeatures::default()).0.as_slice(), &[("kern".to_string(), 1)]);
    }

    #[test]
    fn a_line_break_in_a_label_becomes_a_space() {
        assert_eq!(rounded_text("a\nb").text.as_ref(), "a b");
        assert_eq!(rounded_text("Host").text.as_ref(), "Host");
    }
}
