//! Wayland backends, one module per protocol or interface. None is implemented yet: xcap reaches Wayland through the
//! portal, which is the last rung of the ladder.

pub(crate) mod ext_copy;
pub(crate) mod kwin;
pub(crate) mod portal;
pub(crate) mod wlr_screencopy;
