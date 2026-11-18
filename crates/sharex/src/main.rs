//! ShareX entry point.
//!
//! Usage:
//!   sharex [-portable|-p] [-sandbox] [-silent] [-<Job>]   Start ShareX; `-RectangleRegion`, `-PrintScreen`, ... run a job.
//!   sharex -ImageEditor [FILE]                             Open only the Image Editor (an empty 800x600 image without FILE).

// A GUI application on Windows; it attaches to the console of a terminal it was started from, for logs.
#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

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
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    let command = parse_args();

    gpui::application().run(move |cx| {
        gpui::init(cx);
        match command {
            Command::ImageEditor(path) => {
                sharex_ui::Theme::init(cx, ThemeKind::Dark);
                let image = match &path {
                    Some(p) => match sharex_imaging::load_image(p) {
                        Ok(image) => image,
                        Err(e) => {
                            log::error!("{e:#}");
                            blank()
                        }
                    },
                    None => blank(),
                };
                if let Err(e) = sharex_editor::open_editor_window(image, path, EditorOptions::default(), EditorConfig::default(), cx) {
                    log::error!("opening the editor failed: {e:#}");
                    cx.quit();
                }
            }
            Command::App(options) => sharex_app::run(options, cx),
        }
    });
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

/// The editor's debug image: 800x600 filled with #232323.
fn blank() -> image::RgbaImage {
    image::RgbaImage::from_pixel(800, 600, image::Rgba([35, 35, 35, 255]))
}
