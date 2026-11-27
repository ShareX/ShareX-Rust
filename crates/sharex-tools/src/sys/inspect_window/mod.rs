//! Inspect window: reading and changing other applications' windows by handle. `cfg(target_os)` picks the backend.

#[cfg(target_os = "windows")]
mod windows;
#[cfg(target_os = "windows")]
pub(crate) use windows::*;

#[cfg(not(target_os = "windows"))]
pub(crate) use other::*;

/// Elsewhere other applications' windows cannot be read or changed by handle (ShareX reads them with user32 only).
#[cfg(not(target_os = "windows"))]
mod other {
    use crate::inspect_window::{Handle, ListedWindow, WindowDetails};
    use image::RgbaImage;

    pub fn visible_windows(_ignored: Handle) -> Vec<ListedWindow> {
        Vec::new()
    }

    pub fn window_at_point(_x: i32, _y: i32, _top_level: bool) -> Handle {
        0
    }

    pub fn details(handle: Handle) -> WindowDetails {
        WindowDetails { handle, opacity: 255, ..Default::default() }
    }

    pub fn icon(_handle: Handle) -> Option<RgbaImage> {
        None
    }

    pub fn set_top_most(_handle: Handle, _top_most: bool) -> anyhow::Result<()> {
        anyhow::bail!("changing other windows is not supported on this platform")
    }

    pub fn set_opacity(_handle: Handle, _alpha: u8) -> anyhow::Result<()> {
        anyhow::bail!("changing other windows is not supported on this platform")
    }

    /// ShareX reads the foreground window with user32 only.
    pub fn is_active_window_fullscreen() -> bool {
        false
    }
}
