//! What the start screen offers (`UI/StartScreen.cs`), without the drawing: the size templates, the recent files it
//! lists and their thumbnails.

use std::path::{Path, PathBuf};

use sharex_l10n::{pixel_editor as text, tr};
use sharex_pixel_editor::settings::EditorSettings;
use sharex_pixel_editor::{PixelBuffer, Sprite, compositor, import};

/// The sizes of the template buttons.
pub const TEMPLATES: [(i32, i32); 5] = [(16, 16), (32, 32), (64, 64), (128, 128), (320, 180)];

/// The most recent files listed.
pub const MAX_RECENT: usize = 12;

/// The longest side of a thumbnail before it is scaled down.
const THUMBNAIL_SIZE: f64 = 88.0;

/// The template button's text, `16×16`.
pub fn template_label((w, h): (i32, i32)) -> String {
    format!("{w}\u{d7}{h}")
}

/// The sprite a template button opens: transparent, one layer, "Untitled 1".
pub fn template_sprite((w, h): (i32, i32)) -> Sprite {
    let title = tr(text::Sprite_Untitled).replace("{0}", "1");
    let layer = format!("{} 1", tr(text::Layer_DefaultName));
    Sprite::create(w, h, &title, &layer, 0)
}

/// The recent files the start screen lists: those that still exist, at most twelve, newest first.
pub fn recent_files(settings: &EditorSettings) -> Vec<PathBuf> {
    settings.recent_files.iter().map(PathBuf::from).filter(|p| p.is_file()).take(MAX_RECENT).collect()
}

/// The first frame of a file, scaled down (nearest neighbour, so small sprites stay crisp) to fit 88 pixels, or
/// `None` when it doesn't open. Runs in the background.
pub fn thumbnail(path: &Path) -> Option<PixelBuffer> {
    let sprite = import::load(path, "").ok()?;
    let flat = compositor::flatten(&sprite, 0, false, None);
    let (w, h) = (flat.width(), flat.height());
    let scale = (THUMBNAIL_SIZE / w.max(h) as f64).min(1.0);
    Some(if scale < 1.0 { flat.scale_nearest(((w as f64 * scale) as i32).max(1), ((h as f64 * scale) as i32).max(1)) } else { flat })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn templates_open_an_untitled_transparent_sprite() {
        assert_eq!(template_label((320, 180)), "320\u{d7}180");
        let s = template_sprite((16, 16));
        assert_eq!((s.width(), s.height()), (16, 16));
        assert_eq!(s.title, tr(text::Sprite_Untitled).replace("{0}", "1"));
        assert_eq!(s.all_layers().len(), 1);
        assert_eq!(s.all_layers()[0].name, format!("{} 1", tr(text::Layer_DefaultName)));
        assert!(s.get_buffer(s.active_layer().unwrap(), 0).is_none_or(|b| b.pixels().iter().all(|&p| p == 0)));
    }

    #[test]
    fn recent_files_skip_missing_ones_and_keep_twelve() {
        let dir = std::env::temp_dir().join(format!("pe-start-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut settings = EditorSettings::default();
        for i in 0..15 {
            let path = dir.join(format!("{i}.sxpixel"));
            if i != 3 {
                std::fs::write(&path, b"x").unwrap();
            }
            settings.recent_files.push(path.to_string_lossy().into_owned());
        }
        let listed = recent_files(&settings);
        assert_eq!(listed.len(), 12);
        assert!(!listed.iter().any(|p| p.ends_with("3.sxpixel")));
        assert!(listed[0].ends_with("0.sxpixel") && listed[11].ends_with("12.sxpixel"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn thumbnails_fit_88_pixels() {
        let dir = std::env::temp_dir().join(format!("pe-thumb-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("wide.png");
        image::RgbaImage::from_pixel(300, 100, image::Rgba([10, 20, 30, 255])).save(&path).unwrap();
        let thumb = thumbnail(&path).unwrap();
        // 88 / 300 = 0.2933: 88 x 29 (truncated).
        assert_eq!((thumb.width(), thumb.height()), (88, 29));
        let small = dir.join("small.png");
        image::RgbaImage::from_pixel(8, 4, image::Rgba([1, 2, 3, 255])).save(&small).unwrap();
        assert_eq!(thumbnail(&small).map(|t| (t.width(), t.height())), Some((8, 4)));
        assert!(thumbnail(&dir.join("missing.png")).is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
