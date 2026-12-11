//! Windows: reads the current user's registrations the C# app writes (its Startup and Send To shortcuts, Explorer menu
//! keys and browser host keys), for [`crate::csharp_takeover`] to find the ones that still start the C# app (#1764).

use crate::csharp_takeover::SystemReads;
use crate::integration::Registry as _;
use std::path::{Path, PathBuf};

struct WindowsReads {
    registry: super::shell::CurrentUserRegistry,
}

impl SystemReads for WindowsReads {
    fn registry_string(&self, path: &str, name: Option<&str>) -> Option<String> {
        self.registry.get_string(path, name)
    }

    fn shortcut_target(&self, file: &Path) -> Option<String> {
        if !file.is_file() {
            return None;
        }
        super::shell::shortcut_target(file)
    }

    fn is_file(&self, path: &Path) -> bool {
        path.is_file()
    }

    fn read_text(&self, path: &Path) -> Option<String> {
        std::fs::read_to_string(path).ok()
    }

    fn startup_folder(&self) -> Option<PathBuf> {
        super::startup::windows::folder().ok()
    }

    fn send_to_folder(&self) -> Option<PathBuf> {
        super::shell::send_to_folder()
    }

    fn startup_disabled_by_user(&self) -> bool {
        super::startup::windows::disabled_by_user(super::startup::windows::startup_approved().as_deref())
    }
}

/// The system's registrations to look through.
pub fn reads() -> Option<Box<dyn SystemReads>> {
    Some(Box::new(WindowsReads { registry: super::shell::CurrentUserRegistry::new() }))
}
