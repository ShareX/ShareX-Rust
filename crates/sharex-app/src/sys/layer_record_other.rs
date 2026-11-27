//! Non-Linux stub for screen recording layer-shell overlays (Windows/macOS open popup windows).

use gpui::WindowKind;

pub fn use_layer_shell() -> bool {
    false
}

pub fn fullscreen_overlay_kind(
    _namespace: &'static str,
    _keyboard_on_demand: bool,
) -> Option<WindowKind> {
    None
}

pub fn floating_bar_kind(
    _namespace: &'static str,
    _top: f32,
    _left: f32,
    _keyboard_on_demand: bool,
) -> Option<WindowKind> {
    None
}

pub fn unsupported(_error: &anyhow::Error) -> bool {
    false
}

pub fn set_input_region(_window: &gpui::Window, _rects: Option<&[gpui::Bounds<gpui::Pixels>]>) {}
