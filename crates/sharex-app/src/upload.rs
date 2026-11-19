//! Uploading in a task (`WorkerTask.DoUploadJob` and `DoAfterUploadJobs`): the upload runs on a background thread
//! with its progress shown in the task list; afterwards the URL is shortened, copied and opened as configured and
//! the task is recorded in the history. With the after capture `DeleteFile` task, the task's file is removed after
//! a successful upload.

use crate::state::AppState;
use crate::tasks::TaskItem;
use gpui::App;
use sharex_core::settings::TaskSettings;
use sharex_core::task_helpers::TaskMetadata;
use sharex_core::{AfterCaptureTasks, AfterUploadTasks, TaskJob, TaskStatus};
use sharex_uploaders::{DataKind, Destinations, Job, Progress, UploadResult, UploadersConfig};
use std::path::Path;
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

/// `WorkerTask.ThreadDoWork`: the jobs that remove the task's file with the after capture `DeleteFile` task —
/// the capture job always, a file upload only with `UseAfterCaptureTasksDuringFileUpload`; text and URL jobs
/// never.
fn deletes_file_after_upload(job: TaskJob, task: &TaskSettings) -> bool {
    let job_deletes = job == TaskJob::Job || (job == TaskJob::FileUpload && task.advanced().use_after_capture_tasks_during_file_upload);
    job_deletes && task.after_capture_job.contains(AfterCaptureTasks::DeleteFile)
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

/// Uploads the data of a task and finishes it (`DoUploadJob`). `job` is the task's `TaskJob`, which decides
/// whether the task's file is deleted after the upload (`ThreadDoWork`).
pub fn start(item_id: u64, payload: Payload, job: TaskJob, task: TaskSettings, metadata: TaskMetadata, cx: &mut App) {
    let kind = match &payload {
        Payload::Data(k, _) => *k,
        Payload::ShortenUrl(_) => DataKind::File,
    };
    let shorten_only = matches!(payload, Payload::ShortenUrl(_));
    // Whether the task's file is deleted after the upload (`AfterCaptureTasks.DeleteFile`).
    let delete_file = deletes_file_after_upload(job, &task);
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

/// The file a task removes after the upload (`File.Delete(Info.FilePath)` in `ThreadDoWork`'s `finally`).
/// The legacy deletes the file whatever the upload result; here it is only removed after a successful upload,
/// so a failed or stopped upload never deletes the only copy. A task that saved nothing has no file to delete.
fn file_to_delete_after_upload<'a>(delete_file: bool, result: &'a UploadResult, path: Option<&'a Path>) -> Option<&'a Path> {
    if delete_file && !result.is_error() { path } else { None }
}

/// Removes the task's file. A missing file is not an error: the legacy checks `File.Exists` first.
fn remove_file(path: &Path) {
    match std::fs::remove_file(path) {
        Ok(()) => log::info!("File deleted: {}", path.display()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => log::warn!("deleting {} failed: {e}", path.display()),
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
    delete_file: bool,
    host: String,
    metadata: TaskMetadata,
    cx: &mut App,
) {
    let Some(item) = AppState::get_mut(cx).tasks.iter_mut().find(|t| t.id == item_id) else { return };
    item.progress = None;
    item.upload_cancel = None;
    if cancelled {
        item.status = TaskStatus::Stopped;
        crate::main_window::refresh(cx);
        return;
    }
    let url = result.best_url().to_string();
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
    let item = item.clone();
    if let Some(path) = file_to_delete_after_upload(delete_file, &result, item.file_path.as_deref()) {
        remove_file(path);
    }
    if !result.is_error() && (!url.is_empty() || !result.is_url_expected) {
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

    #[test]
    fn the_delete_file_task_runs_for_capture_jobs_and_file_uploads() {
        let mut task = TaskSettings::default();
        task.after_capture_job = AfterCaptureTasks::DeleteFile;
        assert!(deletes_file_after_upload(TaskJob::Job, &task));
        // `UseAfterCaptureTasksDuringFileUpload` is on by default.
        assert!(deletes_file_after_upload(TaskJob::FileUpload, &task));
        // Text and URL jobs never delete a file.
        assert!(!deletes_file_after_upload(TaskJob::TextUpload, &task));
        assert!(!deletes_file_after_upload(TaskJob::ShortenURL, &task));
    }

    #[test]
    fn the_delete_file_task_needs_the_flag() {
        let task = TaskSettings::default();
        assert!(!deletes_file_after_upload(TaskJob::Job, &task));
        assert!(!deletes_file_after_upload(TaskJob::FileUpload, &task));
    }

    #[test]
    fn file_upload_delete_needs_use_after_capture_tasks_during_file_upload() {
        let mut task = TaskSettings::default();
        task.after_capture_job = AfterCaptureTasks::DeleteFile;
        let mut advanced = task.advanced();
        advanced.use_after_capture_tasks_during_file_upload = false;
        task.advanced_settings = Some(advanced);
        assert!(!deletes_file_after_upload(TaskJob::FileUpload, &task));
        // The capture job does not depend on the setting.
        assert!(deletes_file_after_upload(TaskJob::Job, &task));
    }

    #[test]
    fn the_file_is_only_deleted_after_a_successful_upload() {
        let path = Path::new("shot.png");
        let ok = UploadResult { url: "https://example.com/shot.png".into(), ..Default::default() };
        let failed = UploadResult::error("upload failed");
        assert_eq!(file_to_delete_after_upload(true, &ok, Some(path)), Some(path));
        assert_eq!(file_to_delete_after_upload(false, &ok, Some(path)), None);
        assert_eq!(file_to_delete_after_upload(true, &failed, Some(path)), None);
        assert_eq!(file_to_delete_after_upload(true, &ok, None), None);
    }

    #[test]
    fn removing_a_missing_file_is_not_an_error() {
        let dir = std::env::temp_dir().join(format!("sharex-upload-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("shot.png");
        std::fs::write(&file, b"png").unwrap();
        remove_file(&file);
        assert!(!file.exists());
        // The legacy checks `File.Exists` first; a missing file is skipped.
        remove_file(&file);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
