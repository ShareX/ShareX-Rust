//! `UploadInfoParser` (`ShareX/UploadInfoParser.cs`): a name parser of type `Default` followed by the task's `$`
//! variables, and the link patterns it is used with. The main window's Copy submenu keeps one for as long as the
//! window is open (`UploadInfoManager`) and each After upload window has its own, so `%i` keeps counting within each.

use crate::tasks::TaskItem;
use sharex_core::files::{file_name_extension, IMAGE_EXTENSIONS};
use sharex_core::name_parser::{NameParser, NameParserType};

/// `UploadInfoParser`'s link patterns.
pub mod pattern {
    pub const HTML_LINK: &str = "<a href=\"$url\">$url</a>";
    pub const HTML_IMAGE: &str = "<img src=\"$url\">";
    pub const HTML_LINKED_IMAGE: &str = "<a href=\"$url\"><img src=\"$thumbnailurl\"></a>";
    pub const FORUM_LINK: &str = "[url]$url[/url]";
    pub const FORUM_IMAGE: &str = "[img]$url[/img]";
    pub const FORUM_LINKED_IMAGE: &str = "[url=$url][img]$thumbnailurl[/img][/url]";
    pub const WIKI_IMAGE: &str = "[$url]";
    pub const WIKI_LINKED_IMAGE: &str = "[$url $thumbnailurl]";
    pub const MARKDOWN_LINK: &str = "[$url]($url)";
    pub const MARKDOWN_IMAGE: &str = "![]($url)";
    pub const MARKDOWN_LINKED_IMAGE: &str = "[![]($thumbnailurl)]($url)";
}

/// A new `UploadInfoParser`: a `NameParser` of type `Default`, so `%n` stays as it is.
pub fn new_parser() -> NameParser {
    NameParser::new(NameParserType::Default)
}

/// `UploadInfoParser.Parse(info, pattern)` for a task: the name parser, then the task's `$` variables. `$uploadtime`
/// is replaced only when the task has an upload time (`Info.UploadDuration`); a task the main window lists keeps none,
/// as for a task restored from history in the reference.
pub fn parse(parser: &mut NameParser, format: &str, task: &TaskItem, upload_ms: Option<u128>) -> String {
    if format.is_empty() {
        return String::new();
    }
    let text = parser.parse(format);
    let result = sharex_uploaders::UploadResult {
        url: task.url.clone().unwrap_or_default(),
        shortened_url: task.shortened_url.clone().unwrap_or_default(),
        thumbnail_url: task.thumbnail_url.clone().unwrap_or_default(),
        deletion_url: task.deletion_url.clone().unwrap_or_default(),
        ..Default::default()
    };
    crate::upload::replace_upload_info(text, task, &result, upload_ms)
}

/// `FileHelpers.IsImageFile` on a URL: its extension is an image one.
pub fn is_image_url(url: &str) -> bool {
    let ext = file_name_extension(url);
    IMAGE_EXTENSIONS.iter().any(|e| e.eq_ignore_ascii_case(&ext))
}
