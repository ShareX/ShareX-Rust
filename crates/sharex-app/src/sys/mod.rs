//! Platform code of the app (R003 §6 rule 4): one module per system, picked at build time.
//!
//! The system's light or dark preference comes from GPUI on every system (`App::window_appearance`): `UISettings` on
//! Windows, `NSApp.effectiveAppearance` on macOS, and the XDG desktop portal's `color-scheme` on Linux X11 and
//! Wayland. This module adds what GPUI does not report: the system accent color and, on Windows, the event that
//! reports accent changes.

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::*;

#[cfg(not(windows))]
mod other;
#[cfg(not(windows))]
pub use other::*;
