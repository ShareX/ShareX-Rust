//! File extension based uploader routing (ported from XerahS's `InstanceManager.FileTypeOverrides.cs`
//! and R008 §3.3 / §3.10 / §3.12).
//!
//! One routing table sends every file with a matching extension to a chosen uploader — built-in or named
//! custom uploader — regardless of whether the upload entered as Image, Text, or File. Longest matching
//! extension wins (`tar.gz` before `gz`), matching is case-insensitive on every OS, and a route whose
//! target is missing stops before sending any bytes rather than silently redirecting.

use crate::config::UploadersConfig;
use crate::crypto;
use crate::custom::{CustomUploaderDestinationType, CustomUploaderItem, Interaction};
use crate::http::Job;
use crate::result::UploadResult;
use crate::url;
use crate::{DataKind, Destinations, UploaderService};
use serde::{Deserialize, Serialize};
use sharex_core::files::{IMAGE_EXTENSIONS, VIDEO_EXTENSIONS, file_name_extension};
use sharex_core::settings::UploaderFilter;
use std::fs::OpenOptions;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

/// Extra modern image extensions accepted by Image uploaders (matching XerahS `OverrideImageExtensions`).
const EXTRA_IMAGE_EXTENSIONS: &[&str] = &["webp", "avif", "heic", "heif", "jxl", "svg"];

/// Text extensions accepted by Text uploaders (matching XerahS `FileTypeScope.TextFileExtensions`).
pub const TEXT_FILE_EXTENSIONS: &[&str] = &[
    "txt", "text", "log", "nfo", "md", "markdown", "mdown", "mkd", "rst", "adoc", "org", "tex",
    "json", "jsonc", "json5", "yaml", "yml", "toml", "xml", "csv", "tsv", "ini", "cfg", "conf", "env", "properties",
    "html", "htm", "xhtml", "xht", "css", "scss", "less", "js", "mjs", "cjs", "ts", "tsx", "jsx",
    "c", "cpp", "cc", "cxx", "h", "hpp", "hxx", "cs", "vb", "fs", "java", "kt", "kts", "swift", "go", "gohtml",
    "rs", "py", "rb", "php", "pl", "lua", "dart", "r", "sql", "sh", "bash", "zsh", "fish", "ps1", "bat", "cmd",
    "diff", "patch", "srt", "vtt",
];

/// Prefix identifying a specific custom uploader by name in `FileTypeRoute.target`.
pub const CUSTOM_TARGET_PREFIX: &str = "custom:";

/// One extension-to-uploader route (`FileTypeOverride`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct FileTypeRoute {
    /// Lowercase extension without the leading dot (e.g. `"md"` or `"tar.gz"`).
    pub extension: String,
    /// Target uploader identifier (e.g. `"AmazonS3"`, `"Gist"`, `"Imgur"`, or `"custom:My Docs"`).
    pub target: String,
}

/// Persistent container saved in `FileTypeRoutes.json`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct FileTypeRouteTable {
    pub file_type_overrides: Vec<FileTypeRoute>,
}

/// A resolved uploader target for a route or upload.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RouteTarget {
    BuiltIn(UploaderService),
    CustomUploader {
        name: String,
        index: usize,
        destination_type: CustomUploaderDestinationType,
    },
}

/// Errors resolving a user-supplied target string (from CLI or settings).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RouteTargetError {
    NotFound(String),
    Ambiguous { query: String, matches: Vec<String> },
}

impl std::fmt::Display for RouteTargetError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotFound(q) => write!(f, "No uploader matches '{q}'."),
            Self::Ambiguous { query, matches } => {
                write!(f, "'{query}' matches several uploaders: {}.", matches.join(", "))
            }
        }
    }
}

impl std::error::Error for RouteTargetError {}

impl RouteTarget {
    /// Resolves a target query (canonical target string, built-in identifier or display name, or custom uploader name).
    pub fn resolve(query: &str, config: &UploadersConfig) -> Result<Self, RouteTargetError> {
        let q = query.trim();
        if q.is_empty() {
            return Err(RouteTargetError::NotFound(String::new()));
        }

        // Explicit `custom:<name>` prefix matches `UploadersConfig.custom_uploaders_list`.
        if let Some(rest) = strip_prefix_ignore_ascii_case(q, CUSTOM_TARGET_PREFIX) {
            return find_custom_uploader(rest.trim(), config);
        }

        // Built-in service identifier (e.g. "AmazonS3", "Dropbox", "Gist", "Imgur").
        if let Some(svc) = UploaderService::from_identifier(q) {
            return Ok(Self::BuiltIn(svc));
        }

        // Built-in localized display name (e.g. "Amazon S3", "GitHub Gist", "Backblaze B2").
        let built_in_by_name: Vec<UploaderService> = UploaderService::all()
            .into_iter()
            .filter(|svc| svc.service_name().eq_ignore_ascii_case(q))
            .collect();
        if built_in_by_name.len() == 1 {
            return Ok(Self::BuiltIn(built_in_by_name[0]));
        }
        if built_in_by_name.len() > 1 {
            return Err(RouteTargetError::Ambiguous {
                query: q.into(),
                matches: built_in_by_name.iter().map(|s| s.identifier().to_string()).collect(),
            });
        }

        // Custom uploader by display name (or request URL host if unnamed).
        if let Ok(custom) = find_custom_uploader(q, config) {
            return Ok(custom);
        } else if let Err(e @ RouteTargetError::Ambiguous { .. }) = find_custom_uploader(q, config) {
            return Err(e);
        }

        Err(RouteTargetError::NotFound(q.into()))
    }

    /// Canonical string stored in `FileTypeRoute.target`.
    pub fn canonical_target(&self) -> String {
        match self {
            Self::BuiltIn(svc) => svc.identifier().to_string(),
            Self::CustomUploader { name, .. } => format!("{CUSTOM_TARGET_PREFIX}{name}"),
        }
    }

    /// User-visible name of the uploader (for task host column, history, and CLI output).
    pub fn display_name(&self) -> String {
        match self {
            Self::BuiltIn(svc) => svc.service_name().to_string(),
            Self::CustomUploader { name, .. } => name.clone(),
        }
    }

    /// Primary category label (`"Image"`, `"Text"`, or `"File"`).
    pub fn category_label(&self) -> &'static str {
        match self {
            Self::BuiltIn(UploaderService::Image(_)) => "Image",
            Self::BuiltIn(UploaderService::Text(_)) => "Text",
            Self::BuiltIn(UploaderService::File(_)) => "File",
            Self::CustomUploader { destination_type, .. } => {
                if destination_type.contains(CustomUploaderDestinationType::FileUploader) || destination_type.is_empty() {
                    "File"
                } else if destination_type.contains(CustomUploaderDestinationType::ImageUploader) {
                    "Image"
                } else if destination_type.contains(CustomUploaderDestinationType::TextUploader) {
                    "Text"
                } else {
                    "File"
                }
            }
        }
    }

    /// Display name with its category, without repeating the category when already present
    /// (matching XerahS `InstanceManager.DescribeInstance`).
    pub fn describe(&self) -> String {
        describe_with_category(&self.display_name(), self.category_label())
    }
}

/// Formats `display_name` with `(category)`, unless `display_name` already contains `(category)` (case-insensitive).
pub fn describe_with_category(display_name: &str, category: &str) -> String {
    let tag = format!("({category})");
    if display_name.to_ascii_lowercase().contains(&tag.to_ascii_lowercase()) {
        display_name.to_string()
    } else {
        format!("{display_name} ({category})")
    }
}

fn custom_uploader_display_name(item: &CustomUploaderItem) -> String {
    if !item.name.trim().is_empty() {
        item.name.trim().to_string()
    } else {
        url::host_name(&item.request_url)
    }
}

fn find_custom_uploader(query: &str, config: &UploadersConfig) -> Result<RouteTarget, RouteTargetError> {
    let matches: Vec<(usize, &CustomUploaderItem, String)> = config
        .custom_uploaders_list
        .iter()
        .enumerate()
        .filter_map(|(idx, item)| {
            let name = custom_uploader_display_name(item);
            (!name.is_empty() && name.eq_ignore_ascii_case(query)).then_some((idx, item, name))
        })
        .collect();
    match matches.len() {
        0 => Err(RouteTargetError::NotFound(query.into())),
        1 => {
            let (index, item, name) = &matches[0];
            Ok(RouteTarget::CustomUploader {
                name: name.clone(),
                index: *index,
                destination_type: item.destination_type,
            })
        }
        _ => Err(RouteTargetError::Ambiguous {
            query: query.into(),
            matches: matches.iter().map(|(i, _, n)| format!("{n} (#{i})")).collect(),
        }),
    }
}

/// Normalizes a file extension per XerahS (`InstanceManager.NormalizeOverrideExtension`):
/// lowercase, trimmed, no leading dot, preserves inner dots (`"tar.gz"`), rejects empty input or
/// input containing path separators, wildcards, whitespace, or a trailing dot.
pub fn normalize_extension(raw: &str) -> Option<String> {
    let ext = raw.trim().trim_start_matches('.').to_ascii_lowercase();
    if ext.is_empty()
        || ext.ends_with('.')
        || ext.contains(['/', '\\', '*', '?', ' ', '\t', '\r', '\n'])
        || ext.contains("..")
    {
        return None;
    }
    Some(ext)
}

/// Checks whether `target` can accept files with `extension` (matching XerahS `InstanceManager.CanTakeExtension`).
///
/// File uploaders accept any extension; Image uploaders accept image formats (plus video formats on Imgur);
/// Text uploaders accept [`TEXT_FILE_EXTENSIONS`]. Custom uploaders accept whatever categories their
/// `DestinationType` enables (`FileUploader` or unset accepts everything).
pub fn can_take_extension(target: &RouteTarget, extension: &str) -> Result<(), String> {
    let Some(ext) = normalize_extension(extension) else {
        return Err(format!("'{extension}' is not a valid file extension."));
    };
    let last = ext.rsplit('.').next().unwrap_or(&ext);

    let fits = match target {
        RouteTarget::BuiltIn(UploaderService::File(_)) => true,
        RouteTarget::BuiltIn(UploaderService::Image(id)) => {
            is_override_image_ext(last) || (id.eq_ignore_ascii_case("Imgur") && is_video_ext(last))
        }
        RouteTarget::BuiltIn(UploaderService::Text(_)) => is_override_text_ext(last),
        RouteTarget::CustomUploader { destination_type, .. } => {
            if destination_type.is_empty() || destination_type.contains(CustomUploaderDestinationType::FileUploader) {
                true
            } else {
                let img_ok = destination_type.contains(CustomUploaderDestinationType::ImageUploader) && is_override_image_ext(last);
                let txt_ok = destination_type.contains(CustomUploaderDestinationType::TextUploader) && is_override_text_ext(last);
                img_ok || txt_ok
            }
        }
    };

    if fits {
        Ok(())
    } else {
        let cat = target.category_label();
        let article = if cat == "Image" { "an Image" } else { "a Text" };
        Err(format!("{} is {article} uploader and cannot take .{ext} files.", target.describe()))
    }
}

pub fn is_override_image_ext(ext: &str) -> bool {
    let ext = ext.trim().trim_start_matches('.');
    IMAGE_EXTENSIONS.iter().any(|e| e.eq_ignore_ascii_case(ext))
        || EXTRA_IMAGE_EXTENSIONS.iter().any(|e| e.eq_ignore_ascii_case(ext))
}

pub fn is_override_text_ext(ext: &str) -> bool {
    let ext = ext.trim().trim_start_matches('.');
    TEXT_FILE_EXTENSIONS.iter().any(|e| e.eq_ignore_ascii_case(ext))
}

fn is_video_ext(ext: &str) -> bool {
    let ext = ext.trim().trim_start_matches('.');
    VIDEO_EXTENSIONS.iter().any(|e| e.eq_ignore_ascii_case(ext)) || ext.eq_ignore_ascii_case("gifv")
}

fn strip_prefix_ignore_ascii_case<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    (s.len() >= prefix.len() && s[..prefix.len()].eq_ignore_ascii_case(prefix)).then(|| &s[prefix.len()..])
}

fn base_file_name(file_name: &str) -> &str {
    file_name.trim().rsplit(['/', '\\']).next().unwrap_or("")
}

impl FileTypeRouteTable {
    /// Normalizes extensions, deduplicates (last entry wins), and sorts alphabetically by extension.
    pub fn normalize(&mut self) {
        let mut deduped: Vec<FileTypeRoute> = Vec::with_capacity(self.file_type_overrides.len());
        for route in self.file_type_overrides.drain(..) {
            let Some(ext) = normalize_extension(&route.extension) else { continue };
            let target = route.target.trim().to_string();
            if target.is_empty() {
                continue;
            }
            deduped.retain(|r| r.extension != ext);
            deduped.push(FileTypeRoute { extension: ext, target });
        }
        deduped.sort_by(|a, b| a.extension.cmp(&b.extension));
        self.file_type_overrides = deduped;
    }

    /// Sets or replaces the route for `extension` after validating compatibility with `target`.
    pub fn set(&mut self, extension: &str, target: &RouteTarget) -> Result<String, String> {
        let ext = normalize_extension(extension).ok_or_else(|| format!("'{extension}' is not a valid file extension."))?;
        can_take_extension(target, &ext)?;
        self.file_type_overrides.retain(|r| r.extension != ext);
        self.file_type_overrides.push(FileTypeRoute { extension: ext.clone(), target: target.canonical_target() });
        self.file_type_overrides.sort_by(|a, b| a.extension.cmp(&b.extension));
        Ok(ext)
    }

    /// Removes the route for `extension`. Returns `true` if a route existed and was removed.
    pub fn remove(&mut self, extension: &str) -> bool {
        let Some(ext) = normalize_extension(extension) else { return false };
        let before = self.file_type_overrides.len();
        self.file_type_overrides.retain(|r| r.extension != ext);
        self.file_type_overrides.len() != before
    }

    /// Returns the longest matching route for `file_name` (case-insensitive, stripping directory path).
    /// Bare names without a preceding stem (e.g. `"md"` or `".md"`) do not match `"md"`.
    pub fn find_route(&self, file_name: &str) -> Option<&FileTypeRoute> {
        let name = base_file_name(file_name).to_ascii_lowercase();
        if name.is_empty() {
            return None;
        }
        self.file_type_overrides
            .iter()
            .filter(|r| {
                !r.extension.is_empty()
                    && name.len() > r.extension.len() + 1
                    && name.as_bytes()[name.len() - r.extension.len() - 1] == b'.'
                    && name.ends_with(&r.extension)
            })
            .max_by_key(|r| r.extension.len())
    }

    /// Returns the extension (without leading dot) to keep when renaming `file_name` with a name pattern,
    /// preserving any matching multi-part route extension (such as `TAR.GZ`) in its original casing
    /// (matching XerahS `InstanceManager.GetExtensionToKeep`).
    pub fn extension_to_keep(&self, file_name: &str) -> String {
        let name = base_file_name(file_name);
        if name.is_empty() {
            return String::new();
        }
        let multi = self
            .file_type_overrides
            .iter()
            .filter(|r| {
                r.extension.contains('.')
                    && name.len() > r.extension.len() + 1
                    && name.as_bytes()[name.len() - r.extension.len() - 1] == b'.'
                    && name[name.len() - r.extension.len()..].eq_ignore_ascii_case(&r.extension)
            })
            .max_by_key(|r| r.extension.len());
        if let Some(r) = multi {
            name[name.len() - r.extension.len()..].to_string()
        } else {
            file_name_extension(name)
        }
    }
}

/// Why a particular uploader was selected for an upload.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RouteSource {
    /// Explicitly picked for this one upload (`--uploader` or per-upload picker); beats everything.
    ExplicitOverride,
    /// Matched an entry in `FileTypeRouteTable`; beats category destinations and legacy filters.
    FileTypeRoute { extension: String },
    /// Matched a legacy `TaskSettingsUpload.UploaderFilters` rule.
    LegacyUploaderFilter { uploader: String },
    /// Fell through to the default destination for `DataKind`.
    CategoryDefault(DataKind),
}

/// Resolved destination and human-readable explanation of which rule matched.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RouteResolution {
    pub target: RouteTarget,
    pub source: RouteSource,
    pub rule_description: String,
}

/// Outcome of resolving an upload route.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RouteOutcome {
    Resolved(RouteResolution),
    /// A configured file-extension route matched, but its target uploader is missing or removed.
    /// Per R008 §3.3, the upload must stop with an error instead of silently redirecting.
    BrokenRoute {
        extension: String,
        missing_target: String,
    },
}

impl RouteOutcome {
    pub fn host_name(&self) -> String {
        match self {
            Self::Resolved(r) => r.target.display_name(),
            Self::BrokenRoute { missing_target, .. } => missing_target.clone(),
        }
    }
}

/// The single shared upload route resolver (R008 §3.3).
///
/// Precedence:
/// 1. `explicit_override` (picked for this single upload)
/// 2. `routes` (`FileTypeRouteTable`, category-independent, longest extension wins)
/// 3. `filters` (legacy `TaskSettingsUpload.UploaderFilters`)
/// 4. `destinations` (category default for `kind`)
pub fn resolve_upload_route(
    config: &UploadersConfig,
    destinations: &Destinations,
    routes: &FileTypeRouteTable,
    filters: &[UploaderFilter],
    explicit_override: Option<&RouteTarget>,
    kind: DataKind,
    file_name: &str,
) -> RouteOutcome {
    if let Some(target) = explicit_override {
        return RouteOutcome::Resolved(RouteResolution {
            target: target.clone(),
            source: RouteSource::ExplicitOverride,
            rule_description: "Explicit destination chosen for this upload.".into(),
        });
    }

    if let Some(route) = routes.find_route(file_name) {
        return match RouteTarget::resolve(&route.target, config) {
            Ok(target) => RouteOutcome::Resolved(RouteResolution {
                target,
                source: RouteSource::FileTypeRoute { extension: route.extension.clone() },
                rule_description: format!(
                    "File type route for .{} (applies to image, text and file uploads alike).",
                    route.extension
                ),
            }),
            Err(_) => RouteOutcome::BrokenRoute {
                extension: route.extension.clone(),
                missing_target: route.target.clone(),
            },
        };
    }

    if let Some(svc) = crate::match_filter(filters, file_name) {
        let ext = file_name_extension(file_name);
        return RouteOutcome::Resolved(RouteResolution {
            target: RouteTarget::BuiltIn(svc),
            source: RouteSource::LegacyUploaderFilter { uploader: svc.identifier().into() },
            rule_description: format!("Legacy uploader filter matched .{ext}."),
        });
    }

    let default_service = default_service_for_kind(destinations, kind);
    let kind_label = match kind {
        DataKind::Image => "Image",
        DataKind::Text => "Text",
        DataKind::File => "File",
    };
    let ext = file_name_extension(file_name);
    let no_route_note = if ext.is_empty() {
        "No route for files without an extension.".to_string()
    } else {
        format!("No file type route for .{ext}.")
    };
    RouteOutcome::Resolved(RouteResolution {
        target: RouteTarget::BuiltIn(default_service),
        source: RouteSource::CategoryDefault(kind),
        rule_description: format!("{kind_label} upload; default {kind_label} uploader. {no_route_note}"),
    })
}

fn default_service_for_kind(destinations: &Destinations, kind: DataKind) -> UploaderService {
    match kind {
        DataKind::Image if destinations.image != "FileUploader" => UploaderService::from_identifier(&destinations.image)
            .unwrap_or(UploaderService::File("Dropbox")),
        DataKind::Image => UploaderService::from_identifier(&destinations.image_file)
            .unwrap_or(UploaderService::File("Dropbox")),
        DataKind::Text if destinations.text != "FileUploader" => UploaderService::from_identifier(&destinations.text)
            .unwrap_or(UploaderService::File("Dropbox")),
        DataKind::Text => UploaderService::from_identifier(&destinations.text_file)
            .unwrap_or(UploaderService::File("Dropbox")),
        DataKind::File => UploaderService::from_identifier(&destinations.file)
            .unwrap_or(UploaderService::File("Dropbox")),
    }
}

/// Uploads `data` directly to a resolved [`RouteTarget`].
pub fn upload_resolved(
    job: &Job,
    config: &UploadersConfig,
    target: &RouteTarget,
    data: Arc<[u8]>,
    file_name: &str,
    interaction: &Arc<dyn Interaction>,
) -> UploadResult {
    match target {
        RouteTarget::BuiltIn(svc) => crate::upload_to_service(job, config, *svc, data, file_name, interaction),
        RouteTarget::CustomUploader { index, destination_type, .. } => {
            let kind = if destination_type.contains(CustomUploaderDestinationType::FileUploader) || destination_type.is_empty() {
                CustomUploaderDestinationType::FileUploader
            } else if destination_type.contains(CustomUploaderDestinationType::TextUploader) {
                CustomUploaderDestinationType::TextUploader
            } else {
                CustomUploaderDestinationType::ImageUploader
            };
            let text_input = if kind == CustomUploaderDestinationType::TextUploader {
                String::from_utf8_lossy(&data).into_owned()
            } else {
                String::new()
            };
            crate::services::custom(job, config, kind, *index as i32, Some(data), file_name, &text_input, interaction)
        }
    }
}

/// Uploads `data` using the unified route resolver (`resolve_upload_route`).
/// Never silently redirects when a configured extension route points to a missing uploader (R008 §3.3).
#[allow(clippy::too_many_arguments)]
pub fn upload_with_routes(
    job: &Job,
    config: &UploadersConfig,
    destinations: &Destinations,
    routes: &FileTypeRouteTable,
    filters: &[UploaderFilter],
    explicit_override: Option<&RouteTarget>,
    kind: DataKind,
    data: Arc<[u8]>,
    file_name: &str,
    interaction: &Arc<dyn Interaction>,
) -> UploadResult {
    match resolve_upload_route(config, destinations, routes, filters, explicit_override, kind, file_name) {
        RouteOutcome::BrokenRoute { extension, missing_target } => UploadResult::error(format!(
            "File type route for .{extension} points to '{missing_target}', which is missing or removed. Fix or remove the route (`sharex route remove {extension}`) before uploading."
        )),
        RouteOutcome::Resolved(res) => {
            let mut result = upload_resolved(job, config, &res.target, data, file_name, interaction);
            if !result.errors.is_empty() {
                let host = res.target.display_name();
                let title = sharex_l10n::tr(sharex_l10n::main::WorkerTask_ErrorTitle).replace("{0}", &host);
                if !title.is_empty() && !result.errors.iter().any(|e| e.starts_with(&title)) {
                    result.errors.insert(0, title);
                }
            }
            result
        }
    }
}

/// Cross-process synchronized store for `FileTypeRoutes.json` (R008 §3.12 & XerahS finding #5).
///
/// Readers check the file's modified timestamp and re-read automatically when another process updates it.
/// Writers hold a cross-process lock file (`FileTypeRoutes.json.lock`) across read, modify, and atomic write.
pub struct RouteStore {
    path: PathBuf,
    sandbox: bool,
    state: Mutex<(Option<SystemTime>, FileTypeRouteTable)>,
}

impl RouteStore {
    pub fn load(path: impl Into<PathBuf>, sandbox: bool) -> Self {
        let path = path.into();
        let (stamp, table) = read_table_from_disk(&path);
        Self { path, sandbox, state: Mutex::new((stamp, table)) }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Returns a fresh snapshot of the route table, reloading from disk if another process modified it.
    pub fn snapshot(&self) -> FileTypeRouteTable {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        sync_if_changed(&self.path, &mut guard);
        guard.1.clone()
    }

    /// Convenience helper calling [`FileTypeRouteTable::extension_to_keep`] against the synchronized table.
    pub fn extension_to_keep(&self, file_name: &str) -> String {
        self.snapshot().extension_to_keep(file_name)
    }

    /// Sets a file extension route atomically under the cross-process lock.
    pub fn set_route(&self, extension: &str, target: &RouteTarget) -> Result<String, String> {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let _lock = if self.sandbox { None } else { Some(acquire_file_lock(&self.path).map_err(|e| e.to_string())?) };
        read_while_locked(&self.path, &mut guard);
        let ext = guard.1.set(extension, target)?;
        if !self.sandbox {
            write_table_atomic(&self.path, &guard.1).map_err(|e| e.to_string())?;
            guard.0 = file_mtime(&self.path);
        }
        Ok(ext)
    }

    /// Removes a file extension route atomically under the cross-process lock.
    pub fn remove_route(&self, extension: &str) -> Result<bool, String> {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let _lock = if self.sandbox { None } else { Some(acquire_file_lock(&self.path).map_err(|e| e.to_string())?) };
        read_while_locked(&self.path, &mut guard);
        if !guard.1.remove(extension) {
            return Ok(false);
        }
        if !self.sandbox {
            write_table_atomic(&self.path, &guard.1).map_err(|e| e.to_string())?;
            guard.0 = file_mtime(&self.path);
        }
        Ok(true)
    }
}

fn file_mtime(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).ok().and_then(|m| m.modified().ok())
}

fn read_table_from_disk(path: &Path) -> (Option<SystemTime>, FileTypeRouteTable) {
    let stamp = file_mtime(path);
    let mut table = match std::fs::read_to_string(path) {
        Ok(raw) => serde_json::from_str::<FileTypeRouteTable>(&raw).unwrap_or_default(),
        Err(_) => FileTypeRouteTable::default(),
    };
    table.normalize();
    (stamp, table)
}

fn read_while_locked(path: &Path, state: &mut (Option<SystemTime>, FileTypeRouteTable)) {
    let disk_stamp = file_mtime(path);
    if disk_stamp.is_none() || disk_stamp == state.0 {
        return;
    }
    if let Ok(raw) = std::fs::read_to_string(path)
        && let Ok(mut table) = serde_json::from_str::<FileTypeRouteTable>(&raw)
    {
        table.normalize();
        state.1 = table;
        state.0 = disk_stamp;
    }
}

fn sync_if_changed(path: &Path, state: &mut (Option<SystemTime>, FileTypeRouteTable)) {
    let disk_stamp = file_mtime(path);
    if disk_stamp.is_none() || disk_stamp == state.0 {
        return;
    }
    if let Ok(_lock) = acquire_file_lock(path) {
        read_while_locked(path, state);
    }
}

fn write_table_atomic(path: &Path, table: &FileTypeRouteTable) -> std::io::Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(table).map_err(std::io::Error::other)?;
    let tmp = path.with_extension(format!("tmp.{}", crypto::random_alphanumeric(8)));
    std::fs::write(&tmp, json.as_bytes())?;
    if let Err(e) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    Ok(())
}

struct LockGuard(PathBuf);

impl Drop for LockGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn acquire_file_lock(target: &Path) -> std::io::Result<LockGuard> {
    if let Some(parent) = target.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    let lock_path = PathBuf::from(format!("{}.lock", target.display()));
    for _ in 0..100 {
        match OpenOptions::new().write(true).create_new(true).open(&lock_path) {
            Ok(_) => return Ok(LockGuard(lock_path)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                // Reclaim stale lock left behind by a crashed process (> 30s old).
                if let Some(mtime) = file_mtime(&lock_path)
                    && SystemTime::now().duration_since(mtime).unwrap_or_default() > Duration::from_secs(30)
                {
                    let _ = std::fs::remove_file(&lock_path);
                    continue;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::new(std::io::ErrorKind::TimedOut, format!("timed out acquiring lock {}", lock_path.display())))
}
