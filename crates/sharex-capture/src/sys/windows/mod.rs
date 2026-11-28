//! Windows: window enumeration with `windows-sys`, the desktop wallpaper, and HDR displays' frames for the colour
//! correction (`windows`, DXGI Desktop Duplication). Screen capture itself goes through xcap (DXGI).

pub(crate) mod hdr;
pub(crate) mod transparent;
pub(crate) mod input;
mod cursor;
mod wallpaper;
mod window_list;

pub(crate) use cursor::*;
pub(crate) use wallpaper::desktop_wallpaper;
pub(crate) use window_list::*;
