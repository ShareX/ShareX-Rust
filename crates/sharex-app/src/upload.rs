//! Uploading in a task (`WorkerTask.DoUploadJob` and `DoAfterUploadJobs`): the upload runs on a background thread
//! with its progress shown in the task list; afterwards the URL is shortened, copied and opened as configured and
//! the task is recorded in the history.

use crate::state::AppState;
use crate::tasks::TaskItem;
use gpui::App;
use sharex_core::settings::{ApplicationConfig, TaskSettings};
use sharex_core::task_helpers::TaskMetadata;
use sharex_core::{AfterUploadTasks, TaskStatus};
use sharex_uploaders::{DataKind, Destinations, Job, Progress, UploadResult, UploadersConfig};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// The proxy a job sends through (`HttpClientFactory` applying `HelpersOptions.CurrentProxy`):
/// the `ProxySettings` of `ApplicationConfig`, resolved per request.
pub fn job_proxy(config: &ApplicationConfig) -> Option<sharex_uploaders::http::ProxySettings> {
    Some(sharex_uploaders::http::ProxySettings {
        method: config.other_str("ProxySettings.ProxyMethod"),
        host: config.other_str("ProxySettings.Host"),
        port: config.other_i64("ProxySettings.Port", 0),
        username: config.other_str("ProxySettings.Username"),
        password: config.other_str("ProxySettings.Password"),
    })
}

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

/// Uploads the data of a task and finishes it (`DoUploadJob`).
/// What a task sends.
pub enum Payload {
    Data(DataKind, Arc<[u8]>),
    /// A URL to shorten (`TaskJob.ShortenURL`).
    ShortenUrl(String),
    /// A file to download into `path` and then upload (`TaskJob.DownloadUpload`).
    Download { url: String, path: std::path::PathBuf, kind: DataKind },
}

pub fn start(item_id: u64, payload: Payload, task: TaskSettings, metadata: TaskMetadata, cx: &mut App) {
    let kind = match &payload {
        Payload::Data(k, _) | Payload::Download { kind: k, .. } => *k,
        Payload::ShortenUrl(_) => DataKind::File,
    };
    let shorten_only = matches!(payload, Payload::ShortenUrl(_));
    let state = AppState::get(cx);
    let destinations = destinations(&task);
    let config = config_for(&task, &state.uploaders);
    let host = if shorten_only { sharex_uploaders::shortener_name(&destinations) } else { sharex_uploaders::host_name(&destinations, kind) };
    let proxy = job_proxy(&state.config);
    let progress: Arc<Mutex<Option<Progress>>> = Arc::new(Mutex::new(None));
    let cancel = Arc::new(AtomicBool::new(false));
    let job = Job {
        progress: Some({
            let p = progress.clone();
            Arc::new(move |pr| *p.lock().unwrap() = Some(pr))
        }),
        cancel: cancel.clone(),
        proxy,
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
        // A downloaded image, for the task thumbnail.
        let mut downloaded_image = None;
        let mut result = match payload {
            Payload::Data(kind, data) => sharex_uploaders::upload(&job, &config, &destinations, kind, data, &file_name, &interaction),
            Payload::ShortenUrl(url) => sharex_uploaders::UploadResult { url, ..Default::default() },
            Payload::Download { url, path, kind } => {
                let downloaded = sharex_uploaders::http::download_file(&job, &url, &path).and_then(|_| Ok(std::fs::read(&path)?));
                match downloaded {
                    Ok(data) => {
                        if kind == DataKind::Image {
                            downloaded_image = image::load_from_memory(&data).ok().map(|i| Arc::new(i.to_rgba8()));
                        }
                        sharex_uploaders::upload(&job, &config, &destinations, kind, Arc::from(data), &file_name, &interaction)
                    }
                    Err(e) => {
                        let message = sharex_l10n::tr(sharex_l10n::main::UploadManager_DownloadAndUploadFile_Download_failed).replace("{0}", &e.to_string());
                        UploadResult { errors: if job.is_cancelled() { Vec::new() } else { vec![message] }, ..Default::default() }
                    }
                }
            }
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
        (result, elapsed, job.is_cancelled(), downloaded_image)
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
        let (result, elapsed, cancelled, downloaded_image) = work.await;
        let _ = cx.update(|cx| {
            if let Some(image) = downloaded_image {
                if let Some(t) = AppState::get_mut(cx).tasks.iter_mut().find(|t| t.id == item_id) {
                    t.image.get_or_insert(image);
                }
            }
            finish(item_id, result, elapsed, cancelled, after, advanced, host, metadata, cx)
        });
    })
    .detach();
}

/// `WorkerTask.ReplaceReservedCharacters`-like file names: characters that break URLs become `_`.
fn replace_reserved(name: &str) -> String {
    name.chars().map(|c| if c.is_ascii_alphanumeric() || "-._~".contains(c) { c } else { '_' }).collect()
}

#[allow(clippy::too_many_arguments)]
fn finish(
    item_id: u64,
    result: UploadResult,
    elapsed: u128,
    cancelled: bool,
    after: AfterUploadTasks,
    advanced: sharex_core::settings::TaskSettingsAdvanced,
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
    use serde_json::Value;

    #[test]
    fn job_proxy_reads_the_settings() {
        // As the settings window saves them (the method is the enum's name) and legacy files carry them.
        let config: ApplicationConfig =
            serde_json::from_str(r#"{"ProxySettings":{"ProxyMethod":"Manual","Host":"proxy.local","Port":8080,"Username":"user","Password":"pass"}}"#).unwrap();
        let settings = job_proxy(&config).unwrap();
        assert_eq!(settings.method, "Manual");
        assert_eq!(settings.host, "proxy.local");
        assert_eq!(settings.port, 8080);
        assert_eq!(settings.username, "user");
        assert_eq!(settings.password, "pass");
        assert_eq!(settings.url_for("https://example.com/x").as_deref(), Some("http://user:pass@proxy.local:8080"));
    }

    #[test]
    fn job_proxy_follows_the_settings_window_writes() {
        let mut config = ApplicationConfig::default();
        config.set_other("ProxySettings.ProxyMethod", Value::String("Manual".into()));
        config.set_other("ProxySettings.Host", Value::String("proxy.local".into()));
        config.set_other("ProxySettings.Port", Value::from(3128));
        assert_eq!(job_proxy(&config).unwrap().url_for("https://example.com/x").as_deref(), Some("http://proxy.local:3128"));
    }

    #[test]
    fn job_proxy_without_settings_sends_direct() {
        // A first run carries no ProxySettings at all: the method defaults to Manual, whose empty
        // host is not a valid proxy, so every request goes direct.
        let settings = job_proxy(&ApplicationConfig::default()).unwrap();
        assert_eq!(settings.method, "");
        assert_eq!(settings.url_for("https://example.com/x"), None);
    }
}
