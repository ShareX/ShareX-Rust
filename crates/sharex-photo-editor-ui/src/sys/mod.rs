//! What differs between systems for the window's own title bar.

/// Whether the window draws its own minimize, maximize and close buttons. macOS keeps its traffic lights, which the
/// title bar leaves room for on the left instead.
pub const DRAWS_CAPTION_BUTTONS: bool = !cfg!(target_os = "macos");

/// Room on the left of the title bar for the system's window buttons (macOS's traffic lights).
pub const SYSTEM_BUTTONS_INSET: f32 = if cfg!(target_os = "macos") { 70.0 } else { 0.0 };
