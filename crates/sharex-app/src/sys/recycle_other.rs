//! macOS and Linux: a file goes to the trash through the system's own tool. The C# app calls the Windows shell here
//! (`FileSystem.DeleteFile` with `RecycleOption.SendToRecycleBin`), which these systems do not have. When the tool
//! fails or is missing, the file stays where it is: it is never deleted for good.

use std::io;
use std::path::Path;
use std::process::Command;

/// Moves `path` to the trash.
pub fn send_to_recycle_bin(path: &Path) -> io::Result<()> {
    // Absolute, so the path is never read as an option of the tool.
    let path = std::path::absolute(path)?;
    trash(&path)
}

/// `NSFileManager.trashItemAtURL` through JavaScript for Automation, which needs no permission to control the Finder.
#[cfg(target_os = "macos")]
fn trash(path: &Path) -> io::Result<()> {
    let script = "function run(argv) { ObjC.import('Foundation'); \
                  return $.NSFileManager.defaultManager.trashItemAtURLResultingItemURLError($.NSURL.fileURLWithPath(argv[0]), null, null); }";
    let out = Command::new("osascript").args(["-l", "JavaScript", "-e", script]).arg(path).output()?;
    if out.status.success() && String::from_utf8_lossy(&out.stdout).trim() == "true" {
        Ok(())
    } else {
        Err(io::Error::other(format!("osascript: {}", String::from_utf8_lossy(&out.stderr).trim())))
    }
}

/// The freedesktop.org trash, through `gio trash` (GLib), which GNOME, KDE and most desktops ship.
#[cfg(not(target_os = "macos"))]
fn trash(path: &Path) -> io::Result<()> {
    let out = Command::new("gio").arg("trash").arg(path).output()?;
    if out.status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!("gio trash: {}", String::from_utf8_lossy(&out.stderr).trim())))
    }
}
