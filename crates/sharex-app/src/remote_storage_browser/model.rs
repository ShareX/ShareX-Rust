//! `RemoteStorageBrowserViewModel` without the window: the current folder's items, the search filter, the sort, which
//! commands are enabled and the status line. Calls to the storage run elsewhere; this only takes their results.

use sharex_l10n::{tools as t, tr};
use sharex_uploaders::remote_storage::{Capabilities, RemoteStorageItem};
use std::cmp::Ordering;

/// `RemoteStorageSortColumn`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SortColumn {
    #[default]
    Name,
    Size,
    Modified,
}

/// The list's state for the selected provider.
#[derive(Debug, Default)]
pub struct BrowserModel {
    /// The folder shown (`CurrentPath`).
    pub current_path: String,
    /// Every item of the folder (`_currentFolderItems`).
    pub folder_items: Vec<RemoteStorageItem>,
    /// The items shown: the folder filtered by the search and sorted (`Items`).
    pub items: Vec<RemoteStorageItem>,
    pub search_text: String,
    /// The index in [`Self::items`] of the selected item.
    pub selected: Option<usize>,
    pub sort_column: SortColumn,
    pub sort_descending: bool,
    pub busy: bool,
    pub status_text: String,
}

/// Whether a file name is an image the image viewer opens (`FileHelpers.IsImageFile`).
pub fn is_image(item: &RemoteStorageItem) -> bool {
    !item.is_folder && sharex_core::files::is_image_file(std::path::Path::new(&item.name))
}

/// `SizeText`: the size with `ToSizeString`, empty for folders and unknown sizes.
pub fn size_text(item: &RemoteStorageItem) -> String {
    item.size.map(|s| crate::main_window::size_string(s, false)).unwrap_or_default()
}

/// `ModifiedText`: the local date and time in the `g` format, empty when unknown.
pub fn modified_text(item: &RemoteStorageItem) -> String {
    item.modified.map(|m| sharex_core::locale::short_date_time(&m.with_timezone(&chrono::Local).naive_local())).unwrap_or_default()
}

/// `RemoteStorageBrowser_ItemCount`: "{0} files, {1} folders, {2}".
pub fn item_count_text(items: &[RemoteStorageItem]) -> String {
    let files = items.iter().filter(|i| !i.is_folder).count();
    let folders = items.len() - files;
    let total: u64 = items.iter().filter(|i| !i.is_folder).filter_map(|i| i.size).sum();
    tr(t::RemoteStorageBrowser_ItemCount)
        .replace("{0}", &files.to_string())
        .replace("{1}", &folders.to_string())
        .replace("{2}", &crate::main_window::size_string(total, false))
}

/// `StringComparer.CurrentCultureIgnoreCase`, with the exact names breaking ties so the order is stable.
fn compare_names(a: &str, b: &str) -> Ordering {
    a.to_lowercase().cmp(&b.to_lowercase()).then_with(|| a.cmp(b))
}

impl BrowserModel {
    /// `EmptyMessage`: shown when nothing is listed and nothing is loading.
    pub fn empty_message(&self) -> Option<&'static str> {
        if self.busy || !self.items.is_empty() {
            return None;
        }
        Some(if self.search_text.trim().is_empty() { tr(t::RemoteStorageBrowser_EmptyFolder) } else { tr(t::RemoteStorageBrowser_NoMatchingItems) })
    }

    pub fn selected_item(&self) -> Option<&RemoteStorageItem> {
        self.selected.and_then(|i| self.items.get(i))
    }

    /// `ChangeProviderAsync`: forgets the folder, the search and the selection, at `root`.
    pub fn reset(&mut self, root: String) {
        self.folder_items.clear();
        self.items.clear();
        self.search_text.clear();
        self.selected = None;
        self.current_path = root;
    }

    /// `BrowseAsync` once the listing arrived: the folder's items, the status line, and the search cleared when the
    /// folder changed.
    pub fn set_listing(&mut self, path: String, items: Vec<RemoteStorageItem>) {
        let path_changed = path != self.current_path;
        self.status_text = item_count_text(&items);
        self.folder_items = items;
        self.current_path = path;
        if path_changed {
            self.search_text.clear();
        }
        self.apply_filter();
    }

    /// `OnSearchTextChanged`.
    pub fn set_search_text(&mut self, text: String) {
        if text != self.search_text {
            self.search_text = text;
            self.apply_filter();
        }
    }

    /// `SortBy`: the same column again turns the order around; another column sorts ascending.
    pub fn sort_by(&mut self, column: SortColumn) {
        if self.sort_column == column {
            self.sort_descending = !self.sort_descending;
        } else {
            self.sort_column = column;
            self.sort_descending = false;
        }
        self.apply_filter();
    }

    /// `ApplyFilter`: the folder's items whose name holds the search (ignoring case), sorted, nothing selected.
    pub fn apply_filter(&mut self) {
        let search = self.search_text.trim().to_lowercase();
        let mut items: Vec<RemoteStorageItem> =
            self.folder_items.iter().filter(|i| search.is_empty() || i.name.to_lowercase().contains(&search)).cloned().collect();
        self.sort(&mut items);
        self.items = items;
        self.selected = None;
    }

    /// `GetSortedItems`: folders first; then by the column, items without a size or date last, ties by name.
    fn sort(&self, items: &mut [RemoteStorageItem]) {
        let descending = self.sort_descending;
        let flip = |o: Ordering| if descending { o.reverse() } else { o };
        items.sort_by(|a, b| {
            b.is_folder.cmp(&a.is_folder).then_with(|| match self.sort_column {
                SortColumn::Name => flip(compare_names(&a.name, &b.name)),
                SortColumn::Size => a.size.is_none().cmp(&b.size.is_none()).then_with(|| flip(a.size.cmp(&b.size))).then_with(|| compare_names(&a.name, &b.name)),
                SortColumn::Modified => {
                    a.modified.is_none().cmp(&b.modified.is_none()).then_with(|| flip(a.modified.cmp(&b.modified))).then_with(|| compare_names(&a.name, &b.name))
                }
            })
        });
    }

    /// Whether another item of the folder already has `name` (`NameAlreadyExists`), leaving out `except`'s path.
    pub fn name_exists(&self, name: &str, except: Option<&str>) -> bool {
        self.folder_items.iter().any(|i| i.name == name && Some(i.path.as_str()) != except)
    }
}

/// Which commands are enabled (`CanUpload`, `CanDownload`, ...), from the model, the provider's capabilities, its
/// parent of the current folder and its URL of the selected item.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Commands {
    pub go_up: bool,
    pub upload: bool,
    pub create_folder: bool,
    pub download: bool,
    pub rename: bool,
    pub delete: bool,
    pub view: bool,
    pub use_url: bool,
}

impl Commands {
    pub fn of(model: &BrowserModel, capabilities: Capabilities, has_parent: bool, selected_url: Option<&str>) -> Self {
        let idle = !model.busy;
        let selected = model.selected_item();
        let file = selected.filter(|i| !i.is_folder);
        let download = idle && file.is_some() && capabilities.download;
        Self {
            go_up: idle && has_parent,
            upload: idle && capabilities.upload,
            create_folder: idle && capabilities.create_folder,
            download,
            rename: idle && selected.is_some() && capabilities.rename,
            delete: idle && selected.is_some() && capabilities.delete,
            view: download && file.is_some_and(is_image),
            use_url: idle && file.is_some() && capabilities.url && selected_url.is_some_and(|u| !u.trim().is_empty()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(name: &str, is_folder: bool, size: Option<u64>, minute: Option<u32>) -> RemoteStorageItem {
        let modified = minute.map(|m| chrono::DateTime::parse_from_rfc3339(&format!("2026-01-01T10:{m:02}:00+00:00")).unwrap());
        RemoteStorageItem { name: name.into(), path: format!("dir/{name}"), is_folder, size, modified }
    }

    fn names(model: &BrowserModel) -> Vec<&str> {
        model.items.iter().map(|i| i.name.as_str()).collect()
    }

    fn model() -> BrowserModel {
        let mut m = BrowserModel::default();
        m.set_listing(
            "dir".into(),
            vec![item("b.png", false, Some(30), Some(5)), item("Docs", true, None, None), item("a.txt", false, None, Some(9)), item("c.zip", false, Some(10), None)],
        );
        m
    }

    #[test]
    fn folders_first_then_the_column_with_unknown_values_last() {
        let mut m = model();
        assert_eq!(names(&m), ["Docs", "a.txt", "b.png", "c.zip"]);
        m.sort_by(SortColumn::Name);
        assert_eq!(names(&m), ["Docs", "c.zip", "b.png", "a.txt"]);
        m.sort_by(SortColumn::Size);
        assert_eq!(names(&m), ["Docs", "c.zip", "b.png", "a.txt"]);
        m.sort_by(SortColumn::Size);
        assert_eq!(names(&m), ["Docs", "b.png", "c.zip", "a.txt"]);
        m.sort_by(SortColumn::Modified);
        assert_eq!(names(&m), ["Docs", "b.png", "a.txt", "c.zip"]);
    }

    #[test]
    fn the_search_filters_ignoring_case_and_clears_on_another_folder() {
        let mut m = model();
        m.selected = Some(1);
        m.set_search_text("PNG".into());
        assert_eq!(names(&m), ["b.png"]);
        assert_eq!(m.selected, None);
        m.set_search_text("nothing".into());
        assert_eq!(m.empty_message(), Some(tr(t::RemoteStorageBrowser_NoMatchingItems)));
        // The same folder again keeps the search; another clears it.
        m.set_listing("dir".into(), m.folder_items.clone());
        assert_eq!(m.search_text, "nothing");
        m.set_listing("dir/Docs".into(), Vec::new());
        assert_eq!(m.search_text, "");
        assert_eq!(m.empty_message(), Some(tr(t::RemoteStorageBrowser_EmptyFolder)));
    }

    #[test]
    fn commands_follow_the_selection_the_capabilities_and_busy() {
        let mut m = model();
        let all = Capabilities::all(true);
        let none = Commands::of(&m, all, false, None);
        assert!(none.upload && none.create_folder && !none.go_up && !none.download && !none.rename && !none.delete);
        m.selected = Some(2); // b.png
        let image = Commands::of(&m, all, true, Some("https://x/b.png"));
        assert!(image.go_up && image.download && image.view && image.use_url && image.rename && image.delete);
        assert!(!Commands::of(&m, all, true, Some(" ")).use_url);
        assert!(!Commands::of(&m, Capabilities::all(false), true, None).upload);
        m.selected = Some(0); // the folder
        let folder = Commands::of(&m, all, true, Some("https://x/"));
        assert!(!folder.download && !folder.view && !folder.use_url && folder.rename && folder.delete);
        m.busy = true;
        assert_eq!(Commands::of(&m, all, true, Some("u")), Commands::default());
    }

    #[test]
    fn names_already_in_the_folder_are_found_except_the_renamed_item() {
        let m = model();
        assert!(m.name_exists("Docs", None));
        assert!(!m.name_exists("docs", None));
        assert!(!m.name_exists("Docs", Some("dir/Docs")));
    }

    #[test]
    fn the_status_counts_files_folders_and_their_size() {
        let m = model();
        let expected = tr(t::RemoteStorageBrowser_ItemCount).replace("{0}", "3").replace("{1}", "1").replace("{2}", "40 B");
        assert_eq!(m.status_text, expected);
    }
}
