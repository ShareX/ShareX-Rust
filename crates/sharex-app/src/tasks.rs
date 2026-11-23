//! Capture tasks (`WorkerTask`): after a capture, the after capture tasks run in ShareX's order and the
//! result is listed in the main window.

use crate::state::AppState;
use gpui::App;
use sharex_core::settings::TaskSettings;
use sharex_core::task_helpers::{self, ExistingFile, TaskMetadata};
use sharex_core::{AfterCaptureTasks, ImageFormat, TaskJob, TaskStatus};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// A task listed in the main window.
#[derive(Clone)]
pub struct TaskItem {
    pub id: u64,
    pub file_name: String,
    pub file_path: Option<PathBuf>,
    pub url: Option<String>,
    pub status: TaskStatus,
    pub error: Option<String>,
    /// The captured image, for the thumbnail and the task actions.
    pub image: Option<Arc<image::RgbaImage>>,
    pub thumbnail_file: Option<PathBuf>,
    pub started: chrono::DateTime<chrono::Local>,
    pub data_kind: sharex_uploaders::DataKind,
    /// The uploader's name, for the history.
    pub host: String,
    pub thumbnail_url: Option<String>,
    pub deletion_url: Option<String>,
    pub shortened_url: Option<String>,
    /// Upload progress while uploading, and the flag that stops the upload.
    pub progress: Option<sharex_uploaders::Progress>,
    pub upload_cancel: Option<Arc<std::sync::atomic::AtomicBool>>,
    /// The full upload response (`TaskInfo.Result`), for inspecting in the Response window.
    pub upload_result: Option<sharex_uploaders::UploadResult>,
}

fn image_format(f: ImageFormat) -> image::ImageFormat {
    match f {
        ImageFormat::JPEG => image::ImageFormat::Jpeg,
        ImageFormat::WEBP => image::ImageFormat::WebP,
        ImageFormat::GIF => image::ImageFormat::Gif,
        ImageFormat::BMP => image::ImageFormat::Bmp,
        ImageFormat::PNG => image::ImageFormat::Png,
    }
}

pub use sharex_core::clipboard::{copy_file, copy_image, copy_text};
pub use sharex_core::shell::{open_path, show_in_explorer};

/// Runs the after capture tasks for a captured image (`WorkerTask.DoAfterCaptureJobs` and `DoFileJobs`).
pub fn run_capture_task(image: image::RgbaImage, metadata: TaskMetadata, task: TaskSettings, cx: &mut App) {
    let jobs = task.after_capture_job;
    if jobs.contains(AfterCaptureTasks::AnnotateImage) {
        // `TaskHelpers.AnnotateImage`: the editor opens in task mode and the task continues with the result.
        let options = task.image_editor_options();
        let mut rest = task.clone();
        rest.after_capture_job.set(AfterCaptureTasks::AnnotateImage, false);
        let config = sharex_editor::EditorConfig {
            show_file_menu: false,
            on_options: Some(crate::jobs::editor_options_saver(Some(task.clone()))),
            services: crate::jobs::editor_services(&task),
            ..Default::default()
        };
        let result = sharex_editor::open_editor_task(image, options, config, cx, move |edited, cx| {
            if let Some(edited) = edited {
                run_capture_task(edited, metadata, rest, cx);
            }
        });
        if let Err(e) = result {
            log::error!("opening the editor failed: {e:#}");
        }
        return;
    }
    let skipped = [
        AfterCaptureTasks::ShowQuickTaskMenu,
        AfterCaptureTasks::ShowAfterCaptureWindow,
        AfterCaptureTasks::BeautifyImage,
        AfterCaptureTasks::AddImageEffects,
        AfterCaptureTasks::OpenInPhotoEditor,
        AfterCaptureTasks::PinToScreen,
        AfterCaptureTasks::SendImageToPrinter,
        AfterCaptureTasks::PerformActions,
        AfterCaptureTasks::AnalyzeImage,
        AfterCaptureTasks::ScanQRCode,
        AfterCaptureTasks::DoOCR,
        AfterCaptureTasks::ShowBeforeUploadWindow,
    ];
    for flag in skipped {
        if jobs.contains(flag) {
            log::warn!("after capture task {} is not ported yet", sharex_core::AfterCaptureTasks::name_of(flag));
        }
    }

    let id = {
        let state = AppState::get_mut(cx);
        let id = state.next_task_id;
        state.next_task_id += 1;
        id
    };
    let mut item = TaskItem {
        id,
        file_name: String::new(),
        file_path: None,
        url: None,
        status: TaskStatus::Working,
        error: None,
        image: Some(Arc::new(image.clone())),
        thumbnail_file: None,
        started: chrono::Local::now(),
        data_kind: sharex_uploaders::DataKind::Image,
        host: String::new(),
        thumbnail_url: None,
        deletion_url: None,
        shortened_url: None,
        progress: None,
        upload_cancel: None,
        upload_result: None,
    };
    let metadata = TaskMetadata { image_size: Some((image.width(), image.height())), ..metadata };

    if jobs.contains(AfterCaptureTasks::CopyImageToClipboard) {
        if let Err(e) = copy_image(&image) {
            log::error!("copying the image failed: {e:#}");
        }
    }

    let image_settings = task.image();
    let uploads = jobs.contains(AfterCaptureTasks::UploadImageToHost);
    let saves = uploads
        || jobs.contains(AfterCaptureTasks::SaveImageToFile)
        || jobs.contains(AfterCaptureTasks::SaveImageToFileWithDialog)
        || jobs.contains(AfterCaptureTasks::SaveThumbnailImageToFile);
    let mut encoded = None;
    if saves {
        let auto_jpeg = (image_settings.image_auto_use_jpeg && image_settings.image_format != ImageFormat::JPEG)
            .then_some(image_settings.image_auto_use_jpeg_size.max(0) as u64);
        match sharex_imaging::prepare_image(&image, image_format(image_settings.image_format), image_settings.image_jpeg_quality.clamp(1, 100) as u8, auto_jpeg) {
            Ok(e) => encoded = Some(e),
            Err(e) => item.error = Some(format!("{e:#}")),
        }
    }
    let state = AppState::get_mut(cx);
    let extension = encoded.as_ref().map(|e| e.extension()).unwrap_or("png");
    item.file_name = task_helpers::get_file_name(&mut state.config, &task, Some(extension), &metadata);

    if let Some(encoded) = &encoded {
        if jobs.contains(AfterCaptureTasks::SaveImageToFile) {
            let folder = task_helpers::get_screenshots_folder(&state.paths, &state.config, &task, &metadata);
            match task_helpers::handle_exists_file(folder.join(&item.file_name), image_settings.file_exist_action) {
                // The "file exists" dialog is not ported yet; a unique name is used instead of asking.
                ExistingFile::Use(path) | ExistingFile::Ask(path) => {
                    let path = if path.exists() && image_settings.file_exist_action == sharex_core::FileExistAction::Ask {
                        task_helpers::unique_file_path(&path)
                    } else {
                        path
                    };
                    match write_file(&path, &encoded.bytes) {
                        Ok(()) => {
                            log::info!("Image saved to file: {}", path.display());
                            item.file_path = Some(path);
                        }
                        Err(e) => item.error = Some(format!("{e:#}")),
                    }
                }
                ExistingFile::Cancel => {}
            }
        }
        if jobs.contains(AfterCaptureTasks::SaveThumbnailImageToFile) {
            let (folder, name) = match &item.file_path {
                Some(p) => (p.parent().map(Path::to_path_buf).unwrap_or_default(), p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()),
                None => (task_helpers::get_screenshots_folder(&state.paths, &state.config, &task, &metadata), item.file_name.clone()),
            };
            item.thumbnail_file = create_thumbnail(&image, &folder, &name, &task);
        }
    }

    if let Some(path) = item.file_path.clone() {
        if jobs.contains(AfterCaptureTasks::CopyFileToClipboard) {
            let _ = copy_file(&path);
        } else if jobs.contains(AfterCaptureTasks::CopyFilePathToClipboard) {
            let _ = copy_text(&path.to_string_lossy());
        } else if jobs.contains(AfterCaptureTasks::CopyFolderPathToClipboard) {
            let _ = copy_text(&path.parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default());
        }
        if jobs.contains(AfterCaptureTasks::ShowInExplorer) {
            show_in_explorer(&path);
        }
    }

    item.status = if item.error.is_some() { TaskStatus::Failed } else { TaskStatus::Completed };
    let upload_data: Option<Arc<[u8]>> = (uploads && item.error.is_none()).then(|| encoded.as_ref().map(|e| Arc::from(e.bytes.clone()))).flatten();
    let save_dialog = jobs.contains(AfterCaptureTasks::SaveImageToFileWithDialog).then(|| encoded.map(|e| e.bytes)).flatten();
    AppState::get_mut(cx).tasks.push(item.clone());
    let upload_data_was_none = upload_data.is_none();
    match upload_data {
        Some(data) => crate::upload::start(
            id,
            crate::upload::Payload::Data(sharex_uploaders::DataKind::Image, data),
            // The capture job (`TaskJob.Job`).
            TaskJob::Job,
            task.clone(),
            // The file the uploaded data came from, captured now: the path a Save with dialog writes into the
            // task later is never deleted.
            item.file_path.clone(),
            metadata.clone(),
            cx,
        ),
        None => {
            // The legacy deletes the saved file even when nothing is uploaded; it is kept here, and said so
            // (issue #135).
            if jobs.contains(AfterCaptureTasks::DeleteFile) {
                if let Some(path) = &item.file_path {
                    log::info!("File kept, nothing was uploaded: {}", path.display());
                }
            }
            add_to_history(&item, "Image", "", &metadata, cx);
            crate::main_window::refresh(cx);
            // With Save with dialog the task completes once the file is saved, or the dialog is cancelled.
            if save_dialog.is_none() {
                notify_capture_done(&item, &task, cx);
            }
        }
    }

    if let Some(bytes) = save_dialog {
        let notify = upload_data_was_none.then(|| task.clone());
        let dir = item.file_path.as_ref().and_then(|p| p.parent().map(Path::to_path_buf)).unwrap_or_else(|| AppState::get(cx).screenshots_folder());
        let _ = std::fs::create_dir_all(&dir);
        let receiver = cx.prompt_for_new_path(&dir, Some(&item.file_name));
        cx.spawn(async move |cx| {
            if let Ok(Ok(Some(path))) = receiver.await {
                match write_file(&path, &bytes) {
                    Ok(()) => {
                        let _ = cx.update(|cx| {
                            if let Some(t) = AppState::get_mut(cx).tasks.iter_mut().find(|t| t.id == id) {
                                t.file_path = Some(path);
                            }
                            crate::main_window::refresh(cx);
                        });
                    }
                    // With an upload the task's status is the upload's, so a failed save is only logged.
                    Err(e) if !upload_data_was_none => log::error!("saving failed: {e:#}"),
                    Err(e) => {
                        log::error!("saving failed: {e:#}");
                        cx.update(|cx| {
                            if let Some(t) = AppState::get_mut(cx).tasks.iter_mut().find(|t| t.id == id) {
                                t.error = Some(format!("{e:#}"));
                                t.status = TaskStatus::Failed;
                            }
                            crate::main_window::refresh(cx);
                        });
                    }
                }
            }
            if let Some(task) = notify {
                cx.update(|cx| {
                    if let Some(item) = AppState::get(cx).tasks.iter().find(|t| t.id == id).cloned() {
                        notify_capture_done(&item, &task, cx);
                    }
                });
            }
        })
        .detach();
    }
}

/// The notification of a capture task that uploaded nothing (`TaskManager.Task_TaskCompleted`): the saved file and
/// the image, or the error. An image that was neither saved nor uploaded, such as one only copied to the
/// clipboard, still gets a notification showing the image.
fn notify_capture_done(item: &TaskItem, task: &TaskSettings, cx: &mut App) {
    let general = task.general();
    if let Some(error) = &item.error {
        crate::notification::show_task_error(&general, error, cx);
        return;
    }
    let file = item.file_path.as_ref().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    let format = task.advanced().balloon_tip_content_format;
    let text = if file.is_empty() || format.is_empty() {
        file
    } else {
        crate::upload::parse_upload_info(&format, item, &sharex_uploaders::UploadResult::default(), 0)
    };
    let result = crate::notification::TaskResult { text, url: None, file_path: item.file_path.clone(), image: item.image.clone() };
    crate::notification::show_task_completed(&general, result, cx);
}

fn write_file(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, bytes)?;
    Ok(())
}

/// `TaskHelpers.CreateThumbnail`: a JPEG at most `ThumbnailWidth` x `ThumbnailHeight`, named `<name>-thumbnail.jpg`.
fn create_thumbnail(image: &image::RgbaImage, folder: &Path, file_name: &str, task: &TaskSettings) -> Option<PathBuf> {
    let s = task.image();
    let (tw, th) = (s.thumbnail_width.max(0) as u32, s.thumbnail_height.max(0) as u32);
    if tw == 0 && th == 0 {
        return None;
    }
    if s.thumbnail_check_size && !(image.width() > tw && image.height() > th) {
        return None;
    }
    let (w, h) = (image.width() as f32, image.height() as f32);
    let scale = match (tw, th) {
        (0, th) => th as f32 / h,
        (tw, 0) => tw as f32 / w,
        (tw, th) => (tw as f32 / w).min(th as f32 / h),
    };
    let (nw, nh) = (((w * scale).round() as u32).max(1), ((h * scale).round() as u32).max(1));
    let thumb = image::imageops::resize(image, nw, nh, image::imageops::FilterType::CatmullRom);
    let stem = Path::new(file_name).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let path = folder.join(format!("{stem}{}.jpg", s.thumbnail_name));
    let bytes = sharex_imaging::encode(&thumb, image::ImageFormat::Jpeg, 90).ok()?;
    write_file(&path, &bytes).ok()?;
    Some(path)
}

/// Records a finished task in `History.db` (`TaskManager` with `HistorySaveTasks`), on a background thread.
pub fn add_to_history(item: &TaskItem, kind: &str, host: &str, metadata: &TaskMetadata, cx: &mut App) {
    add_to_history_with_tags(item, kind, host, metadata, &[], cx);
}

/// Same as [`add_to_history`], additionally attaching extra key-value tags (such as R008 §3.8 route and
/// instance metadata) without changing the `History.db` schema.
pub fn add_to_history_with_tags(
    item: &TaskItem,
    kind: &str,
    host: &str,
    metadata: &TaskMetadata,
    extra_tags: &[(String, String)],
    cx: &mut App,
) {
    let state = AppState::get(cx);
    if !state.config.history_save_tasks || state.paths.sandbox {
        return;
    }
    let url = item.url.clone().unwrap_or_default();
    let file_path = item.file_path.as_ref().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    // Only tasks with a result (URL or file) are recorded; with `HistoryCheckURL` only uploads.
    if (url.is_empty() && file_path.is_empty()) || (state.config.history_check_url && url.is_empty()) {
        return;
    }
    let mut history_item = sharex_history::HistoryItem {
        file_name: item.file_name.clone(),
        file_path,
        date_time: Some(sharex_history::now()),
        kind: kind.to_string(),
        host: host.to_string(),
        url,
        thumbnail_url: item.thumbnail_url.clone().unwrap_or_default(),
        deletion_url: item.deletion_url.clone().unwrap_or_default(),
        shortened_url: item.shortened_url.clone().unwrap_or_default(),
        ..Default::default()
    };
    if let Some(t) = metadata.window_title.clone().filter(|t| !t.is_empty()) {
        history_item.tags.insert("WindowTitle".into(), Some(t));
    }
    if let Some(p) = metadata.process_name.clone().filter(|p| !p.is_empty()) {
        history_item.tags.insert("ProcessName".into(), Some(p));
    }
    for (k, v) in extra_tags {
        if !k.is_empty() && !v.is_empty() {
            history_item.tags.insert(k.clone(), Some(v.clone()));
        }
    }
    let path = state.paths.history_file();
    std::thread::spawn(move || {
        let result = sharex_history::History::open(&path).and_then(|mut h| h.append(std::slice::from_mut(&mut history_item)));
        if let Err(e) = result {
            log::error!("adding to the history failed: {e:#}");
        }
    });
}
