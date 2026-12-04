//! Mouse highlighter: the global mouse hook (`MouseHighlighterMouseHook`, `MouseHighlighterInputBuffer`) and the
//! click-through overlay windows (`MouseHighlighterOverlayWindow`). `cfg(target_os)` picks the backend: ShareX has them
//! on Windows only; this app has them on X11 too (`x11`, which refuses on a Wayland session at run time). On macOS
//! starting the highlighter fails with a message, as ShareX's does everywhere but Windows.

use crate::mouse_highlighter::Button;
use std::time::Instant;

/// A button going down or up, as the hook saw it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RawButtonEvent {
    pub button: Button,
    pub pressed: bool,
    pub position: (i32, i32),
    pub at: Instant,
}

/// `MouseHighlighterInputBuffer.Capacity`: button events kept between two frames.
pub const INPUT_CAPACITY: usize = 256;

#[cfg(target_os = "windows")]
mod windows;
#[cfg(target_os = "windows")]
pub use windows::{MouseInput, Overlay};

#[cfg(any(test, all(unix, not(target_os = "macos"))))]
mod input_buffer;
#[cfg(any(test, all(unix, not(target_os = "macos"))))]
mod x11_frame;
#[cfg(all(unix, not(target_os = "macos")))]
mod x11;
#[cfg(all(unix, not(target_os = "macos")))]
pub use x11::{MouseInput, Overlay};

#[cfg(not(any(target_os = "windows", all(unix, not(target_os = "macos")))))]
pub use other::{MouseInput, Overlay};

#[cfg(not(any(target_os = "windows", all(unix, not(target_os = "macos")))))]
mod other {
    use super::RawButtonEvent;
    use crate::mouse_highlighter::Rect;

    pub struct MouseInput;

    impl MouseInput {
        pub fn start() -> anyhow::Result<MouseInput> {
            anyhow::bail!("the mouse highlighter needs a global mouse hook, which this platform does not offer")
        }

        pub fn position(&self) -> (i32, i32) {
            (0, 0)
        }

        pub fn pressed(&self) -> [bool; 3] {
            [false; 3]
        }

        pub fn drain(&self) -> (bool, Vec<RawButtonEvent>) {
            (false, Vec::new())
        }

        pub fn failure(&self) -> Option<String> {
            None
        }
    }

    pub struct Overlay;

    impl Overlay {
        pub fn new(_screen: Rect) -> anyhow::Result<Overlay> {
            anyhow::bail!("the mouse highlighter's overlay is not available on this platform")
        }

        pub fn screen(&self) -> Rect {
            Rect::new(0, 0, 0, 0)
        }

        pub fn show(&mut self, _frame: Option<(Rect, &tiny_skia::Pixmap)>) -> anyhow::Result<()> {
            Ok(())
        }
    }
}
