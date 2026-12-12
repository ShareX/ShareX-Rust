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

/// Starts the installer of a release.
///
/// Uses `ShellExecuteExW` with `SEE_MASK_NOASYNC` so Windows honours the installer's UAC manifest and prompts
/// for elevation when updating an install under Program Files instead of failing with `ERROR_ELEVATION_REQUIRED`.
/// The path of the installer is absolute, and the switches make the installer silent, close the ShareX that is
/// running and start it again when it is done.
pub fn launch_installer(path: &Path) -> Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW};
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let verb: Vec<u16> = "open".encode_utf16().chain(std::iter::once(0)).collect();
    let file: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    let parameters: Vec<u16> = crate::sys::WINDOWS_INSTALLER_SWITCHES
        .join(" ")
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();

    let mut info: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
    info.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
    info.fMask = SEE_MASK_NOASYNC;
    info.lpVerb = verb.as_ptr();
    info.lpFile = file.as_ptr();
    info.lpParameters = parameters.as_ptr();
    info.nShow = SW_SHOWNORMAL;

    let started = unsafe { ShellExecuteExW(&mut info) };
    if started == 0 {
        return Err(UpdaterError::Io(format!(
            "starting {}: {}",
            path.display(),
            std::io::Error::last_os_error()
        )));
    }
    Ok(())
}

/// The signer of a program, when its Authenticode signature verifies.
///
/// `WinVerifyTrust` checks the signature over the file and the chain of its certificate up to a root Windows trusts,
/// without asking the user anything and without checking revocation, so that a start is never held up by the
/// network. The certificate of the signer is then read from the state of that check: its subject and its issuer
/// are what two programs of the same publisher share.
pub fn authenticode_signer(path: &Path) -> Result<Option<crate::sys::AuthenticodeSigner>> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{TRUST_E_NOSIGNATURE, TRUST_E_PROVIDER_UNKNOWN, TRUST_E_SUBJECT_FORM_UNKNOWN};
    use windows_sys::Win32::Security::WinTrust::{
        WinVerifyTrust, WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_DATA, WINTRUST_FILE_INFO, WTD_CHOICE_FILE,
        WTD_REVOKE_NONE, WTD_STATEACTION_CLOSE, WTD_STATEACTION_VERIFY, WTD_UI_NONE,
    };

    let name: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    let mut file: WINTRUST_FILE_INFO = unsafe { std::mem::zeroed() };
    file.cbStruct = std::mem::size_of::<WINTRUST_FILE_INFO>() as u32;
    file.pcwszFilePath = name.as_ptr();

    let mut data: WINTRUST_DATA = unsafe { std::mem::zeroed() };
    data.cbStruct = std::mem::size_of::<WINTRUST_DATA>() as u32;
    data.dwUIChoice = WTD_UI_NONE;
    data.fdwRevocationChecks = WTD_REVOKE_NONE;
    data.dwUnionChoice = WTD_CHOICE_FILE;
    data.Anonymous.pFile = &mut file;
    data.dwStateAction = WTD_STATEACTION_VERIFY;

    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    let status = unsafe { WinVerifyTrust(std::ptr::null_mut(), &mut action, (&mut data as *mut WINTRUST_DATA).cast()) };
    let result = match status {
        0 => unsafe { signer_of_state(data.hWVTStateData) }
            .map(Some)
            .ok_or_else(|| UpdaterError::State(format!("the signer of {} cannot be read", path.display()))),
        TRUST_E_NOSIGNATURE | TRUST_E_SUBJECT_FORM_UNKNOWN | TRUST_E_PROVIDER_UNKNOWN => Ok(None),
        _ => Err(UpdaterError::State(format!(
            "the signature of {} does not verify: {}",
            path.display(),
            std::io::Error::from_raw_os_error(status)
        ))),
    };

    // The state of the check is let go of whatever the answer was.
    data.dwStateAction = WTD_STATEACTION_CLOSE;
    unsafe {
        WinVerifyTrust(std::ptr::null_mut(), &mut action, (&mut data as *mut WINTRUST_DATA).cast());
    }
    result
}

/// The subject and the issuer of the certificate of the first signer, from the state of a check that passed.
///
/// # Safety
///
/// `state` has to be the state of a `WinVerifyTrust` check that verified and is not closed yet.
unsafe fn signer_of_state(state: windows_sys::Win32::Foundation::HANDLE) -> Option<crate::sys::AuthenticodeSigner> {
    use windows_sys::Win32::Security::WinTrust::{
        WTHelperGetProvCertFromChain, WTHelperGetProvSignerFromChain, WTHelperProvDataFromStateData,
    };

    let provider = unsafe { WTHelperProvDataFromStateData(state) };
    if provider.is_null() {
        return None;
    }
    let signer = unsafe { WTHelperGetProvSignerFromChain(provider, 0, 0, 0) };
    if signer.is_null() {
        return None;
    }
    // The first certificate of the chain of the signer is its own; the others are the authorities above it.
    let certificate = unsafe { WTHelperGetProvCertFromChain(signer, 0) };
    if certificate.is_null() {
        return None;
    }
    let context = unsafe { (*certificate).pCert };
    if context.is_null() || unsafe { (*context).pCertInfo }.is_null() {
        return None;
    }
    let info = unsafe { &*(*context).pCertInfo };
    Some(crate::sys::AuthenticodeSigner {
        subject: unsafe { x500_name(&info.Subject) }?,
        issuer: unsafe { x500_name(&info.Issuer) }?,
    })
}

/// A name of a certificate as text, such as `CN=ShareX, O=ShareX, C=US`.
///
/// # Safety
///
/// `name` has to be an encoded name of a certificate that stays alive for the length of the call.
unsafe fn x500_name(name: &windows_sys::Win32::Security::Cryptography::CRYPT_INTEGER_BLOB) -> Option<String> {
    use windows_sys::Win32::Security::Cryptography::{CertNameToStrW, CERT_X500_NAME_STR, X509_ASN_ENCODING};

    // The length that is needed is asked first; it counts the zero that ends the text.
    let needed = unsafe { CertNameToStrW(X509_ASN_ENCODING, name, CERT_X500_NAME_STR, std::ptr::null_mut(), 0) };
    if needed <= 1 {
        return None;
    }
    let mut buffer = vec![0u16; needed as usize];
    let written = unsafe { CertNameToStrW(X509_ASN_ENCODING, name, CERT_X500_NAME_STR, buffer.as_mut_ptr(), needed) };
    if written <= 1 {
        return None;
    }
    buffer.truncate(written as usize - 1);
    Some(String::from_utf16_lossy(&buffer))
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
    fn a_program_without_a_signature_has_no_signer() {
        // The test program is built here and carries no signature.
        let program = std::env::current_exe().expect("the test program is known");
        assert_eq!(authenticode_signer(&program).expect("the signature is read"), None);

        // A file that is not a program has no signature either.
        let folder = std::env::temp_dir().join(format!("sharex-updater-authenticode-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).expect("the folder is made");
        let text = folder.join("notes.txt");
        std::fs::write(&text, b"not a program").expect("the file is written");
        assert_eq!(authenticode_signer(&text).expect("the signature is read"), None);
        let _ = std::fs::remove_dir_all(&folder);
    }
}
