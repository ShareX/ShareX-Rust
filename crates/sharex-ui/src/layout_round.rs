//! Avalonia's layout rounding, for lengths a view authors in GPUI at the window's scale.
//!
//! Avalonia rounds each element on its own (`LayoutHelper`): a margin, padding or spacing to the nearest device pixel
//! with halves to even, and a desired size up to whole device pixels. GPUI rounds every authored length to whole
//! device pixels too, but halves toward zero. At 100% the two agree; at 125% and 150% they don't: a 1px `Separator` is
//! 2 device pixels in the reference and 1 in GPUI, a `Margin="0,1"` is 2 + 2 at 150% and 1 + 1, so a list of them
//! drifts by a pixel a row (#1080). A length given as one of these is a whole number of device pixels, which GPUI
//! keeps as it is.

/// `LayoutHelper.RoundLayoutValue`: a margin, padding or spacing of `value` logical pixels at `scale`, to the nearest
/// device pixel, halves to even (.NET `Math.Round`).
pub fn round(value: f32, scale: f32) -> f32 {
    (value * scale).round_ties_even() / scale
}

/// `LayoutHelper.RoundLayoutValueUp`: a desired size of `value` logical pixels at `scale`, up to whole device pixels.
/// At 100% that is a plain ceiling. At other scales a size that is a whole number of device pixels stays: Avalonia
/// cuts its doubles to 8 decimal places for that (`RoundTo8Digits`), which is finer than an `f32` holds, so this lets
/// the `f32` noise of the multiplication and of summed lengths (up to 1e-3 of a device pixel) through.
pub fn round_up(value: f32, scale: f32) -> f32 {
    if scale == 1.0 {
        return value.ceil();
    }
    let device = value * scale;
    let whole = device.round();
    let device = if (device - whole).abs() < 1e-3 { whole } else { device.ceil() };
    device / scale
}

/// `Layoutable.ArrangeCore` with layout rounding: Avalonia rounds a child's origin, its layout slot's start plus its
/// margin, to the nearest device pixel (halves to even) relative to the parent, not the margin on its own. So the margin
/// a child gets depends on where its slot starts: at 125% a 6px margin (7.5 device pixels) is 8 from a slot at 0 and 7
/// from a slot at 71 (#1087). `start` is the slot's start in logical pixels, a whole number of device pixels (the sizes
/// before it are rounded up); the result is the margin to author, a whole number of device pixels.
pub fn margin_at(start: f32, margin: f32, scale: f32) -> f32 {
    let start = (start * scale).round();
    ((start + margin * scale).round_ties_even() - start) / scale
}

/// The gaps Avalonia leaves between the children of a `StackPanel` (or the rows of a `Grid`) with `Spacing`: each
/// child's slot starts at the sum of the sizes before it and the spacings, unrounded, and the child's origin is then
/// rounded (halves to even), so at 125% a 10px spacing (12.5 device pixels) after a 25 pixel row is 13, not 12 (#1087).
/// `sizes` are the children's heights (or widths) in logical pixels, each a whole number of device pixels (Avalonia
/// rounds desired sizes up). Returns the gap to author before each child after the first, and the panel's extent: its
/// desired size, rounded up, which can be a device pixel more than the children and the gaps.
pub fn stack(sizes: &[f32], spacing: f32, scale: f32) -> (Vec<f32>, f32) {
    let device: Vec<f32> = sizes.iter().map(|s| (s * scale).round()).collect();
    let spacing = spacing * scale;
    let mut gaps = Vec::new();
    let (mut sum, mut end) = (0.0_f32, 0.0_f32);
    for (i, size) in device.iter().enumerate() {
        if i > 0 {
            let origin = (sum + i as f32 * spacing).round_ties_even();
            gaps.push((origin - end) / scale);
            end = origin;
        }
        sum += size;
        end += size;
    }
    let raw = sum + device.len().saturating_sub(1) as f32 * spacing;
    let whole = raw.round();
    let extent = if (raw - whole).abs() < 1e-3 { whole } else { raw.ceil() };
    (gaps, extent.max(end) / scale)
}

/// The sizes of a row's or column's children as GPUI laid them out on the last frame, for the [`stack`] gaps between
/// them where a child's size depends on its content (a button's text). Keep one in the view, put a [`Measured::probe`]
/// in each child and author the gaps from [`Measured::gaps`]: a child's size doesn't depend on the gaps, so the second
/// frame has them right, and the probes ask for it.
#[derive(Clone, Default)]
pub struct Measured(std::rc::Rc<std::cell::RefCell<Vec<f32>>>);

impl Measured {
    /// The gaps before children 1 to `count - 1`, [`stack`]'s for the sizes measured last frame; `spacing` itself until
    /// every child has been measured.
    pub fn gaps(&self, count: usize, spacing: f32, scale: f32) -> Vec<f32> {
        self.gaps_and_trailing(count, spacing, scale).0
    }

    /// [`Measured::gaps`] and what the panel's rounded-up extent leaves after its last child (a device pixel or
    /// nothing), which belongs to the panel.
    fn gaps_and_trailing(&self, count: usize, spacing: f32, scale: f32) -> (Vec<f32>, f32) {
        // Sizes of children past `count` are stale: a later frame with more children measures them again.
        self.0.borrow_mut().truncate(count);
        let sizes = self.0.borrow();
        match sizes.get(..count) {
            Some(sizes) if sizes.iter().all(|s| *s >= 0.0) => {
                let (gaps, extent) = stack(sizes, spacing, scale);
                let end = sizes.iter().sum::<f32>() + gaps.iter().sum::<f32>();
                let trailing = ((extent - end) * scale).round().max(0.0) / scale;
                (gaps, trailing)
            }
            _ => (vec![spacing; count.saturating_sub(1)], 0.0),
        }
    }

    /// A column of `children` (a `StackPanel` or a `Grid`'s rows with `spacing`) with the gaps Avalonia leaves: each
    /// child in a wrapper with its gap above and a probe. The wrappers stretch their child across the column unless
    /// `align_start` (the column's `items_start`). A hidden row that keeps its spacing is an empty child.
    pub fn column(&self, children: Vec<gpui::AnyElement>, spacing: f32, align_start: bool, scale: f32) -> Vec<gpui::AnyElement> {
        use gpui::{IntoElement, ParentElement, Styled};
        let count = children.len();
        let (gaps, trailing) = self.gaps_and_trailing(count, spacing, scale);
        children
            .into_iter()
            .enumerate()
            .map(|(i, child)| {
                let gap = if i == 0 { 0.0 } else { gaps.get(i - 1).copied().unwrap_or(spacing) };
                // The panel's rounded-up extent leaves its last device pixel, if any, after the last row.
                let after = if i + 1 == count { trailing } else { 0.0 };
                let wrapper = gpui::div().relative().flex().flex_col().mt(gpui::px(gap)).mb(gpui::px(after));
                let wrapper = if align_start { wrapper.items_start() } else { wrapper };
                wrapper.child(child).child(self.probe(i, false)).into_any_element()
            })
            .collect()
    }

    /// Gives child `index` a known size instead of a measured one (a fixed column), so it needs no probe.
    pub fn set(&self, index: usize, size: f32) {
        let mut sizes = self.0.borrow_mut();
        if sizes.len() <= index {
            sizes.resize(index + 1, -1.0);
        }
        sizes[index] = size;
    }

    /// Records child `index`'s width (`horizontal`) or height each frame and asks for the next frame when it changed
    /// (not at 100%, where the gaps are whole pixels whatever the sizes). It fills the child's padding box, so the child
    /// must be `relative` and have no border along the measured axis, or the same on both sides. A child's size must not
    /// depend on the gaps (give a row's children `flex_none`), or the frames would not settle.
    pub fn probe(&self, index: usize, horizontal: bool) -> impl gpui::IntoElement {
        use gpui::Styled;
        let store = self.clone();
        gpui::canvas(
            move |bounds, window, _| {
                let size = f32::from(if horizontal { bounds.size.width } else { bounds.size.height });
                let mut sizes = store.0.borrow_mut();
                if sizes.len() <= index {
                    sizes.resize(index + 1, -1.0);
                }
                if (sizes[index] - size).abs() > 1e-3 {
                    sizes[index] = size;
                    if window.scale_factor() != 1.0 {
                        window.on_next_frame(|window, _| window.refresh());
                    }
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0()
    }
}

/// Where a child `child` long goes when centred in `space` (`VerticalAlignment.Center` and the like), both whole device
/// pixels at `scale`, as `Layoutable.ArrangeCore` places it: half the difference in logical pixels, rounded to the
/// nearest device pixel, halves to even. Avalonia does that in `double`s on lengths it has already rounded (`device /
/// scale`), and their noise decides an exact half: at 150% a 26 device pixel line in 39 is (26 - 17.333333333333332) / 2
/// = 4.333333333333334, which is 6.500000000000001 device pixels and goes to 7, while 24 in 26 is 0.999999999999999 and
/// goes to 1. This repeats that arithmetic. GPUI's flex centring rounds its own way, a pixel off in such cases.
pub fn center(space: f32, child: f32, scale: f32) -> f32 {
    let s = f64::from(scale);
    let logical = |v: f32| (f64::from(v) * s).round() / s;
    let offset = (logical(space) - logical(child)) / 2.0;
    ((offset * s).round_ties_even() / s) as f32
}

#[cfg(test)]
mod tests {
    use super::{center, margin_at, round, round_up, stack};

    #[test]
    fn a_margin_rounds_with_its_slot_start() {
        // Image history at 125% (#1087): the list's 6px margin, 7.5 device pixels, is 8 on the left (slot at 0) and 7
        // at the top (slot at 71, after the 71px toolbar). At 150% 9 from 86.
        assert_eq!(margin_at(0.0, 6.0, 1.25) * 1.25, 8.0);
        assert!((margin_at(71.0 / 1.25, 6.0, 1.25) * 1.25 - 7.0).abs() < 1e-4);
        assert!((margin_at(86.0 / 1.5, 6.0, 1.5) * 1.5 - 9.0).abs() < 1e-4);
        assert_eq!(margin_at(57.0, 6.0, 1.0), 6.0);
    }

    #[test]
    fn stack_spacing_rounds_the_offsets_not_the_gaps() {
        let device = |(gaps, extent): (Vec<f32>, f32), scale: f32| (gaps.iter().map(|g| (g * scale * 1000.0).round() / 1000.0).collect::<Vec<_>>(), (extent * scale * 1000.0).round() / 1000.0);
        // The Image converter's Output panel at 125%: a 25 device pixel heading, then a 50 pixel row, with Spacing 10:
        // the row at 37.5 -> 38, the next at 100.5 -> 100 (measured on the reference).
        assert_eq!(device(stack(&[20.0, 40.0, 40.0], 10.0, 1.25), 1.25), (vec![13.0, 12.0], 150.0));
        // An Image history card at 150%: a 26 pixel name, Spacing 3 (4.5), a 225 pixel thumbnail: the thumbnail at 30.5
        // -> 30, and the panel 255.5 -> 256 high.
        assert_eq!(device(stack(&[26.0 / 1.5, 150.0], 3.0, 1.5), 1.5), (vec![4.0], 256.0));
        // The order counts: with the name under the thumbnail the name is at 225 + 4.5 -> 230, a gap of 5.
        assert_eq!(device(stack(&[150.0, 26.0 / 1.5], 3.0, 1.5), 1.5), (vec![5.0], 256.0));
        // At 100% nothing changes.
        assert_eq!(stack(&[18.0, 150.0], 3.0, 1.0), (vec![3.0], 171.0));
    }

    #[test]
    fn centring_follows_avalonias_double_arithmetic() {
        let dp = |v: f32, s: f32| (v * s).round();
        // A navigation button's content at 150%, as measured on the reference: the 26 device pixel line in 39 goes to 7
        // (6.500000000000001), the 16px icon (24) in that line's 26 to 1 (0.999999999999999), and a 14px chevron (21)
        // to 2 (2.499999999999999).
        assert_eq!(dp(center(26.0, 26.0 / 1.5, 1.5), 1.5), 7.0);
        assert_eq!(dp(center(26.0 / 1.5, 16.0, 1.5), 1.5), 1.0);
        assert_eq!(dp(center(26.0 / 1.5, 14.0, 1.5), 1.5), 2.0);
        // At 125%: 22 in 34 to 6 (5.999999999999999), 20 in 22 to 1; at 100% whole offsets stay.
        assert_eq!(dp(center(34.0 / 1.25, 22.0 / 1.25, 1.25), 1.25), 6.0);
        assert_eq!(dp(center(22.0 / 1.25, 16.0, 1.25), 1.25), 1.0);
        assert_eq!(center(26.0, 18.0, 1.0), 4.0);
        // An exact half still goes to even: 3 in 6 at 100% is 1.5, to 2; 3 in 8 is 2.5, to 2.
        assert_eq!(center(6.0, 3.0, 1.0), 2.0);
        assert_eq!(center(8.0, 3.0, 1.0), 2.0);
    }

    #[test]
    fn margins_round_halves_to_even() {
        // 1px at 125% is 1.25 device pixels: 1. At 150% 1.5: 2. At 250% 2.5: 2.
        assert_eq!(round(1.0, 1.25) * 1.25, 1.0);
        assert_eq!(round(1.0, 1.5) * 1.5, 2.0);
        assert_eq!(round(1.0, 2.5) * 2.5, 2.0);
        // 2px at 125% is 2.5: 2. 9px at 150% is 13.5: 14.
        assert_eq!(round(2.0, 1.25) * 1.25, 2.0);
        assert_eq!(round(9.0, 1.5) * 1.5, 14.0);
        assert_eq!(round(5.0, 1.0), 5.0);
    }

    #[test]
    fn sizes_round_up_to_device_pixels() {
        // A 1px separator: 2 device pixels at 125% and 150%.
        assert_eq!(round_up(1.0, 1.25) * 1.25, 2.0);
        assert_eq!(round_up(1.0, 1.5) * 1.5, 2.0);
        // A 30px nav button at 125%: 37.5 up to 38. 32px at 150%: 48, which stays.
        assert_eq!(round_up(30.0, 1.25) * 1.25, 38.0);
        assert_eq!(round_up(32.0, 1.5) * 1.5, 48.0);
        // Segoe UI 13px's 17.29px line: 18 at 100%, 26 device pixels at 150%.
        assert_eq!(round_up(13.0 * 2724.0 / 2048.0, 1.0), 18.0);
        assert_eq!(round_up(13.0 * 2724.0 / 2048.0, 1.5) * 1.5, 26.0);
    }
}
