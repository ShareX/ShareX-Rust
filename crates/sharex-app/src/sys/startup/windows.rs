//! Windows: `ShareX.lnk` in the user's Startup folder, starting the ShareX executable with `-silent` from its own
//! folder (`StartupManager` and `ShortcutHelpers`, the build that is not the Microsoft Store package). Task Manager
//! turns the shortcut off without deleting it, in `StartupApproved\StartupFolder`; ShareX then shows it as disabled by
//! the user.

use super::{StartupState, StartupTarget, SILENT_ARGUMENT};
use std::path::{Path, PathBuf};
use windows::core::{Interface, HSTRING};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IPersistFile, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, STGM_READ,
};
use windows::Win32::UI::Shell::{FOLDERID_Startup, IShellLinkW, SHGetKnownFolderPath, ShellLink, KF_FLAG_DEFAULT};

/// The shortcut's file name (`GetShortcutPath(Environment.SpecialFolder.Startup, "ShareX")`), which is also its value
/// name under `StartupApproved\StartupFolder`.
pub const FILE_NAME: &str = "ShareX.lnk";

const STARTUP_APPROVED_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\StartupFolder";

/// `Environment.GetFolderPath(Environment.SpecialFolder.Startup)`.
pub fn folder() -> std::io::Result<PathBuf> {
    unsafe {
        let path = SHGetKnownFolderPath(&FOLDERID_Startup, KF_FLAG_DEFAULT, None).map_err(std::io::Error::other)?;
        let text = path.to_string();
        CoTaskMemFree(Some(path.0 as *const _));
        text.map(PathBuf::from).map_err(std::io::Error::other)
    }
}

/// COM for the calls on this thread, released when dropped. The app's main thread already has it (GPUI initializes
/// OLE); this keeps the shortcut code working on any thread, tests included.
struct Com(bool);

impl Com {
    fn init() -> Self {
        Com(unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok())
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

/// Whether a shortcut to `program` starts `target`, comparing the long forms of both: the shell resolves a shortcut to
/// the long path, while ShareX may run from a folder written in its 8.3 short form (`C:\Users\RUNNER~1\...`).
fn starts(target: &StartupTarget, program: &Path) -> bool {
    let long = StartupTarget { path: long_path(&target.path), case_insensitive: target.case_insensitive };
    target.matches(program) || long.matches(&long_path(program))
}

/// The long form of `path` (`GetLongPathNameW`), or `path` itself when it can't be found.
fn long_path(path: &Path) -> PathBuf {
    let mut buffer = vec![0u16; 1024];
    let n = unsafe { windows::Win32::Storage::FileSystem::GetLongPathNameW(&HSTRING::from(path.as_os_str()), Some(&mut buffer)) } as usize;
    if n == 0 || n > buffer.len() {
        return path.to_path_buf();
    }
    PathBuf::from(String::from_utf16_lossy(&buffer[..n]))
}

/// The path a shortcut points to (`IWshShortcut.TargetPath`).
fn shortcut_target(file: &Path) -> windows::core::Result<String> {
    let _com = Com::init();
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.cast::<IPersistFile>()?.Load(&HSTRING::from(file.as_os_str()), STGM_READ)?;
        let mut buffer = vec![0u16; 32768];
        link.GetPath(&mut buffer, std::ptr::null_mut(), 0)?;
        let len = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
        Ok(String::from_utf16_lossy(&buffer[..len]))
    }
}

/// `ShortcutHelpers.CreateShortcut`: the target, `-silent` and the target's folder as the working directory.
fn create_shortcut(file: &Path, target: &Path) -> windows::core::Result<()> {
    let _com = Com::init();
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(&HSTRING::from(target.as_os_str()))?;
        link.SetArguments(&HSTRING::from(SILENT_ARGUMENT))?;
        if let Some(folder) = target.parent() {
            link.SetWorkingDirectory(&HSTRING::from(folder.as_os_str()))?;
        }
        link.cast::<IPersistFile>()?.Save(&HSTRING::from(file.as_os_str()), true)
    }
}

/// The shortcut's `StartupApproved\StartupFolder` value, when Windows has written one.
pub fn startup_approved() -> Option<Vec<u8>> {
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_BINARY};
    let key: Vec<u16> = STARTUP_APPROVED_KEY.encode_utf16().chain([0]).collect();
    let value: Vec<u16> = FILE_NAME.encode_utf16().chain([0]).collect();
    let mut data = vec![0u8; 256];
    let mut size = data.len() as u32;
    let status = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), value.as_ptr(), RRF_RT_REG_BINARY, std::ptr::null_mut(), data.as_mut_ptr().cast(), &mut size)
    };
    (status == 0).then(|| {
        data.truncate(size as usize);
        data
    })
}

/// Task Manager writes 3 as the first byte of a startup entry it turned off, and 2 or 6 when it is on.
pub fn disabled_by_user(approved: Option<&[u8]>) -> bool {
    approved.and_then(|status| status.first()) == Some(&3)
}

/// `StartupManager.State` read from `folder`: disabled without a shortcut to `target` (a shortcut that cannot be read
/// counts as missing, as in `CheckShortcut`), disabled by the user when `approved` says Task Manager turned it off,
/// enabled otherwise.
pub fn state_in(folder: &Path, target: &StartupTarget, approved: impl FnOnce() -> Option<Vec<u8>>) -> StartupState {
    let file = folder.join(FILE_NAME);
    if !file.is_file() {
        return StartupState::Disabled;
    }
    match shortcut_target(&file) {
        Ok(path) if !path.is_empty() && starts(target, Path::new(&path)) => {
            if disabled_by_user(approved().as_deref()) {
                StartupState::DisabledByUser
            } else {
                StartupState::Enabled
            }
        }
        Ok(_) => StartupState::Disabled,
        Err(e) => {
            log::warn!("cannot read {}: {e}", file.display());
            StartupState::Disabled
        }
    }
}

/// `ShortcutHelpers.SetShortcut`: enabling deletes any shortcut and creates one to `target`, and does nothing at all
/// when `target` does not exist (`CreateShortcut` returns false); disabling deletes the shortcut whatever it points to.
pub fn set_in(folder: &Path, target: &StartupTarget, enable: bool) -> std::io::Result<()> {
    if enable && !target.path.is_file() {
        return Ok(());
    }
    let file = folder.join(FILE_NAME);
    match std::fs::remove_file(&file) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    if enable {
        create_shortcut(&file, &target.path).map_err(std::io::Error::other)?;
    }
    Ok(())
}

pub fn state(target: &StartupTarget) -> std::io::Result<StartupState> {
    Ok(state_in(&folder()?, target, startup_approved))
}

pub fn set(target: &StartupTarget, enable: bool) -> std::io::Result<()> {
    set_in(&folder()?, target, enable)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("sharex-startup-lnk-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    /// An executable that exists: `CreateShortcut` does nothing for a missing target.
    fn exe(folder: &Path) -> StartupTarget {
        let path = folder.join("ShareX.exe");
        std::fs::write(&path, b"").unwrap();
        StartupTarget { path, case_insensitive: true }
    }

    #[test]
    fn task_manager_turns_the_shortcut_off_with_3() {
        assert!(!disabled_by_user(None));
        assert!(!disabled_by_user(Some(&[])));
        assert!(!disabled_by_user(Some(&[2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0])));
        assert!(!disabled_by_user(Some(&[6])));
        assert!(disabled_by_user(Some(&[3, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8])));
    }

    #[test]
    fn the_shortcut_starts_sharex_silently_from_its_folder() {
        let folder = temp_folder("create");
        let sharex = exe(&folder);
        set_in(&folder, &sharex, true).unwrap();
        let file = folder.join(FILE_NAME);
        let _com = Com::init();
        unsafe {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
            link.cast::<IPersistFile>().unwrap().Load(&HSTRING::from(file.as_os_str()), STGM_READ).unwrap();
            let read = |get: &dyn Fn(&mut [u16])| {
                let mut buffer = vec![0u16; 1024];
                get(&mut buffer);
                String::from_utf16_lossy(&buffer[..buffer.iter().position(|&c| c == 0).unwrap()])
            };
            assert_eq!(read(&|b| link.GetArguments(b).unwrap()), "-silent");
            assert_eq!(read(&|b| link.GetWorkingDirectory(b).unwrap()), folder.display().to_string());
        }
        assert!(starts(&sharex, Path::new(&shortcut_target(&file).unwrap())));
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// The CI runners' temp folder is `C:\Users\RUNNER~1\...`; the shell gives the shortcut's target in long form.
    #[test]
    fn a_shortcut_made_from_a_short_path_is_still_found() {
        let folder = temp_folder("short name folder");
        let mut buffer = vec![0u16; 1024];
        let n = unsafe { windows::Win32::Storage::FileSystem::GetShortPathNameW(&HSTRING::from(folder.as_os_str()), Some(&mut buffer)) } as usize;
        let short = PathBuf::from(String::from_utf16_lossy(&buffer[..n.min(buffer.len())]));
        if n == 0 || short == folder {
            // No 8.3 names on this volume.
            let _ = std::fs::remove_dir_all(&folder);
            return;
        }
        let sharex = exe(&short);
        set_in(&short, &sharex, true).unwrap();
        assert_eq!(state_in(&short, &sharex, || None), StartupState::Enabled);
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn the_shortcut_state_follows_the_file_and_task_manager() {
        let folder = temp_folder("state");
        let sharex = exe(&folder);
        assert_eq!(state_in(&folder, &sharex, || None), StartupState::Disabled);
        set_in(&folder, &sharex, true).unwrap();
        assert_eq!(state_in(&folder, &sharex, || None), StartupState::Enabled);
        assert_eq!(state_in(&folder, &sharex, || Some(vec![2; 12])), StartupState::Enabled);
        assert_eq!(state_in(&folder, &sharex, || Some(vec![3; 12])), StartupState::DisabledByUser);
        let upper = StartupTarget { path: PathBuf::from(sharex.path.display().to_string().to_uppercase()), case_insensitive: true };
        assert_eq!(state_in(&folder, &upper, || None), StartupState::Enabled, "paths compare ignoring case");
        let other = StartupTarget { path: folder.join("Other.exe"), case_insensitive: true };
        assert_eq!(state_in(&folder, &other, || None), StartupState::Disabled, "a shortcut to another executable");
        set_in(&folder, &other, false).unwrap();
        assert!(!folder.join(FILE_NAME).exists(), "disabling deletes it whatever it points to");
        set_in(&folder, &sharex, false).unwrap();
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_missing_executable_gets_no_shortcut() {
        let folder = temp_folder("missing");
        let missing = StartupTarget { path: folder.join("Missing.exe"), case_insensitive: true };
        set_in(&folder, &missing, true).unwrap();
        assert!(!folder.join(FILE_NAME).exists());
        let _ = std::fs::remove_dir_all(&folder);
    }
}
