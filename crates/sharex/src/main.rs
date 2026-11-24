//! ShareX entry point.
//!
//! Usage:
//!   sharex [-portable|-p] [-sandbox] [-silent] [-<Job>]   Start ShareX; `-RectangleRegion`, `-PrintScreen`, ... run a job.
//!   sharex -ImageEditor [FILE]                             Open only the Image Editor (an empty 800x600 image without FILE).
//!   sharex instance list|add|duplicate|rename|remove ...   Manage named destination instances (R008, ShareX#8868).
//!   sharex route list|set|remove|explain|migrate ...       Manage, explain, or migrate file type routes (R008 §3.10).
//!   sharex upload [--as-file] [--explain] [--instance X] F Upload a file or explain its route without uploading.

// A GUI application on Windows; it attaches to the console of a terminal it was started from, for logs.
#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod cli_routes;

use sharex_annotate::EditorOptions;
use sharex_editor::EditorConfig;
use sharex_theme::ThemeKind;
use std::path::PathBuf;

enum Command {
    /// The standalone Image Editor (`ShareX.ImageEditor.App`).
    ImageEditor(Option<PathBuf>),
    App(sharex_app::StartOptions),
}

fn parse_args() -> Command {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        let name = arg.trim_start_matches(['-', '/']);
        if name.eq_ignore_ascii_case("image-editor") || name.eq_ignore_ascii_case("imageeditor") {
            return Command::ImageEditor(iter.next().map(PathBuf::from));
        }
    }
    let args = args.into_iter().map(|a| if a == "--region" { "-RectangleRegion".to_string() } else { a }).collect();
    Command::App(sharex_app::StartOptions::parse(args))
}

fn main() {
    attach_parent_console();
    if diagnose() {
        return;
    }
    let raw_args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(code) = cli_routes::try_run(&raw_args) {
        std::process::exit(code);
    }
    init_logger();
    let command = parse_args();

    sharex_ui::application().run(move |cx| {
        gpui::init(cx);
        match command {
            Command::ImageEditor(path) => {
                sharex_ui::Theme::init(cx, ThemeKind::Dark);
                let image = match &path {
                    Some(p) => match sharex_imaging::load_image(p) {
                        Ok(image) => image,
                        Err(e) => {
                            log::error!("{e:#}");
                            sharex_editor::blank_image()
                        }
                    },
                    None => sharex_editor::blank_image(),
                };
                // Without a file the start screen opens (`ShowStartScreen`), which can download an image by URL.
                let fetch: sharex_editor::start_screen::FetchUrl = std::sync::Arc::new(|url: &str| sharex_uploaders::http::download_bytes(&sharex_uploaders::Job::default(), url, 100 * 1024 * 1024));
                let config = EditorConfig { show_start_screen: path.is_none(), fetch_url: Some(fetch), ..Default::default() };
                if let Err(e) = sharex_editor::open_editor_window(image, path, EditorOptions::default(), config, cx) {
                    log::error!("opening the editor failed: {e:#}");
                    cx.quit();
                }
            }
            Command::App(options) => sharex_app::run(options, cx),
        }
    });
}

/// Logs to the console (`RUST_LOG`, information and up by default) and to the debug log (`DebugHelper`), which the
/// Debug log window shows and the app writes to its log file.
fn init_logger() {
    struct Logger(env_logger::Logger);
    impl log::Log for Logger {
        fn enabled(&self, metadata: &log::Metadata) -> bool {
            self.0.enabled(metadata)
        }
        fn log(&self, record: &log::Record) {
            if self.0.matches(record) {
                self.0.log(record);
                sharex_core::debug_log::write_line(&sharex_core::debug_log::record_message(record));
            }
        }
        fn flush(&self) {
            self.0.flush();
        }
    }
    let console = env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).build();
    log::set_max_level(console.filter());
    if let Err(e) = log::set_boxed_logger(Box::new(Logger(console))) {
        eprintln!("cannot start logging: {e}");
    }
}

/// `sharex --diagnose` prints the session profile and the backend plan; `--export-profile` prints a profile file (the recorded
/// environment, with an empty `expect`), to add a desktop to `crates/sharex-session/tests/profiles/` (R003 §3.2).
fn diagnose() -> bool {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |name: &str| args.iter().any(|a| a == name);
    if !has("--diagnose") {
        return false;
    }
    if has("--export-profile") {
        let doc = serde_json::json!({ "environment": sharex_session::Environment::from_process(), "expect": {} });
        println!("{}", serde_json::to_string_pretty(&doc).unwrap_or_default());
        return true;
    }
    let profile = sharex_session::SessionProfile::detect();
    let plan = sharex_session::plan(&profile, &sharex_session::Overrides::from_process());
    println!("OS:          {:?}", profile.os);
    println!("Session:     {:?}", profile.session_type);
    println!("Compositor:  {} (desktop: {:?})", profile.compositor.name(), profile.desktop);
    println!("Sandbox:     {:?}", profile.sandbox);
    println!("Distro:      {} {}", profile.distro.id, profile.distro.version_id);
    match &profile.wayland_globals {
        Some(g) => println!("Globals:     {} offered", g.len()),
        None => println!("Globals:     not probed yet (every rung stays in the plan until it is)"),
    }
    println!("\nBackend plan, first choice first:");
    for (feature, rungs) in &plan.rungs {
        let names: Vec<_> = rungs.iter().map(|b| b.name()).collect();
        println!("  {:<14}{}", format!("{feature:?}"), names.join(" > "));
    }
    for note in &plan.notes {
        println!("note: {note}");
    }
    true
}

#[cfg(target_os = "windows")]
fn attach_parent_console() {
    unsafe extern "system" {
        fn AttachConsole(process_id: u32) -> i32;
    }
    const ATTACH_PARENT_PROCESS: u32 = u32::MAX;
    unsafe {
        AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

#[cfg(not(target_os = "windows"))]
fn attach_parent_console() {}

