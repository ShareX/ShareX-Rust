//! ShareX entry point.
//!
//! Usage:
//!   sharex --image-editor [FILE]   Open the Image Editor (an empty 800x600 image without FILE).
//!   sharex --region                Start Region Capture.

#![cfg_attr(all(target_os = "windows", not(debug_assertions)), windows_subsystem = "windows")]

use sharex_annotate::EditorOptions;
use sharex_editor::EditorConfig;
use sharex_theme::ThemeKind;
use std::path::PathBuf;

enum Command {
    ImageEditor(Option<PathBuf>),
    Region,
}

fn parse_args() -> Command {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--image-editor" | "-imageeditor" => return Command::ImageEditor(iter.next().map(PathBuf::from)),
            "--region" | "-RectangleRegion" => return Command::Region,
            other if !other.starts_with('-') => return Command::ImageEditor(Some(PathBuf::from(other))),
            _ => {}
        }
    }
    Command::ImageEditor(None)
}

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    let command = parse_args();

    gpui::application().run(move |cx| {
        gpui::init(cx);
        sharex_ui::Theme::init(cx, ThemeKind::Dark);

        match command {
            Command::ImageEditor(path) => {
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
            Command::Region => {
                log::error!("Region capture is not available yet");
                cx.quit();
            }
        }
    });
}

/// The editor's debug image: 800x600 filled with #232323.
fn blank() -> image::RgbaImage {
    image::RgbaImage::from_pixel(800, 600, image::Rgba([35, 35, 35, 255]))
}
