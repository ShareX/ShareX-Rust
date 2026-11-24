//! Platform code for the UI layer (R003 §6 rule 4).

#[cfg(windows)]
mod windows;

/// The GPUI application. On Windows its platform draws ShareX's crosshair and hand cursors
/// ([`crate::cursor::CustomCursor`]) where views ask for `CursorStyle::Crosshair`, `OpenHand` or `ClosedHand`: GPUI
/// draws the system cross there and the arrow for both hands. macOS, X11 and Wayland keep GPUI's themed cursors of
/// those names; GPUI has no custom cursor images there.
pub fn application() -> gpui::Application {
    #[cfg(windows)]
    {
        windows::application()
    }
    #[cfg(not(windows))]
    {
        gpui::application()
    }
}

/// The system crosshair (`StandardCursorType.Cross`), for the views that do not use ShareX's: the Ruler and the
/// Inspect window picker.
pub fn system_crosshair() -> gpui::CursorStyle {
    #[cfg(windows)]
    {
        windows::SYSTEM_CROSSHAIR
    }
    #[cfg(not(windows))]
    {
        gpui::CursorStyle::Crosshair
    }
}

/// The four-way move cursor (`StandardCursorType.SizeAll`) of the toolbar drag handles. GPUI cannot name it; outside
/// Windows the open hand stands in for it.
pub fn size_all() -> gpui::CursorStyle {
    #[cfg(windows)]
    {
        windows::SIZE_ALL
    }
    #[cfg(not(windows))]
    {
        gpui::CursorStyle::OpenHand
    }
}
