//! Windows: window enumeration with `windows-sys`, and the desktop wallpaper. Screen capture itself goes through xcap (DXGI).

mod cursor;
mod wallpaper;
mod window_list;

pub(crate) use cursor::*;
pub(crate) use wallpaper::desktop_wallpaper;
pub(crate) use window_list::*;
