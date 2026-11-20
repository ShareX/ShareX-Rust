//! Windows CSPRNG (`BCryptGenRandom`) and Windows Credential Manager (`advapi32`).

use super::OsSecretError;
use std::ffi::c_void;
use std::path::Path;
use std::ptr;

const BCRYPT_USE_SYSTEM_PREFERRED_RNG: u32 = 0x0000_0002;
const CRED_TYPE_GENERIC: u32 = 1;
const CRED_PERSIST_LOCAL_MACHINE: u32 = 2;
const ERROR_NOT_FOUND: u32 = 1168;

#[repr(C)]
struct FileTime {
    low_date_time: u32,
    high_date_time: u32,
}

#[repr(C)]
struct CredentialW {
    flags: u32,
    cred_type: u32,
    target_name: *mut u16,
    comment: *mut u16,
    last_written: FileTime,
    credential_blob_size: u32,
    credential_blob: *mut u8,
    persist: u32,
    attribute_count: u32,
    attributes: *mut c_void,
    target_alias: *mut u16,
    user_name: *mut u16,
}

#[link(name = "bcrypt")]
unsafe extern "system" {
    fn BCryptGenRandom(algorithm: *mut c_void, buffer: *mut u8, buffer_len: u32, flags: u32) -> i32;
}

#[link(name = "advapi32")]
unsafe extern "system" {
    fn CredReadW(target_name: *const u16, cred_type: u32, flags: u32, credential: *mut *mut CredentialW) -> i32;
    fn CredWriteW(credential: *const CredentialW, flags: u32) -> i32;
    fn CredDeleteW(target_name: *const u16, cred_type: u32, flags: u32) -> i32;
    fn CredFree(buffer: *mut c_void);
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetLastError() -> u32;
}

pub fn os_random(buf: &mut [u8]) -> std::io::Result<()> {
    if buf.is_empty() {
        return Ok(());
    }
    let len = u32::try_from(buf.len()).map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidInput, "buffer too large"))?;
    let status = unsafe { BCryptGenRandom(ptr::null_mut(), buf.as_mut_ptr(), len, BCRYPT_USE_SYSTEM_PREFERRED_RNG) };
    if status == 0 {
        Ok(())
    } else {
        Err(std::io::Error::other(format!("BCryptGenRandom failed with NTSTATUS 0x{status:08x}")))
    }
}

pub fn set_owner_only_permissions(_path: &Path) -> std::io::Result<()> {
    Ok(())
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn target(service: &str, account: &str) -> Vec<u16> {
    wide(&format!("{service}:{account}"))
}

pub fn secret_get(service: &str, account: &str) -> Result<Option<String>, OsSecretError> {
    let target_w = target(service, account);
    let mut cred_ptr: *mut CredentialW = ptr::null_mut();
    let ok = unsafe { CredReadW(target_w.as_ptr(), CRED_TYPE_GENERIC, 0, &mut cred_ptr) };
    if ok == 0 {
        let err = unsafe { GetLastError() };
        if err == ERROR_NOT_FOUND {
            return Ok(None);
        }
        return Err(OsSecretError::Backend(format!("CredReadW failed (Win32 error {err})")));
    }
    let result = unsafe {
        let cred = &*cred_ptr;
        let bytes = if cred.credential_blob.is_null() || cred.credential_blob_size == 0 {
            &[]
        } else {
            std::slice::from_raw_parts(cred.credential_blob, cred.credential_blob_size as usize)
        };
        let decoded = String::from_utf8(bytes.to_vec())
            .map_err(|e| OsSecretError::Backend(format!("stored credential is not valid UTF-8: {e}")));
        CredFree(cred_ptr.cast());
        decoded
    };
    result.map(Some)
}

pub fn secret_set(service: &str, account: &str, secret: &str) -> Result<(), OsSecretError> {
    let mut target_w = target(service, account);
    let mut user_w = wide(account);
    let mut blob = secret.as_bytes().to_vec();
    let blob_len = u32::try_from(blob.len()).map_err(|_| OsSecretError::Backend("secret too large for Credential Manager".into()))?;

    let cred = CredentialW {
        flags: 0,
        cred_type: CRED_TYPE_GENERIC,
        target_name: target_w.as_mut_ptr(),
        comment: ptr::null_mut(),
        last_written: FileTime { low_date_time: 0, high_date_time: 0 },
        credential_blob_size: blob_len,
        credential_blob: if blob.is_empty() { ptr::null_mut() } else { blob.as_mut_ptr() },
        persist: CRED_PERSIST_LOCAL_MACHINE,
        attribute_count: 0,
        attributes: ptr::null_mut(),
        target_alias: ptr::null_mut(),
        user_name: user_w.as_mut_ptr(),
    };

    let ok = unsafe { CredWriteW(&cred, 0) };
    if ok == 0 {
        let err = unsafe { GetLastError() };
        Err(OsSecretError::Backend(format!("CredWriteW failed (Win32 error {err})")))
    } else {
        Ok(())
    }
}

pub fn secret_delete(service: &str, account: &str) -> Result<(), OsSecretError> {
    let target_w = target(service, account);
    let ok = unsafe { CredDeleteW(target_w.as_ptr(), CRED_TYPE_GENERIC, 0) };
    if ok == 0 {
        let err = unsafe { GetLastError() };
        if err == ERROR_NOT_FOUND {
            return Ok(());
        }
        return Err(OsSecretError::Backend(format!("CredDeleteW failed (Win32 error {err})")));
    }
    Ok(())
}
