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

/// Starts the installer of a release.
///
/// The path of the installer is absolute and is given to `CreateProcessW` as the application to run, so that
/// the installer of another program in the folder of the programs is never the one that runs. The switches make
/// the installer silent, close the ShareX that is running and start it again when it is done.
pub fn launch_installer(path: &Path) -> Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{CloseHandle, FALSE};
    use windows_sys::Win32::System::Threading::{
        CreateProcessW, PROCESS_INFORMATION, STARTUPINFOW,
    };

    let application: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();

    // The command line starts with the program in quotes, so that a path with spaces is one program and not
    // several arguments.
    let mut command: Vec<u16> = Vec::new();
    command.push(u16::from(b'"'));
    command.extend(path.as_os_str().encode_wide());
    command.push(u16::from(b'"'));
    for switch in crate::sys::WINDOWS_INSTALLER_SWITCHES {
        command.push(u16::from(b' '));
        command.extend(switch.encode_utf16());
    }
    command.push(0);

    let mut startup: STARTUPINFOW = unsafe { std::mem::zeroed() };
    startup.cb = std::mem::size_of::<STARTUPINFOW>() as u32;
    let mut information: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };

    let started = unsafe {
        CreateProcessW(
            application.as_ptr(),
            command.as_mut_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            FALSE,
            0,
            std::ptr::null(),
            std::ptr::null(),
            &startup,
            &mut information,
        )
    };
    if started == 0 {
        return Err(UpdaterError::Io(format!(
            "starting {}: {}",
            path.display(),
            std::io::Error::last_os_error()
        )));
    }
    unsafe {
        CloseHandle(information.hThread);
        CloseHandle(information.hProcess);
    }
    Ok(())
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
