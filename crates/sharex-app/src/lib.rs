//! The ShareX application (`ShareX` project): settings, the main window, global hotkeys, jobs and the capture
//! tasks.

pub mod hotkeys;
pub mod jobs;
pub mod main_window;
pub mod menus;
mod platform;
pub mod state;
pub mod tasks;
pub mod tray;
pub(crate) mod tray_menu;

use gpui::App;
use sharex_core::AppPaths;
use state::AppState;

/// Command line options (`ShareXCLIManager`).
#[derive(Clone, Debug, Default)]
pub struct StartOptions {
    pub args: Vec<String>,
    /// `-silent`: start without showing the main window.
    pub silent: bool,
    /// A job to run right away (`-RectangleRegion`, `-PrintScreen`, ...).
    pub job: Option<sharex_core::HotkeyType>,
}

impl StartOptions {
    pub fn parse(args: Vec<String>) -> Self {
        let mut o = StartOptions { args: args.clone(), ..Default::default() };
        for a in &args {
            let name = a.trim_start_matches(['-', '/']);
            if name.eq_ignore_ascii_case("silent") || name.eq_ignore_ascii_case("s") {
                o.silent = true;
            } else if let Some(job) = sharex_core::HotkeyType::from_name(name).filter(|j| *j != sharex_core::HotkeyType::None) {
                o.job = Some(job);
            }
        }
        o
    }
}

/// Starts ShareX: loads the settings, applies the theme and language, registers the hotkeys and opens the main
/// window.
pub fn run(options: StartOptions, cx: &mut App) {
    let paths = AppPaths::detect(&options.args);
    log::info!("personal folder: {}{}", paths.personal_folder.display(), if paths.sandbox { " (sandbox)" } else { "" });
    let state = AppState::load(paths);
    state.paths.create_folders(&state.screenshots_folder());
    let theme = if state.config.theme_options.is_dark() { sharex_theme::ThemeKind::Dark } else { sharex_theme::ThemeKind::Light };
    let silent = options.silent || state.config.silent_run;
    cx.set_global(state);
    sharex_ui::Theme::init(cx, theme);

    hotkeys::init(cx);
    tray::init(cx);
    // Without a tray icon a silent start would leave no way to reach ShareX.
    if !silent || !tray::is_active(cx) {
        if let Err(e) = main_window::open(cx) {
            log::error!("opening the main window failed: {e:#}");
        }
    }
    if let Some(job) = options.job {
        jobs::execute_job(job, None, cx);
    }
}

/// Saves the settings and quits (`ApplicationLifecycle.ForceClose`).
pub fn exit(cx: &mut App) {
    AppState::get_mut(cx).save();
    cx.quit();
}
