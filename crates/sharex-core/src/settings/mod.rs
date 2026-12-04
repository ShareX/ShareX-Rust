//! The settings files, read and written like ShareX's `SettingsBase`: JSON with PascalCase names, saved
//! through a `.temp` file with the previous file kept in `Backup`, a weekly backup, and loading that falls back
//! to the temp file, the backup and the latest weekly backup.

pub mod application;
pub mod compat;
pub mod history;
pub mod hotkeys;
pub mod task;
pub mod transfer;

pub use application::{ApplicationConfig, ClipboardFormat, QuickTaskInfo, ThemeOptions};
pub use history::{HistoryColumnSettings, HistorySettings, ImageHistorySettings, WindowState};
pub use hotkeys::{HotkeySettings, HotkeysConfig};
pub use task::*;

use anyhow::Context;
use serde::{Serialize, de::DeserializeOwned};
use std::path::{Path, PathBuf};

/// The ShareX version this port writes into `ApplicationVersion`, so ShareX reads the files as its own.
pub const SHAREX_VERSION: &str = "22.4.0";

/// Loads `path`, falling back to `path.temp`, `<backup>/<name>` and the latest weekly backup; the default
/// when none can be read.
pub fn load<T: DeserializeOwned + Default>(path: &Path, backup_folder: Option<&Path>) -> T {
    load_candidates(path, backup_folder, &mut |text| Ok(serde_json::from_str(text)?))
}

/// [`load`], reading each candidate as a JSON value first and building the settings with `parse`, which may change
/// the value before it is deserialized (for example to read values a legacy file stores encrypted). A candidate
/// whose `parse` fails is skipped like one that is not valid JSON.
pub fn load_with<T: Default>(
    path: &Path,
    backup_folder: Option<&Path>,
    mut parse: impl FnMut(serde_json::Value) -> anyhow::Result<T>,
) -> T {
    load_candidates(path, backup_folder, &mut |text| parse(serde_json::from_str(text)?))
}

fn load_candidates<T: Default>(
    path: &Path,
    backup_folder: Option<&Path>,
    parse: &mut dyn FnMut(&str) -> anyhow::Result<T>,
) -> T {
    let mut candidates = vec![path.to_path_buf(), with_suffix(path, ".temp")];
    if let (Some(folder), Some(name)) = (backup_folder, path.file_name()) {
        candidates.push(folder.join(name));
        if let Some(stem) = path.file_stem().map(|s| s.to_string_lossy().into_owned()) {
            if let Ok(entries) = std::fs::read_dir(folder) {
                let mut weekly: Vec<PathBuf> = entries
                    .filter_map(|e| e.ok().map(|e| e.path()))
                    .filter(|p| {
                        p.file_name()
                            .is_some_and(|n| n.to_string_lossy().starts_with(&format!("{stem}-")))
                    })
                    .collect();
                weekly.sort();
                candidates.extend(weekly.pop());
            }
        }
    }
    for candidate in candidates {
        match read(&candidate, parse) {
            Ok(Some(v)) => {
                log::info!("settings loaded: {}", candidate.display());
                return v;
            }
            Ok(None) => {}
            Err(e) => log::warn!("settings load failed: {}: {e:#}", candidate.display()),
        }
    }
    log::info!("settings not found, using defaults: {}", path.display());
    T::default()
}

fn read<T>(path: &Path, parse: &mut dyn FnMut(&str) -> anyhow::Result<T>) -> anyhow::Result<Option<T>> {
    if !path.exists() {
        return Ok(None);
    }
    let text = std::fs::read_to_string(path)?;
    let text = text.trim_start_matches('\u{feff}');
    if text.trim().is_empty() {
        anyhow::bail!("file is empty");
    }
    Ok(Some(parse(text)?))
}

/// Saves `value` to `path` through `path.temp`, moving the previous file to `backup_folder` and making a
/// weekly backup there.
pub fn save<T: Serialize>(
    value: &T,
    path: &Path,
    backup_folder: Option<&Path>,
) -> anyhow::Result<()> {
    save_with(value, path, backup_folder, false)
}

/// [`save`] for a file that holds secrets (`UploadersConfig.json` with the passwords and tokens of the
/// destinations): on Unix the file, the file it is written through and the backups are readable by their owner
/// only (`0600`), so another user of the computer cannot read them.
pub fn save_private<T: Serialize>(
    value: &T,
    path: &Path,
    backup_folder: Option<&Path>,
) -> anyhow::Result<()> {
    save_with(value, path, backup_folder, true)
}

/// [`save`], with the file and its backups readable by their owner only when `owner_only` is set.
fn save_with<T: Serialize>(
    value: &T,
    path: &Path,
    backup_folder: Option<&Path>,
    owner_only: bool,
) -> anyhow::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    }
    let json = serde_json::to_string_pretty(value)?;
    let temp = with_suffix(path, ".temp");
    if owner_only {
        crate::sys::write_owner_only(&temp, json.as_bytes())
            .with_context(|| format!("writing {}", temp.display()))?;
    } else {
        std::fs::write(&temp, json.as_bytes())
            .with_context(|| format!("writing {}", temp.display()))?;
    }
    if path.exists()
        && let (Some(folder), Some(name)) = (backup_folder, path.file_name())
    {
        let backup = folder.join(name);
        if owner_only {
            crate::sys::create_dir_all_owner_only(folder)
                .with_context(|| format!("creating {}", folder.display()))?;
            copy_owner_only(path, &backup)
                .with_context(|| format!("backing up {}", backup.display()))?;
        } else {
            std::fs::create_dir_all(folder)?;
            let _ = std::fs::copy(path, &backup);
        }
    }
    std::fs::rename(&temp, path).with_context(|| format!("replacing {}", path.display()))?;
    if owner_only {
        crate::sys::set_owner_only_permissions(path)
            .with_context(|| format!("setting permissions on {}", path.display()))?;
    }
    if let Some(folder) = backup_folder {
        backup_weekly(path, folder, owner_only)?;
        if owner_only {
            tighten_backups(path, folder);
        }
    }
    Ok(())
}

/// Restricts a Backup folder an earlier build made, and the weekly backups of `path` in it, to their owner
/// (`create_dir_all_owner_only` only sets the mode of a folder it creates). A failure is logged, not an error: the
/// settings are saved by now.
fn tighten_backups(path: &Path, folder: &Path) {
    let (Some(stem), Some(ext)) = (path.file_stem(), path.extension()) else {
        return;
    };
    if !folder.is_dir() {
        return;
    }
    if let Err(e) = crate::sys::set_owner_only_dir_permissions(folder) {
        log::warn!("setting permissions on {}: {e}", folder.display());
    }
    let prefix = format!("{}-", stem.to_string_lossy());
    let suffix = format!(".{}", ext.to_string_lossy());
    let entries = match std::fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(e) => return log::warn!("reading {}: {e}", folder.display()),
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        // `file_type` does not follow links, so a link's target keeps its mode.
        if name.starts_with(&prefix)
            && name.ends_with(&suffix)
            && entry.file_type().is_ok_and(|t| t.is_file())
            && let Err(e) = crate::sys::set_owner_only_permissions(&entry.path())
        {
            log::warn!("setting permissions on {}: {e}", entry.path().display());
        }
    }
}

/// Copies `src` onto `dst` atomically through a fresh owner-only sibling `.temp` file, so an existing world-readable
/// `dst` inode is never overwritten in place.
fn copy_owner_only(src: &Path, dst: &Path) -> std::io::Result<()> {
    let bytes = std::fs::read(src)?;
    let temp = with_suffix(dst, ".temp");
    crate::sys::write_owner_only(&temp, &bytes)?;
    if let Err(e) = std::fs::rename(&temp, dst) {
        let _ = std::fs::remove_file(&temp);
        return Err(e);
    }
    crate::sys::set_owner_only_permissions(dst)
}

/// `FileHelpers.BackupFileWeekly`: `<name>-yyyy-MM-Www.json`, once per week.
fn backup_weekly(path: &Path, folder: &Path, owner_only: bool) -> anyhow::Result<()> {
    let (Some(stem), Some(ext)) = (path.file_stem(), path.extension()) else {
        return Ok(());
    };
    let now = chrono::Local::now();
    let week = crate::name_parser::week_of_year(now.date_naive());
    let name = format!(
        "{}-{}-W{:02}.{}",
        stem.to_string_lossy(),
        now.format("%Y-%m"),
        week,
        ext.to_string_lossy()
    );
    let target = folder.join(name);
    if !target.exists() {
        if owner_only {
            crate::sys::create_dir_all_owner_only(folder)
                .with_context(|| format!("creating {}", folder.display()))?;
            copy_owner_only(path, &target)
                .with_context(|| format!("writing weekly backup {}", target.display()))?;
        } else {
            let _ = std::fs::create_dir_all(folder);
            let _ = std::fs::copy(path, &target);
        }
    }
    Ok(())
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(suffix);
    PathBuf::from(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn either_the_json_key_or_the_policy_disables_the_update_check() {
        use super::application::update_check_disabled;
        assert!(!update_check_disabled(false, || false));
        assert!(update_check_disabled(false, || true));
        assert!(update_check_disabled(true, || panic!("the policy is not needed")));
        // Off Windows there is no policy, so the JSON key alone decides.
        if !cfg!(windows) {
            assert!(!ApplicationConfig::default().disable_update_check());
            let on: ApplicationConfig = serde_json::from_str(r#"{"DisableUpdateCheck":true}"#).unwrap();
            assert!(on.disable_update_check());
        }
    }

    #[test]
    fn disable_update_check_is_read_and_kept_from_a_legacy_file() {
        assert!(!ApplicationConfig::default().disable_update_check_key());
        let on: ApplicationConfig = serde_json::from_str(r#"{"AutoCheckUpdate":true,"DisableUpdateCheck":true}"#).unwrap();
        assert!(on.disable_update_check_key());
        let written = serde_json::to_value(&on).unwrap();
        assert_eq!(written["DisableUpdateCheck"], serde_json::json!(true));
        let again: ApplicationConfig = serde_json::from_value(written).unwrap();
        assert!(again.disable_update_check_key());
        let off: ApplicationConfig = serde_json::from_str(r#"{"DisableUpdateCheck":false}"#).unwrap();
        assert!(!off.disable_update_check_key());
    }

    #[test]
    fn disable_update_check_reads_values_like_convert_to_boolean() {
        let read = |v: &str| {
            let c: ApplicationConfig = serde_json::from_str(&format!(r#"{{"DisableUpdateCheck":{v}}}"#)).unwrap();
            c.disable_update_check_key()
        };
        for on in ["true", "1", "2", "-1", "1.5", r#""true""#, r#""TRUE""#, r#""True""#] {
            assert!(read(on), "{on}");
        }
        for off in ["false", "0", "0.0", "null", r#""false""#, r#""0""#, r#""""#, r#""yes""#, "[]", "{}"] {
            assert!(!read(off), "{off}");
        }
        assert!(!serde_json::from_str::<ApplicationConfig>("{}").unwrap().disable_update_check_key());
    }

    #[test]
    fn application_config_round_trips_unknown_fields() {
        let json = r#"{"DefaultTaskSettings":{"AfterCaptureJob":"SaveImageToFile","Job":"None","SomethingNew":{"A":1},
            "CaptureSettings":{"ShowCursor":false,"FFmpegOptions":{"VideoCodec":"libx264"}}},
            "TaskViewMode":"ListView","SomethingNewAtTheTop":[1,2],"ThumbnailSize":"100, 80"}"#;
        let c: ApplicationConfig = serde_json::from_str(json).unwrap();
        assert_eq!(
            c.default_task_settings.after_capture_job,
            crate::AfterCaptureTasks::SaveImageToFile
        );
        assert!(!c.default_task_settings.capture().show_cursor);
        assert_eq!(c.task_view_mode, crate::TaskViewMode::ListView);
        assert_eq!(c.thumbnail_size.width, 100);
        let out = serde_json::to_value(&c).unwrap();
        assert_eq!(out["SomethingNewAtTheTop"], serde_json::json!([1, 2]));
        assert_eq!(out["DefaultTaskSettings"]["SomethingNew"]["A"], 1);
        assert_eq!(
            out["DefaultTaskSettings"]["CaptureSettings"]["FFmpegOptions"]["VideoCodec"],
            "libx264"
        );
    }

    #[test]
    fn hotkeys_default_and_resolve() {
        let h = HotkeysConfig::default();
        let json = serde_json::to_string(&h).unwrap();
        assert!(json.contains("\"Hotkey\":\"PrintScreen, Control\""));
        assert!(json.contains("\"GeneralSettings\":null"));
        let back: HotkeysConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(back.hotkeys.len(), 5);
        let defaults = TaskSettings::default();
        let resolved = back.hotkeys[0].task_settings.resolved(&defaults);
        assert_eq!(resolved.job, crate::HotkeyType::RectangleRegion);
        assert!(resolved.capture_settings.is_some());
    }

    #[test]
    fn save_and_load_with_backup() {
        let dir = std::env::temp_dir().join(format!("sharex-core-test-{}", std::process::id()));
        let path = dir.join("ApplicationConfig.json");
        let backup = dir.join("Backup");
        let mut c = ApplicationConfig::default();
        save(&c, &path, Some(&backup)).unwrap();
        c.show_tray = false;
        save(&c, &path, Some(&backup)).unwrap();
        let loaded: ApplicationConfig = load(&path, Some(&backup));
        assert!(!loaded.show_tray);
        assert!(backup.join("ApplicationConfig.json").exists());
        std::fs::remove_file(&path).unwrap();
        let fallback: ApplicationConfig = load(&path, Some(&backup));
        assert!(
            fallback.show_tray,
            "falls back to the previous version in Backup"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The file that holds the passwords and tokens is readable by its owner only, and so are its backups.
    #[cfg(unix)]
    #[test]
    fn a_private_settings_file_is_readable_by_its_owner_only() {
        use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};

        fn mode(path: &std::path::Path) -> u32 {
            std::fs::metadata(path).unwrap().permissions().mode() & 0o777
        }

        let dir = std::env::temp_dir().join(format!("sharex-core-private-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("UploadersConfig.json");
        let backup = dir.join("Backup");
        let value = serde_json::json!({"MegaPassword": "secret"});
        // A file that another user could read, as the ones this port wrote before.
        std::fs::write(&path, "{}").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();

        save_private(&value, &path, Some(&backup)).unwrap();
        assert_eq!(mode(&path), 0o600, "the file another user could read");
        assert_eq!(mode(&backup), 0o700, "the backup folder is owner-only");
        // The file it is written through holds the secret as well, and is created with the same mode.
        let temp = dir.join("UploadersConfig.json.temp");
        crate::sys::write_owner_only(&temp, b"{}").unwrap();
        assert_eq!(mode(&temp), 0o600);
        // The backup of the file that was there before.
        let backup_file = backup.join("UploadersConfig.json");
        assert_eq!(mode(&backup_file), 0o600);

        // If an old backup had 0644, saving again replaces its inode rather than streaming secrets into 0644.
        std::fs::set_permissions(&backup_file, std::fs::Permissions::from_mode(0o644)).unwrap();
        let old_backup_ino = std::fs::metadata(&backup_file).unwrap().ino();
        save_private(&serde_json::json!({"MegaPassword": "secret2"}), &path, Some(&backup)).unwrap();
        assert_eq!(mode(&backup_file), 0o600);
        assert_ne!(std::fs::metadata(&backup_file).unwrap().ino(), old_backup_ino);

        // The weekly backup.
        let weekly: Vec<_> = std::fs::read_dir(&backup)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with("UploadersConfig-"))
            .collect();
        assert_eq!(weekly.len(), 1, "the weekly backup is missing");
        assert_eq!(mode(&weekly[0].path()), 0o600);
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[cfg(all(test, unix))]
mod backup_permission_tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt as _;

    fn mode(path: &Path) -> u32 {
        std::fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    fn set_mode(path: &Path, mode: u32) {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
    }

    #[test]
    fn an_existing_backup_folder_and_its_old_weekly_backups_are_tightened() {
        let dir = std::env::temp_dir().join(format!("sharex-core-tighten-{}-{}", std::process::id(), fastrand::u64(..)));
        let backup = dir.join("Backup");
        std::fs::create_dir_all(&backup).unwrap();
        set_mode(&backup, 0o755);
        let old = backup.join("UploadersConfig-2026-01-W03.json");
        let other = backup.join("History-2026-01-W03.json");
        let target = dir.join("elsewhere.json");
        for file in [&old, &other, &target] {
            std::fs::write(file, "{}").unwrap();
            set_mode(file, 0o644);
        }
        std::os::unix::fs::symlink(&target, backup.join("UploadersConfig-link.json")).unwrap();

        save_private(&serde_json::json!({}), &dir.join("UploadersConfig.json"), Some(&backup)).unwrap();

        assert_eq!(mode(&backup), 0o700);
        assert_eq!(mode(&old), 0o600);
        assert_eq!(mode(&other), 0o644, "another file's backups are tightened when it is saved");
        assert_eq!(mode(&target), 0o644, "links are not followed");
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[cfg(test)]
mod reference_files {
    use super::*;

    /// Round-trips a real ShareX settings file given in `SHAREX_TEST_CONFIG`: every value survives.
    #[test]
    fn real_application_config_round_trips() {
        let Ok(path) = std::env::var("SHAREX_TEST_CONFIG") else {
            return;
        };
        let text = std::fs::read_to_string(path).unwrap();
        let original: serde_json::Value =
            serde_json::from_str(text.trim_start_matches('\u{feff}')).unwrap();
        let config: ApplicationConfig =
            serde_json::from_str(text.trim_start_matches('\u{feff}')).unwrap();
        let written = serde_json::to_value(&config).unwrap();
        let mut diffs = Vec::new();
        diff("", &original, &written, &mut diffs);
        assert!(diffs.is_empty(), "values changed:\n{}", diffs.join("\n"));
    }

    fn diff(path: &str, a: &serde_json::Value, b: &serde_json::Value, out: &mut Vec<String>) {
        use serde_json::Value;
        match (a, b) {
            (Value::Object(x), Value::Object(y)) => {
                for (k, v) in x {
                    match y.get(k) {
                        Some(w) => diff(&format!("{path}.{k}"), v, w, out),
                        None => out.push(format!("{path}.{k}: missing")),
                    }
                }
            }
            (Value::Number(x), Value::Number(y)) if x.as_f64() == y.as_f64() => {}
            _ if a != b => out.push(format!("{path}: {a} -> {b}")),
            _ => {}
        }
    }
}
