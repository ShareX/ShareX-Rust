//! The toast card as a wlr-layer-shell surface (Wayland). GPUI's `WindowKind::LayerShell` exists on Linux only, so
//! the conversion lives here; `notification.rs` decides the anchors, margins and size as plain numbers.

use crate::notification::LayerToast;
use gpui::layer_shell::{Anchor, KeyboardInteractivity, Layer, LayerShellOptions};
use gpui::{WindowKind, px};

/// The anchor edges as GPUI's flags.
pub fn anchor(spec: &LayerToast) -> Anchor {
    let mut anchor = Anchor::empty();
    anchor.set(Anchor::TOP, spec.top);
    anchor.set(Anchor::RIGHT, spec.right);
    anchor.set(Anchor::BOTTOM, spec.bottom);
    anchor.set(Anchor::LEFT, spec.left);
    anchor
}

/// The window kind that opens the toast as a layer surface: the overlay layer, never the keyboard, and no exclusive
/// zone, so other windows are not pushed aside.
pub fn window_kind(spec: &LayerToast) -> Option<WindowKind> {
    let (top, right, bottom, left) = spec.margin;
    Some(WindowKind::LayerShell(LayerShellOptions {
        namespace: "sharex-toast".into(),
        layer: Layer::Overlay,
        anchor: anchor(spec),
        exclusive_zone: None,
        exclusive_edge: None,
        margin: Some((px(top), px(right), px(bottom), px(left))),
        keyboard_interactivity: KeyboardInteractivity::None,
    }))
}

/// Whether `error` (from opening a window) means the compositor has no layer-shell.
pub fn unsupported(error: &anyhow::Error) -> bool {
    error.is::<gpui::layer_shell::LayerShellNotSupportedError>()
}

/// Restricts pointer and touch input on the layer surface to `card` (window-local logical pixels), so clicks in the
/// transparent shadow margin pass through to whatever sits underneath.
pub fn restrict_input(window: &gpui::Window, card: gpui::Bounds<gpui::Pixels>) {
    window.set_input_region(Some(&[card]));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_toast_is_an_overlay_that_never_takes_the_keyboard() {
        let spec = LayerToast { top: false, right: true, bottom: true, left: false, margin: (0.0, 5.0, 5.0, 0.0), size: (428.0, 128.0) };
        let Some(WindowKind::LayerShell(options)) = window_kind(&spec) else { panic!("not a layer surface") };
        assert_eq!(options.namespace, "sharex-toast");
        assert_eq!(options.layer, Layer::Overlay);
        assert_eq!(options.anchor, Anchor::BOTTOM | Anchor::RIGHT);
        assert_eq!(options.keyboard_interactivity, KeyboardInteractivity::None);
        assert_eq!(options.exclusive_zone, None);
        assert_eq!(options.margin, Some((px(0.0), px(5.0), px(5.0), px(0.0))));
        assert_eq!(anchor(&LayerToast { top: false, right: false, bottom: false, left: false, margin: (0.0, 0.0, 0.0, 0.0), size: (1.0, 1.0) }), Anchor::empty());
    }
}
