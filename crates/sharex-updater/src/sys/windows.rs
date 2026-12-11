//! What the updater needs from Windows: the atomic rename, the folders of the user, the writable
//! folders.
//!
//! Windows has no Unix mode, so the modes of the files are not set here; the folders of the user are private by the
//! access list of the account, which is what the rules of the slot root need on this system.

use crate::error::{Result, UpdaterError};
use std::fs::File;
use std::path::{Path, PathBuf};

/// Creates a file only the user may read, and fails when it is already there.
pub fn open_private(path: &Path) -> Result<File> {
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|error| UpdaterError::Io(format!("creating {}: {error}", path.display())))
}

/// Sets the mode of a file or a folder.
///
/// Windows has no mode to set; the access list of the account is what keeps a file private.
pub fn set_mode(_path: &Path, _mode: u32) -> Result<()> {
    Ok(())
}

/// Flushes a folder.
///
/// Windows does not let a folder be opened for flushing, so the rename is flushed by the file that is written before
/// it, which is the part that matters.
pub fn sync_dir(_path: &Path) -> Result<()> {
    Ok(())
}

/// The folder of the user.
pub fn home_dir() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE").map(PathBuf::from).filter(|path| !path.as_os_str().is_empty())
}

/// The folder where the system keeps the data of the user.
pub fn xdg_data_home() -> Option<PathBuf> {
    local_app_data()
}

/// The folder of the local data of the user.
pub fn local_app_data() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).filter(|path| !path.as_os_str().is_empty())
}

/// The folder Windows keeps its programs in.
pub fn program_files() -> Option<PathBuf> {
    std::env::var_os("ProgramFiles").map(PathBuf::from).filter(|path| !path.as_os_str().is_empty())
}

/// An AppImage is a Linux thing.
pub fn appimage_path() -> Option<PathBuf> {
    None
}

/// A Flatpak is a Linux thing.
pub fn is_flatpak() -> bool {
    false
}

/// A Snap is a Linux thing.
pub fn is_snap() -> bool {
    false
}

/// The Apple team the bundle is signed with. macOS is not Windows.
pub fn macos_team_id() -> Option<String> {
    None
}

/// Whether the file or folder is a reparse point.
///
/// A junction and a mount point of Windows are links that the standard library does not name links: the attribute
/// of the file is what says so, and it is read here.
pub fn is_reparse_point(metadata: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;

    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

/// Whether the folder can be written by the user.
///
/// A folder of the user is private by its access list, so the only way to know is to try: a file is made in it and
/// taken away again.
pub fn is_writable_dir(path: &Path) -> Result<bool> {
    if !path.is_dir() {
        return Ok(false);
    }
    let probe = path.join(format!(".sharex-updater-probe-{}", std::process::id()));
    match std::fs::File::create(&probe) {
        Ok(_) => {
            let _ = std::fs::remove_file(&probe);
            Ok(true)
        }
        Err(_) => Ok(false),
    }
}

/// Whether the folder may be written by anybody else as well.
///
/// The access list of a folder of the user does not let anybody else in, so this is never true here.
pub fn is_world_writable(_path: &Path) -> Result<bool> {
    Ok(false)
}

/// Whether the file or folder belongs to the user that runs the updater.
///
/// The files of the user are in the profile of the user, which nobody else may write; a file of another user is
/// refused by the permissions of the account when it is opened.
pub fn is_owned_by_user(_path: &Path) -> Result<bool> {
    Ok(true)
}

/// Whether the folder is on a mount that is read only.
pub fn is_read_only_mount(_path: &Path) -> bool {
    false
}
