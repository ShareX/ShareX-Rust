//! The ShareX application (`ShareX` project): settings, the main window, global hotkeys, jobs and the capture
//! tasks.

pub mod app_settings;
pub mod custom_uploader_settings;
pub mod destination_settings;
pub mod history;
pub mod hotkey_settings;
pub mod hotkeys;
pub mod jobs;
pub mod main_window;
pub mod menus;
pub(crate) mod platform;
pub mod state;
pub mod task_settings;
pub mod tasks;
pub mod upload;
pub mod upload_dialogs;
pub mod upload_jobs;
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
    /// Files and folders to upload (arguments that are not options).
    pub files: Vec<std::path::PathBuf>,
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
            } else if !a.starts_with('-') && std::path::Path::new(a).exists() {
                o.files.push(std::path::PathBuf::from(a));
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
    let silent = options.silent || state.config.silent_run;
    cx.set_global(state);
    apply_theme(cx);
    apply_language(cx);

    hotkeys::init(cx);
    tray::init(cx);
    // ShareX keeps running in the tray when its windows close; `exit` quits.
    cx.set_quit_mode(gpui::QuitMode::Explicit);
    // Without a tray icon a silent start would leave no way to reach ShareX.
    if !silent || !tray::is_active(cx) {
        if let Err(e) = main_window::open(cx) {
            log::error!("opening the main window failed: {e:#}");
        }
    }
    if let Some(job) = options.job {
        jobs::execute_job(job, None, cx);
    }
    if !options.files.is_empty() {
        let task = AppState::get(cx).default_task_settings();
        upload_jobs::upload_files(options.files, task, cx);
    }
}

/// Saves the settings and quits (`ApplicationLifecycle.ForceClose`).
pub fn exit(cx: &mut App) {
    AppState::get_mut(cx).save();
    cx.quit();
}

/// The RESX culture of a `SupportedLanguage` (`LanguageHelper.GetCultureName`).
fn language_code(language: sharex_core::SupportedLanguage) -> String {
    use sharex_core::SupportedLanguage::*;
    match language {
        Automatic => return system_language(),
        Arabic => "ar-YE",
        Czech => "cs",
        Danish => "da",
        Dutch => "nl-NL",
        English => "en",
        French => "fr",
        German => "de",
        Hebrew => "he-IL",
        Hindi => "hi",
        Hungarian => "hu",
        Indonesian => "id-ID",
        Italian => "it-IT",
        Japanese => "ja-JP",
        Korean => "ko-KR",
        MexicanSpanish => "es-MX",
        Persian => "fa-IR",
        Polish => "pl",
        Portuguese => "pt-PT",
        PortugueseBrazil => "pt-BR",
        Romanian => "ro",
        Russian => "ru",
        SimplifiedChinese => "zh-CN",
        Spanish => "es",
        Swedish => "sv",
        Thai => "th",
        TraditionalChinese => "zh-TW",
        Turkish => "tr",
        Ukrainian => "uk",
        Vietnamese => "vi-VN",
    }
    .to_string()
}

/// The user's UI language (`CultureInfo.CurrentUICulture`).
fn system_language() -> String {
    #[cfg(windows)]
    {
        unsafe extern "system" {
            fn GetUserDefaultLocaleName(name: *mut u16, len: i32) -> i32;
        }
        let mut buf = [0u16; 85];
        let n = unsafe { GetUserDefaultLocaleName(buf.as_mut_ptr(), buf.len() as i32) };
        if n > 1 {
            return String::from_utf16_lossy(&buf[..n as usize - 1]);
        }
        "en".into()
    }
    #[cfg(not(windows))]
    {
        std::env::var("LC_ALL").or_else(|_| std::env::var("LANG")).map(|l| l.split('.').next().unwrap_or("en").replace('_', "-")).unwrap_or_else(|_| "en".into())
    }
}

/// Applies the language setting to the UI strings.
pub fn apply_language(cx: &mut App) {
    let code = language_code(AppState::get(cx).config.language);
    let selected = sharex_l10n::set_language(&code);
    log::info!("language: {selected}");
    cx.refresh_windows();
}

/// Applies the theme setting (dark or light, icon pack) to every window.
pub fn apply_theme(cx: &mut App) {
    let options = &AppState::get(cx).config.theme_options;
    let kind = if options.is_dark() { sharex_theme::ThemeKind::Dark } else { sharex_theme::ThemeKind::Light };
    let legacy = options.icon_pack.eq_ignore_ascii_case("Legacy");
    sharex_ui::Theme::init(cx, kind);
    if legacy {
        cx.global_mut::<sharex_ui::Theme>().icon_pack = sharex_icons::IconPack::Legacy;
    }
    cx.refresh_windows();
}
