//! Windows: window enumeration with `windows-sys`. Screen capture itself goes through xcap (DXGI).

mod cursor;
mod window_list;

pub(crate) use cursor::*;
pub(crate) use window_list::*;
