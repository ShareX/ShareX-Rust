//! File naming and folders for task outputs (`TaskHelpers.GetFileName`, `GetScreenshotsFolder`,
//! `HandleExistsFile`).

use crate::enums::FileExistAction;
use crate::name_parser::{NameParser, NameParserType};
use crate::paths::{absolute_path, AppPaths};
use crate::settings::{ApplicationConfig, TaskSettings};
use std::path::{Path, PathBuf};

/// What is known about a capture (`TaskMetadata`).
#[derive(Clone, Debug, Default)]
pub struct TaskMetadata {
    pub image_size: Option<(u32, u32)>,
    pub window_title: Option<String>,
    pub process_name: Option<String>,
}

fn parser_for(kind: NameParserType, metadata: &TaskMetadata) -> NameParser {
    let mut p = NameParser::new(kind);
    if let Some((w, h)) = metadata.image_size {
        p.image_width = w;
        p.image_height = h;
    }
    p.window_text = metadata.window_title.clone().filter(|t| !t.is_empty());
    p.process_name = metadata.process_name.clone().filter(|t| !t.is_empty());
    p
}

/// The file name of a task's output, from the name patterns; advances the auto increment number in `config`.
pub fn get_file_name(config: &mut ApplicationConfig, task: &TaskSettings, extension: Option<&str>, metadata: &TaskMetadata) -> String {
    let advanced = task.advanced();
    let upload = task.upload();
    let mut p = parser_for(NameParserType::FileName, metadata);
    p.auto_increment_number = config.name_parser_auto_increment_number;
    p.max_name_length = advanced.name_pattern_max_length.max(0) as usize;
    p.max_title_length = advanced.name_pattern_max_title_length.max(0) as usize;
    // `TaskHelpers.GetFileName`: the custom zone names the file only when the task uses one.
    p.custom_time_zone = upload.use_custom_time_zone.then(|| upload.custom_time_zone.clone());
    let pattern = if !upload.name_format_pattern_active_window.is_empty() && p.window_text.is_some() {
        &upload.name_format_pattern_active_window
    } else {
        &upload.name_format_pattern
    };
    let mut name = p.parse(pattern);
    config.name_parser_auto_increment_number = p.auto_increment_number;
    if let Some(ext) = extension.filter(|e| !e.is_empty()) {
        name.push('.');
        name.push_str(ext.trim_start_matches('.'));
    }
    name
}

/// The folder a task saves to: the task's own folder, or the screenshots folder with the sub folder pattern.
pub fn get_screenshots_folder(paths: &AppPaths, config: &ApplicationConfig, task: &TaskSettings, metadata: &TaskMetadata) -> PathBuf {
    let mut p = parser_for(NameParserType::FilePath, metadata);
    if task.override_screenshots_folder && !task.screenshots_folder.is_empty() {
        return absolute_path(&p.parse(&task.screenshots_folder));
    }
    let pattern = if !config.save_image_sub_folder_pattern_window.is_empty() && p.window_text.is_some() {
        &config.save_image_sub_folder_pattern_window
    } else {
        &config.save_image_sub_folder_pattern
    };
    let sub = p.parse(pattern);
    let folder = paths.screenshots_parent_folder(config).join(sub);
    absolute_path(&folder.to_string_lossy())
}

/// `FileHelpers.GetUniqueFilePath`: `name (2).png`, `name (3).png`, ...
pub fn unique_file_path(path: &Path) -> PathBuf {
    if !path.exists() {
        return path.to_path_buf();
    }
    let folder = path.parent().map(Path::to_path_buf).unwrap_or_default();
    let ext = path.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    let mut stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let mut number = 1;
    if let Some(open) = stem.rfind(" (") {
        if stem.ends_with(')') {
            if let Ok(n) = stem[open + 2..stem.len() - 1].parse::<i32>() {
                number = n;
                stem.truncate(open);
            }
        }
    }
    loop {
        number += 1;
        let candidate = folder.join(format!("{stem} ({number}){ext}"));
        if !candidate.exists() {
            return candidate;
        }
    }
}

/// What to do with an output path that exists already.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExistingFile {
    Use(PathBuf),
    /// `FileExistAction.Ask`: the UI asks the user.
    Ask(PathBuf),
    Cancel,
}

/// `TaskHelpers.HandleExistsFile` without the dialog.
pub fn handle_exists_file(path: PathBuf, action: FileExistAction) -> ExistingFile {
    if !path.exists() {
        return ExistingFile::Use(path);
    }
    match action {
        FileExistAction::Ask => ExistingFile::Ask(path),
        FileExistAction::Overwrite => ExistingFile::Use(path),
        FileExistAction::UniqueName => ExistingFile::Use(unique_file_path(&path)),
        FileExistAction::Cancel => ExistingFile::Cancel,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Datelike, Timelike};

    #[test]
    fn unique_names() {
        let dir = std::env::temp_dir().join(format!("sharex-unique-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let a = dir.join("shot.png");
        std::fs::write(&a, b"x").unwrap();
        assert_eq!(unique_file_path(&a), dir.join("shot (2).png"));
        std::fs::write(dir.join("shot (2).png"), b"x").unwrap();
        assert_eq!(unique_file_path(&dir.join("shot (2).png")), dir.join("shot (3).png"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn file_name_uses_patterns() {
        let mut config = ApplicationConfig::default();
        let task = TaskSettings::default();
        let name = get_file_name(&mut config, &task, Some("png"), &TaskMetadata::default());
        assert_eq!(name.len(), 14);
        assert!(name.ends_with(".png"));
        let meta = TaskMetadata { window_title: Some("Title".into()), process_name: Some("notepad".into()), ..Default::default() };
        assert!(get_file_name(&mut config, &task, None, &meta).starts_with("notepad_"));
    }

    #[test]
    fn file_name_uses_the_custom_time_zone_when_on() {
        let mut config = ApplicationConfig::default();
        let mut task = TaskSettings::default();
        task.upload_settings.as_mut().unwrap().use_custom_time_zone = true;
        task.upload_settings.as_mut().unwrap().custom_time_zone = crate::name_parser::TimeZone::parse("Asia/Tokyo");
        task.upload_settings.as_mut().unwrap().name_format_pattern = "%y-%mo-%d_%h-%mi".into();
        let expected = |now: chrono::DateTime<chrono_tz::Tz>| {
            format!("{}-{:02}-{:02}_{:02}-{:02}", now.year(), now.month(), now.day(), now.hour(), now.minute())
        };
        let zone = "Asia/Tokyo".parse().unwrap();
        let before = chrono::Local::now().with_timezone(&zone);
        let name = get_file_name(&mut config, &task, None, &TaskMetadata::default());
        let after = chrono::Local::now().with_timezone(&zone);
        // The clock can tick a minute between the two reads; both sides are then correct.
        assert!(
            name == expected(before) || name == expected(after),
            "{name} is neither {} (before) nor {} (after)",
            expected(before),
            expected(after)
        );
    }

    #[test]
    fn file_name_stays_local_when_the_custom_time_zone_is_off() {
        let mut config = ApplicationConfig::default();
        let mut task = TaskSettings::default();
        // A chosen zone that is switched off must not change the name.
        task.upload_settings.as_mut().unwrap().custom_time_zone = crate::name_parser::TimeZone::parse("Pacific/Kiritimati");
        task.upload_settings.as_mut().unwrap().name_format_pattern = "%y-%mo-%d_%h-%mi".into();
        let expected = |now: chrono::DateTime<chrono::Local>| {
            format!("{}-{:02}-{:02}_{:02}-{:02}", now.year(), now.month(), now.day(), now.hour(), now.minute())
        };
        let before = chrono::Local::now();
        let name = get_file_name(&mut config, &task, None, &TaskMetadata::default());
        let after = chrono::Local::now();
        assert!(name == expected(before) || name == expected(after));
    }
}
