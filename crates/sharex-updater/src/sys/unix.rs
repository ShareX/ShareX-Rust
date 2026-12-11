//! What the updater needs from a Unix system: the modes, the atomic rename, the folders of the user.
//!
//! A Unix file has the mode the user set, so the rules of the slot root can be checked with it: the root belongs to
//! the user, nobody else may write into it, and a link is never followed.

use crate::error::{Result, UpdaterError};
use std::fs::{File, OpenOptions};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

/// Creates a file only the user may read, and fails when it is already there.
pub fn open_private(path: &Path) -> Result<File> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(crate::sys::PRIVATE_FILE)
        .open(path)
        .map_err(|error| UpdaterError::Io(format!("creating {}: {error}", path.display())))
}

/// Sets the mode of a file or a folder.
pub fn set_mode(path: &Path, mode: u32) -> Result<()> {
    let permissions = std::fs::Permissions::from_mode(mode);
    std::fs::set_permissions(path, permissions)
        .map_err(|error| UpdaterError::Io(format!("setting the mode of {}: {error}", path.display())))
}

/// Flushes a folder, so that a rename inside it survives a crash.
///
/// macOS does not support flushing a folder: `fsync` on a folder is `EINVAL` there, and on some file systems it
/// is `ENOTSUP`. The rename inside the folder is atomic without it, so the answer of the system is not a failure.
pub fn sync_dir(path: &Path) -> Result<()> {
    let folder = File::open(path)
        .map_err(|error| UpdaterError::Io(format!("opening {}: {error}", path.display())))?;
    match folder.sync_all() {
        Ok(()) => Ok(()),
        Err(error) if is_not_supported(&error) => Ok(()),
        Err(error) => Err(UpdaterError::Io(format!("flushing {}: {error}", path.display()))),
    }
}

/// Whether the system says it does not support what was asked of it.
fn is_not_supported(error: &std::io::Error) -> bool {
    matches!(error.raw_os_error(), Some(libc::EINVAL) | Some(libc::ENOTSUP))
}

/// The folder of the user.
pub fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from).filter(|path| !path.as_os_str().is_empty())
}

/// The folder where the system keeps the data of the user.
pub fn xdg_data_home() -> Option<PathBuf> {
    match std::env::var_os("XDG_DATA_HOME") {
        Some(value) if !value.is_empty() => Some(PathBuf::from(value)),
        _ => home_dir().map(|home| home.join(".local").join("share")),
    }
}

/// Windows keeps this; a Unix system has no such folder.
pub fn local_app_data() -> Option<PathBuf> {
    None
}

/// Windows keeps this; a Unix system has no such folder.
pub fn program_files() -> Option<PathBuf> {
    None
}

/// The AppImage that is running, when the program is one.
pub fn appimage_path() -> Option<PathBuf> {
    std::env::var_os("APPIMAGE").map(PathBuf::from).filter(|path| !path.as_os_str().is_empty())
}

/// Whether the program runs inside a Flatpak.
pub fn is_flatpak() -> bool {
    Path::new("/.flatpak-info").exists()
}

/// Whether the program runs inside a Snap.
pub fn is_snap() -> bool {
    std::env::var_os("SNAP").is_some_and(|value| !value.is_empty())
}

/// The Apple team the bundle is signed with.
///
/// A build that was signed with Developer ID has the team in the environment of the build; a build that was not
/// signed at all has none, and may not swap its bundle.
pub fn macos_team_id() -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        option_env!("MACOS_TEAM_ID").map(|team| team.to_string())
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}

/// Whether the file or folder is a link.
///
/// A Unix system has links and nothing else, so the standard library is enough to know.
pub fn is_reparse_point(metadata: &std::fs::Metadata) -> bool {
    metadata.file_type().is_symlink()
}

/// Whether the folder can be written by the user.
pub fn is_writable_dir(path: &Path) -> Result<bool> {
    let metadata = std::fs::metadata(path)
        .map_err(|error| UpdaterError::Io(format!("reading {}: {error}", path.display())))?;
    Ok(metadata.is_dir() && metadata.permissions().mode() & 0o200 != 0)
}

/// Whether the folder may be written by anybody else as well.
pub fn is_world_writable(path: &Path) -> Result<bool> {
    let metadata = std::fs::metadata(path)
        .map_err(|error| UpdaterError::Io(format!("reading {}: {error}", path.display())))?;
    Ok(metadata.permissions().mode() & 0o022 != 0)
}

/// Whether the file or folder belongs to the user that runs the updater.
pub fn is_owned_by_user(path: &Path) -> Result<bool> {
    let metadata = std::fs::metadata(path)
        .map_err(|error| UpdaterError::Io(format!("reading {}: {error}", path.display())))?;
    // The owner of the slot root has to be the user that runs the updater, or somebody else may write into it.
    Ok(metadata.uid() == unsafe { libc::geteuid() })
}

/// Whether the folder is on a mount that is read only.
///
/// A folder that cannot be written is not a folder to swap a program in, whatever its mode says.
pub fn is_read_only_mount(path: &Path) -> bool {
    #[cfg(target_os = "linux")]
    {
        let Ok(mounts) = std::fs::read_to_string("/proc/self/mountinfo") else {
            return false;
        };
        let wanted = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        for line in mounts.lines() {
            let Some(mount_point) = mount_point_of(line) else { continue };
            if Path::new(&mount_point) != wanted {
                continue;
            }
            let options = line.split_whitespace().nth(5).unwrap_or_default();
            if options.split(',').any(|option| option == "ro") {
                return true;
            }
        }
        false
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = path;
        false
    }
}

/// The place a mount is mounted on, with the spaces of the name put back.
#[cfg(target_os = "linux")]
fn mount_point_of(line: &str) -> Option<String> {
    let mut fields = line.split_whitespace();
    for _ in 0..4 {
        fields.next()?;
    }
    let mount_point = fields.next()?;
    Some(mount_point.replace("\\040", " "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_folders_of_the_user_are_read() {
        assert!(home_dir().is_some());
        assert!(xdg_data_home().is_some());
        assert!(local_app_data().is_none());
        assert!(program_files().is_none());
    }

    #[test]
    fn the_mode_of_a_file_is_read_back() {
        let folder = std::env::temp_dir().join(format!("sharex-updater-sys-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).expect("the folder is made");
        let file = folder.join("file");
        std::fs::write(&file, b"x").expect("the file is written");
        set_mode(&file, 0o600).expect("the mode is set");
        let metadata = std::fs::metadata(&file).expect("the file is read");
        assert_eq!(metadata.permissions().mode() & 0o777, 0o600);
        assert!(is_owned_by_user(&file).expect("the owner is read"));
        assert!(!is_world_writable(&folder).expect("the mode is read"));
        let _ = std::fs::remove_dir_all(&folder);
    }
}
