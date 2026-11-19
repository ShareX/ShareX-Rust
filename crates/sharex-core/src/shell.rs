//! Opening URLs, files and folders with the system (`URLHelpers.OpenURL`, `FileHelpers.OpenFile`,
//! `FileHelpers.OpenFolderWithFile`).

use std::path::Path;
use std::process::Command;

pub fn open_url(url: &str) {
    #[cfg(target_os = "windows")]
    let r = Command::new("rundll32")
        .args(["url.dll,FileProtocolHandler", url])
        .spawn();
    #[cfg(target_os = "macos")]
    let r = Command::new("open").arg(url).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let r = Command::new("xdg-open").arg(url).spawn();
    if let Err(e) = r {
        log::error!("cannot open {url}: {e}");
    }
}

/// Opens a file or folder with its default application.
pub fn open_path(path: &Path) {
    #[cfg(target_os = "windows")]
    let result = Command::new("explorer").arg(path).spawn();
    #[cfg(target_os = "macos")]
    let result = Command::new("open").arg(path).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let result = Command::new("xdg-open").arg(path).spawn();
    if let Err(e) = result {
        log::error!("cannot open {}: {e}", path.display());
    }
}

/// Opens the folder of `path` with the file selected.
pub fn show_in_explorer(path: &Path) {
    #[cfg(target_os = "windows")]
    let result = Command::new("explorer")
        .arg(format!("/select,{}", path.display()))
        .spawn();
    #[cfg(target_os = "macos")]
    let result = Command::new("open").arg("-R").arg(path).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let result = Command::new("xdg-open")
        .arg(path.parent().unwrap_or(path))
        .spawn();
    if let Err(e) = result {
        log::error!("cannot show {}: {e}", path.display());
    }
}
