//! The list's context menu and the copy and open actions (`HistoryContextMenuHelpers`, the `OnCopy*` and
//! `OnOpen*` handlers of `HistoryWindow`).

use crate::history_window::HistoryView;
use crate::{file_exists, is_image, is_text, is_video};
use gpui::{App, Context, WeakEntity, Window};
use sharex_history::HistoryItem;
use sharex_icons::app as i;
use sharex_l10n::{history as s, tr};
use sharex_ui::flyout::FlyoutEntry;
use std::path::Path;

/// Runs `f` on the view with its window.
fn with_view(view: &WeakEntity<HistoryView>, cx: &mut App, f: impl FnOnce(&mut HistoryView, &mut Window, &mut Context<HistoryView>) + 'static) {
    let Some(entity) = view.upgrade() else { return };
    let handle = entity.read(cx).window_handle;
    // Menu actions run while the window handles the click; update it once that is done.
    cx.defer(move |cx| {
        let _ = handle.update(cx, |_, window, cx| entity.update(cx, |v, cx| f(v, window, cx)));
    });
}

pub(crate) fn copy_values(view: &HistoryView, value: impl Fn(&HistoryItem) -> Option<String>, filter: impl Fn(&HistoryItem) -> bool) {
    let values: Vec<String> = view.selected_items().into_iter().filter(|i| filter(i)).filter_map(value).filter(|v| !v.trim().is_empty()).collect();
    if !values.is_empty() {
        let newline = if cfg!(windows) { "\r\n" } else { "\n" };
        if let Err(e) = sharex_core::clipboard::copy_text(&values.join(newline)) {
            log::error!("{e:#}");
        }
    }
}

pub(crate) fn copy_files(view: &HistoryView) {
    let files: Vec<&Path> = view.selected_items().into_iter().filter(|i| file_exists(&i.file_path)).map(|i| Path::new(&i.file_path)).collect();
    if !files.is_empty() {
        if let Err(e) = sharex_core::clipboard::copy_files(&files) {
            log::error!("{e:#}");
        }
    }
}

pub(crate) fn copy_image(view: &HistoryView) {
    if let Some(item) = view.primary_item() {
        if file_exists(&item.file_path) && is_image(&item.file_path) {
            if let Err(e) = sharex_core::clipboard::copy_image_from_file(Path::new(&item.file_path)) {
                log::error!("{e:#}");
            }
        }
    }
}

fn copy_text_file(view: &HistoryView) {
    if let Some(item) = view.primary_item() {
        if file_exists(&item.file_path) && is_text(&item.file_path) {
            if let Err(e) = sharex_core::clipboard::copy_text_from_file(Path::new(&item.file_path)) {
                log::error!("{e:#}");
            }
        }
    }
}

pub(crate) fn open_file(view: &HistoryView) {
    if let Some(item) = view.primary_item() {
        if file_exists(&item.file_path) {
            sharex_core::shell::open_path(Path::new(&item.file_path));
        }
    }
}

pub(crate) fn open_folder(view: &HistoryView) {
    if let Some(item) = view.primary_item() {
        if file_exists(&item.file_path) {
            sharex_core::shell::show_in_explorer(Path::new(&item.file_path));
        }
    }
}

fn open_url(view: &HistoryView, url: impl Fn(&HistoryItem) -> &str) {
    if let Some(item) = view.primary_item() {
        let u = url(item);
        if !u.trim().is_empty() {
            sharex_core::shell::open_url(u);
        }
    }
}

fn has_url(i: &HistoryItem) -> bool {
    !i.url.trim().is_empty()
}

fn has_image_url(i: &HistoryItem) -> bool {
    has_url(i) && is_image(&i.url)
}

fn has_linked_image(i: &HistoryItem) -> bool {
    has_image_url(i) && !i.thumbnail_url.trim().is_empty()
}

fn stem(path: &str) -> String {
    Path::new(path).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

fn file_name(path: &str) -> String {
    Path::new(path).file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

fn folder(path: &str) -> String {
    Path::new(path).parent().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Drops separators that would be first, last or doubled (`UpdateItems`).
fn tidy(entries: Vec<FlyoutEntry>) -> Vec<FlyoutEntry> {
    let mut out: Vec<FlyoutEntry> = Vec::new();
    let mut pending = false;
    for e in entries {
        match e {
            FlyoutEntry::Separator => pending = !out.is_empty(),
            item => {
                if pending {
                    out.push(FlyoutEntry::Separator);
                    pending = false;
                }
                out.push(item);
            }
        }
    }
    out
}

/// The context menu for the selected items, with the items that do not apply to them hidden.
pub(crate) fn context_menu(view: &HistoryView, cx: &mut Context<HistoryView>) -> Vec<FlyoutEntry> {
    let selected = view.selected_items();
    let single = selected.len() == 1;
    let item = single.then(|| selected[0]);
    let file = item.is_some_and(|i| file_exists(&i.file_path));
    let image_file = file && item.is_some_and(|i| is_image(&i.file_path));
    let text_file = file && item.is_some_and(|i| is_text(&i.file_path));
    let has_file = selected.iter().any(|i| file_exists(&i.file_path));
    let has_path = selected.iter().any(|i| !i.file_path.trim().is_empty());
    let has_folder = selected.iter().any(|i| !folder(&i.file_path).trim().is_empty());
    let has_url_ = selected.iter().any(|i| has_url(i));
    let has_short = selected.iter().any(|i| !i.shortened_url.trim().is_empty());
    let has_thumb = selected.iter().any(|i| !i.thumbnail_url.trim().is_empty());
    let has_deletion = selected.iter().any(|i| !i.deletion_url.trim().is_empty());
    let has_image_url_ = selected.iter().any(|i| has_image_url(i));
    let has_linked = selected.iter().any(|i| has_linked_image(i));
    let favorite = selected.first().is_some_and(|i| i.favorite());
    let svc = view.services.clone();
    let path = item.map(|i| i.file_path.clone()).unwrap_or_default();

    let weak = cx.entity().downgrade();
    // An item that runs `f` on the view.
    let act = |label: &'static str, icon: &'static str, gesture: Option<&'static str>, f: fn(&mut HistoryView, &mut Window, &mut Context<HistoryView>)| {
        let w = weak.clone();
        let e = FlyoutEntry::item(label, icon, move |cx| with_view(&w, cx, move |v, window, cx| f(v, window, cx)));
        match gesture {
            Some(g) => e.gesture(g),
            None => e,
        }
    };
    let add = |list: &mut Vec<FlyoutEntry>, show: bool, entry: FlyoutEntry| {
        if show {
            list.push(entry);
        }
    };

    let mut open = Vec::new();
    add(&mut open, single && has_url_, act(tr(s::HistoryWindows_URL), "", Some("Enter"), |v, _, _| open_url(v, |i| &i.url)));
    add(&mut open, single && has_short, act(tr(s::HistoryWindows_Shortened_URL), "", None, |v, _, _| open_url(v, |i| &i.shortened_url)));
    add(&mut open, single && has_thumb, act(tr(s::HistoryWindows_Thumbnail_URL), "", None, |v, _, _| open_url(v, |i| &i.thumbnail_url)));
    add(&mut open, single && has_deletion, act(tr(s::HistoryWindows_Deletion_URL), "", None, |v, _, _| open_url(v, |i| &i.deletion_url)));
    open.push(FlyoutEntry::Separator);
    add(&mut open, file, act(tr(s::HistoryWindows_File), "", Some("Ctrl+Enter"), |v, _, _| open_file(v)));
    add(&mut open, file, act(tr(s::HistoryWindows_Folder), "", Some("Shift+Enter"), |v, _, _| open_folder(v)));
    let open = tidy(open);

    let images = view.grid.is_some();
    let (mut urls, mut files, mut html_link, mut html_img, mut forum, mut md, mut paths) = (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    add(&mut urls, has_url_, act(tr(s::HistoryWindows_URL), "", Some("Ctrl+C"), |v, _, _| copy_values(v, |i| Some(i.url.clone()), |_| true)));
    add(&mut urls, has_short, act(tr(s::HistoryWindows_Shortened_URL), "", None, |v, _, _| copy_values(v, |i| Some(i.shortened_url.clone()), |_| true)));
    add(&mut urls, has_thumb, act(tr(s::HistoryWindows_Thumbnail_URL), "", None, |v, _, _| copy_values(v, |i| Some(i.thumbnail_url.clone()), |_| true)));
    add(&mut urls, has_deletion, act(tr(s::HistoryWindows_Deletion_URL), "", None, |v, _, _| copy_values(v, |i| Some(i.deletion_url.clone()), |_| true)));
    add(&mut files, has_file, act(tr(s::HistoryWindows_File), "", Some("Shift+C"), |v, _, _| copy_files(v)));
    add(&mut files, image_file, act(tr(s::HistoryWindows_Image), "", Some("Alt+C"), |v, _, _| copy_image(v)));
    add(&mut files, text_file, act(tr(s::HistoryWindows_Text), "", None, |v, _, _| copy_text_file(v)));
    add(&mut html_link, has_url_, act(tr(s::HistoryWindows_HTML_link), "", None, |v, _, _| copy_values(v, |i| Some(format!("<a href=\"{0}\">{0}</a>", i.url)), has_url)));
    add(&mut html_img, has_image_url_, act(tr(s::HistoryWindows_HTML_image), "", None, |v, _, _| copy_values(v, |i| Some(format!("<img src=\"{}\"/>", i.url)), has_image_url)));
    add(
        &mut html_img,
        has_linked,
        act(tr(s::HistoryWindows_HTML_linked_image), "", None, |v, _, _| {
            copy_values(v, |i| Some(format!("<a href=\"{}\"><img src=\"{}\"/></a>", i.url, i.thumbnail_url)), has_linked_image)
        }),
    );
    add(&mut forum, has_url_, act(tr(if images { s::HistoryWindows_Forum_link } else { s::HistoryWindows_Forum_BBCode_link }), "", None, |v, _, _| copy_values(v, |i| Some(format!("[url]{}[/url]", i.url)), has_url)));
    add(&mut forum, has_image_url_, act(tr(if images { s::HistoryWindows_Forum_image } else { s::HistoryWindows_Forum_BBCode_image }), "", None, |v, _, _| copy_values(v, |i| Some(format!("[img]{}[/img]", i.url)), has_image_url)));
    add(
        &mut forum,
        has_linked,
        act(tr(if images { s::HistoryWindows_Forum_linked_image } else { s::HistoryWindows_Forum_BBCode_linked_image }), "", None, |v, _, _| {
            copy_values(v, |i| Some(format!("[url={}][img]{}[/img][/url]", i.url, i.thumbnail_url)), has_linked_image)
        }),
    );
    add(&mut md, has_url_, act(tr(s::HistoryWindows_Markdown_link), "", None, |v, _, _| copy_values(v, |i| Some(format!("[{}]({})", i.file_name, i.url)), has_url)));
    add(&mut md, has_image_url_, act(tr(s::HistoryWindows_Markdown_image), "", None, |v, _, _| copy_values(v, |i| Some(format!("![{}]({})", i.file_name, i.url)), has_image_url)));
    add(
        &mut md,
        has_linked,
        act(tr(s::HistoryWindows_Markdown_linked_image), "", None, |v, _, _| {
            copy_values(v, |i| Some(format!("[![{}]({})]({})", i.file_name, i.thumbnail_url, i.url)), has_linked_image)
        }),
    );
    add(&mut paths, has_path, act(tr(s::HistoryWindows_File_path), "", Some("Ctrl+Shift+C"), |v, _, _| copy_values(v, |i| Some(i.file_path.clone()), |i| !i.file_path.trim().is_empty())));
    add(&mut paths, has_path, act(tr(s::HistoryWindows_File_name), "", None, |v, _, _| copy_values(v, |i| Some(stem(&i.file_path)), |i| !i.file_path.trim().is_empty())));
    add(
        &mut paths,
        has_path,
        act(tr(s::HistoryWindows_File_name_with_extension), "", None, |v, _, _| copy_values(v, |i| Some(file_name(&i.file_path)), |i| !i.file_path.trim().is_empty())),
    );
    add(&mut paths, has_folder, act(tr(s::HistoryWindows_Folder), "", None, |v, _, _| copy_values(v, |i| Some(folder(&i.file_path)), |i| !i.file_path.trim().is_empty())));
    let sep = || vec![FlyoutEntry::Separator];
    let copy = tidy(if images {
        [urls, sep(), files, sep(), html_link, paths, sep(), html_img, forum, md].concat()
    } else {
        [urls, sep(), files, sep(), html_link, html_img, sep(), forum, sep(), md, sep(), paths].concat()
    });

    let mut entries = Vec::new();
    add(&mut entries, images && image_file, act(tr(s::HistoryWindows_Open_image), i::IMAGE, Some("Enter"), |v, w, cx| v.open_selected_item(w, cx)));
    if !open.is_empty() {
        entries.push(FlyoutEntry::parent(tr(s::HistoryWindows_Open), i::EXTERNAL_LINK, move |_| open.clone()));
    }
    if images {
        entries.push(FlyoutEntry::Separator);
    }
    if !copy.is_empty() {
        entries.push(FlyoutEntry::parent(tr(s::HistoryWindows_Copy), i::COPY, move |_| copy.clone()));
    }
    entries.push(FlyoutEntry::Separator);
    let favorite_label = if images {
        tr(s::HistoryWindows_Toggle_favorite)
    } else if favorite { tr(s::HistoryWindow_Unfavorite) } else { tr(s::HistoryWindows_Favorite) };
    entries.push(act(favorite_label, i::STAR, None, |v, _, cx| v.toggle_favorite(cx)));
    add(&mut entries, single, act(tr(s::HistoryWindows_Edit_tag), i::TAG, None, |v, w, cx| v.edit_tag(w, cx)));
    add(&mut entries, single, act(tr(s::HistoryWindows_Edit_item), i::EDIT, None, |v, w, cx| v.edit_item(w, cx)));
    add(&mut entries, file, act(tr(s::HistoryWindows_Rename_file), i::FILE_EDIT, None, |v, w, cx| v.rename_file(w, cx)));
    entries.push(act(tr(s::HistoryWindows_Delete_from_history), i::CLEAR_LIST, Some("Delete"), |v, w, cx| v.confirm_delete(false, w, cx)));
    add(&mut entries, has_file, act(tr(s::HistoryWindows_Delete_file_and_history_item), i::FILE_DELETE, Some("Shift+Delete"), |v, w, cx| v.confirm_delete(true, w, cx)));
    entries.push(FlyoutEntry::Separator);
    add(&mut entries, !images && image_file && svc.show_images.is_some(), act(tr(s::HistoryWindows_Show_image_preview), i::EYE, None, |v, _, cx| v.show_selected_image(cx)));
    add(&mut entries, file && svc.upload_file.is_some(), act(tr(s::HistoryWindows_Upload_file), i::UPLOAD, Some("Ctrl+U"), |v, _, cx| v.run_file_service(v.services.upload_file.clone(), false, cx)));
    add(&mut entries, image_file && svc.edit_image.is_some(), act(tr(s::HistoryWindows_Edit_image), i::IMAGE_EDITOR, Some("Ctrl+E"), |v, _, cx| v.run_file_service(v.services.edit_image.clone(), true, cx)));
    add(
        &mut entries,
        image_file && svc.edit_image_in_photo_editor.is_some(),
        act(tr(s::HistoryWindows_EditImageInPhotoEditor), i::LAYERS, None, |v, _, cx| v.run_file_service(v.services.edit_image_in_photo_editor.clone(), true, cx)),
    );
    add(
        &mut entries,
        file && is_video(&path) && svc.trim_video.is_some(),
        act(tr(s::HistoryWindows_TrimVideo), i::SCISSORS, None, |v, _, cx| v.run_file_service(v.services.trim_video.clone(), false, cx)),
    );
    add(
        &mut entries,
        file && path.to_lowercase().ends_with(".gif") && svc.trim_animated_gif.is_some(),
        act(tr(s::HistoryWindows_TrimAnimatedGif), i::SCISSORS, None, |v, _, cx| v.run_file_service(v.services.trim_animated_gif.clone(), false, cx)),
    );
    add(&mut entries, image_file && svc.pin_to_screen.is_some(), act(tr(s::HistoryWindows_Pin_to_screen), i::PIN, Some("Ctrl+P"), |v, _, cx| v.run_file_service(v.services.pin_to_screen.clone(), true, cx)));
    add(&mut entries, image_file && svc.analyze_image.is_some(), act(tr(s::HistoryWindows_Analyze_image), i::INSPECT_WINDOW, None, |v, _, cx| v.run_file_service(v.services.analyze_image.clone(), true, cx)));
    tidy(entries)
}
