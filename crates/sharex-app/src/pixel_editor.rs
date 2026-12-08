//! How ShareX opens the Pixel editor (`TaskHelpers.OpenPixelEditor`): the Tools menu, the `PixelEditor` hotkey (with
//! a file), and the main window's "Edit image in Pixel editor".

use crate::state::AppState;
use gpui::App;
use sharex_core::settings::task::TaskSettings;
use sharex_core::task_helpers::TaskMetadata;
use sharex_pixel_editor_ui::PixelEditorServices;
use std::path::PathBuf;
use std::rc::Rc;

/// The services of `OpenPixelEditor`: the settings file in the personal folder (none in the sandbox), the task's
/// screenshots folder, and uploading with `task`.
fn services(task: &TaskSettings, cx: &mut App) -> PixelEditorServices {
    let state = AppState::get(cx);
    let settings_file_path = (!state.paths.sandbox).then(|| state.paths.personal_folder.join("PixelEditor.json"));
    let default_folder = sharex_core::task_helpers::get_screenshots_folder(&state.paths, &state.config, task, &TaskMetadata::default());
    let upload_task = task.clone();
    PixelEditorServices {
        settings_file_path,
        default_folder: Some(default_folder),
        upload_image: Some(Rc::new(move |image, cx| crate::upload_jobs::process_image_upload(image, upload_task.clone(), cx))),
        title_icon: Some(Rc::new(crate::app_icon::render_image)),
        screen: crate::photo_editor::target_screen(cx),
    }
}

/// `TaskHelpers.OpenPixelEditor(filePaths, taskSettings)`: the editor with the files, run with `task` or the default
/// task settings. Deferred so the main window isn't in the middle of an update when its display is read.
pub fn open(files: Vec<PathBuf>, task: Option<TaskSettings>, cx: &mut App) {
    cx.defer(move |cx| {
        let task = task.unwrap_or_else(|| AppState::get(cx).default_task_settings());
        let services = services(&task, cx);
        sharex_pixel_editor_ui::show(services, files, cx);
        crate::photo_editor::bring_app_forward(cx);
    });
}
