//! Uploading in a task (`WorkerTask.DoUploadJob` and `DoAfterUploadJobs`): the upload runs on a background thread
//! with its progress shown in the task list; afterwards the URL is shortened, copied and opened as configured and
//! the task is recorded in the history. With the after capture `DeleteFile` task, the capture's own saved file is
//! removed after a successful upload; files the user picked themselves are kept (issue #135).

use crate::state::AppState;
use crate::tasks::TaskItem;
use gpui::App;
use sharex_core::settings::TaskSettings;
use sharex_core::task_helpers::TaskMetadata;
use sharex_core::{AfterCaptureTasks, AfterUploadTasks, TaskJob, TaskStatus};
use sharex_uploaders::{DataKind, Destinations, Job, Progress, UploadResult, UploadersConfig};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// The destinations of a task, with `UseDefaultDestinations` applied.
pub fn destinations(task: &TaskSettings) -> Destinations {
    Destinations {
        image: task.image_destination.clone(),
        image_file: task.image_file_destination.clone(),
        text: task.text_destination.clone(),
        text_file: task.text_file_destination.clone(),
        file: task.file_destination.clone(),
        url_shortener: task.url_shortener_destination.clone(),
    }
}

/// The uploader settings for a task: a task can override the custom uploader to use (`OverrideCustomUploader`).
fn config_for(task: &TaskSettings, config: &UploadersConfig) -> UploadersConfig {
    let mut config = config.clone();
    if task.override_custom_uploader && !config.custom_uploaders_list.is_empty() {
        let index = task.custom_uploader_index.clamp(0, config.custom_uploaders_list.len() as i32 - 1);
        config.custom_image_uploader_selected = index;
        config.custom_text_uploader_selected = index;
        config.custom_file_uploader_selected = index;
        config.custom_url_shortener_selected = index;
        config.custom_url_sharing_service_selected = index;
    }
    config
}

/// Which jobs delete their file after the upload (`WorkerTask.ThreadDoWork` deletes `Info.FilePath`): only the
/// capture's own saved file, `TaskJob::Job`, which the clipboard image path also uses. Files the user picked
/// themselves — Upload file, Upload folder, command line files (`TaskJob::FileUpload`) — are kept even with the
/// task set: a deliberate safety decision recorded in
/// [issue #135](https://github.com/ShareX/ShareX-Rust/issues/135), which a lead can flip here by adding the file
/// upload arm back (the legacy deletes those too, with `UseAfterCaptureTasksDuringFileUpload`).
fn deletes_file_after_upload(job: TaskJob, task: &TaskSettings) -> bool {
    job == TaskJob::Job && task.after_capture_job.contains(AfterCaptureTasks::DeleteFile)
}

/// `UploadInfoParser.Parse`: `$result`, `$url`, `$shorturl`, `$thumbnailurl`, `$deletionurl`, `$filename`,
/// `$filenamenoext`, `$filepath`, `$folderpath`, `$foldername`, `$thumbnailfilename`, `$thumbnailfilenamenoext`
/// and `$uploadtime`, after the name parser.
pub fn parse_upload_info(pattern: &str, item: &TaskItem, result: &UploadResult, upload_ms: u128) -> String {
    let mut out = sharex_core::name_parser::NameParser::parse_with(sharex_core::name_parser::NameParserType::Text, pattern);
    let file_path = item.file_path.as_ref().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    let mut best = result.best_url().to_string();
    if best.is_empty() {
        best = file_path.clone();
    }
    let stem = |p: &str| std::path::Path::new(p).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let name = |p: &str| std::path::Path::new(p).file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let folder = item.file_path.as_ref().and_then(|p| p.parent()).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    let thumb = item.thumbnail_file.as_ref().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    for (k, v) in [
        ("$result", best),
        ("$url", result.url.clone()),
        ("$shorturl", result.shortened_url.clone()),
        ("$thumbnailurl", result.thumbnail_url.clone()),
        ("$deletionurl", result.deletion_url.clone()),
        ("$filenamenoext", stem(&item.file_name)),
        ("$filename", item.file_name.clone()),
        ("$filepath", file_path),
        ("$folderpath", folder.clone()),
        ("$foldername", name(&folder)),
        ("$thumbnailfilenamenoext", stem(&thumb)),
        ("$thumbnailfilename", name(&thumb)),
        ("$uploadtime", upload_ms.to_string()),
    ] {
        out = out.replace(k, &v);
    }
    out
}

/// What a task sends.
pub enum Payload {
    Data(DataKind, Arc<[u8]>),
    /// A URL to shorten (`TaskJob.ShortenURL`).
    ShortenUrl(String),
}

/// Uploads the data of a task and finishes it (`DoUploadJob`). `job` is the task's `TaskJob`, and `file_path`
/// the file the data came from (`Info.FilePath`): with the after capture `DeleteFile` task it is removed after a
/// successful upload, and `deletes_file_after_upload` decides which jobs that is.
pub fn start(item_id: u64, payload: Payload, job: TaskJob, task: TaskSettings, file_path: Option<PathBuf>, metadata: TaskMetadata, cx: &mut App) {
    let kind = match &payload {
        Payload::Data(k, _) => *k,
        Payload::ShortenUrl(_) => DataKind::File,
    };
    let shorten_only = matches!(payload, Payload::ShortenUrl(_));
    // The file to delete after the upload, captured now: the one the data came from, never a path a Save with
    // dialog writes into the task later.
    let delete_file = if deletes_file_after_upload(job, &task) { file_path } else { None };
    let state = AppState::get(cx);
    let destinations = destinations(&task);
    let config = config_for(&task, &state.uploaders);
    let host = if shorten_only { sharex_uploaders::shortener_name(&destinations) } else { sharex_uploaders::host_name(&destinations, kind) };
    let progress: Arc<Mutex<Option<Progress>>> = Arc::new(Mutex::new(None));
    let cancel = Arc::new(AtomicBool::new(false));
    let job = Job {
        progress: Some({
            let p = progress.clone();
            Arc::new(move |pr| *p.lock().unwrap() = Some(pr))
        }),
        cancel: cancel.clone(),
        proxy: None,
    };
    let file_name = AppState::get(cx).tasks.iter().find(|t| t.id == item_id).map(|t| t.file_name.clone()).unwrap_or_default();
    let file_name = if task.upload().file_upload_replace_problematic_characters { replace_reserved(&file_name) } else { file_name };
    if let Some(t) = AppState::get_mut(cx).tasks.iter_mut().find(|t| t.id == item_id) {
        t.status = TaskStatus::Working;
        t.upload_cancel = Some(cancel);
        t.host = host.clone();
    }
    crate::main_window::refresh(cx);

    let after = task.after_upload_job;
    let advanced = task.advanced();
    let upload_settings = task.upload();
    let interaction: Arc<dyn sharex_uploaders::Interaction> = Arc::new(sharex_uploaders::NoInteraction);
    let work = cx.background_executor().spawn(async move {
        let started = std::time::Instant::now();
        let mut result = match payload {
            Payload::Data(kind, data) => sharex_uploaders::upload(&job, &config, &destinations, kind, data, &file_name, &interaction),
            Payload::ShortenUrl(url) => sharex_uploaders::UploadResult { url, ..Default::default() },
        };
        let elapsed = started.elapsed().as_millis();
        if !job.is_cancelled() && !result.url.is_empty() && !shorten_only {
            if upload_settings.url_regex_replace {
                if let Ok(re) = fancy_regex::Regex::new(&upload_settings.url_regex_replace_pattern) {
                    result.url = re.replace_all(&result.url, upload_settings.url_regex_replace_replacement.as_str()).into_owned();
                }
            }
            if advanced.result_force_https {
                result.force_https();
            }
            let auto_shorten = advanced.auto_shorten_url_length > 0 && result.url.chars().count() > advanced.auto_shorten_url_length as usize;
            if after.contains(AfterUploadTasks::UseURLShortener) || auto_shorten {
                let short = sharex_uploaders::shorten_url(&job, &config, &destinations, &result.url, &interaction);
                result.shortened_url = short.shortened_url;
                result.errors.extend(short.errors);
            }
        }
        if shorten_only && !job.is_cancelled() {
            let short = sharex_uploaders::shorten_url(&job, &config, &destinations, &result.url, &interaction);
            result.shortened_url = short.shortened_url;
            result.errors.extend(short.errors);
        }
        (result, elapsed, job.is_cancelled())
    });
    // Show the progress while uploading.
    let poll = progress.clone();
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(Duration::from_millis(150)).await;
            let p = *poll.lock().unwrap();
            let running = cx
                .update(|cx| {
                    let state = AppState::get_mut(cx);
                    let Some(t) = state.tasks.iter_mut().find(|t| t.id == item_id) else { return false };
                    if t.status != TaskStatus::Working {
                        return false;
                    }
                    if p.is_some() && t.progress.map(|x| x.position) != p.map(|x| x.position) {
                        t.progress = p;
                        crate::main_window::refresh(cx);
                    }
                    true
                });
            if !running {
                break;
            }
        }
    })
    .detach();
    cx.spawn(async move |cx| {
        let (result, elapsed, cancelled) = work.await;
        let _ = cx.update(|cx| finish(item_id, result, elapsed, cancelled, after, advanced, delete_file, host, metadata, cx));
    })
    .detach();
}

/// `WorkerTask.ReplaceReservedCharacters`-like file names: characters that break URLs become `_`.
fn replace_reserved(name: &str) -> String {
    name.chars().map(|c| if c.is_ascii_alphanumeric() || "-._~".contains(c) { c } else { '_' }).collect()
}

/// Whether the upload succeeded: the condition the after upload jobs also need (`DoAfterUploadJobs` runs when
/// the result is not an error and there is a URL, unless none was expected), and never a stopped upload.
fn upload_succeeded(cancelled: bool, result: &UploadResult, url: &str) -> bool {
    !cancelled && !result.is_error() && (!url.is_empty() || !result.is_url_expected)
}

/// Deletes the task's file once the upload finishes (`File.Delete(Info.FilePath)` in `ThreadDoWork`). The legacy
/// deletes the file whatever the upload result; here it is only removed after a successful upload, and the file
/// is kept — logged, so the reason is visible — when it did not. Returns whether the file was removed.
fn delete_file_after_upload(file: Option<&Path>, succeeded: bool) -> bool {
    let Some(file) = file else { return false };
    if !succeeded {
        log::info!("File kept, the upload did not succeed: {}", file.display());
        return false;
    }
    remove_file(file)
}

/// Removes the task's file. A missing file is not an error, like the legacy `File.Exists` check: false is
/// returned and nothing is removed.
fn remove_file(path: &Path) -> bool {
    match std::fs::remove_file(path) {
        Ok(()) => {
            log::info!("File deleted: {}", path.display());
            true
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
        Err(e) => {
            log::warn!("deleting {} failed: {e}", path.display());
            false
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn finish(
    item_id: u64,
    result: UploadResult,
    elapsed: u128,
    cancelled: bool,
    after: AfterUploadTasks,
    advanced: sharex_core::settings::TaskSettingsAdvanced,
    delete_file: Option<PathBuf>,
    host: String,
    metadata: TaskMetadata,
    cx: &mut App,
) {
    let Some(item) = AppState::get_mut(cx).tasks.iter_mut().find(|t| t.id == item_id) else { return };
    item.progress = None;
    item.upload_cancel = None;
    let url = result.best_url().to_string();
    if cancelled {
        item.status = TaskStatus::Stopped;
    } else {
        item.url = (!result.url.is_empty()).then(|| result.url.clone());
        item.thumbnail_url = (!result.thumbnail_url.is_empty()).then(|| result.thumbnail_url.clone());
        item.deletion_url = (!result.deletion_url.is_empty()).then(|| result.deletion_url.clone());
        item.shortened_url = (!result.shortened_url.is_empty()).then(|| result.shortened_url.clone());
        if result.is_error() {
            item.status = TaskStatus::Failed;
            item.error = Some(result.errors_text());
            log::warn!("upload failed: {}", result.errors.first().cloned().unwrap_or_default());
        } else {
            item.status = TaskStatus::Completed;
        }
    }
    // The task's file is only deleted after a successful upload, the same condition the after upload jobs use.
    let succeeded = upload_succeeded(cancelled, &result, &url);
    let item = item.clone();
    delete_file_after_upload(delete_file.as_deref(), succeeded);
    if cancelled {
        crate::main_window::refresh(cx);
        return;
    }
    if succeeded {
        if after.contains(AfterUploadTasks::CopyURLToClipboard) {
            let text = if advanced.clipboard_content_format.is_empty() { url.clone() } else { parse_upload_info(&advanced.clipboard_content_format, &item, &result, elapsed) };
            if !text.is_empty() {
                let _ = crate::tasks::copy_text(&text);
            }
        }
        if after.contains(AfterUploadTasks::OpenURL) {
            let target = if advanced.open_url_format.is_empty() { url.clone() } else { parse_upload_info(&advanced.open_url_format, &item, &result, elapsed) };
            if !target.is_empty() {
                sharex_core::shell::open_url(&target);
            }
        }
    }
    let kind = match item.data_kind {
        DataKind::Image => "Image",
        DataKind::Text => "Text",
        DataKind::File => "File",
    };
    crate::tasks::add_to_history(&item, kind, &host, &metadata, cx);
    if result.is_error() {
        crate::main_window::show_message(&result.errors.first().cloned().unwrap_or_default(), cx);
    }
    crate::main_window::refresh(cx);
}

/// `TaskManager.StopAllTasks`: stops the running uploads.
pub fn stop_all(cx: &mut App) {
    for t in &AppState::get(cx).tasks {
        if let Some(c) = &t.upload_cancel {
            c.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A real file, like a saved screenshot.
    fn temp_file(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("sharex-upload-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join(name);
        std::fs::write(&file, b"png").unwrap();
        file
    }

    /// A task with a file, like one that saved a screenshot.
    fn task_item(file_path: Option<PathBuf>) -> TaskItem {
        TaskItem {
            id: 1,
            file_name: file_path.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            file_path,
            url: None,
            status: TaskStatus::Completed,
            error: None,
            image: None,
            thumbnail_file: None,
            started: chrono::Local::now(),
            data_kind: DataKind::Image,
            host: String::new(),
            thumbnail_url: None,
            deletion_url: None,
            shortened_url: None,
            progress: None,
            upload_cancel: None,
        }
    }

    #[test]
    fn only_the_capture_job_deletes_its_file() {
        let mut task = TaskSettings::default();
        task.after_capture_job = AfterCaptureTasks::DeleteFile;
        // Only the capture's own file is deleted; uploads of files the user picked keep them (issue #135).
        assert!(deletes_file_after_upload(TaskJob::Job, &task));
        assert!(!deletes_file_after_upload(TaskJob::FileUpload, &task));
        assert!(!deletes_file_after_upload(TaskJob::TextUpload, &task));
        assert!(!deletes_file_after_upload(TaskJob::ShortenURL, &task));
    }

    #[test]
    fn the_delete_file_task_needs_the_flag() {
        let task = TaskSettings::default();
        assert!(!deletes_file_after_upload(TaskJob::Job, &task));
    }

    #[test]
    fn the_upload_must_succeed_for_the_file_to_be_deleted() {
        let url = "https://example.com/shot.png";
        let ok = UploadResult { url: url.into(), ..Default::default() };
        assert!(upload_succeeded(false, &ok, url));
        // An error keeps the file.
        let failed = UploadResult::error("upload failed");
        assert!(failed.is_error());
        assert!(!upload_succeeded(false, &failed, ""));
        // A stopped upload keeps the file.
        assert!(!upload_succeeded(true, &ok, url));
        // An empty URL with no errors keeps the file: the delete uses the condition of the after upload jobs.
        let no_url = UploadResult::default();
        assert!(!no_url.is_error());
        assert!(!upload_succeeded(false, &no_url, ""));
        let file = temp_file("no-url.png");
        assert!(!delete_file_after_upload(Some(&file), upload_succeeded(false, &no_url, "")));
        assert!(file.exists());
        // An upload that never promised a URL can still delete.
        let not_expected = UploadResult { is_url_expected: false, ..Default::default() };
        assert!(upload_succeeded(false, &not_expected, ""));
    }

    #[test]
    fn a_successful_upload_deletes_the_file() {
        let file = temp_file("shot.png");
        assert!(delete_file_after_upload(Some(&file), true));
        assert!(!file.exists());
        // A task that saved nothing has no file to delete.
        assert!(!delete_file_after_upload(None, true));
    }

    #[test]
    fn the_save_dialog_file_is_never_deleted() {
        // The delete target is the file the uploaded data came from, captured when the upload starts...
        let uploaded_from = temp_file("saved.png");
        // ...not the path a Save with dialog writes into the task afterwards.
        let dialog_wrote = temp_file("dialog.png");
        let mut item = task_item(Some(uploaded_from.clone()));
        let captured = item.file_path.clone();
        item.file_path = Some(dialog_wrote.clone());
        assert!(delete_file_after_upload(captured.as_deref(), true));
        assert!(!uploaded_from.exists());
        assert!(dialog_wrote.exists());
        assert_eq!(item.file_path.as_deref(), Some(dialog_wrote.as_path()));
    }

    #[test]
    fn after_the_delete_the_history_record_still_holds_the_path() {
        // `finish` deletes the captured path, never the task's own record: the history item keeps the path of
        // the deleted file, like the legacy `Info.FilePath`.
        let file = temp_file("history.png");
        let item = task_item(Some(file.clone()));
        let captured = item.file_path.clone();
        assert!(delete_file_after_upload(captured.as_deref(), true));
        assert!(!file.exists());
        assert_eq!(item.file_path.as_deref(), Some(file.as_path()));
    }

    #[test]
    fn a_failed_upload_keeps_the_file_and_says_why() {
        struct Kept;
        static LOG: Mutex<Vec<String>> = Mutex::new(Vec::new());
        impl log::Log for Kept {
            fn enabled(&self, _: &log::Metadata) -> bool { true }
            fn log(&self, record: &log::Record) {
                if record.level() == log::Level::Info { LOG.lock().unwrap().push(record.args().to_string()); }
            }
            fn flush(&self) {}
        }
        let _ = log::set_boxed_logger(Box::new(Kept));
        log::set_max_level(log::LevelFilter::Info);
        let file = temp_file("kept.png");
        assert!(!delete_file_after_upload(Some(&file), false));
        assert!(file.exists());
        assert!(LOG.lock().unwrap().iter().any(|m| m.contains("File kept") && m.contains("kept.png")));
    }

    #[test]
    fn removing_a_missing_file_is_not_an_error() {
        let file = temp_file("missing.png");
        assert!(remove_file(&file));
        assert!(!file.exists());
        // The legacy checks `File.Exists` first: nothing is removed and no error is raised.
        assert!(!remove_file(&file));
    }
}
