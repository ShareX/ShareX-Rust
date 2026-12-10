//! Windows and macOS show ShareX's own notification window, so there is no desktop notification sender here.

use std::path::Path;

/// One notification: title, body, buttons as `(action id, label)`, and the icon file. Only the Linux sender reads
/// the fields.
#[allow(dead_code)]
pub struct DesktopNotification<'a> {
    pub app_name: &'a str,
    pub title: &'a str,
    pub body: &'a str,
    pub actions: &'a [(String, String)],
    pub icon: Option<&'a Path>,
    pub icon_name: Option<&'a str>,
    pub desktop_entry: Option<&'a str>,
}

/// Not used on this system: returns false and never calls `on_action`.
pub fn send(_notification: DesktopNotification<'_>, _on_action: impl FnOnce(Option<String>) + Send + 'static) -> bool {
    false
}
