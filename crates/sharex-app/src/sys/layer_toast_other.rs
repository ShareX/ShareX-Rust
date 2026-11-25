//! GPUI has layer-shell windows on Linux only: Windows and macOS show the card as a popup window.

use crate::notification::LayerToast;
use gpui::WindowKind;

/// No layer surface here: the caller opens the popup window.
pub fn window_kind(_spec: &LayerToast) -> Option<WindowKind> {
    None
}

/// No layer-shell on this system, so no error is one.
pub fn unsupported(_error: &anyhow::Error) -> bool {
    false
}

/// Only Wayland layer surfaces need an input region; nothing to do here.
pub fn restrict_input(_window: &gpui::Window, _card: gpui::Bounds<gpui::Pixels>) {}
