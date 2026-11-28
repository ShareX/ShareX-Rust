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
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

/// `text` (one line) in the inherited text style, kerned and as wide as Avalonia lays it out.
pub fn rounded_text(text: impl Into<SharedString>) -> RoundedText {
    let text: SharedString = text.into();
    // `shape_line` takes one line; a label never holds a line break, but keep one from tripping it.
    let text = if text.contains(['\n', '\r']) { SharedString::from(text.replace(['\r', '\n'], " ")) } else { text };
    RoundedText { text, hit: None }
}

/// Which rows of its line box a text takes the pointer in, in Avalonia, at `scale`: a `TextBlock` with no background
/// is hit only inside its glyph run's bounds (`GlyphRunImpl.Bounds`), the union of the glyphs' ink boxes as Skia's
/// hinting gives them, rounded out to whole device pixels from the glyph's origin on the baseline. So it spans from
/// the tallest glyph's top to the lowest descender, cut to the line box. Measured on the reference's History settings
/// (#687), Inter SemiBold 13 in a 16px line: "Remember search text" takes rows 3 to 13, and "Remember window size and
/// position", whose "p" goes below the baseline, rows 3 to 15.
///
/// `baseline` is where the text's baseline is in the line box, `above` how far the ink goes above it and `below` how
/// far below it (negative when it ends above it). Returns `(top, bottom)`, the hit rows being `top <= y < bottom`.
pub(crate) fn text_hit_rows(line_box: f32, baseline: f32, above: f32, below: f32, scale: f32) -> (f32, f32) {
    // Ink that ends on a device pixel stays there: `f32` noise from the font units is far under a pixel.
    let out = |v: f32| ((v * scale) - 1e-3).ceil() / scale;
    let top = (baseline - out(above)).clamp(0.0, line_box);
    let bottom = (baseline + out(below)).clamp(top, line_box);
    (top, bottom)
}

/// GPUI's baseline in a line box of `line_height` (`ShapedLine::paint` centres the font's ascent and descent).
fn painted_baseline(line_height: f32, ascent: f32, descent: f32) -> f32 {
    (line_height - ascent - descent) / 2.0 + ascent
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
    /// Where to put the part of the text that takes the pointer at each prepaint ([`RoundedText::report_hit_bounds`]).
    hit: Option<Rc<Cell<Option<Bounds<Pixels>>>>>,
}

impl RoundedText {
    /// Puts the part of the text that takes the pointer in Avalonia in `cell` at each prepaint, for a control whose
    /// string content takes a click there and nowhere around it (a `ToggleSwitch`'s header): the rows of its ink
    /// ([`text_hit_rows`]), across the text's laid-out width. The glyphs' rounded-out boxes fill that width in the
    /// reference: "Remember window size and position" is 230 wide and takes a click in its first and last columns.
    /// A cluster with marks counts each of its characters' boxes at each of its glyphs' vertical offsets, which can
    /// take a little more than the ink: GPUI gives bounds only for a character, not for a shaped glyph.
    pub(crate) fn report_hit_bounds(mut self, cell: Rc<Cell<Option<Bounds<Pixels>>>>) -> Self {
        self.hit = Some(cell);
        self
    }

    /// How far the shaped text's ink goes above and below its baseline (positive up, as the font's own bounds are).
    /// `None` if the text system knows no glyph's bounds.
    fn ink_extent(&self, line: &ShapedLine, window: &Window) -> Option<(f32, f32)> {
        // GPUI's public bounds take a character, not a glyph: each glyph counts every character of its cluster (a
        // Thai or Devanagari mark shaped with its base shares the base's index), at the glyph's vertical offset.
        let mut starts: Vec<usize> = line.runs.iter().flat_map(|r| r.glyphs.iter().map(|g| g.index)).collect();
        starts.sort_unstable();
        starts.dedup();
        let mut extent: Option<(f32, f32)> = None;
        for run in &line.runs {
            for glyph in &run.glyphs {
                let end = starts.iter().copied().find(|&s| s > glyph.index).unwrap_or(self.text.len());
                let Some(cluster) = self.text.get(glyph.index..end) else { continue };
                // GPUI paints the glyph `position.y` below the baseline.
                let dy = f32::from(glyph.position.y);
                for ch in cluster.chars().filter(|c| !c.is_whitespace()) {
                    // The character's box in font units turned to pixels, y up: `origin.y` is the ink's bottom.
                    let Ok(b) = window.text_system().typographic_bounds(run.font_id, line.font_size, ch) else { continue };
                    let (bottom, top) = (f32::from(b.origin.y), f32::from(b.origin.y + b.size.height));
                    let (above, below) = extent.unwrap_or((f32::MIN, f32::MIN));
                    extent = Some((above.max(top - dy), below.max(dy - bottom)));
                }
            }
        }
        extent
    }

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

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), window: &mut Window, _: &mut App) {
        let Some(cell) = &self.hit else { return };
        let (line, line_height, _) = self.shape(window);
        let line_box = f32::from(bounds.size.height);
        let baseline = painted_baseline(f32::from(line_height), f32::from(line.ascent), f32::from(line.descent));
        // With no glyph bounds (no font, or a text system that can't tell), the whole line box takes the pointer.
        let (top, bottom) = match self.ink_extent(&line, window) {
            Some((above, below)) => text_hit_rows(line_box, baseline, above, below, window.scale_factor()),
            None => (0.0, line_box),
        };
        cell.set(Some(Bounds::new(bounds.origin + gpui::point(px(0.0), px(top)), gpui::size(bounds.size.width, px(bottom - top)))));
    }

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
    fn text_takes_the_pointer_only_in_the_rows_of_its_ink() {
        // Inter 13 in a 16px line: ascent 12.59 and descent 3.14 (1984 and 494 of 2048), so GPUI's baseline is at
        // 12.73. Its tall letters reach 9.8 above the baseline, round ones 0.2 below it and "p" 3.1 below it.
        let baseline = painted_baseline(16.0, 13.0 * 1984.0 / 2048.0, 13.0 * 494.0 / 2048.0);
        assert!((baseline - 12.729).abs() < 1e-3, "{baseline}");
        let rows = |(top, bottom): (f32, f32)| (top.ceil() as i32, bottom.ceil() as i32 - 1);
        // Measured on the reference (#687): "Remember search text" takes rows 3 to 13, and "Remember window size and
        // position" rows 3 to 15, cut by its line box.
        assert_eq!(rows(text_hit_rows(16.0, baseline, 9.8, 0.2, 1.0)), (3, 13));
        assert_eq!(rows(text_hit_rows(16.0, baseline, 9.8, 3.1, 1.0)), (3, 15));
        // Ink that ends on a pixel doesn't take the next one, and ink above the baseline only ends above it.
        assert_eq!(rows(text_hit_rows(16.0, 12.0, 9.0, 0.0, 1.0)), (3, 11));
        assert_eq!(rows(text_hit_rows(16.0, 12.0, 9.0, -5.5, 1.0)), (3, 6));
        // At 150% the ink rounds out to device pixels: 9.8 is 14.7 device pixels, so 15 (10 logical).
        let (top, bottom) = text_hit_rows(16.0, 12.0, 9.8, 0.2, 1.5);
        assert!((top - 2.0).abs() < 1e-4 && (bottom - 12.0 - 1.0 / 1.5).abs() < 1e-4, "{top} {bottom}");
    }

    #[test]
    fn a_line_break_in_a_label_becomes_a_space() {
        assert_eq!(rounded_text("a\nb").text.as_ref(), "a b");
        assert_eq!(rounded_text("Host").text.as_ref(), "Host");
    }
}
