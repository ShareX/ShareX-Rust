//! X11 backends, one module per rung (not implemented yet: xcap covers X11 capture), and Scrolling capture's input.

pub(crate) mod input;

pub(crate) mod xgetimage;
pub(crate) mod xshm;
