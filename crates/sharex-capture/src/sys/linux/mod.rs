//! Linux. Today every capture goes through xcap, which uses X11 on X11 sessions and the XDG desktop portal on
//! Wayland. The modules below are where the native backends of R002 P3's capability ladder go, one file per rung.
//! `sharex-session` decides the order for the running session (`sharex --diagnose` prints it), and a backend that
//! turns out not to work hands over to the next rung.
//!
//! | Module | Rung | Sessions |
//! |---|---|---|
//! | [`x11`] | `xshm` (plus the EWMH window list), `xgetimage` | X11 |
//! | [`wayland::ext_copy`] | `ext-image-copy-capture-v1` | any compositor that offers it |
//! | [`wayland::wlr_screencopy`] | `wlr-screencopy-unstable-v1` | Sway, Hyprland, river, labwc, Wayfire |
//! | [`wayland::kwin`] | `org.kde.KWin.ScreenShot2` | KDE Plasma, outside a sandbox |
//! | [`wayland::portal`] | xdg-desktop-portal ScreenCast and Screenshot | every desktop, the universal fallback |
//!
//! Rule: a module is named after a protocol or an interface, never after a distribution. A compositor gets its own
//! module only when it has an interface nobody else has, as KDE does.

pub(crate) mod wayland;
pub(crate) mod x11;
