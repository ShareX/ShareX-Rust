//! Unix file permissions: files and directories that hold secrets are accessible by their owner only.

use std::fs::{DirBuilder, File, OpenOptions, Permissions};
use std::io::Write as _;
use std::os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _, PermissionsExt as _};
use std::path::Path;

/// The mode of a file only its owner may read and write.
const OWNER_ONLY: u32 = 0o600;
/// The mode of a directory only its owner may read, write, and traverse.
const OWNER_ONLY_DIR: u32 = 0o700;

/// Restricts `path` to owner-only read/write permissions (`0600`).
pub fn set_owner_only_permissions(path: &Path) -> std::io::Result<()> {
    std::fs::set_permissions(path, Permissions::from_mode(OWNER_ONLY))
}

/// Creates `dir` and any missing parent directories with owner-only permissions (`0700`).
pub fn create_dir_all_owner_only(dir: &Path) -> std::io::Result<()> {
    DirBuilder::new().recursive(true).mode(OWNER_ONLY_DIR).create(dir)
}

/// Creates a brand-new writable file at `path` with owner-only permissions (`0600`), failing if `path` already exists
/// and never following symlinks.
pub fn create_owner_only_file(path: &Path) -> std::io::Result<File> {
    let file = OpenOptions::new().write(true).create_new(true).mode(OWNER_ONLY).open(path)?;
    file.set_permissions(Permissions::from_mode(OWNER_ONLY))?;
    Ok(file)
}

/// Writes `bytes` to `path` as a fresh `0600` inode, unlinking any stale file or symlink at `path` first and syncing
/// before returning so the secret is never written into a world-readable inode or through a symlink.
pub fn write_owner_only(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    match std::fs::remove_file(path) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    let mut file = create_owner_only_file(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

/// Opens or creates `path` for appending with owner-only permissions (`0600`), refusing symlinks.
pub fn open_append_owner_only(path: &Path) -> std::io::Result<File> {
    if std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "refusing to open symlinked file",
        ));
    }
    let file = OpenOptions::new().create(true).append(true).mode(OWNER_ONLY).open(path)?;
    file.set_permissions(Permissions::from_mode(OWNER_ONLY))?;
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::MetadataExt as _;

    fn mode(path: &Path) -> u32 {
        std::fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[test]
    fn write_owner_only_replaces_stale_wide_file_and_unlinks_symlinks() {
        let dir = std::env::temp_dir().join(format!("sharex-unix-perm-{}-{}", std::process::id(), fastrand::u64(..)));
        create_dir_all_owner_only(&dir).unwrap();
        assert_eq!(mode(&dir), 0o700);

        let path = dir.join("secret.json.temp");
        std::fs::write(&path, "stale").unwrap();
        std::fs::set_permissions(&path, Permissions::from_mode(0o644)).unwrap();
        let old_ino = std::fs::metadata(&path).unwrap().ino();

        write_owner_only(&path, b"fresh-secret").unwrap();
        let meta = std::fs::metadata(&path).unwrap();
        assert_eq!(meta.permissions().mode() & 0o777, 0o600);
        assert_ne!(meta.ino(), old_ino, "must allocate a fresh 0600 inode");
        assert_eq!(std::fs::read(&path).unwrap(), b"fresh-secret");

        // A symlink at `path` must be unlinked, never followed to overwrite `victim`.
        let victim = dir.join("victim.txt");
        std::fs::write(&victim, "keep-me").unwrap();
        std::fs::remove_file(&path).unwrap();
        std::os::unix::fs::symlink(&victim, &path).unwrap();
        write_owner_only(&path, b"new-secret").unwrap();
        assert_eq!(std::fs::read_to_string(&victim).unwrap(), "keep-me");
        assert!(!std::fs::symlink_metadata(&path).unwrap().file_type().is_symlink());
        assert_eq!(mode(&path), 0o600);

        let log_path = dir.join("log.txt");
        std::fs::write(&log_path, "first\n").unwrap();
        std::fs::set_permissions(&log_path, Permissions::from_mode(0o644)).unwrap();
        let mut f = open_append_owner_only(&log_path).unwrap();
        f.write_all(b"second\n").unwrap();
        drop(f);
        assert_eq!(mode(&log_path), 0o600);
        assert_eq!(std::fs::read_to_string(&log_path).unwrap(), "first\nsecond\n");

        let link_log = dir.join("link-log.txt");
        std::os::unix::fs::symlink(&victim, &link_log).unwrap();
        assert!(open_append_owner_only(&link_log).is_err());
        assert_eq!(std::fs::read_to_string(&victim).unwrap(), "keep-me");

        // Transfer exports, staged imports, pre-import backups, and DebugLog files all land with 0600/0700.
        let sxb = dir.join("export.sxb");
        crate::settings::transfer::write_archive(&sxb, &[("UploadersConfig.json", b"{}")]).unwrap();
        assert_eq!(mode(&sxb), 0o600);

        let uploaders = dir.join("UploadersConfig.json");
        write_owner_only(&uploaders, b"{\"old\":true}").unwrap();
        let before_import = crate::settings::transfer::backup_files(&dir.join("Backup"), "Before-import", &[&uploaders])
            .unwrap()
            .unwrap();
        assert_eq!(mode(&before_import), 0o700);
        assert_eq!(mode(&before_import.join("UploadersConfig.json")), 0o600);

        let staged = crate::settings::transfer::stage_files(&[(uploaders.clone(), "{\"new\":true}".into())]).unwrap();
        crate::settings::transfer::commit_staged(&staged).unwrap();
        assert_eq!(mode(&uploaders), 0o600);

        let dbg_file = dir.join("Logs").join("ShareX-Log-2026-12.txt");
        let mut dbg = crate::debug_log::DebugLog::new();
        dbg.set_file(&dbg_file).unwrap();
        assert_eq!(mode(&dbg_file), 0o600);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
