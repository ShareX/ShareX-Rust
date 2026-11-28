//! The settings files, read and written like ShareX's `SettingsBase`: JSON with PascalCase names, saved
//! through a `.temp` file with the previous file kept in `Backup`, a weekly backup, and loading that falls back
//! to the temp file, the backup and the latest weekly backup.

pub mod application;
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
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    }
    let json = serde_json::to_string_pretty(value)?;
    let temp = with_suffix(path, ".temp");
    std::fs::write(&temp, json.as_bytes())
        .with_context(|| format!("writing {}", temp.display()))?;
    if path.exists() {
        if let (Some(folder), Some(name)) = (backup_folder, path.file_name()) {
            std::fs::create_dir_all(folder)?;
            let _ = std::fs::copy(path, folder.join(name));
        }
    }
    std::fs::rename(&temp, path).with_context(|| format!("replacing {}", path.display()))?;
    if let Some(folder) = backup_folder {
        backup_weekly(path, folder);
    }
    Ok(())
}

/// `FileHelpers.BackupFileWeekly`: `<name>-yyyy-MM-Www.json`, once per week.
fn backup_weekly(path: &Path, folder: &Path) {
    let (Some(stem), Some(ext)) = (path.file_stem(), path.extension()) else {
        return;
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
        let _ = std::fs::create_dir_all(folder);
        let _ = std::fs::copy(path, target);
    }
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
