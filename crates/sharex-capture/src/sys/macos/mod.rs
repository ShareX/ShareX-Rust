//! macOS. Screen and window capture go through xcap (CoreGraphics) for now.
//!
//! Planned (R002 P3): ScreenCaptureKit as the first backend, `CGWindowList` as the fallback.

pub(crate) mod input;
