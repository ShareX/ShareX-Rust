//! What the launcher needs from the system: how a program is started, and where the slots are.
//!
//! Everything that is different between Windows, Linux and macOS lives here and nowhere else.

#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

#[cfg(unix)]
mod platform {
    pub use super::unix::*;
}

#[cfg(windows)]
mod platform {
    pub use super::windows::*;
}

use sharex_updater::error::Result;
use std::path::{Path, PathBuf};

/// Narrows the folders a DLL may be loaded from.
///
/// On Windows the search path of the DLLs is the folder of the program and the folders of the PATH, and either
/// of them may hold a program that is not ours. The call is made before anything else happens, so that only
/// the programs of the system and the ones next to the program itself may be loaded. The other systems have no
/// such call and do nothing.
pub fn restrict_dll_search_path() {
    platform::restrict_dll_search_path();
}

/// Starts a program, waits for it and gives the code it ended with.
pub fn run(program: &Path, arguments: &[String], folder: &Path, environment: &[(String, String)]) -> Result<i32> {
    platform::run(program, arguments, folder, environment)
}

/// The root of the slots, when it is not next to the launcher.
pub fn default_slot_root(launcher: &Path) -> Option<PathBuf> {
    platform::default_slot_root(launcher)
}
