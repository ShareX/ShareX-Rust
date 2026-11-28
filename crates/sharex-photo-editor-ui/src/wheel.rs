//! `CanvasView.OnPointerWheelChanged` without a window: what a wheel step over the canvas does.

/// What a wheel step does to the view.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum WheelAction {
    /// Zoom by this factor around the pointer.
    Zoom(f64),
    /// Pan by this many screen pixels.
    Pan(f64, f64),
}

/// One wheel step. `notches` is (x, y) in wheel notches, positive up and left as Avalonia's `Delta`; `pixels` is set
/// instead for a touchpad's precise scrolling. Ctrl or Alt zooms by 1.2 per notch, Shift pans sideways, anything
/// else pans 60px per notch.
pub fn wheel_action(notches: (f64, f64), control_or_alt: bool, shift: bool) -> WheelAction {
    let (dx, dy) = notches;
    if control_or_alt {
        WheelAction::Zoom(1.2f64.powf(dy))
    } else if shift {
        WheelAction::Pan(dy * 60.0, 0.0)
    } else {
        WheelAction::Pan(dx * 60.0, dy * 60.0)
    }
}

/// GPUI's wheel delta as Avalonia's notches. A line step is one notch whatever the system scrolls per notch (GPUI
/// multiplies by it, and puts a Shift step on x); pixel steps (touchpads) count 120 pixels as one notch, the size
/// Windows reports a notch in.
pub fn notches(delta: gpui::ScrollDelta, shift: bool) -> (f64, f64) {
    match delta {
        gpui::ScrollDelta::Lines(p) => {
            let sign = |v: f32| if v > 0.0 { 1.0 } else if v < 0.0 { -1.0 } else { 0.0 };
            if shift { (0.0, sign(p.x + p.y)) } else { (sign(p.x), sign(p.y)) }
        }
        gpui::ScrollDelta::Pixels(p) => {
            let (x, y) = (f32::from(p.x) as f64 / 120.0, f32::from(p.y) as f64 / 120.0);
            if shift { (0.0, x + y) } else { (x, y) }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{point, px, ScrollDelta};

    #[test]
    fn steps_zoom_or_pan_as_csharp_does() {
        assert_eq!(wheel_action((0.0, 1.0), true, false), WheelAction::Zoom(1.2));
        match wheel_action((0.0, -2.0), true, true) {
            WheelAction::Zoom(f) => assert!((f - 1.0 / 1.44).abs() < 1e-12),
            other => panic!("{other:?}"),
        }
        assert_eq!(wheel_action((0.0, 1.0), false, true), WheelAction::Pan(60.0, 0.0));
        assert_eq!(wheel_action((0.5, -1.0), false, false), WheelAction::Pan(30.0, -60.0));
    }

    #[test]
    fn a_line_step_is_one_notch() {
        assert_eq!(notches(ScrollDelta::Lines(point(0.0, 3.0)), false), (0.0, 1.0));
        assert_eq!(notches(ScrollDelta::Lines(point(0.0, -3.0)), false), (0.0, -1.0));
        // GPUI puts a Shift step on x.
        assert_eq!(notches(ScrollDelta::Lines(point(-3.0, 0.0)), true), (0.0, -1.0));
        assert_eq!(notches(ScrollDelta::Pixels(point(px(0.0), px(60.0))), false), (0.0, 0.5));
    }
}
