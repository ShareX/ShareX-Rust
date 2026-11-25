//! Where ShareX keeps its files (`AppPaths`, `PersonalPathManager`).
//!
//! The personal folder is `Documents/ShareX`, or `ShareX` next to the executable in portable mode (`-portable`,
//! `-p`, or a `Portable` file next to the executable), or the path in `PersonalPath.cfg` (next to the executable
//! if that file exists, otherwise in `Documents/ShareX`). The Paths page of Application settings edits that file;
//! the new folder is used from the next start, and nothing is moved to it. With `-sandbox` nothing is written.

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
    absolute_path_from(&application_folder(), path)
}

/// `absolute_path` with relative paths resolved against `base`. Like `Path.GetFullPath`, `.` and `..` are
/// removed.
pub fn absolute_path_from(base: &Path, path: &str) -> PathBuf {
    let expanded = PathBuf::from(expand_folder_variables(path));
    let joined = if expanded.is_absolute() {
        expanded
    } else {
        base.join(expanded)
    };
    normalize(&joined)
}

/// Removes `.` and `..` components without touching the file system.
fn normalize(path: &Path) -> PathBuf {
    use std::path::Component;
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                if matches!(out.components().next_back(), Some(Component::Normal(_))) {
                    out.pop();
                } else if !out.has_root() {
                    out.push("..");
                }
            }
            c => out.push(c),
        }
    }
    out
}

pub fn default_personal_folder() -> PathBuf {
    dirs::document_dir()
        .unwrap_or_else(|| dirs::home_dir().unwrap_or_default())
        .join("ShareX")
}

/// The file that holds a custom personal folder path. It lives outside the settings so ShareX can find them.
pub const PERSONAL_PATH_CONFIG_FILE_NAME: &str = "PersonalPath.cfg";

/// `PersonalPathManager.ConfigFilePath`: `PersonalPath.cfg` next to the executable if that file exists,
/// otherwise in the default personal folder (`Documents/ShareX`).
pub fn personal_path_config_file() -> PathBuf {
    personal_path_config_file_in(&application_folder(), &default_personal_folder())
}

fn personal_path_config_file_in(
    application_folder: &Path,
    default_personal_folder: &Path,
) -> PathBuf {
    let next_to_exe = application_folder.join(PERSONAL_PATH_CONFIG_FILE_NAME);
    if next_to_exe.is_file() {
        next_to_exe
    } else {
        default_personal_folder.join(PERSONAL_PATH_CONFIG_FILE_NAME)
    }
}

/// `PersonalPathManager.ReadConfig`: the file's text, trimmed, or empty when there is no file.
pub fn read_personal_path_config(file: &Path) -> String {
    std::fs::read_to_string(file)
        .map(|s| s.trim_start_matches('\u{feff}').trim().to_string())
        .unwrap_or_default()
}

/// `PersonalPathManager.WriteConfig`: stores `path` (trimmed) in `file` as UTF-8 with a byte order mark, like
/// the C# app. Nothing is written when the path is unchanged (ignoring case), or empty and there is no file yet.
/// Returns whether the file was written, so the caller knows a restart is needed.
pub fn write_personal_path_config(file: &Path, path: &str) -> std::io::Result<bool> {
    let path = path.trim();
    let is_default_path = path.is_empty() && !file.exists();
    if is_default_path || path.to_lowercase() == read_personal_path_config(file).to_lowercase() {
        return Ok(false);
    }
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(file, format!("\u{feff}{path}"))?;
    Ok(true)
}

/// `FileHelpers.SanitizePath` for a personal folder path. `Path.GetInvalidFileNameChars` depends on the system:
/// Windows removes `"<>|:*?` and control characters, while Linux and macOS only forbid NUL, so a folder like
/// `/home/me/Team:ShareX` stays as it is there.
pub fn sanitize_personal_path(text: &str) -> String {
    if std::path::MAIN_SEPARATOR == '\\' {
        crate::name_parser::sanitize_path(text)
    } else {
        text.trim().replace('\0', "")
    }
}

/// `UpdatePersonalFolderPreview`: the folder a personal path typed on the Paths page stands for. An empty path
/// means the default folder (`ShareX` next to the executable in portable mode); anything else is sanitized, has
/// its variables expanded and, when relative, is resolved against the executable's folder.
pub fn personal_folder_preview(text: &str, portable: bool) -> PathBuf {
    personal_folder_preview_in(
        &application_folder(),
        &default_personal_folder(),
        text,
        portable,
    )
}

fn personal_folder_preview_in(
    application_folder: &Path,
    default_personal_folder: &Path,
    text: &str,
    portable: bool,
) -> PathBuf {
    let path = sanitize_personal_path(text);
    if path.is_empty() {
        if portable {
            application_folder.join("ShareX")
        } else {
            default_personal_folder.to_path_buf()
        }
    } else {
        absolute_path_from(application_folder, &path)
    }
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
        // `PersonalPathManager.Initialize` stops at `-sandbox`, before portable mode and `PersonalPath.cfg`.
        if sandbox {
            return Self {
                personal_folder: default_personal_folder(),
                portable: false,
                sandbox,
            };
        }
        let portable_folder = absolute_path("ShareX");
        let mut paths = if has(&["portable", "p"]) || absolute_path("Portable").exists() {
            Self {
                personal_folder: portable_folder,
                portable: true,
                sandbox,
            }
        } else {
            let custom = read_personal_path_config(&personal_path_config_file());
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
        };
        paths.ensure_personal_folder(&default_personal_folder());
        paths
    }

    /// `PersonalPathManager.EnsurePersonalFolder`: creates the personal folder, and when that fails (a drive
    /// that is gone, a path ShareX may not write to) falls back to `default`, so the settings still load and save.
    fn ensure_personal_folder(&mut self, default: &Path) {
        if self.personal_folder.is_dir() {
            return;
        }
        if let Err(e) = std::fs::create_dir_all(&self.personal_folder) {
            log::error!(
                "Unable to create folder: \"{}\": {e}; using {}",
                self.personal_folder.display(),
                default.display()
            );
            self.personal_folder = default.to_path_buf();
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

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "sharex-personal-path-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn config_file_next_to_the_executable_wins_when_it_exists() {
        let dir = temp_dir("location");
        let (exe, documents) = (dir.join("app"), dir.join("Documents").join("ShareX"));
        std::fs::create_dir_all(&exe).unwrap();
        assert_eq!(
            personal_path_config_file_in(&exe, &documents),
            documents.join("PersonalPath.cfg")
        );
        std::fs::write(exe.join("PersonalPath.cfg"), "").unwrap();
        assert_eq!(
            personal_path_config_file_in(&exe, &documents),
            exe.join("PersonalPath.cfg")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn config_round_trips_like_the_csharp_file() {
        let dir = temp_dir("round-trip");
        let file = dir
            .join("Documents")
            .join("ShareX")
            .join("PersonalPath.cfg");
        // Empty and no file yet: nothing to store.
        assert!(!write_personal_path_config(&file, "  ").unwrap());
        assert!(!file.exists());
        assert_eq!(read_personal_path_config(&file), "");
        // A new path creates the folder and the file, UTF-8 with a byte order mark, trimmed.
        assert!(write_personal_path_config(&file, "  D:\\ShareX data \r\n").unwrap());
        assert_eq!(
            std::fs::read(&file).unwrap(),
            b"\xEF\xBB\xBFD:\\ShareX data"
        );
        assert_eq!(read_personal_path_config(&file), "D:\\ShareX data");
        // The same path in another case is not a change.
        assert!(!write_personal_path_config(&file, "d:\\sharex DATA").unwrap());
        // Clearing it keeps the file, empty, which means the default folder.
        assert!(write_personal_path_config(&file, "").unwrap());
        assert_eq!(read_personal_path_config(&file), "");
        assert!(!write_personal_path_config(&file, "").unwrap());
        // A file written without a byte order mark, with spaces around the path, reads the same.
        std::fs::write(&file, " %USERPROFILE%\\ShareX \n").unwrap();
        assert_eq!(read_personal_path_config(&file), "%USERPROFILE%\\ShareX");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn writing_to_a_place_that_is_not_a_folder_is_an_error() {
        let dir = temp_dir("blocked");
        std::fs::write(dir.join("file"), "").unwrap();
        assert!(
            write_personal_path_config(&dir.join("file").join("PersonalPath.cfg"), "x").is_err()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn preview_resolves_empty_relative_and_variable_paths() {
        let dir = temp_dir("preview");
        let (exe, documents) = (dir.join("app"), dir.join("Documents").join("ShareX"));
        assert_eq!(
            personal_folder_preview_in(&exe, &documents, "", false),
            documents
        );
        assert_eq!(
            personal_folder_preview_in(&exe, &documents, "   ", true),
            exe.join("ShareX")
        );
        assert_eq!(
            personal_folder_preview_in(&exe, &documents, "Data", false),
            exe.join("Data")
        );
        assert_eq!(
            personal_folder_preview_in(&exe, &documents, "./Data/../Other", false),
            exe.join("Other")
        );
        assert_eq!(
            personal_folder_preview_in(&exe, &documents, "../Data", false),
            dir.join("Data")
        );
        unsafe {
            std::env::set_var(
                "SHAREX_PERSONAL_TEST",
                dir.join("env").to_string_lossy().as_ref(),
            )
        };
        assert_eq!(
            personal_folder_preview_in(&exe, &documents, "%SHAREX_PERSONAL_TEST%/ShareX", false),
            dir.join("env").join("ShareX")
        );
        // Characters the system doesn't allow in a file name are removed, like `FileHelpers.SanitizePath`.
        let windows = std::path::MAIN_SEPARATOR == '\\';
        assert_eq!(
            personal_folder_preview_in(&exe, &documents, "Da*ta?", false),
            exe.join(if windows { "Data" } else { "Da*ta?" })
        );
        assert_eq!(sanitize_personal_path(" Team:Share\0X "), if windows { "TeamShareX" } else { "Team:ShareX" });
        assert_eq!(sanitize_personal_path("C:\\Sha|reX"), if windows { "C:\\ShareX" } else { "C:\\Sha|reX" });
        // A first character of more than one byte used to panic in `sanitize_path`.
        assert_eq!(
            personal_folder_preview_in(&exe, &documents, "éa", false),
            exe.join("éa")
        );
        let absolute = dir.join("abs");
        assert_eq!(
            personal_folder_preview_in(&exe, &documents, &absolute.to_string_lossy(), false),
            absolute
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_folder_that_cannot_be_created_falls_back_to_the_default() {
        let dir = temp_dir("ensure");
        std::fs::write(dir.join("file"), "").unwrap();
        let default = dir.join("Documents").join("ShareX");
        let mut paths = AppPaths {
            personal_folder: dir.join("file").join("ShareX"),
            portable: false,
            sandbox: false,
        };
        paths.ensure_personal_folder(&default);
        assert_eq!(paths.personal_folder, default);
        let mut paths = AppPaths {
            personal_folder: dir.join("new").join("ShareX"),
            portable: false,
            sandbox: false,
        };
        paths.ensure_personal_folder(&default);
        assert_eq!(paths.personal_folder, dir.join("new").join("ShareX"));
        assert!(paths.personal_folder.is_dir());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
