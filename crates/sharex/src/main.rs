//! ShareX entry point.
//!
//! Usage:
//!   sharex --image-editor [FILE]   Open the Image Editor (an empty 800x600 image without FILE).
//!   sharex --region                Start Region Capture.

// A GUI application on Windows; it attaches to the console of a terminal it was started from, for logs.
#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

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
    attach_parent_console();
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
                if let Err(e) = start_region_capture(cx) {
                    log::error!("region capture failed: {e:#}");
                    cx.quit();
                }
            }
        }
    });
}

/// Captures the screen and starts Region Capture; the captured image is saved and copied to the clipboard.
fn start_region_capture(cx: &mut gpui::App) -> anyhow::Result<()> {
    let screenshot = sharex_capture::capture_all()?;
    sharex_region::start(screenshot, sharex_region::RegionOptions::default(), EditorOptions::default(), cx, |result, cx| {
        if let sharex_region::RegionResult::Captured { image, rect } = result {
            log::info!("captured {}x{} at {},{}", rect.width, rect.height, rect.x, rect.y);
            match save_screenshot(&image) {
                Ok(path) => println!("{}", path.display()),
                Err(e) => log::error!("saving failed: {e:#}"),
            }
            if let Err(e) = arboard::Clipboard::new().and_then(|mut c| {
                c.set_image(arboard::ImageData { width: image.width() as usize, height: image.height() as usize, bytes: image.as_raw().into() })
            }) {
                log::error!("copying failed: {e}");
            }
        }
        cx.quit();
    })
}

/// Saves to `Documents/ShareX/Screenshots/yyyy-MM`, as ShareX does by default.
fn save_screenshot(image: &image::RgbaImage) -> anyhow::Result<PathBuf> {
    let now = chrono::Local::now();
    let dir = dirs::document_dir().unwrap_or_else(std::env::temp_dir).join("ShareX").join("Screenshots").join(now.format("%Y-%m").to_string());
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(format!("ShareX_{}.png", now.format("%Y%m%d%H%M%S%3f")));
    sharex_imaging::save_image(image, &path)?;
    Ok(path)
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
