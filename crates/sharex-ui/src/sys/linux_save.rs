//! The save dialog with file types ([`crate::save_dialog`]) on Linux: the XDG desktop portal's FileChooser, which GPUI's
//! own save prompt asks too, with a filter for each type, starting on the suggested name's. A name typed without an
//! extension gets the starting type's: the portal's answer doesn't say which type was chosen. When the portal can't be
//! asked, GPUI's prompt opens instead, which reports what is missing.

use crate::save_dialog::{initial_type, FileType, SaveReceiver};
use ashpd::desktop::file_chooser::{FileFilter, SaveFileRequest};
use std::ffi::OsString;
use std::os::unix::ffi::OsStringExt;
use std::path::{Path, PathBuf};

pub(crate) fn prompt_for_new_path(directory: &Path, suggested_name: Option<&str>, types: &[FileType], cx: &gpui::App) -> SaveReceiver {
    let (sender, receiver) = futures_channel::oneshot::channel();
    let directory = directory.to_path_buf();
    let suggested_name = suggested_name.map(str::to_owned);
    let types = types.to_vec();
    cx.spawn(async move |cx| {
        let start = initial_type(&types, suggested_name.as_deref());
        let result = match ask(&directory, suggested_name.as_deref(), &types, start).await {
            Ok(Some(uri)) => match file_uri_path(&uri) {
                Some(path) => Ok(Some(with_default_extension(path, types.get(start)))),
                None => Err(anyhow::anyhow!("the save dialog answered with a location that is not a local file: {uri}")),
            },
            Ok(None) => Ok(None),
            Err(e) => {
                log::warn!("the desktop portal's save dialog failed, using GPUI's: {e}");
                let fallback = cx.update(|cx| cx.prompt_for_new_path(&directory, suggested_name.as_deref()));
                fallback.await.unwrap_or_else(|_| Err(anyhow::anyhow!("the save dialog closed without an answer")))
            }
        };
        let _ = sender.send(result);
    })
    .detach();
    receiver
}

/// Asks the portal; the chosen file's URI, or `None` when the dialog was cancelled.
async fn ask(directory: &Path, suggested_name: Option<&str>, types: &[FileType], start: usize) -> anyhow::Result<Option<String>> {
    let filters: Vec<FileFilter> = types.iter().map(filter).collect();
    let mut request = SaveFileRequest::default().modal(true).current_folder(directory)?.filters(filters.clone());
    if let Some(current) = filters.get(start) {
        request = request.current_filter(current.clone());
    }
    if let Some(name) = suggested_name {
        request = request.current_name(name);
    }
    let response = request.send().await?;
    match response.response() {
        Ok(files) => Ok(files.uris().first().map(|u| u.as_str().to_owned())),
        Err(ashpd::Error::Response(_)) => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// The portal's filter for a type: its name and a glob for each extension (`*.png`, or `*` for every file).
fn filter(t: &FileType) -> FileFilter {
    t.extensions.iter().fold(FileFilter::new(&t.name), |f, e| f.glob(&glob(e)))
}

fn glob(extension: &str) -> String {
    if extension == "*" { "*".to_owned() } else { format!("*.{extension}") }
}

/// The local path of a `file://` URI (with no host or `localhost`), its `%XX` escapes decoded.
fn file_uri_path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    let path = rest.strip_prefix("localhost").unwrap_or(rest);
    if !path.starts_with('/') {
        return None;
    }
    let bytes = path.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = std::str::from_utf8(bytes.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    Some(PathBuf::from(OsString::from_vec(out)))
}

/// `path` with `t`'s extension when it was typed without one, as the Windows dialog's default extension does.
fn with_default_extension(path: PathBuf, t: Option<&FileType>) -> PathBuf {
    match t.and_then(FileType::default_extension) {
        Some(ext) if path.extension().is_none() => path.with_extension(ext),
        _ => path,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_type_is_a_filter_with_a_glob_for_each_extension() {
        let jpeg = filter(&FileType::new("JPEG", &["jpg", "jpeg"]));
        assert_eq!((jpeg.label(), jpeg.pattern_filters()), ("JPEG", vec!["*.jpg", "*.jpeg"]));
        let all = filter(&FileType::all("All files"));
        assert_eq!(all.pattern_filters(), vec!["*"]);
    }

    #[test]
    fn a_file_uri_is_a_local_path() {
        assert_eq!(file_uri_path("file:///home/me/shot%20one.png"), Some(PathBuf::from("/home/me/shot one.png")));
        assert_eq!(file_uri_path("file://localhost/tmp/a.webp"), Some(PathBuf::from("/tmp/a.webp")));
        assert_eq!(file_uri_path("file:///tmp/%C3%A9t%C3%A9.png"), Some(PathBuf::from("/tmp/été.png")));
        assert_eq!(file_uri_path("file://server/share/a.png"), None);
        assert_eq!(file_uri_path("https://example.com/a.png"), None);
        assert_eq!(file_uri_path("file:///tmp/bad%2"), None);
    }

    #[test]
    fn a_name_without_an_extension_gets_the_types() {
        let png = FileType::new("PNG", &["png"]);
        assert_eq!(with_default_extension(PathBuf::from("/tmp/shot"), Some(&png)), PathBuf::from("/tmp/shot.png"));
        assert_eq!(with_default_extension(PathBuf::from("/tmp/shot.webp"), Some(&png)), PathBuf::from("/tmp/shot.webp"));
        assert_eq!(with_default_extension(PathBuf::from("/tmp/shot"), Some(&FileType::all("All"))), PathBuf::from("/tmp/shot"));
        assert_eq!(with_default_extension(PathBuf::from("/tmp/shot"), None), PathBuf::from("/tmp/shot"));
    }
}
