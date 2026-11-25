//! macOS and Linux: the C# app's shell integration is Windows-only (Explorer verbs, the registry, the Send To
//! folder), so there is no registry and no Send To folder. Linux has file manager entries instead ([`file_manager`],
//! #399, D007); macOS has none (Finder Quick Actions need a bundle) and the Integration page hides the options.

use crate::integration::Registry;
use std::path::{Path, PathBuf};

pub mod file_manager;

/// The Windows options do not exist here.
pub const AVAILABLE: bool = false;

/// The file manager entries exist on Linux only.
pub const FILE_MANAGER_AVAILABLE: bool = cfg!(target_os = "linux");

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
