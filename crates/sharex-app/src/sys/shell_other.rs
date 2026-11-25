//! macOS and Linux: the C# app's shell integration is Windows-only (Explorer verbs, the registry, the Send To
//! folder), so there is nothing to write and the Integration page hides these options. A file manager design for
//! Linux (Nautilus scripts, Dolphin service menus, Thunar custom actions, `.desktop` actions) is open in #399.

use crate::integration::Registry;
use std::path::{Path, PathBuf};

/// The options do not exist here.
pub const AVAILABLE: bool = false;

/// There is no registry.
pub fn with_registry<R>(_f: impl FnOnce(&mut dyn Registry) -> R) -> Option<R> {
    None
}

pub fn notify_associations_changed() {}

/// There is no Send To folder.
pub fn send_to_folder() -> Option<PathBuf> {
    None
}

pub fn shortcut_target(_shortcut: &Path) -> Option<String> {
    None
}

pub fn create_shortcut(_shortcut: &Path, _target: &Path, _arguments: &str) -> Result<(), String> {
    Err("shortcuts are not supported on this system".into())
}
