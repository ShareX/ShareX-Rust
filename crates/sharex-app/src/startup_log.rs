//! The lines ShareX writes to the debug log as it starts (`Program.Run`), with the Rust and GPUI versions where the C#
//! app writes the .NET version (D091).

use crate::display_diagnostics::{version_text, GPUI_KIT_VERSION};
use sharex_core::AppPaths;
use std::ffi::OsString;

/// The Rust compiler that built this copy (`build.rs`).
pub const RUST_VERSION: &str = env!("SHAREX_RUSTC_VERSION");

/// GPUI itself: the `gpui-pre` version in `Cargo.lock`.
pub const GPUI_VERSION: &str = "0.3.15";

/// What the lines say about this run.
struct Startup {
    version: String,
    build: &'static str,
    command_line: String,
    personal_path: String,
    detection_method: Option<String>,
    operating_system: String,
    elevated: bool,
}

fn lines(s: &Startup) -> Vec<String> {
    let mut lines = vec![
        "ShareX starting.".to_string(),
        format!("Version: {}", s.version),
        format!("Build: {}", s.build),
        format!("Command line: {}", s.command_line),
        format!("Personal path: {}", s.personal_path),
    ];
    if let Some(method) = &s.detection_method {
        lines.push(format!("Personal path detection method: {method}"));
    }
    lines.extend([
        format!("Operating system: {}", s.operating_system),
        format!("Rust version: {RUST_VERSION}"),
        format!("GPUI Kit: {GPUI_KIT_VERSION}"),
        format!("GPUI (gpui-pre): {GPUI_VERSION}"),
        // `bool.ToString()`.
        format!("Running as elevated process: {}", if s.elevated { "True" } else { "False" }),
    ]);
    lines
}

/// `Environment.CommandLine`: the program and its arguments, one with a space in it quoted.
fn command_line(args: impl IntoIterator<Item = OsString>) -> String {
    args.into_iter()
        .map(|a| {
            let a = a.to_string_lossy().into_owned();
            if a.is_empty() || a.contains(char::is_whitespace) { format!("\"{a}\"") } else { a }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Writes the lines for a run that uses `paths`.
pub(crate) fn write(paths: &AppPaths, detection_method: Option<String>) {
    let startup = Startup {
        version: version_text(&crate::main_window::title_for(paths.portable)),
        build: if cfg!(debug_assertions) { "Debug" } else { "Release" },
        command_line: command_line(std::env::args_os()),
        personal_path: format!("{}{}", paths.personal_folder.display(), if paths.sandbox { " (sandbox)" } else { "" }),
        detection_method,
        // `GetOperatingSystemProductName(true)`; every target ShareX builds for is 64-bit.
        operating_system: format!("{} ({}-bit)", crate::sys::display::os_product_name(), usize::BITS),
        elevated: crate::sys::display::is_elevated(),
    };
    for line in lines(&startup) {
        log::info!("{line}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_startup_lines_name_the_rust_and_gpui_versions() {
        let startup = Startup {
            version: "22.4 Dev".into(),
            build: "Release",
            command_line: "sharex -silent".into(),
            personal_path: "/home/user/Documents/ShareX".into(),
            detection_method: None,
            operating_system: "Omarchy (64-bit)".into(),
            elevated: false,
        };
        assert_eq!(
            lines(&startup),
            [
                "ShareX starting.".to_string(),
                "Version: 22.4 Dev".into(),
                "Build: Release".into(),
                "Command line: sharex -silent".into(),
                "Personal path: /home/user/Documents/ShareX".into(),
                "Operating system: Omarchy (64-bit)".into(),
                format!("Rust version: {RUST_VERSION}"),
                format!("GPUI Kit: {GPUI_KIT_VERSION}"),
                format!("GPUI (gpui-pre): {GPUI_VERSION}"),
                "Running as elevated process: False".into(),
            ]
        );
        assert!(RUST_VERSION.starts_with(|c: char| c.is_ascii_digit()), "{RUST_VERSION}");
    }

    #[test]
    fn the_detection_method_follows_the_personal_path() {
        let startup = Startup {
            version: "22.4 Dev Portable".into(),
            build: "Debug",
            command_line: String::new(),
            personal_path: "p".into(),
            detection_method: Some("Portable file".into()),
            operating_system: "o".into(),
            elevated: true,
        };
        let lines = lines(&startup);
        assert_eq!(lines[4..6], ["Personal path: p", "Personal path detection method: Portable file"]);
        assert_eq!(lines.last().map(String::as_str), Some("Running as elevated process: True"));
    }

    #[test]
    fn an_argument_with_a_space_is_quoted() {
        let args = ["/opt/sharex", "-task", "My task"].map(OsString::from);
        assert_eq!(command_line(args), "/opt/sharex -task \"My task\"");
    }

    #[test]
    fn the_gpui_version_is_the_one_cargo_lock_pins() {
        let lock = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../Cargo.lock")).unwrap().replace('\r', "");
        assert!(lock.contains(&format!("name = \"gpui-pre\"\nversion = \"{GPUI_VERSION}\"\n")), "update GPUI_VERSION");
    }
}
