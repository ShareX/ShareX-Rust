//! Display diagnostics on macOS and Linux (`CollectAvaloniaOnly`): the operating system and the monitors the UI knows.

use super::display::Inputs;
use crate::display_diagnostics::{OtherMonitor, OtherSnapshot, Rect, System};

/// `StartupOptions.IsAdmin`: running as root.
pub fn is_elevated() -> bool {
    // The owner of `/proc/self` is the process's user on Linux; elsewhere `id -u` says it.
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        if let Ok(meta) = std::fs::metadata("/proc/self") {
            return meta.uid() == 0;
        }
        std::process::Command::new("id").arg("-u").output().ok().is_some_and(|o| String::from_utf8_lossy(&o.stdout).trim() == "0")
    }
    #[cfg(not(unix))]
    false
}

fn command(program: &str, args: &[&str]) -> Option<String> {
    std::process::Command::new(program)
        .args(args)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty())
}

/// `RuntimeInformation.OSDescription`: `macOS <version>` on macOS; the name in `/etc/os-release` on Linux; otherwise
/// the kernel's name, release and version, as `uname -srv` prints them.
fn os_description() -> String {
    if cfg!(target_os = "macos") {
        // `Environment.OSVersion.Version` has three parts: 15.1 is 15.1.0.
        if let Some(version) = command("sw_vers", &["-productVersion"]) {
            let parts = version.split('.').count();
            return format!("macOS {version}{}", ".0".repeat(3usize.saturating_sub(parts)));
        }
    }
    if cfg!(target_os = "linux") {
        let text = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
        if let Some(name) = crate::display_diagnostics::pretty_name(&text) {
            return name;
        }
    }
    command("uname", &["-srv"]).unwrap_or_else(|| std::env::consts::OS.to_string())
}

/// `GetOperatingSystemProductName`: the same name Display diagnostics reports here.
pub fn os_product_name() -> String {
    os_description()
}

fn variable(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

pub fn collect(inputs: Inputs) -> System {
    // Windows reports these; ShareX lists only the operating system and the monitors elsewhere.
    let _ = (inputs.window, inputs.capture_bounds, &inputs.capture);
    let monitors = if inputs.capture_monitors.is_empty() {
        // The capture code found no monitors (a portal-only Wayland session): what GPUI reports, in its pixels.
        inputs
            .gpui_displays
            .iter()
            .enumerate()
            .map(|(i, d)| {
                let r = |b: &crate::display_diagnostics::LogicalRect| {
                    Rect::new(b.x.round() as i32, b.y.round() as i32, b.width.round() as i32, b.height.round() as i32)
                };
                OtherMonitor {
                    name: String::new(),
                    primary: inputs.gpui_primary == Some(i),
                    bounds: r(&d.bounds),
                    working_area: r(&d.working_area),
                    scale_percent: (inputs.scale_factor * 100.0).round() as i32,
                }
            })
            .collect()
    } else {
        inputs.capture_monitors
    };
    System::Other(OtherSnapshot {
        os_description: os_description(),
        session: variable("XDG_SESSION_TYPE"),
        desktop: variable("XDG_CURRENT_DESKTOP"),
        monitors,
    })
}
