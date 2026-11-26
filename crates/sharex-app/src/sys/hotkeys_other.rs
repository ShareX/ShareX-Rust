//! Non-Linux stub for the Wayland `GlobalShortcuts` portal worker.

use super::hotkeys_protocol::{PortalEvent, PortalShortcut};

pub struct PortalHandle;

impl PortalHandle {
    pub fn start() -> Option<(Self, async_channel::Receiver<PortalEvent>)> {
        None
    }

    pub fn sync(&self, _shortcuts: Vec<PortalShortcut>) {}

    pub fn unregister_all(&self) {}

    pub fn shutdown(&self) {}
}
