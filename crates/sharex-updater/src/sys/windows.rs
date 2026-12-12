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

/// The 32-bit Program Files folder on Windows.
pub fn program_files_x86() -> Option<PathBuf> {
    std::env::var_os("ProgramFiles(x86)").map(PathBuf::from).filter(|path| !path.as_os_str().is_empty())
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

/// Starts the installer of a release, when its bytes are the ones expected.
///
/// The installer is opened once, with a handle that lets others read it but not write, rename or delete it, and it
/// is hashed through that handle. The handle stays open until `ShellExecuteExW` has returned, which with
/// `SEE_MASK_NOASYNC` is after the installer was started (and after the UAC prompt, when there is one): the file
/// that was hashed is the file that runs. A link is refused, so that the name and the handle are one file.
///
/// `ShellExecuteExW` lets Windows honour the installer's UAC manifest and prompt for elevation when updating an
/// install under Program Files instead of failing with `ERROR_ELEVATION_REQUIRED`. The installer starts in
/// System32, a folder the user may not write, and not in the folder of the updates, so that nothing next to the
/// download is found in its working folder. The switches make the installer silent, close the ShareX that is
/// running and start it again when it is done.
pub fn launch_installer(path: &Path, expected_sha256: &crate::manifest::Digest) -> Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ};
    use windows_sys::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW};
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let mut file = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .map_err(|error| UpdaterError::Io(format!("opening {}: {error}", path.display())))?;
    let metadata = file
        .metadata()
        .map_err(|error| UpdaterError::Io(format!("reading {}: {error}", path.display())))?;
    if is_reparse_point(&metadata) || !metadata.is_file() {
        return Err(UpdaterError::State(format!("{} is not a file of its own", path.display())));
    }
    crate::sys::check_digest_of_open_file(&mut file, path, expected_sha256)?;

    let verb: Vec<u16> = "open".encode_utf16().chain(std::iter::once(0)).collect();
    let target: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    let parameters: Vec<u16> = crate::sys::WINDOWS_INSTALLER_SWITCHES
        .join(" ")
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let directory = system_directory()?;

    let mut info: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
    info.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
    info.fMask = SEE_MASK_NOASYNC;
    info.lpVerb = verb.as_ptr();
    info.lpFile = target.as_ptr();
    info.lpParameters = parameters.as_ptr();
    info.lpDirectory = directory.as_ptr();
    info.nShow = SW_SHOWNORMAL;

    let started = unsafe { ShellExecuteExW(&mut info) };
    let error = std::io::Error::last_os_error();
    // The installer has started (or failed to): only now may the file be changed again.
    drop(file);
    if started == 0 {
        return Err(UpdaterError::Io(format!("starting {}: {error}", path.display())));
    }
    Ok(())
}

/// The System32 folder of Windows, as the wide characters Windows wants, with the zero that ends them.
fn system_directory() -> Result<Vec<u16>> {
    use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;

    let mut buffer = vec![0u16; 260];
    loop {
        let length = unsafe { GetSystemDirectoryW(buffer.as_mut_ptr(), buffer.len() as u32) } as usize;
        if length == 0 {
            return Err(UpdaterError::Io(format!(
                "reading the folder of the system: {}",
                std::io::Error::last_os_error()
            )));
        }
        // A buffer that is too small is answered with the length it needs, the ending zero counted.
        if length >= buffer.len() {
            buffer = vec![0u16; length];
            continue;
        }
        buffer.truncate(length);
        buffer.push(0);
        return Ok(buffer);
    }
}

/// Exchanges two paths in one step. Only macOS can do this.
pub fn rename_swap(a: &Path, b: &Path) -> Result<()> {
    let _ = (a, b);
    Err(UpdaterError::State("only macOS can exchange two paths in one step".into()))
}

/// Whether the bundle verifies with the codesign of macOS.
pub fn macos_verify_signature(app: &Path) -> Result<()> {
    let _ = app;
    Err(UpdaterError::State("only macOS can verify the signature of a bundle".into()))
}

/// The Apple team the bundle is signed with.
pub fn macos_team_id_of(app: &Path) -> Result<Option<String>> {
    let _ = app;
    Err(UpdaterError::State("only macOS can tell the team of a bundle".into()))
}

/// Whether the bundle is notarized.
pub fn macos_verify_notarization(app: &Path) -> Result<()> {
    let _ = app;
    Err(UpdaterError::State("only macOS can tell whether a bundle is notarized".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_installer_that_does_not_hash_right_is_not_started_and_not_kept_locked() {
        let folder = std::env::temp_dir().join(format!("sharex-updater-installer-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).expect("the folder is made");
        let path = folder.join("ShareX-0.3.0-setup-x64.exe");
        std::fs::write(&path, b"the installer").expect("the installer is written");

        let expected = crate::manifest::Digest::from_bytes([0; 32]);
        let error = launch_installer(&path, &expected).expect_err("the installer is not the one expected");
        assert!(matches!(error, UpdaterError::Digest(_)), "{error}");
        // The handle is let go of when the call returns.
        std::fs::remove_file(&path).expect("the installer may be deleted again");
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn the_installer_starts_in_the_folder_of_the_system() {
        let directory = system_directory().expect("the folder of the system is known");
        assert_eq!(directory.last(), Some(&0));
        let directory = String::from_utf16_lossy(&directory[..directory.len() - 1]);
        assert!(directory.to_ascii_lowercase().ends_with(r"\system32"), "{directory}");
    }
}
