use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Everything [`crate::SessionProfile`] reads from the system, captured once. Fixtures store this as JSON, so a
/// profile recorded on a real desktop can be replayed in a test. Paths and ids are not kept (see `PRESENCE_ONLY`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Environment {
    /// Environment variables that matter, by name. Only the names in [`Environment::VARIABLES`] are kept.
    pub variables: BTreeMap<String, String>,
    /// `/etc/os-release`.
    pub os_release: String,
    /// `/.flatpak-info` exists.
    pub flatpak_info: bool,
    /// Wayland globals offered by the compositor, as `interface` names (`zwlr_layer_shell_v1`). `None` until probed.
    pub wayland_globals: Option<Vec<String>>,
}

impl Environment {
    /// The variables the profile looks at. Anything else is not copied, so a profile file holds no personal data.
    pub const VARIABLES: &'static [&'static str] = &[
        "XDG_SESSION_TYPE",
        "XDG_CURRENT_DESKTOP",
        "XDG_SESSION_DESKTOP",
        "DESKTOP_SESSION",
        "WAYLAND_DISPLAY",
        "DISPLAY",
        "HYPRLAND_INSTANCE_SIGNATURE",
        "SWAYSOCK",
        "NIRI_SOCKET",
        "I3SOCK",
        "KDE_FULL_SESSION",
        "FLATPAK_ID",
        "SNAP",
        "APPIMAGE",
    ];

    /// Variables whose value is a path or an id that can identify the user. The profile only needs to know they are
    /// set, so `from_process` stores `"set"` for them and the exported file is safe to commit.
    const PRESENCE_ONLY: &'static [&'static str] =
        &["HYPRLAND_INSTANCE_SIGNATURE", "SWAYSOCK", "NIRI_SOCKET", "I3SOCK", "FLATPAK_ID", "SNAP", "APPIMAGE"];

    /// Reads the running system. Wayland globals are not probed here: that needs a connection to the compositor,
    /// which belongs to the platform crates.
    pub fn from_process() -> Self {
        let mut env = Environment::default();
        for name in Self::VARIABLES {
            if let Ok(value) = std::env::var(name).map(|v| if Self::PRESENCE_ONLY.contains(name) { "set".to_string() } else { v }) {
                if !value.is_empty() {
                    env.variables.insert((*name).to_string(), value);
                }
            }
        }
        #[cfg(target_os = "linux")]
        {
            let text = std::fs::read_to_string("/etc/os-release").or_else(|_| std::fs::read_to_string("/usr/lib/os-release")).unwrap_or_default();
            // Only the fields the profile reads, so an exported file carries no URLs or build ids.
            env.os_release = text.lines().filter(|l| ["ID=", "VERSION_ID=", "ID_LIKE="].iter().any(|k| l.starts_with(k))).collect::<Vec<_>>().join("\n");
            env.flatpak_info = std::path::Path::new("/.flatpak-info").exists();
        }
        env
    }

    pub(crate) fn var(&self, name: &str) -> Option<&str> {
        self.variables.get(name).map(String::as_str).filter(|v| !v.is_empty())
    }
}
