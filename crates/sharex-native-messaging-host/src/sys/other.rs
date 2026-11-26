//! macOS and Linux: the C# app registers the host on Windows only, so nothing starts it here. ShareX is started as
//! a plain process with no standard input or output, and a message goes to standard error.

use super::Icon;
use std::path::Path;
use std::process::{Command, Stdio};

/// Starts ShareX with `-NativeMessagingInput <file>`. Returns whether it started.
pub fn start_sharex(sharex: &Path, file: &Path) -> bool {
    Command::new(sharex).arg("-NativeMessagingInput").arg(file).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().is_ok()
}

pub fn show_message(text: &str, title: &str, _icon: Icon) {
    eprintln!("{title}: {text}");
}
