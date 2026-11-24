//! Platform code of the app crate (R003 §6 rule 4): one module per system, picked at build time.

#[cfg(windows)]
mod windows;
#[cfg(not(windows))]
mod other;

/// Display diagnostics: reads what the system knows about the monitors.
pub mod display {
    use crate::display_diagnostics::{CaptureSettings, GpuiDisplay, OtherMonitor, Rect};

    #[cfg(not(windows))]
    pub use super::other::{collect, is_elevated};
    #[cfg(windows)]
    pub use super::windows::{collect, is_elevated};

    /// What the window passes in: what GPUI and ShareX's capture code know.
    pub struct Inputs {
        /// The diagnostics window's native handle (`HWND` on Windows), 0 when unknown.
        pub window: isize,
        /// The window's GPUI scale factor.
        pub scale_factor: f32,
        pub gpui_displays: Vec<GpuiDisplay>,
        /// The index in `gpui_displays` of GPUI's primary display.
        pub gpui_primary: Option<usize>,
        /// The monitors ShareX captures (`sharex_capture::monitors`), as the report lists them on other systems.
        pub capture_monitors: Vec<OtherMonitor>,
        /// The union of the captured monitors.
        pub capture_bounds: Rect,
        pub capture: Option<CaptureSettings>,
    }
}
