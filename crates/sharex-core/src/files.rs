//! File type helpers (`FileHelpers`).

use std::path::{Path, PathBuf};

pub const IMAGE_EXTENSIONS: &[&str] = &["jpg", "jpeg", "png", "gif", "bmp", "ico", "webp"];
pub const TEXT_EXTENSIONS: &[&str] = &[
    "txt", "log", "nfo", "c", "cpp", "cc", "cxx", "h", "hpp", "hxx", "cs", "vb", "html", "htm",
    "xhtml", "xht", "xml", "css", "js", "php", "bat", "java", "lua", "py", "pl", "cfg", "ini",
    "dart", "go", "gohtml",
];
pub const VIDEO_EXTENSIONS: &[&str] = &[
    "mp4", "webm", "mkv", "avi", "vob", "ogv", "ogg", "mov", "qt", "wmv", "m4p", "m4v", "mpg",
    "mp2", "mpeg", "mpe", "mpv", "m2v", "m4v", "flv", "f4v",
];

fn has_extension(path: &Path, list: &[&str]) -> bool {
    path.extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .is_some_and(|e| list.contains(&e.as_str()))
}

/// `path` with `suffix` added to the end of its last part (`settings.json` + `.temp` is `settings.json.temp`).
pub fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(suffix);
    PathBuf::from(s)
}

pub fn is_image_file(path: &Path) -> bool {
    has_extension(path, IMAGE_EXTENSIONS)
}

pub fn is_text_file(path: &Path) -> bool {
    has_extension(path, TEXT_EXTENSIONS)
}

pub fn is_video_file(path: &Path) -> bool {
    has_extension(path, VIDEO_EXTENSIONS)
}

/// `Path.GetFileName`, as text: the last part of the path, or empty when it has none. A name that is not Unicode keeps
/// replacement characters.
pub fn file_name(path: impl AsRef<Path>) -> String {
    path.as_ref().file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// `Path.GetFileNameWithoutExtension`, as text: the file name without its last extension, or empty when the path has
/// no file name.
pub fn file_stem(path: impl AsRef<Path>) -> String {
    path.as_ref().file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// `FileHelpers.GetFileNameExtension(filePath, includeDot: false, checkSecondExtension: true)`:
/// returns the extension without the leading dot, keeping compound `.tar.<ext>` extensions intact
/// (e.g. `"archive.tar.gz"` -> `"tar.gz"`), or empty when the file name has no extension.
pub fn file_name_extension(file_path: &str) -> String {
    let name = file_path.rsplit(['/', '\\']).next().unwrap_or(file_path);
    let Some(pos) = name.rfind('.') else {
        return String::new();
    };
    let ext = &name[pos + 1..];
    if ext.is_empty() {
        return String::new();
    }
    let stem = &name[..pos];
    if let Some(pos2) = stem.rfind('.') {
        let ext2 = &stem[pos2 + 1..];
        if ext2.eq_ignore_ascii_case("tar") {
            return format!("{ext2}.{ext}");
        }
    }
    ext.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_name_is_the_last_part_of_the_path() {
        assert_eq!(file_name("dir/shot.png"), "shot.png");
        assert_eq!(file_name(Path::new("shot")), "shot");
        assert_eq!(file_name(""), "");
        assert_eq!(file_name("/"), "");
    }

    #[test]
    fn file_stem_drops_the_last_extension() {
        assert_eq!(file_stem("dir/shot.png"), "shot");
        assert_eq!(file_stem("archive.tar.gz"), "archive.tar");
        assert_eq!(file_stem(".hidden"), ".hidden");
        assert_eq!(file_stem(""), "");
    }

    #[test]
    fn file_name_extension_matches_legacy() {
        assert_eq!(file_name_extension("shot.png"), "png");
        assert_eq!(file_name_extension("SHOT.PNG"), "PNG");
        assert_eq!(file_name_extension("archive.tar.gz"), "tar.gz");
        assert_eq!(file_name_extension("archive.TAR.XZ"), "TAR.XZ");
        assert_eq!(file_name_extension("dir.with.dots/noext"), "");
        assert_eq!(file_name_extension("C:\\dir.with.dots\\file.webp"), "webp");
        assert_eq!(file_name_extension("trailing."), "");
        assert_eq!(file_name_extension("noext"), "");
        assert_eq!(file_name_extension(""), "");
    }
}
