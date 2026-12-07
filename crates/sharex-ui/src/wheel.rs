//! Wheel steps as Avalonia counts them (`PointerWheelEventArgs.Delta`), for the canvases that zoom or pan by wheel
//! notches (the Photo and Pixel editors).

/// GPUI's wheel delta as Avalonia's `Delta`, in notches, positive up and left (`WM_MOUSEWHEEL / 120` on y,
/// `-WM_MOUSEHWHEEL / 120` on x). GPUI multiplies a vertical step by the lines the system scrolls per notch and a
/// horizontal one by its characters, and moves a vertical step made with Shift onto x, which Avalonia doesn't. Pixel
/// steps (touchpads) count 120 pixels as one notch, the size Windows reports a notch in.
pub fn notches(delta: gpui::ScrollDelta, shift: bool) -> (f64, f64) {
    notches_with(delta, shift, crate::sys::wheel_amounts())
}

/// [`notches`] with the lines and characters GPUI scrolls per notch given.
pub fn notches_with(delta: gpui::ScrollDelta, shift: bool, amounts: (f32, f32)) -> (f64, f64) {
    let (lines, chars) = (amounts.0.max(f32::MIN_POSITIVE), amounts.1.max(f32::MIN_POSITIVE));
    match delta {
        gpui::ScrollDelta::Lines(p) => {
            if shift && p.y == 0.0 {
                // A Shift step GPUI put on x, scaled by the characters per notch. GPUI reports a horizontal wheel with
                // Shift held the same way, so that one moves onto y too, where Avalonia keeps it on x.
                (0.0, (p.x / chars) as f64)
            } else {
                ((p.x / chars) as f64, (p.y / lines) as f64)
            }
        }
        gpui::ScrollDelta::Pixels(p) => {
            let (x, y) = (f32::from(p.x) as f64 / 120.0, f32::from(p.y) as f64 / 120.0);
            if shift { (0.0, x + y) } else { (x, y) }
        }
    }
}

/// The zoom after a trackpad pinch step of `delta` (GPUI's `PinchEvent::delta`, macOS's magnification: 0.1 is 10%
/// more) from `zoom` (#1522). The editors clamp it to their own range.
pub fn pinch_zoom(zoom: f64, delta: f32) -> f64 {
    zoom * (1.0 + f64::from(delta)).max(0.01)
}

/// A pinch's magnification added up into whole zoom steps, for a canvas that zooms by levels (the Pixel editor): one
/// step for every [`PinchSteps::STEP`] of magnification, so a pinch the size of a wheel notch's zoom moves one level.
/// What is left over is dropped when a pinch starts or ends.
#[derive(Clone, Copy, Debug, Default)]
pub struct PinchSteps(f32);

impl PinchSteps {
    /// The magnification one step takes.
    pub const STEP: f32 = 0.2;

    /// Adds `delta` from a pinch in `phase`, and returns the steps it completed: positive to zoom in, negative out.
    pub fn add(&mut self, delta: f32, phase: gpui::TouchPhase) -> i32 {
        if phase == gpui::TouchPhase::Started {
            self.0 = 0.0;
        }
        self.0 += delta;
        let steps = (self.0 / Self::STEP).trunc();
        self.0 -= steps * Self::STEP;
        if phase == gpui::TouchPhase::Ended {
            self.0 = 0.0;
        }
        steps as i32
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{point, px, ScrollDelta};

    /// A pinch zooms by its magnification (#1522), and never to zero or below.
    #[test]
    fn a_pinch_zooms_by_its_magnification() {
        assert!((pinch_zoom(2.0, 0.1) - 2.2).abs() < 1e-6);
        assert!((pinch_zoom(2.0, -0.5) - 1.0).abs() < 1e-6);
        assert!(pinch_zoom(1.0, -2.0) > 0.0);
    }

    /// A pinch on a canvas zoomed by levels steps a level each time its magnification adds up to a step's worth.
    #[test]
    fn a_pinch_adds_up_to_whole_zoom_steps() {
        use gpui::TouchPhase::{Ended, Moved, Started};
        let mut pinch = PinchSteps::default();
        assert_eq!(pinch.add(0.1, Started), 0);
        assert_eq!(pinch.add(0.15, Moved), 1);
        assert_eq!(pinch.add(0.5, Moved), 2);
        assert_eq!(pinch.add(-0.6, Moved), -2);
        // What is left over doesn't carry into the next pinch.
        assert_eq!(pinch.add(0.15, Ended), 0);
        assert_eq!(pinch.add(0.1, Started), 0);
    }

    #[test]
    fn line_steps_are_notches_as_avalonia_counts_them() {
        assert_eq!(notches_with(ScrollDelta::Lines(point(0.0, 3.0)), false, (3.0, 3.0)), (0.0, 1.0));
        // Two notches in one message, and half a notch from a fine wheel, keep their size.
        assert_eq!(notches_with(ScrollDelta::Lines(point(0.0, -6.0)), false, (3.0, 3.0)), (0.0, -2.0));
        assert_eq!(notches_with(ScrollDelta::Lines(point(0.0, 1.5)), false, (3.0, 3.0)), (0.0, 0.5));
        // GPUI puts a Shift step on x, scaled by the characters per notch.
        assert_eq!(notches_with(ScrollDelta::Lines(point(-4.0, 0.0)), true, (3.0, 4.0)), (0.0, -1.0));
        // A horizontal wheel stays on x.
        assert_eq!(notches_with(ScrollDelta::Lines(point(4.0, 0.0)), false, (3.0, 4.0)), (1.0, 0.0));
        assert_eq!(notches_with(ScrollDelta::Pixels(point(px(0.0), px(60.0))), false, (3.0, 3.0)), (0.0, 0.5));
    }
}
