//! X11 backends, one module per rung (not implemented yet: xcap covers X11 capture), Scrolling capture's input, and the pointer's position.

pub(crate) mod input;
pub(crate) mod pointer;

pub(crate) mod xgetimage;
pub(crate) mod xshm;
