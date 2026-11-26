//! `UploadResult`.

use crate::http::ResponseInfo;

#[derive(Clone, Debug)]
pub struct UploadResult {
    pub url: String,
    pub thumbnail_url: String,
    pub deletion_url: String,
    pub shortened_url: String,
    pub response: String,
    pub response_info: Option<ResponseInfo>,
    pub is_success: bool,
    /// An uploader may succeed without giving a URL (`{output:...}` custom uploaders).
    pub is_url_expected: bool,
    pub errors: Vec<String>,
    /// The title of the errors (`UploaderErrorInfo.Title`, from `UploaderErrorManager.DefaultTitle`): "{0} error" with
    /// the uploader's name. Kept beside the errors, so `errors_text` is `ErrorsToString`, which joins only the texts.
    pub error_title: String,
}

impl Default for UploadResult {
    fn default() -> Self {
        Self {
            url: String::new(),
            thumbnail_url: String::new(),
            deletion_url: String::new(),
            shortened_url: String::new(),
            response: String::new(),
            response_info: None,
            is_success: false,
            is_url_expected: true,
            errors: Vec::new(),
            error_title: String::new(),
        }
    }
}

impl UploadResult {
    pub fn error(message: impl Into<String>) -> Self {
        Self { errors: vec![message.into()], ..Default::default() }
    }

    /// `IsError`: there are errors and (when a URL is expected) no URL.
    pub fn is_error(&self) -> bool {
        !self.errors.is_empty() && (!self.is_url_expected || self.url.is_empty())
    }

    /// The URL to use: the shortened URL, otherwise the URL (`ToString`).
    pub fn best_url(&self) -> &str {
        if !self.shortened_url.is_empty() { &self.shortened_url } else { &self.url }
    }

    pub fn errors_text(&self) -> String {
        self.errors.join("\n\n")
    }

    /// `ForceHTTPS`.
    pub fn force_https(&mut self) {
        for u in [&mut self.url, &mut self.thumbnail_url, &mut self.deletion_url, &mut self.shortened_url] {
            if !u.is_empty() {
                let rest = ["http://", "https://", "ftp://", "ftps://", "file://", "//"]
                    .iter()
                    .find_map(|p| u.strip_prefix(p).map(str::to_string))
                    .unwrap_or_else(|| u.clone());
                *u = format!("https://{rest}");
            }
        }
    }
}
