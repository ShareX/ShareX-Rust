//! Start ShareX when the user logs in (`StartupManager`): reads and changes the system's startup entry for this
//! executable. Each entry starts ShareX with `-silent`, so it starts in the tray (`StartupOptions.SilentRun`).
//!
//! | System | Entry | Turned off outside ShareX |
//! |---|---|---|
//! | Windows | `ShareX.lnk` in the Startup folder ([`windows`]) | Task Manager, in `StartupApproved` |
//! | Linux X11 and Wayland, BSD | `ShareX.desktop` in `~/.config/autostart` ([`xdg`]) | `Hidden=true`, `X-GNOME-Autostart-enabled=false` |
//! | macOS | `com.getsharex.ShareX.plist` in `~/Library/LaunchAgents` ([`launchd`]) | not detected |
//!
//! The C# app is built for Windows only, so the Linux and macOS entries are this app's own (DIFFERENCES.md). The
//! Microsoft Store and Steam builds of the C# app (a `StartupTask`, the Steam launcher as the target) have no Rust
//! build yet. Inside a Flatpak or Snap sandbox the autostart folder is the sandbox's own, which the desktop never
//! reads, so the option is not available there until the background portal is used.

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub mod launchd;
#[cfg(windows)]
pub mod windows;
#[cfg_attr(any(windows, target_os = "macos"), allow(dead_code))]
pub mod xdg;

use std::path::{Path, PathBuf};

/// The argument every startup entry passes (`ShortcutHelpers.SetShortcut(..., "-silent")`).
pub const SILENT_ARGUMENT: &str = "-silent";

/// `StartupState`: what the startup entry is. The policy states come from the Microsoft Store's `StartupTask`, which
/// no Rust build has yet, so nothing reports them today; the option shows them as the C# app does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartupState {
    Disabled,
    DisabledByUser,
    Enabled,
    #[allow(dead_code)]
    DisabledByPolicy,
    #[allow(dead_code)]
    EnabledByPolicy,
}

/// The executable a startup entry starts (`StartupManager.StartupTargetPath`), and how entries are compared with it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartupTarget {
    pub path: PathBuf,
    /// Windows compares paths ignoring case (`StringComparison.OrdinalIgnoreCase`).
    pub case_insensitive: bool,
}

impl StartupTarget {
    /// Whether an entry that starts `program` starts this executable.
    pub fn matches(&self, program: &Path) -> bool {
        if self.case_insensitive {
            program.to_string_lossy().to_lowercase() == self.path.to_string_lossy().to_lowercase()
        } else {
            program == self.path
        }
    }

    /// This executable (`Environment.ProcessPath`). An AppImage runs from a mount that changes on every start, so
    /// there the entry starts the AppImage file itself (`$APPIMAGE`).
    pub fn current() -> std::io::Result<Self> {
        let appimage = cfg!(all(unix, not(target_os = "macos"))).then(|| std::env::var_os("APPIMAGE")).flatten().filter(|p| !p.is_empty());
        let path = match appimage {
            Some(path) => PathBuf::from(path),
            None => std::env::current_exe()?,
        };
        Ok(StartupTarget { path, case_insensitive: cfg!(windows) })
    }
}

/// Inside a Flatpak or Snap sandbox, where the autostart folder ShareX sees is not the desktop's.
#[cfg(all(unix, not(target_os = "macos")))]
fn sandboxed() -> bool {
    Path::new("/.flatpak-info").exists() || std::env::var_os("SNAP").is_some_and(|s| !s.is_empty())
}

/// `StartupManager.State` (get). An error means the state cannot be read; the option is then disabled.
pub fn state() -> Result<StartupState, String> {
    let target = StartupTarget::current().map_err(|e| e.to_string())?;
    #[cfg(windows)]
    {
        windows::state(&target).map_err(|e| e.to_string())
    }
    #[cfg(target_os = "macos")]
    {
        let folder = launchd::folder().ok_or("no home folder")?;
        Ok(launchd::state_in(&folder, &target))
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if sandboxed() {
            return Err("starting with the system is not available in a Flatpak or Snap sandbox yet".into());
        }
        let folder = xdg::folder().ok_or("no configuration folder")?;
        Ok(xdg::state_in(&folder, &target))
    }
    #[cfg(not(any(windows, unix)))]
    {
        let _ = target;
        Err("starting with the system is not available on this system".into())
    }
}

/// `StartupManager.State = Enabled or Disabled` (set).
pub fn set(enable: bool) -> Result<(), String> {
    let target = StartupTarget::current().map_err(|e| e.to_string())?;
    #[cfg(windows)]
    {
        windows::set(&target, enable).map_err(|e| e.to_string())
    }
    #[cfg(target_os = "macos")]
    {
        let folder = launchd::folder().ok_or("no home folder")?;
        launchd::set_in(&folder, &target, enable).map_err(|e| e.to_string())
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if sandboxed() {
            return Err("starting with the system is not available in a Flatpak or Snap sandbox yet".into());
        }
        let folder = xdg::folder().ok_or("no configuration folder")?;
        xdg::set_in(&folder, &target, enable).map_err(|e| e.to_string())
    }
    #[cfg(not(any(windows, unix)))]
    {
        let _ = (target, enable);
        Err("starting with the system is not available on this system".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn targets_compare_ignoring_case_only_on_windows() {
        let windows = StartupTarget { path: PathBuf::from(r"C:\Program Files\ShareX\ShareX.exe"), case_insensitive: true };
        assert!(windows.matches(Path::new(r"c:\program files\sharex\sharex.exe")));
        assert!(!windows.matches(Path::new(r"C:\Other\ShareX.exe")));
        let unix = StartupTarget { path: PathBuf::from("/opt/ShareX/sharex"), case_insensitive: false };
        assert!(unix.matches(Path::new("/opt/ShareX/sharex")));
        assert!(!unix.matches(Path::new("/opt/sharex/sharex")));
        assert_eq!(StartupTarget::current().unwrap().case_insensitive, cfg!(windows));
    }
}
