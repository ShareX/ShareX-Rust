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

/// Folder variables ShareX expands in paths, like `FileHelpers.ExpandFolderVariables`: the `%Name%` of
/// every `Environment.SpecialFolder` that has an equivalent on this platform, then `%ENV%` environment
/// variables. One left-to-right scan: a name the folder table resolves becomes that folder, a name that is
/// an environment variable becomes that value, anything else stays literal so the user can see what failed
/// to expand, and a value that itself contains `%Name%` text is copied as it is, never scanned again.
pub fn expand_folder_variables(path: &str) -> String {
    expand_with(path, special_folder_variable, env_variable)
}

/// The `%ENV%` side of `expand_folder_variables`, reading the real environment.
fn env_variable(name: &str) -> Option<String> {
    env_variable_with(name, |key| std::env::var(key).ok())
}

/// `getter` is the environment lookup. A name that is a special-folder name never reaches it: when the
/// folder table cannot resolve it here (an empty `ProgramFiles` on Windows, a folder with no equivalent on
/// this OS) the token stays literal instead of being replaced by an environment variable of the same name,
/// which may be empty and would delete the token. .NET would substitute an empty string in that case;
/// keeping the token visible is a recorded decision.
fn env_variable_with(name: &str, getter: impl Fn(&str) -> Option<String>) -> Option<String> {
    if SPECIAL_FOLDER_NAMES
        .iter()
        .any(|listed| listed.eq_ignore_ascii_case(name))
    {
        return None;
    }
    getter(name)
}

/// One left-to-right scan over `path`. At each `%`, the text up to the next `%` is a candidate name, like
/// `Environment.ExpandEnvironmentVariables`: any text, no character set and no length cap. A non-empty
/// name that `folder` resolves, or else `env` resolves, is replaced by the value, which is never scanned
/// again. Anything else (an empty or unresolved name, no closing `%`) emits only that opening `%` as literal
/// and resumes right after it, so the `%` that would have closed the failed token can open the next one.
/// Linear: a failed token costs the gap to the next `%`, which the following step scans once more, so
/// every gap between two consecutive `%` is read at most twice. Text without a `%` needs no resolver at all.
fn expand_with(
    path: &str,
    folder: impl Fn(&str) -> Option<String>,
    env: impl Fn(&str) -> Option<String>,
) -> String {
    // The common case: nothing can expand, and no resolver is called.
    if !path.contains('%') {
        return path.to_string();
    }
    let mut out = String::with_capacity(path.len());
    let mut rest = path;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after_open = &rest[start + 1..];
        let Some(close) = after_open.find('%') else {
            // No closing `%`: this one and everything after it is literal.
            out.push('%');
            rest = after_open;
            break;
        };
        let name = &after_open[..close];
        if !name.is_empty() {
            if let Some(value) = folder(name).or_else(|| env(name)) {
                out.push_str(&value);
                // Continue after the closing `%`; the appended value is never rescanned.
                rest = &after_open[close + 1..];
                continue;
            }
        }
        // Not a resolvable token: this `%` is literal; the next `%` may open a real one.
        out.push('%');
        rest = after_open;
    }
    out.push_str(rest);
    out
}

/// Every `Environment.SpecialFolder` name, in enum order, the way `Helpers.GetEnums<Environment.SpecialFolder>`
/// iterates them in `FileHelpers.ExpandFolderVariables`.
const SPECIAL_FOLDER_NAMES: &[&str] = &[
    "Desktop",
    "Programs",
    "MyDocuments",
    "Personal",
    "Favorites",
    "Startup",
    "Recent",
    "SendTo",
    "StartMenu",
    "MyMusic",
    "MyVideos",
    "DesktopDirectory",
    "MyComputer",
    "NetworkShortcuts",
    "Fonts",
    "Templates",
    "CommonStartMenu",
    "CommonPrograms",
    "CommonStartup",
    "CommonDesktopDirectory",
    "ApplicationData",
    "PrintHood",
    "LocalApplicationData",
    "InternetCache",
    "Cookies",
    "History",
    "CommonApplicationData",
    "Windows",
    "System",
    "ProgramFiles",
    "MyPictures",
    "UserProfile",
    "SystemX86",
    "ProgramFilesX86",
    "CommonProgramFiles",
    "CommonProgramFilesX86",
    "CommonTemplates",
    "CommonDocuments",
    "CommonAdminTools",
    "AdminTools",
    "CommonMusic",
    "CommonPictures",
    "CommonVideos",
    "Resources",
    "LocalizedResources",
    "CommonOemLinks",
    "CDBurning",
];

/// The folder side of `expand_folder_variables`: `name` matched case-insensitively against
/// [`SPECIAL_FOLDER_NAMES`] (the .NET names are all ASCII), then the canonical name's folder as a string.
/// `None` when the name is not a special folder on this platform, which leaves the token for the `%ENV%`
/// resolver.
fn special_folder_variable(name: &str) -> Option<String> {
    let canonical = SPECIAL_FOLDER_NAMES
        .iter()
        .find(|listed| listed.eq_ignore_ascii_case(name))?;
    special_folder(canonical).map(|path| path.to_string_lossy().into_owned())
}

/// One `Environment.SpecialFolder` name mapped to the folder it stands for on this platform, or `None` when
/// there is no equivalent here. `None` keeps the `%Name%` token literal, so the user can see what failed to
/// expand; .NET substitutes an empty string for a folder `GetFolderPath` cannot resolve, which quietly
/// deletes the token instead. `special_folder_variable` passes the canonical name from the list above; a
/// direct call still matches the name ASCII-case-insensitively itself.
///
/// The Windows column reads the standard environment variables (`dirs` has no functions for those folders)
/// and is `None` when the variable is unset or empty: an empty value is treated as unset, so an empty
/// `SystemRoot` still falls back to `WINDIR` and an empty `ProgramData` leaves the token literal. It follows
/// the known-folder layout of a normal Windows install; it is derived, not verified against a real Windows
/// host (this was written on Linux).
///
/// | Name | Windows | Linux (and any other non-Windows, non-macOS OS) | macOS |
/// |---|---|---|---|
/// | Desktop | `dirs::desktop_dir` | same | same |
/// | Programs | unexpanded | `dirs::data_dir()/applications` | `/Applications` |
/// | MyDocuments | `dirs::document_dir` | same | same |
/// | Personal | `dirs::document_dir` | same | same |
/// | Favorites | unexpanded | unexpanded | unexpanded |
/// | Startup | unexpanded | `dirs::config_dir()/autostart` | unexpanded |
/// | Recent | unexpanded | unexpanded | unexpanded |
/// | SendTo | unexpanded | unexpanded | unexpanded |
/// | StartMenu | unexpanded | `dirs::data_dir()/applications` | `/Applications` |
/// | MyMusic | `dirs::audio_dir` | same | same |
/// | MyVideos | `dirs::video_dir` | same | same |
/// | DesktopDirectory | `dirs::desktop_dir` | same | same |
/// | MyComputer | unexpanded | unexpanded | unexpanded |
/// | NetworkShortcuts | unexpanded | unexpanded | unexpanded |
/// | Fonts | unexpanded | `dirs::data_dir()/fonts` | `dirs::home_dir()/Library/Fonts` |
/// | Templates | unexpanded | `dirs::template_dir()` (the XDG `TEMPLATES` user dir), else `dirs::home_dir()/Templates` | unexpanded |
/// | CommonStartMenu | `%ProgramData%\Microsoft\Windows\Start Menu` | `/usr/share/applications` | `/Applications` |
/// | CommonPrograms | `%ProgramData%\Microsoft\Windows\Start Menu\Programs` | `/usr/share/applications` | `/Applications` |
/// | CommonStartup | `%ProgramData%\Microsoft\Windows\Start Menu\Programs\StartUp` | `/etc/xdg/autostart` | unexpanded |
/// | CommonDesktopDirectory | `%PUBLIC%\Desktop` | unexpanded | unexpanded |
/// | ApplicationData | `dirs::config_dir` | same | same |
/// | PrintHood | unexpanded | unexpanded | unexpanded |
/// | LocalApplicationData | `dirs::data_local_dir` | same | same |
/// | InternetCache | unexpanded | `dirs::cache_dir` | same |
/// | Cookies | unexpanded | unexpanded | unexpanded |
/// | History | unexpanded | unexpanded | unexpanded |
/// | CommonApplicationData | `%ProgramData%` | `/usr/share` | `/Library/Application Support` |
/// | Windows | `%SystemRoot%` (fallback `%WINDIR%`) | unexpanded | unexpanded |
/// | System | `%SystemRoot%\System32` | unexpanded | unexpanded |
/// | ProgramFiles | `%ProgramFiles%` | `/opt` | `/opt` |
/// | MyPictures | `dirs::picture_dir` | same | same |
/// | UserProfile | `dirs::home_dir` | same | same |
/// | SystemX86 | `%SystemRoot%\SysWOW64` | unexpanded | unexpanded |
/// | ProgramFilesX86 | `%ProgramFiles(x86)%` | unexpanded | unexpanded |
/// | CommonProgramFiles | `%CommonProgramFiles%` | unexpanded | unexpanded |
/// | CommonProgramFilesX86 | `%CommonProgramFiles(x86)%` | unexpanded | unexpanded |
/// | CommonTemplates | `%ProgramData%\Microsoft\Windows\Templates` | unexpanded | unexpanded |
/// | CommonDocuments | `%PUBLIC%\Documents` | unexpanded | unexpanded |
/// | CommonAdminTools | `%ProgramData%\Microsoft\Windows\Start Menu\Programs\Administrative Tools` | unexpanded | unexpanded |
/// | AdminTools | unexpanded | unexpanded | unexpanded |
/// | CommonMusic | `%PUBLIC%\Music` | unexpanded | unexpanded |
/// | CommonPictures | `%PUBLIC%\Pictures` | unexpanded | unexpanded |
/// | CommonVideos | `%PUBLIC%\Videos` | unexpanded | unexpanded |
/// | Resources | unexpanded | unexpanded | unexpanded |
/// | LocalizedResources | unexpanded | unexpanded | unexpanded |
/// | CommonOemLinks | unexpanded | unexpanded | unexpanded |
/// | CDBurning | unexpanded | unexpanded | unexpanded |
///
/// "Unexpanded" keeps the `%Name%` token literal. The per-user Windows shell folders (Favorites, Recent,
/// SendTo, Startup, Programs, StartMenu, Fonts, Templates, MyComputer, NetworkShortcuts, PrintHood,
/// InternetCache, Cookies, History, AdminTools, Resources, LocalizedResources, CommonOemLinks, CDBurning)
/// have no standard environment variable naming them and no `dirs` function, so rather than invent a path
/// the C# app would not produce, the token is left for the user to read. The same applies the other way
/// round to the Windows system folders (Windows, System, SystemX86, ProgramFilesX86, CommonProgramFiles,
/// CommonProgramFilesX86) on Unix, and to the Common* folders that name a Windows-wide location with no
/// shared per-user Unix equivalent (CommonDocuments, CommonDesktopDirectory, CommonMusic, CommonPictures,
/// CommonVideos, CommonTemplates, CommonAdminTools, AdminTools). On macOS, Startup and CommonStartup have
/// no fixed location either, and Templates is not a macOS concept, so those stay literal there too. On
/// Linux, Templates comes from `dirs::template_dir()`, the `TEMPLATES` user dir of the XDG user-dirs
/// convention, with `~/Templates` as the fallback when that has no entry.
fn special_folder(name: &str) -> Option<PathBuf> {
    // The resolver above matches the name against the list case-insensitively; this lookup lowers it
    // itself too, so a direct call with any casing works the same way.
    let name = name.to_ascii_lowercase();
    let os = std::env::consts::OS;

    // The same `dirs` folder on every platform: the nine names that were already expanded, plus
    // `DesktopDirectory`, which is the same folder as `Desktop`.
    match name.as_str() {
        "mydocuments" | "personal" => return dirs::document_dir(),
        "mypictures" => return dirs::picture_dir(),
        "myvideos" => return dirs::video_dir(),
        "mymusic" => return dirs::audio_dir(),
        "desktop" | "desktopdirectory" => return dirs::desktop_dir(),
        "userprofile" => return dirs::home_dir(),
        "applicationdata" => return dirs::config_dir(),
        "localapplicationdata" => return dirs::data_local_dir(),
        _ => {}
    }

    if os == "windows" {
        return windows_special_folder(&name, |key| std::env::var_os(key));
    }
    if os == "macos" {
        return macos_special_folder(&name, dirs::home_dir(), dirs::cache_dir());
    }
    linux_special_folder(
        &name,
        &LinuxDirs {
            home: dirs::home_dir(),
            data: dirs::data_dir(),
            config: dirs::config_dir(),
            cache: dirs::cache_dir(),
            templates: dirs::template_dir(),
        },
    )
}

/// Windows-only folders `dirs` has no function for: the standard environment variable (`getter` is the
/// environment lookup), or `None` when the variable is unset or empty (an empty value would otherwise name
/// the current directory, which is never what a system folder token means). `name` is lowercase.
fn windows_special_folder(
    name: &str,
    getter: impl Fn(&str) -> Option<std::ffi::OsString>,
) -> Option<PathBuf> {
    let var = |key: &str| {
        getter(key)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
    };
    let system_root = || var("SystemRoot").or_else(|| var("WINDIR"));
    let start_menu = |tail: &[&str]| {
        var("ProgramData").map(|data| {
            let mut path = data.join("Microsoft").join("Windows");
            for part in tail {
                path = path.join(part);
            }
            path
        })
    };
    match name {
        "windows" => system_root(),
        "system" => system_root().map(|root| root.join("System32")),
        "systemx86" => system_root().map(|root| root.join("SysWOW64")),
        "programfiles" => var("ProgramFiles"),
        "programfilesx86" => var("ProgramFiles(x86)"),
        "commonprogramfiles" => var("CommonProgramFiles"),
        "commonprogramfilesx86" => var("CommonProgramFiles(x86)"),
        "commonapplicationdata" => var("ProgramData"),
        "commonstartmenu" => start_menu(&["Start Menu"]),
        "commonprograms" => start_menu(&["Start Menu", "Programs"]),
        "commonstartup" => start_menu(&["Start Menu", "Programs", "StartUp"]),
        "commontemplates" => start_menu(&["Templates"]),
        "commonadmintools" => start_menu(&["Start Menu", "Programs", "Administrative Tools"]),
        "commondocuments" => var("PUBLIC").map(|public| public.join("Documents")),
        "commondesktopdirectory" => var("PUBLIC").map(|public| public.join("Desktop")),
        "commonmusic" => var("PUBLIC").map(|public| public.join("Music")),
        "commonpictures" => var("PUBLIC").map(|public| public.join("Pictures")),
        "commonvideos" => var("PUBLIC").map(|public| public.join("Videos")),
        // Favorites, Recent, SendTo, StartMenu, Programs, Startup, Fonts, Templates, MyComputer and the
        // rest have no standard variable of their own, so the token stays literal.
        _ => None,
    }
}

/// macOS equivalents (`name` is lowercase), or `None`.
fn macos_special_folder(
    name: &str,
    home: Option<PathBuf>,
    cache: Option<PathBuf>,
) -> Option<PathBuf> {
    match name {
        "internetcache" => cache,
        "fonts" => home.map(|home| home.join("Library").join("Fonts")),
        "programs" | "startmenu" | "commonstartmenu" | "commonprograms" => {
            Some(PathBuf::from("/Applications"))
        }
        "programfiles" => Some(PathBuf::from("/opt")),
        "commonapplicationdata" => Some(PathBuf::from("/Library/Application Support")),
        _ => None,
    }
}

/// The `dirs` values the Linux table reads, so the table can be tested with literal paths.
struct LinuxDirs {
    home: Option<PathBuf>,
    data: Option<PathBuf>,
    config: Option<PathBuf>,
    cache: Option<PathBuf>,
    /// The XDG `TEMPLATES` user dir.
    templates: Option<PathBuf>,
}

/// Linux, and any other non-Windows, non-macOS OS (`name` is lowercase), or `None`.
fn linux_special_folder(name: &str, dirs: &LinuxDirs) -> Option<PathBuf> {
    match name {
        "internetcache" => dirs.cache.clone(),
        "fonts" => dirs.data.as_ref().map(|data| data.join("fonts")),
        "templates" => dirs
            .templates
            .clone()
            .or_else(|| dirs.home.as_ref().map(|home| home.join("Templates"))),
        "programs" | "startmenu" => dirs.data.as_ref().map(|data| data.join("applications")),
        "startup" => dirs.config.as_ref().map(|config| config.join("autostart")),
        "commonstartmenu" | "commonprograms" => Some(PathBuf::from("/usr/share/applications")),
        "commonstartup" => Some(PathBuf::from("/etc/xdg/autostart")),
        "commonapplicationdata" => Some(PathBuf::from("/usr/share")),
        "programfiles" => Some(PathBuf::from("/opt")),
        _ => None,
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
        (!self.sandbox).then(|| {
            self.logs_folder()
                .join(crate::debug_log::file_name(chrono::Local::now()))
        })
    }

    /// Where SFTP remembers the host keys it trusted (`SftpKnownHosts`, trust on first use, D021). None in sandbox
    /// mode, which writes nothing: an SFTP upload is then refused rather than trusting a key it cannot remember.
    pub fn sftp_known_hosts_file(&self) -> Option<PathBuf> {
        (!self.sandbox).then(|| self.personal_folder.join("SftpKnownHosts"))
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
    fn the_known_hosts_file_is_in_the_personal_folder_and_none_in_the_sandbox() {
        let mut paths = AppPaths { personal_folder: PathBuf::from("/p"), portable: false, sandbox: false };
        assert_eq!(paths.sftp_known_hosts_file(), Some(PathBuf::from("/p/SftpKnownHosts")));
        paths.sandbox = true;
        assert_eq!(paths.sftp_known_hosts_file(), None);
    }

    /// The fake folder table for the scanner tests: three names matched with `eq_ignore_ascii_case`,
    /// the way the real resolver matches [`SPECIAL_FOLDER_NAMES`]. Every expected value below is a
    /// literal; none is computed by calling `special_folder`.
    fn fake_folder(name: &str) -> Option<String> {
        for (n, v) in [("Desktop", "/d"), ("MyPictures", "/p"), ("Other", "/o")] {
            if n.eq_ignore_ascii_case(name) {
                return Some(v.to_string());
            }
        }
        None
    }

    /// Scanner shorthand: the fake folders above and no environment variables.
    fn fake_expand(path: &str) -> String {
        expand_with(path, fake_folder, |_| None)
    }

    #[test]
    fn names_match_case_insensitively() {
        assert_eq!(fake_expand("%desktop%"), "/d");
        assert_eq!(fake_expand("%DESKTOP%"), "/d");
    }

    #[test]
    fn two_tokens_expand_in_one_path() {
        assert_eq!(fake_expand("%Desktop%/%MyPictures%"), "/d//p");
    }

    #[test]
    fn a_token_inside_a_longer_path_expands() {
        assert_eq!(fake_expand("x/%Desktop%/y"), "x//d/y");
    }

    #[test]
    fn a_token_no_resolver_knows_stays_literal() {
        assert_eq!(fake_expand("%NotAFolder%"), "%NotAFolder%");
        assert_eq!(fake_expand("%NOPE%"), "%NOPE%");
    }

    #[test]
    fn a_replacement_that_contains_a_token_is_not_reexpanded() {
        // Every name the replacements mention resolves, in the folder table and in the environment, so a
        // scan that revisited its output would visibly change it.
        let folder = |name: &str| match name {
            "Desktop" => Some("/tmp/%Other%".to_string()),
            "Other" => Some("/BOOM".to_string()),
            "Self" => Some("/tmp/%Self%".to_string()),
            _ => None,
        };
        let env = |name: &str| (name == "Other").then(|| "/BOOM2".to_string());
        assert_eq!(expand_with("%Desktop%", folder, env), "/tmp/%Other%");
        assert_eq!(expand_with("%Self%", folder, env), "/tmp/%Self%");
        assert_eq!(
            expand_with("%Desktop%|%Other%", folder, env),
            "/tmp/%Other%|/BOOM"
        );
    }

    #[test]
    fn a_folder_name_wins_over_an_env_var_of_the_same_name() {
        let env = |name: &str| (name == "Desktop").then(|| "ENV".to_string());
        assert_eq!(expand_with("%Desktop%", fake_folder, env), "/d");
    }

    #[test]
    fn an_env_var_is_used_when_the_folder_table_has_no_entry() {
        let env = |name: &str| (name == "HOME_X").then(|| "E".to_string());
        assert_eq!(expand_with("%HOME_X%", fake_folder, env), "E");
    }

    #[test]
    fn adjacent_tokens_expand_separately() {
        // The `%` that closes the first token opens the second; nothing between them is lost.
        let folder = |name: &str| match name {
            "a" => Some("A".to_string()),
            "b" => Some("B".to_string()),
            _ => None,
        };
        assert_eq!(expand_with("%a%%b%", folder, |_| None), "AB");
    }

    #[test]
    fn percent_edge_cases_with_fake_resolvers() {
        // (input, expected); Desktop -> /d, MyPictures -> /p, Other -> /o, nothing in the environment.
        let cases = [
            ("100%", "100%"),
            ("a%b", "a%b"),
            ("%", "%"),
            ("%%", "%%"),
            ("%Desktop", "%Desktop"),
            ("Desktop%", "Desktop%"),
            ("%Desktop%%", "/d%"),
            ("%%Desktop%", "%/d"),
            ("%%%Desktop%", "%%/d"),
            ("100%/%Desktop%", "100%//d"),
            ("50% off/%MyPictures%", "50% off//p"),
            ("%NOPE%Desktop%", "%NOPE/d"),
            ("%NOPE%", "%NOPE%"),
            ("%a%%b%", "%a%%b%"),
            ("%Desktop%%MyPictures%", "/d/p"),
            ("%Desktop %Desktop%", "%Desktop /d"),
            ("%De sktop%", "%De sktop%"),
            ("%Desktop%Other%", "/dOther%"),
            ("%é%Desktop%", "%é/d"),
            ("%C:\\%Desktop%", "%C:\\/d"),
        ];
        for (input, expected) in cases {
            assert_eq!(fake_expand(input), expected, "input {input:?}");
        }
    }

    #[test]
    fn adjacent_resolvable_names_around_percent_runs() {
        let folder = |name: &str| match name {
            "a" => Some("A".to_string()),
            "b" => Some("B".to_string()),
            _ => None,
        };
        assert_eq!(expand_with("%a%%b%", folder, |_| None), "AB");
        assert_eq!(expand_with("%%a%", folder, |_| None), "%A");
        assert_eq!(expand_with("%a%%", folder, |_| None), "A%");
    }

    #[test]
    fn env_names_are_any_text_between_percents() {
        let long = "x".repeat(200);
        let env = |name: &str| match name {
            "MY-DIR" => Some("/a".to_string()),
            "MY VAR" => Some("/b".to_string()),
            "app.dir" => Some("/c".to_string()),
            n if n == "x".repeat(200) => Some("/long".to_string()),
            _ => None,
        };
        let expand = |input: &str| expand_with(input, fake_folder, env);
        assert_eq!(expand("%MY-DIR%"), "/a");
        assert_eq!(expand("%MY VAR%/%app.dir%"), "/b//c");
        assert_eq!(expand(&format!("[%{long}%]")), "[/long]");
        assert_eq!(expand("%MY-DIR%%Desktop%"), "/a/d");
        assert_eq!(expand("%NOPE-X%%MY-DIR%"), "%NOPE-X%/a");
    }

    #[test]
    fn unmatched_percent_runs_scan_in_linear_time() {
        // No timing assertion: a scan that rescanned to the end of the text from every `%` would make
        // each of these quadratic, and millions of bytes of it would not finish.
        let n = 2_000_000;
        assert_eq!(fake_expand(&"%a".repeat(n)), "%a".repeat(n));
        assert_eq!(fake_expand(&"%".repeat(n)), "%".repeat(n));
        assert_eq!(fake_expand(&"%x%".repeat(n)), "%x%".repeat(n));
        assert_eq!(
            fake_expand(&"%Deskto".repeat(n / 4)),
            "%Deskto".repeat(n / 4)
        );
        assert_eq!(fake_expand(&"% ".repeat(n)), "% ".repeat(n));
        let spaces = format!("%{}", " ".repeat(1_000_000));
        assert_eq!(fake_expand(&spaces), spaces);
        let long = format!("%{}", "x".repeat(n));
        assert_eq!(fake_expand(&long), long);
        // `%a%b%c%...`: every other `%` closes a failed token.
        let alternating = "%a%b%c%d".repeat(n / 4);
        assert_eq!(fake_expand(&alternating), alternating);
    }

    #[test]
    fn a_special_folder_name_never_reaches_the_environment() {
        // A getter that has a value for every folder name; none may be asked for.
        let getter = |name: &str| match name {
            "ProgramFiles" => Some(String::new()),
            "Favorites" | "FAVORITES" | "favorites" | "ProgramFilesX86" | "Cookies" => {
                Some("FROM_ENV".to_string())
            }
            "MY_VAR" => Some("v".to_string()),
            _ => None,
        };
        for name in [
            "Favorites",
            "FAVORITES",
            "favorites",
            "ProgramFiles",
            "ProgramFilesX86",
            "Cookies",
        ] {
            assert_eq!(env_variable_with(name, getter), None, "{name}");
        }
        assert_eq!(env_variable_with("MY_VAR", getter).as_deref(), Some("v"));
        assert_eq!(env_variable_with("OTHER", getter), None);
    }

    #[test]
    fn ten_thousand_tokens_do_not_overflow_the_stack() {
        // Replacing once per occurrence used to recurse once per match and overflow here; the scan is
        // a loop, so this runs in linear time on constant stack.
        assert_eq!(
            fake_expand(&"%Desktop%".repeat(10_000)),
            "/d".repeat(10_000)
        );
    }

    #[test]
    fn multibyte_text_around_a_token_does_not_panic() {
        // U+0130 and U+1E9E change byte length under Unicode lowercasing, and the old
        // case-insensitive replace sliced the original by an index into the lowercased string; the
        // scan never lowercases, so there is no index to go wrong.
        assert_eq!(fake_expand("ẞ%Desktop%İ"), "ẞ/dİ");
    }

    #[test]
    fn a_path_without_percents_is_unchanged() {
        assert_eq!(fake_expand("C:/plain/path"), "C:/plain/path");
    }

    #[test]
    fn expands_env_and_keeps_unknown() {
        let env = |name: &str| (name == "SHAREX_TEST_VAR").then(|| "abc".to_string());
        assert_eq!(
            expand_with("x/%SHAREX_TEST_VAR%/%NOPE_NOT_SET%/y", fake_folder, env),
            "x/abc/%NOPE_NOT_SET%/y"
        );
    }

    // `Environment.SpecialFolder` has these 47 values. This is the test's own copy of the list the
    // resolver uses, so a forgotten or misspelled name fails the first assertion below.
    const SPECIAL_FOLDER_NAMES: &[&str] = &[
        "Desktop",
        "Programs",
        "MyDocuments",
        "Personal",
        "Favorites",
        "Startup",
        "Recent",
        "SendTo",
        "StartMenu",
        "MyMusic",
        "MyVideos",
        "DesktopDirectory",
        "MyComputer",
        "NetworkShortcuts",
        "Fonts",
        "Templates",
        "CommonStartMenu",
        "CommonPrograms",
        "CommonStartup",
        "CommonDesktopDirectory",
        "ApplicationData",
        "PrintHood",
        "LocalApplicationData",
        "InternetCache",
        "Cookies",
        "History",
        "CommonApplicationData",
        "Windows",
        "System",
        "ProgramFiles",
        "MyPictures",
        "UserProfile",
        "SystemX86",
        "ProgramFilesX86",
        "CommonProgramFiles",
        "CommonProgramFilesX86",
        "CommonTemplates",
        "CommonDocuments",
        "CommonAdminTools",
        "AdminTools",
        "CommonMusic",
        "CommonPictures",
        "CommonVideos",
        "Resources",
        "LocalizedResources",
        "CommonOemLinks",
        "CDBurning",
    ];

    #[test]
    fn the_name_list_is_exactly_the_dotnet_special_folders() {
        assert_eq!(super::SPECIAL_FOLDER_NAMES, SPECIAL_FOLDER_NAMES);
        assert_eq!(SPECIAL_FOLDER_NAMES.len(), 47);
        // Any casing canonicalizes through that list.
        assert_eq!(
            special_folder_variable("MYDOCUMENTS"),
            special_folder_variable("MyDocuments")
        );
    }

    /// A fake Windows environment: `(key, value)` pairs.
    fn win(
        vars: &'static [(&'static str, &'static str)],
    ) -> impl Fn(&str) -> Option<std::ffi::OsString> {
        move |key| {
            vars.iter()
                .find(|(k, _)| *k == key)
                .map(|(_, v)| std::ffi::OsString::from(*v))
        }
    }

    #[test]
    fn windows_folders_come_from_environment_variables() {
        let env = win(&[
            ("SystemRoot", "C:\\Windows"),
            ("ProgramFiles", "C:\\PF"),
            ("ProgramFiles(x86)", "C:\\PF86"),
            ("CommonProgramFiles", "C:\\CPF"),
            ("CommonProgramFiles(x86)", "C:\\CPF86"),
            ("ProgramData", "C:\\PD"),
            ("PUBLIC", "C:\\Pub"),
        ]);
        let get = |name: &str| windows_special_folder(name, &env);
        let p = |text: &str| Some(PathBuf::from(text));
        assert_eq!(get("windows"), p("C:\\Windows"));
        assert_eq!(
            get("system"),
            Some(PathBuf::from("C:\\Windows").join("System32"))
        );
        assert_eq!(
            get("systemx86"),
            Some(PathBuf::from("C:\\Windows").join("SysWOW64"))
        );
        assert_eq!(get("programfiles"), p("C:\\PF"));
        assert_eq!(get("programfilesx86"), p("C:\\PF86"));
        assert_eq!(get("commonprogramfiles"), p("C:\\CPF"));
        assert_eq!(get("commonprogramfilesx86"), p("C:\\CPF86"));
        assert_eq!(get("commonapplicationdata"), p("C:\\PD"));
        assert_eq!(
            get("commonstartmenu"),
            Some(
                PathBuf::from("C:\\PD")
                    .join("Microsoft")
                    .join("Windows")
                    .join("Start Menu")
            )
        );
        assert_eq!(
            get("commonstartup"),
            Some(
                PathBuf::from("C:\\PD")
                    .join("Microsoft")
                    .join("Windows")
                    .join("Start Menu")
                    .join("Programs")
                    .join("StartUp")
            )
        );
        assert_eq!(
            get("commontemplates"),
            Some(
                PathBuf::from("C:\\PD")
                    .join("Microsoft")
                    .join("Windows")
                    .join("Templates")
            )
        );
        assert_eq!(
            get("commonmusic"),
            Some(PathBuf::from("C:\\Pub").join("Music"))
        );
        assert_eq!(
            get("commondocuments"),
            Some(PathBuf::from("C:\\Pub").join("Documents"))
        );
        // No standard variable names these.
        for name in [
            "favorites",
            "recent",
            "sendto",
            "fonts",
            "templates",
            "cdburning",
        ] {
            assert_eq!(get(name), None, "{name}");
        }
    }

    #[test]
    fn windows_empty_or_missing_variables_leave_the_folder_unresolved() {
        let empty = win(&[
            ("ProgramFiles", ""),
            ("SystemRoot", ""),
            ("ProgramData", ""),
        ]);
        for name in [
            "programfiles",
            "windows",
            "system",
            "commonapplicationdata",
            "commonprograms",
            "programfilesx86",
        ] {
            assert_eq!(windows_special_folder(name, &empty), None, "{name}");
        }
        // An empty SystemRoot falls back to WINDIR; a set SystemRoot wins over it.
        let fallback = win(&[("SystemRoot", ""), ("WINDIR", "D:\\Win")]);
        assert_eq!(
            windows_special_folder("windows", &fallback),
            Some(PathBuf::from("D:\\Win"))
        );
        let both = win(&[("SystemRoot", "C:\\A"), ("WINDIR", "D:\\Win")]);
        assert_eq!(
            windows_special_folder("windows", &both),
            Some(PathBuf::from("C:\\A"))
        );
    }

    fn fake_linux_dirs() -> LinuxDirs {
        LinuxDirs {
            home: Some(PathBuf::from("/h")),
            data: Some(PathBuf::from("/h/.d")),
            config: Some(PathBuf::from("/h/.c")),
            cache: Some(PathBuf::from("/h/.k")),
            templates: Some(PathBuf::from("/x/T")),
        }
    }

    #[test]
    fn linux_folders_map_to_xdg_equivalents() {
        let dirs = fake_linux_dirs();
        let get = |name: &str| linux_special_folder(name, &dirs);
        let p = |text: &str| Some(PathBuf::from(text));
        assert_eq!(get("internetcache"), p("/h/.k"));
        assert_eq!(get("fonts"), p("/h/.d/fonts"));
        assert_eq!(get("templates"), p("/x/T"));
        assert_eq!(get("programs"), p("/h/.d/applications"));
        assert_eq!(get("startmenu"), p("/h/.d/applications"));
        assert_eq!(get("startup"), p("/h/.c/autostart"));
        assert_eq!(get("commonstartmenu"), p("/usr/share/applications"));
        assert_eq!(get("commonprograms"), p("/usr/share/applications"));
        assert_eq!(get("commonstartup"), p("/etc/xdg/autostart"));
        assert_eq!(get("commonapplicationdata"), p("/usr/share"));
        assert_eq!(get("programfiles"), p("/opt"));
        for name in ["windows", "system", "favorites", "commonmusic", "cdburning"] {
            assert_eq!(get(name), None, "{name}");
        }
        // Templates falls back to ~/Templates, and to nothing without a home.
        let no_xdg = LinuxDirs {
            templates: None,
            ..fake_linux_dirs()
        };
        assert_eq!(
            linux_special_folder("templates", &no_xdg),
            p("/h/Templates")
        );
        let nothing = LinuxDirs {
            home: None,
            data: None,
            config: None,
            cache: None,
            templates: None,
        };
        assert_eq!(linux_special_folder("templates", &nothing), None);
        assert_eq!(linux_special_folder("fonts", &nothing), None);
    }

    #[test]
    fn macos_folders_map_to_library_equivalents() {
        let home = Some(PathBuf::from("/Users/m"));
        let cache = Some(PathBuf::from("/Users/m/Library/Caches"));
        let get = |name: &str| macos_special_folder(name, home.clone(), cache.clone());
        let p = |text: &str| Some(PathBuf::from(text));
        assert_eq!(get("internetcache"), cache);
        assert_eq!(get("fonts"), p("/Users/m/Library/Fonts"));
        assert_eq!(get("programs"), p("/Applications"));
        assert_eq!(get("commonstartmenu"), p("/Applications"));
        assert_eq!(get("programfiles"), p("/opt"));
        assert_eq!(
            get("commonapplicationdata"),
            p("/Library/Application Support")
        );
        for name in ["templates", "startup", "commonstartup", "windows"] {
            assert_eq!(get(name), None, "{name}");
        }
    }

    /// Smoke test for the real resolver: `%token%` must equal `expected`, a `dirs` value read by the test.
    /// When the host has no such directory (no HOME, no user dirs) the test says so and returns, rather
    /// than comparing `None` to `None`.
    fn assert_real_expansion(token: &str, expected: Option<PathBuf>) {
        let Some(expected) = expected else {
            eprintln!("skipped: this host has no directory for {token}");
            return;
        };
        assert_eq!(
            expand_folder_variables(token),
            expected.to_string_lossy().as_ref(),
            "{token}"
        );
    }

    #[test]
    fn the_real_resolvers_expand_the_dirs_folders_here() {
        assert_real_expansion("%MyDocuments%", dirs::document_dir());
        assert_real_expansion("%personal%", dirs::document_dir());
        assert_real_expansion("%Desktop%", dirs::desktop_dir());
        assert_real_expansion("%MyPictures%", dirs::picture_dir());
        assert_real_expansion("%UserProfile%", dirs::home_dir());
        assert_real_expansion("%ApplicationData%", dirs::config_dir());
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
        // A folder variable in the text expands before the path is made absolute.
        match dirs::home_dir().filter(|home| home.is_absolute()) {
            Some(home) => assert_eq!(
                personal_folder_preview_in(&exe, &documents, "%UserProfile%/ShareX", false),
                home.join("ShareX")
            ),
            None => eprintln!("skipped: this host has no absolute home directory"),
        }
        // Characters the system doesn't allow in a file name are removed, like `FileHelpers.SanitizePath`.
        let windows = std::path::MAIN_SEPARATOR == '\\';
        assert_eq!(
            personal_folder_preview_in(&exe, &documents, "Da*ta?", false),
            exe.join(if windows { "Data" } else { "Da*ta?" })
        );
        assert_eq!(
            sanitize_personal_path(" Team:Share\0X "),
            if windows { "TeamShareX" } else { "Team:ShareX" }
        );
        assert_eq!(
            sanitize_personal_path("C:\\Sha|reX"),
            if windows { "C:\\ShareX" } else { "C:\\Sha|reX" }
        );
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
