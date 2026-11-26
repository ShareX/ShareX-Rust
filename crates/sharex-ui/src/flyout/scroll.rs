//! The scroll buttons of a menu whose items don't fit: Fluent's `FluentMenuScrollViewer` (Avalonia 12.1.6
//! `MenuScrollViewer.xaml`), which the `ContextMenu` and `MenuFlyoutPresenter` templates use. It has no scroll bar: a
//! `RepeatButton` with an up chevron is docked at the top and one with a down chevron at the bottom, each shown only
//! when there is more in its direction (`MenuScrollingVisibilityConverter`), and the items scroll between them.
//!
//! Measured on the C# app (dark theme, a File uploader submenu taller than a 720px work area): each button is 19px
//! tall and as wide as the menu inside its padding, the chevron 8px wide and centred; a click scrolls 16px, a held
//! press 16px more after 300ms and then every 100ms (144px after a one second hold); a pressed button is 98% of its
//! size.

use sharex_theme::{Palette, Rgba8};
use std::time::Duration;

/// A button's height: `ButtonPadding` (8,5,8,6) around the `ScrollBarButtonArrowIconFontSize` (8px) `Viewbox`.
pub(super) const BUTTON_HEIGHT: f32 = 19.0;
/// The `Viewbox`'s top inside the button (the padding's top).
const CHEVRON_TOP: f32 = 5.0;
/// `ScrollBarButtonArrowIconFontSize`: the `Viewbox` the 20-unit chevron path is scaled into.
const CHEVRON_SIZE: f32 = 8.0;
/// `ScrollViewer.LineUp`/`LineDown` move `SmallChange`, 16px (`DefaultSmallChange`) for the menu's `StackPanel`.
pub(super) const LINE: f32 = 16.0;
/// `RepeatButton.Delay`: the wait before a held press repeats.
pub(super) const DELAY: Duration = Duration::from_millis(300);
/// `RepeatButton.Interval`: the time between repeats.
pub(super) const INTERVAL: Duration = Duration::from_millis(100);
/// `RepeatButton:pressed` renders at `scale(0.98)` about its centre.
pub(super) const PRESSED_SCALE: f32 = 0.98;
/// `ControlCornerRadius`.
pub(super) const RADIUS: f32 = 3.0;

/// Layout rounding leaves fractions of a pixel; Avalonia compares with `MathUtilities.AreClose`.
const EPSILON: f32 = 0.01;

/// Which way a button scrolls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Dir {
    Up,
    Down,
}

/// The buttons a menu shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Buttons {
    pub up: bool,
    pub down: bool,
}

impl Buttons {
    /// `MenuScrollingVisibilityConverter` for a menu scrolled `scrolled` px down, `extent` px of items (with the
    /// scroller margin) in `area` px (the scroll viewer's height, buttons included), where the last layout showed
    /// `last`. Nothing shows when the items fit. The up button shows once the menu is scrolled at all; the down button
    /// until the menu is scrolled to the end of the viewport the last layout had, so it stays put when the up button
    /// appears and takes room, and once hidden it stays hidden at the end (the menu is then that much taller).
    /// `laid_out_max` is that end as the last layout measured it, once there was one: GPUI rounds each length to device
    /// pixels, so at a fractional scale the sum of the lengths is off by up to a pixel or two.
    pub fn new(scrolled: f32, extent: f32, area: f32, last: Buttons, laid_out_max: Option<f32>) -> Buttons {
        if extent <= area + EPSILON {
            return Buttons::default();
        }
        let max = laid_out_max.unwrap_or_else(|| extent - (area - last.height()));
        Buttons { up: scrolled > EPSILON, down: scrolled < max - EPSILON }
    }

    /// The height the shown buttons take from the items.
    pub fn height(self) -> f32 {
        BUTTON_HEIGHT * (u8::from(self.up) + u8::from(self.down)) as f32
    }

    pub fn shows(self, dir: Dir) -> bool {
        match dir {
            Dir::Up => self.up,
            Dir::Down => self.down,
        }
    }
}

/// How far down the menu is scrolled after one line in `dir` (`LineUp`/`LineDown`), between 0 and `max`.
pub(super) fn line(scrolled: f32, max: f32, dir: Dir) -> f32 {
    let to = match dir {
        Dir::Up => scrolled - LINE,
        Dir::Down => scrolled + LINE,
    };
    to.min(max).max(0.0)
}

/// How far down to scroll so a row between `row.0` and `row.1` shows in a viewport between `view.0` and `view.1`
/// (window coordinates, the menu scrolled `scrolled` px), as `BringIntoView` on the focused item does: a row above
/// the viewport moves to its top, one below to its bottom, one in view stays. `None` when it is in view.
pub(super) fn reveal(scrolled: f32, row: (f32, f32), view: (f32, f32)) -> Option<f32> {
    if row.0 < view.0 {
        Some(scrolled - (view.0 - row.0))
    } else if row.1 > view.1 {
        Some(scrolled + (row.1 - view.1))
    } else {
        None
    }
}

/// Where row `index` starts in the items (`row_heights` the height of each row, after the 4px scroller margin):
/// what a menu that opens with that row focused scrolls to. Before the popup is laid out its viewport is empty, so
/// `BringIntoView` puts the row at the top: a submenu opened from the keyboard opens scrolled 4px, with its up
/// button showing, when its items don't fit.
pub(super) fn row_top(row_heights: impl IntoIterator<Item = f32>, index: usize) -> f32 {
    4.0 + row_heights.into_iter().take(index).sum::<f32>()
}

/// A button's colours: `RepeatButtonBackgroundPointerOver` (the base colour at 10%) under the pointer,
/// `RepeatButtonBackgroundPressed` (`SystemBaseMediumLowColor`, the base colour at 40%) pressed, and the chevron in
/// `ScrollBarButtonArrowForeground` (`SystemBaseHighColor`) in every state. At rest the button is transparent.
/// Measured on the C# menu: #404040 under the pointer and #808080 pressed over the dark #2B2B2B, #DADADA and #919191
/// over the light #F2F2F2.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Colors {
    pub hover: Rgba8,
    pub pressed: Rgba8,
    pub chevron: Rgba8,
}

pub(super) fn colors(p: &Palette) -> Colors {
    if p.is_dark() {
        Colors { hover: Rgba8::argb(0x19FFFFFF), pressed: Rgba8::argb(0x66FFFFFF), chevron: Rgba8::rgb(0xFFFFFF) }
    } else {
        Colors { hover: Rgba8::argb(0x19000000), pressed: Rgba8::argb(0x66000000), chevron: Rgba8::rgb(0x000000) }
    }
}

/// A rectangle as x, y, width and height.
pub(super) type Rect = (f32, f32, f32, f32);

/// The button's background and chevron inside a button at `(x, y)` sized `(w, h)`, pressed or not: the background
/// rectangle (x, y, w, h) and the chevron's points. The chevron path (20 units) is scaled into the 8px `Viewbox`,
/// centred across and 5px from the top; a pressed button and its chevron shrink to 98% about the button's centre.
pub(super) fn button_shape(dir: Dir, (x, y, w, h): Rect, pressed: bool) -> (Rect, [(f32, f32); 6]) {
    let path = match dir {
        Dir::Up => crate::scroll_bar::ARROW_UP,
        Dir::Down => crate::scroll_bar::ARROW_DOWN,
    };
    let scale = CHEVRON_SIZE / 20.0;
    let origin = (x + (w - CHEVRON_SIZE) / 2.0, y + CHEVRON_TOP);
    let mut points = path.map(|(px, py)| (origin.0 + px * scale, origin.1 + py * scale));
    let mut rect = (x, y, w, h);
    if pressed {
        let (cx, cy) = (x + w / 2.0, y + h / 2.0);
        let shrink = |(px, py): (f32, f32)| (cx + (px - cx) * PRESSED_SCALE, cy + (py - cy) * PRESSED_SCALE);
        points = points.map(shrink);
        rect = (cx - w * PRESSED_SCALE / 2.0, cy - h * PRESSED_SCALE / 2.0, w * PRESSED_SCALE, h * PRESSED_SCALE);
    }
    (rect, points)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: Buttons = Buttons { up: false, down: false };
    const DOWN: Buttons = Buttons { up: false, down: true };
    const BOTH: Buttons = Buttons { up: true, down: true };
    const UP: Buttons = Buttons { up: true, down: false };

    #[test]
    fn no_buttons_when_the_items_fit() {
        assert_eq!(Buttons::new(0.0, 300.0, 300.0, NONE, None), NONE);
        assert_eq!(Buttons::new(0.0, 120.0, 300.0, DOWN, Some(0.0)), NONE);
    }

    #[test]
    fn the_down_button_shows_at_the_top_and_the_up_button_once_scrolled() {
        // The C# File uploader submenu: 1128px of items in a 714px scroll viewer (720px less the border and padding).
        assert_eq!(Buttons::new(0.0, 1128.0, 714.0, NONE, None), DOWN);
        assert_eq!(Buttons::new(0.0, 1128.0, 714.0, DOWN, None), DOWN);
        assert_eq!(Buttons::new(16.0, 1128.0, 714.0, DOWN, None), BOTH);
        assert_eq!(Buttons::new(16.0, 1128.0, 714.0, BOTH, None), BOTH);
    }

    #[test]
    fn the_down_button_goes_at_the_end_and_stays_gone_there() {
        let (extent, area) = (1128.0, 714.0);
        // With both buttons the viewport is 676px, so the end is 452px down.
        assert_eq!(Buttons::new(451.0, extent, area, BOTH, None), BOTH);
        assert_eq!(Buttons::new(452.0, extent, area, BOTH, None), UP);
        // Without it the viewport grows to 695px and the menu is clamped to 433px down: still at the end.
        assert_eq!(Buttons::new(433.0, extent, area, UP, None), UP);
        // A line up from there brings it back.
        assert_eq!(Buttons::new(417.0, extent, area, UP, None), BOTH);
    }

    #[test]
    fn the_end_is_where_the_last_layout_put_it() {
        // At 125% the rounded layout ends 451.2px down, short of the 452px the lengths add up to: the down button
        // goes there, where a line can't scroll any further.
        assert_eq!(Buttons::new(451.2, 1128.0, 714.0, BOTH, Some(451.2)), UP);
        assert_eq!(Buttons::new(435.2, 1128.0, 714.0, BOTH, Some(451.2)), BOTH);
    }

    #[test]
    fn a_line_is_16px_within_the_range() {
        assert_eq!(line(0.0, 453.0, Dir::Down), 16.0);
        assert_eq!(line(16.0, 453.0, Dir::Up), 0.0);
        assert_eq!(line(10.0, 453.0, Dir::Up), 0.0);
        assert_eq!(line(445.0, 453.0, Dir::Down), 453.0);
        // Nine lines: a click held for one second (repeats at 300, 400, ..., 1000ms and the click on release).
        let held = 1 + (1000 - DELAY.as_millis() as u32) / INTERVAL.as_millis() as u32;
        assert_eq!(held + 1, 9);
        assert_eq!((0..held + 1).fold(32.0, |s, _| line(s, 1000.0, Dir::Down)), 176.0);
    }

    #[test]
    fn the_focused_row_is_brought_into_view_at_the_nearer_edge() {
        // Viewport 22..697 (both buttons shown).
        assert_eq!(reveal(100.0, (300.0, 328.0), (22.0, 697.0)), None);
        assert_eq!(reveal(0.0, (679.0, 707.0), (22.0, 697.0)), Some(10.0));
        assert_eq!(reveal(100.0, (10.0, 38.0), (22.0, 697.0)), Some(88.0));
    }

    #[test]
    fn a_menu_opened_focused_scrolls_to_the_rows_top() {
        assert_eq!(row_top([28.0; 40], 0), 4.0);
        assert_eq!(row_top([28.0, 9.0, 28.0], 2), 4.0 + 37.0);
    }

    #[test]
    fn the_buttons_are_the_base_colour_at_10_and_40_percent_with_the_chevron_in_it() {
        let dark = colors(&Palette::dark());
        assert_eq!((dark.hover, dark.pressed, dark.chevron), (Rgba8::argb(0x19FFFFFF), Rgba8::argb(0x66FFFFFF), Rgba8::rgb(0xFFFFFF)));
        let light = colors(&Palette::light());
        assert_eq!((light.hover, light.pressed, light.chevron), (Rgba8::argb(0x19000000), Rgba8::argb(0x66000000), Rgba8::rgb(0x000000)));
    }

    #[test]
    fn the_chevron_is_8px_wide_centred_and_shrinks_with_a_pressed_button() {
        // The C# bottom button: x 7..210, y 698..717 in a 217px menu; its chevron covers x 105..112, y 704..708.
        let (rect, pts) = button_shape(Dir::Down, (7.0, 698.0, 203.0, 19.0), false);
        assert_eq!(rect, (7.0, 698.0, 203.0, 19.0));
        let xs = pts.map(|p| p.0);
        let ys = pts.map(|p| p.1);
        let (min_x, max_x) = (xs.iter().copied().fold(f32::MAX, f32::min), xs.iter().copied().fold(f32::MIN, f32::max));
        let (min_y, max_y) = (ys.iter().copied().fold(f32::MAX, f32::min), ys.iter().copied().fold(f32::MIN, f32::max));
        assert!((min_x - 104.57).abs() < 0.01 && (max_x - 112.43).abs() < 0.01, "{min_x}..{max_x}");
        assert!((min_y - 704.82).abs() < 0.01 && (max_y - 709.1).abs() < 0.01, "{min_y}..{max_y}");
        // Pressed: 98% about the centre, 2px narrower on each side as measured (x 9..207).
        let (rect, _) = button_shape(Dir::Down, (7.0, 698.0, 203.0, 19.0), true);
        assert!((rect.0 - 9.03).abs() < 0.01 && (rect.2 - 198.94).abs() < 0.01, "{rect:?}");
    }
}
