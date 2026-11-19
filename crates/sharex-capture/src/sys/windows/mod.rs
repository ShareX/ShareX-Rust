//! Windows: window enumeration with `windows-sys`. Screen capture itself goes through xcap (DXGI).

mod window_list;

pub(crate) use window_list::*;
