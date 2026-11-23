//! Where ShareX keeps its files (`AppPaths`, `PersonalPathManager`).
//!
//! The personal folder is `Documents/ShareX`, or `ShareX` next to the executable in portable mode (`-portable`,
//! `-p`, or a `Portable` file next to the executable), or the path in `PersonalPath.cfg`. With `-sandbox`
//! nothing is written.

use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct AppPaths {
    pub personal_folder: PathBuf,
    pub portable: bool,
    pub sandbox: bool,
}

/// Folder variables ShareX expands in paths: `%MyPictures%` and the other `Environment.SpecialFolder` names
/// that have an equivalent, then `%ENV%` variables.
pub fn expand_folder_variables(path: &str) -> String {
    let mut out = path.to_string();
    let folders: [(&str, Option<PathBuf>); 9] = [
        ("MyDocuments", dirs::document_dir()),
        ("Personal", dirs::document_dir()),
        ("MyPictures", dirs::picture_dir()),
        ("MyVideos", dirs::video_dir()),
        ("MyMusic", dirs::audio_dir()),
        ("Desktop", dirs::desktop_dir()),
        ("UserProfile", dirs::home_dir()),
        ("ApplicationData", dirs::config_dir()),
        ("LocalApplicationData", dirs::data_local_dir()),
    ];
    for (name, dir) in folders {
        if let Some(dir) = dir {
            out = replace_ignore_case(&out, &format!("%{name}%"), &dir.to_string_lossy());
        }
    }
    // %VARIABLE% environment variables.
    let mut result = String::new();
    let mut rest = out.as_str();
    while let Some(start) = rest.find('%') {
        let after = &rest[start + 1..];
        match after.find('%') {
            Some(end) => {
                let name = &after[..end];
                match std::env::var(name) {
                    Ok(value) if !name.is_empty() => {
                        result.push_str(&rest[..start]);
                        result.push_str(&value);
                    }
                    _ => result.push_str(&rest[..start + 1 + end + 1]),
                }
                rest = &after[end + 1..];
            }
            None => break,
        }
    }
    result.push_str(rest);
    result
}

fn replace_ignore_case(s: &str, from: &str, to: &str) -> String {
    let lower = s.to_lowercase();
    let from_lower = from.to_lowercase();
    match lower.find(&from_lower) {
        Some(i) if lower.len() == s.len() => format!(
            "{}{}{}",
            &s[..i],
            to,
            replace_ignore_case(&s[i + from.len()..], from, to)
        ),
        _ => s.to_string(),
    }
}

/// The executable's folder (`AppDomain.BaseDirectory`).
pub fn application_folder() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."))
}

/// `FileHelpers.GetAbsolutePath`: expands variables and resolves relative paths against the executable's folder.
pub fn absolute_path(path: &str) -> PathBuf {
    let expanded = PathBuf::from(expand_folder_variables(path));
    if expanded.is_absolute() {
        expanded
    } else {
        application_folder().join(expanded)
    }
}

pub fn default_personal_folder() -> PathBuf {
    dirs::document_dir()
        .unwrap_or_else(|| dirs::home_dir().unwrap_or_default())
        .join("ShareX")
}

impl AppPaths {
    /// Detects the personal folder from the command line arguments and the files next to the executable.
    pub fn detect(args: &[String]) -> Self {
        let has = |names: &[&str]| {
            args.iter().any(|a| {
                let a = a.trim_start_matches(['-', '/']);
                names.iter().any(|n| a.eq_ignore_ascii_case(n))
            })
        };
        let sandbox = has(&["sandbox"]);
        let portable_folder = absolute_path("ShareX");
        if has(&["portable", "p"]) || absolute_path("Portable").exists() {
            return Self {
                personal_folder: portable_folder,
                portable: true,
                sandbox,
            };
        }
        let config_next_to_exe = absolute_path("PersonalPath.cfg");
        let config = if config_next_to_exe.exists() {
            config_next_to_exe
        } else {
            default_personal_folder().join("PersonalPath.cfg")
        };
        let custom = std::fs::read_to_string(&config)
            .map(|s| s.trim().trim_start_matches('\u{feff}').to_string())
            .unwrap_or_default();
        let personal_folder = if custom.is_empty() {
            default_personal_folder()
        } else {
            absolute_path(&custom)
        };
        Self {
            personal_folder,
            portable: false,
            sandbox,
        }
    }

    /// Creates the personal folder and its `Backup`, `ImageEffects` and screenshots folders.
    pub fn create_folders(&self, screenshots: &Path) {
        if self.sandbox {
            return;
        }
        for dir in [
            self.personal_folder.clone(),
            self.backup_folder(),
            self.personal_folder.join("ImageEffects"),
            screenshots.to_path_buf(),
        ] {
            if let Err(e) = std::fs::create_dir_all(&dir) {
                log::warn!("cannot create {}: {e}", dir.display());
            }
        }
    }

    pub fn backup_folder(&self) -> PathBuf {
        self.personal_folder.join("Backup")
    }

    pub fn logs_folder(&self) -> PathBuf {
        self.personal_folder.join("Logs")
    }

    /// `AppPaths.LogsFilePath`: `Logs/ShareX-Log-yyyy-MM.txt`, or none in the sandbox, which writes nothing.
    pub fn log_file(&self) -> Option<PathBuf> {
        (!self.sandbox).then(|| self.logs_folder().join(crate::debug_log::file_name(chrono::Local::now())))
    }

    pub fn history_file(&self) -> PathBuf {
        self.personal_folder.join("History.db")
    }

    pub fn application_config_file(&self) -> PathBuf {
        self.personal_folder.join("ApplicationConfig.json")
    }

    pub fn hotkeys_config_file(&self, custom_folder: &str) -> PathBuf {
        let folder = if custom_folder.trim().is_empty() {
            self.personal_folder.clone()
        } else {
            PathBuf::from(expand_folder_variables(custom_folder))
        };
        folder.join("HotkeysConfig.json")
    }

    pub fn uploaders_config_file(&self, custom_folder: &str) -> PathBuf {
        let folder = if custom_folder.trim().is_empty() {
            self.personal_folder.clone()
        } else {
            PathBuf::from(expand_folder_variables(custom_folder))
        };
        folder.join("UploadersConfig.json")
    }

    /// Shared file-extension routing table (`FileTypeRoutes.json`), stored beside `UploadersConfig.json`
    /// so CLI and GUI processes share and synchronize it without altering `UploadersConfig.json` parity.
    pub fn file_type_routes_file(&self, custom_folder: &str) -> PathBuf {
        let folder = if custom_folder.trim().is_empty() {
            self.personal_folder.clone()
        } else {
            PathBuf::from(expand_folder_variables(custom_folder))
        };
        folder.join("FileTypeRoutes.json")
    }

    /// `AppPaths.ScreenshotsParentFolder`.
    pub fn screenshots_parent_folder(
        &self,
        config: &crate::settings::ApplicationConfig,
    ) -> PathBuf {
        if config.use_custom_screenshots_path {
            let primary = config.custom_screenshots_path.trim();
            let fallback = config
                .custom_screenshots_path2
                .as_deref()
                .unwrap_or("")
                .trim();
            if !primary.is_empty() {
                let p = PathBuf::from(expand_folder_variables(primary));
                if fallback.is_empty() || p.exists() {
                    return p;
                }
            }
            if !fallback.is_empty() {
                let p = PathBuf::from(expand_folder_variables(fallback));
                if p.exists() {
                    return p;
                }
            }
        }
        self.personal_folder.join("Screenshots")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_env_and_keeps_unknown() {
        unsafe { std::env::set_var("SHAREX_TEST_VAR", "abc") };
        assert_eq!(
            expand_folder_variables("x/%SHAREX_TEST_VAR%/%NOPE_NOT_SET%/y"),
            "x/abc/%NOPE_NOT_SET%/y"
        );
    }
}
