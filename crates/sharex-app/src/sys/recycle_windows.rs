//! Windows: a file goes to the Recycle Bin through `SHFileOperationW` with `FO_DELETE` and `FOF_ALLOWUNDO`, the call
//! behind `FileSystem.DeleteFile(path, UIOption.OnlyErrorDialogs, RecycleOption.SendToRecycleBin)`: no confirmation
//! and no progress, only the shell's error dialogs. With those flags alone the shell deletes a file it cannot recycle
//! (on a network share, or too large for the bin) for good without asking; `FOF_WANTNUKEWARNING` makes it ask first.

use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use windows_sys::Win32::UI::Shell::{SHFileOperationW, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_SILENT, FOF_WANTNUKEWARNING, FO_DELETE, SHFILEOPSTRUCTW};

/// Moves `path` to the Recycle Bin.
pub fn send_to_recycle_bin(path: &Path) -> std::io::Result<()> {
    // The shell deletes a relative path for good instead of recycling it.
    let path = std::path::absolute(path)?;
    // A list of paths, each ended by a null, and the list by another one.
    let mut from: Vec<u16> = path.as_os_str().encode_wide().collect();
    from.extend([0, 0]);
    let mut op = SHFILEOPSTRUCTW { wFunc: FO_DELETE, pFrom: from.as_ptr(), fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_WANTNUKEWARNING) as u16, ..Default::default() };
    // SAFETY: `op` is fully initialised and `from` outlives the call.
    let result = unsafe { SHFileOperationW(&mut op) };
    if result == 0 && op.fAnyOperationsAborted == 0 {
        Ok(())
    } else {
        Err(std::io::Error::other(format!("SHFileOperationW returned {result:#x}")))
    }
}
