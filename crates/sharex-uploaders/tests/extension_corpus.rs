//! SC-02 / ShareX#134 / R008 criterion 7 (migration parity): after `migrate_from_legacy`, a legacy ShareX 18
//! config routes every file extension to the same destination the C# app would pick, with zero differences.
//!
//! The expected destination comes from an oracle written here, never from the Rust routing code: the image
//! and text extension lists are copied verbatim from `legacy/ShareX.HelpersLib/Helpers/FileHelpers.cs` (not
//! imported from `sharex_core::files`, so drift between the two fails this test), and a name's destination is
//! whatever ShareX 18's `FindDataType` -> image/text/file destination rule picks.

use sharex_core::settings::{ApplicationConfig, HotkeysConfig};
use sharex_uploaders::config::{LocalhostAccount, UploadersConfig};
use sharex_uploaders::custom::{CustomUploaderDestinationType, CustomUploaderItem};
use sharex_uploaders::instances::{FileTypeRef, PremadeFileType, migrate_from_legacy};
use sharex_uploaders::routes::{FileTypeRouteTable, RouteOutcome, RouteTarget, resolve_upload_route_for_task};
use sharex_uploaders::{DataKind, Destinations};

/// `FileHelpers.ImageFileExtensions` (legacy/ShareX.HelpersLib/Helpers/FileHelpers.cs, line 42).
const LEGACY_IMAGE_FILE_EXTENSIONS: &[&str] = &["jpg", "jpeg", "png", "gif", "bmp", "ico", "webp"];

/// `FileHelpers.TextFileExtensions` (legacy/ShareX.HelpersLib/Helpers/FileHelpers.cs, lines 43-44).
const LEGACY_TEXT_FILE_EXTENSIONS: &[&str] = &[
    "txt", "log", "nfo", "c", "cpp", "cc", "cxx", "h", "hpp", "hxx", "cs", "vb",
    "html", "htm", "xhtml", "xht", "xml", "css", "js", "php", "bat", "java", "lua", "py", "pl", "cfg", "ini",
    "dart", "go", "gohtml",
];

/// `FileHelpers.GetFileNameExtension(filePath, includeDot: false, checkSecondExtension: true)`: the part
/// after the last dot, kept whole when the second-to-last part is `tar` (`archive.tar.gz` -> `tar.gz`),
/// and empty when the name has no extension.
fn legacy_file_extension(file_path: &str) -> String {
    let Some(pos) = file_path.rfind('.') else {
        return String::new();
    };
    let extension = &file_path[pos + 1..];
    if extension.is_empty() {
        return String::new();
    }
    let stem = &file_path[..pos];
    if let Some(pos2) = stem.rfind('.')
        && stem[pos2 + 1..].eq_ignore_ascii_case("tar")
    {
        let ext2 = &stem[pos2 + 1..];
        return format!("{ext2}.{extension}");
    }
    extension.to_string()
}

/// `FileHelpers.FindDataType` through `IsImageFile` / `IsTextFile`: Image when the extension is in the
/// image list, else Text when it is in the text list, else File. ShareX 18 sends the upload to the
/// image, text or file destination respectively, so this also decides the expected destination below.
fn legacy_data_kind(file_path: &str) -> DataKind {
    let ext = legacy_file_extension(file_path);
    if LEGACY_IMAGE_FILE_EXTENSIONS.iter().any(|e| e.eq_ignore_ascii_case(&ext)) {
        DataKind::Image
    } else if LEGACY_TEXT_FILE_EXTENSIONS.iter().any(|e| e.eq_ignore_ascii_case(&ext)) {
        DataKind::Text
    } else {
        DataKind::File
    }
}

/// The corpus: one name per extension of both ShareX 18 lists, common extensions the lists do not
/// contain, case variants, multi-dot names, and the degenerate names (no extension, hidden, trailing dot).
fn corpus() -> Vec<String> {
    let mut names: Vec<String> = LEGACY_IMAGE_FILE_EXTENSIONS.iter().map(|ext| format!("photo.{ext}")).collect();
    names.extend(LEGACY_TEXT_FILE_EXTENSIONS.iter().map(|ext| format!("notes.{ext}")));
    names.extend(
        [
            // Common extensions ShareX 18 does not list: `avif`, `heic` and `svg` are NOT in its image
            // list, and `md` / `json` are NOT in its text list, so the legacy app treats them as files.
            "document.pdf", "archive.zip", "backup.7z", "clip.mp4", "song.mp3", "audio.ogg", "video.ogv",
            "picture.avif", "photo.heic", "vector.svg", "notes.md", "data.json", "report.docx", "installer.exe",
            // A compound extension the legacy helper keeps whole.
            "archive.tar.gz",
            "archive.tar.txt",
            "ARCHIVE.TAR.PNG",
            "notes.v2.txt",
            // Uppercase and mixed-case extensions.
            "PHOTO.JPG", "capture.Png", "notes.TXT",
            // Names with several dots.
            "my.photo.JPEG", "report.v2.txt",
            // No extension.
            "README",
            // Hidden files.
            ".gitignore", ".jpg",
            // A trailing dot, and a bare name that is an extension without the dot.
            "draft.", "jpg",
        ]
        .into_iter()
        .map(String::from),
    );
    names
}

/// How a resolved destination is named for the comparison below: `name [uploader]`.
fn describe_target(target: &RouteTarget) -> String {
    match target {
        RouteTarget::Instance { name, uploader, .. } => format!("{name} [{uploader}]"),
        RouteTarget::BuiltIn(svc) => format!("{} [{}]", svc.service_name(), svc.identifier()),
        RouteTarget::CustomUploader { name, .. } => format!("{name} [CustomUploader]"),
    }
}

/// The instance a premade route points to.
fn route_instance_id(table: &FileTypeRouteTable, file_type: PremadeFileType) -> Option<&str> {
    table
        .routes
        .iter()
        .find(|r| r.file_type == FileTypeRef::Premade(file_type))
        .map(|r| r.instance_id.as_str())
}

/// A legacy config whose image, text and file destinations are three different uploaders (built-in, custom
/// uploader by selected index, shared folder by selected index), so a wrong route lands on a visible
/// destination.
fn distinct_destinations() -> (ApplicationConfig, HotkeysConfig, UploadersConfig) {
    let mut app = ApplicationConfig::default();
    app.default_task_settings.image_destination = "Imgur".into();
    app.default_task_settings.text_destination = "CustomTextUploader".into();
    app.default_task_settings.file_destination = "SharedFolder".into();

    let mut uploaders = UploadersConfig::default();
    uploaders.custom_uploaders_list.push(CustomUploaderItem {
        name: "My Custom Paste".into(),
        destination_type: CustomUploaderDestinationType::TextUploader,
        request_url: "https://paste.example/up".into(),
        ..Default::default()
    });
    uploaders.custom_text_uploader_selected = 0;
    uploaders.localhost_account_list.push(LocalhostAccount { name: Some("LAN Share".into()), ..Default::default() });
    uploaders.localhost_selected_files = 0;

    let hotkeys = HotkeysConfig { hotkeys: Vec::new(), ..Default::default() };
    (app, hotkeys, uploaders)
}

/// A legacy config whose text destination is the same shared folder as its file destination.
fn text_and_file_destination_coincide() -> (ApplicationConfig, HotkeysConfig, UploadersConfig) {
    let mut app = ApplicationConfig::default();
    app.default_task_settings.image_destination = "Imgur".into();
    app.default_task_settings.text_destination = "SharedFolder".into();
    app.default_task_settings.file_destination = "SharedFolder".into();

    let mut uploaders = UploadersConfig::default();
    uploaders.localhost_account_list.push(LocalhostAccount { name: Some("LAN Share".into()), ..Default::default() });
    uploaders.localhost_selected_text = 0;
    uploaders.localhost_selected_files = 0;

    let hotkeys = HotkeysConfig { hotkeys: Vec::new(), ..Default::default() };
    (app, hotkeys, uploaders)
}

/// Resolves every corpus name through the migrated table and compares the destination with the ShareX 18
/// oracle. Each name is resolved with the `DataKind` the legacy app derives from its extension, and again
/// as a plain file upload: a migrated table routes by extension, so both must pick the legacy destination.
/// Any genuine difference is reported in `rust_vs_legacy_routing_differences` in the failure message.
fn assert_corpus_routes_like_legacy(
    uploaders: &UploadersConfig,
    table: &FileTypeRouteTable,
    image: &str,
    text: &str,
    file: &str,
) {
    // Deliberately unlike every legacy destination used below: the migrated table itself must route every
    // name, so any fall-through to the per-category default shows up as a difference.
    let dests = Destinations {
        image: "Dropbox".into(),
        image_file: "Dropbox".into(),
        text: "Dropbox".into(),
        text_file: "Dropbox".into(),
        file: "Dropbox".into(),
        url_shortener: "Isgd".into(),
    };
    let corpus = corpus();
    let mut differences: Vec<String> = Vec::new();
    for name in &corpus {
        let derived = legacy_data_kind(name);
        let expected = match derived {
            DataKind::Image => image,
            DataKind::Text => text,
            DataKind::File => file,
        };
        // The Rust app derives the upload's DataKind from the extension (upload_jobs::find_data_type); the
        // CLI can also upload any name as a plain file.
        let kinds = match derived {
            DataKind::File => vec![DataKind::File],
            DataKind::Image => vec![DataKind::Image, DataKind::File],
            DataKind::Text => vec![DataKind::Text, DataKind::File],
        };
        for kind in kinds {
            match resolve_upload_route_for_task(uploaders, &dests, table, &[], &[], None, kind, name) {
                RouteOutcome::Resolved(res) => {
                    let actual = describe_target(&res.target);
                    if actual != expected {
                        differences.push(format!(
                            "{name} ({kind:?}): routed to {actual}; legacy ShareX 18 picks {expected}"
                        ));
                    }
                }
                RouteOutcome::BrokenRoute { extension, missing_target } => {
                    differences.push(format!(
                        "{name} ({kind:?}): route '{extension}' -> {missing_target} is broken; legacy ShareX 18 picks {expected}"
                    ));
                }
            }
        }
    }
    assert!(
        differences.is_empty(),
        "rust_vs_legacy_routing_differences ({} of {} corpus names):\n{}",
        differences.len(),
        corpus.len(),
        differences.join("\n")
    );
}

#[test]
fn migrated_routes_send_every_extension_to_the_legacy_destination() {
    let (app, hotkeys, uploaders) = distinct_destinations();
    let migrated = migrate_from_legacy(&app, &hotkeys, &uploaders);

    // Exactly the three ShareX 18 routes, each to its own instance: no Videos / Audio / Documents /
    // Archives route exists, so those files keep falling to Other files like the legacy app.
    assert_eq!(
        migrated.report.created_routes,
        ["Images -> Imgur", "Text -> My Custom Paste", "Other files -> LAN Share"]
    );
    assert!(migrated.report.unmapped.is_empty(), "{:?}", migrated.report.unmapped);
    assert!(migrated.hotkey_route_overrides.is_empty(), "{:?}", migrated.hotkey_route_overrides);
    let images = route_instance_id(&migrated.table, PremadeFileType::Images).expect("Images route");
    let text = route_instance_id(&migrated.table, PremadeFileType::Text).expect("Text route");
    let other = route_instance_id(&migrated.table, PremadeFileType::OtherFiles).expect("Other files route");
    assert_ne!(images, text);
    assert_ne!(text, other);
    assert_ne!(images, other);

    // The corpus covers every extension of both ShareX 18 lists.
    let corpus = corpus();
    for ext in LEGACY_IMAGE_FILE_EXTENSIONS.iter().chain(LEGACY_TEXT_FILE_EXTENSIONS.iter()) {
        assert!(
            corpus.iter().any(|name| legacy_file_extension(name).eq_ignore_ascii_case(ext)),
            "corpus misses legacy extension '{ext}'"
        );
    }

    assert_corpus_routes_like_legacy(
        &uploaders,
        &migrated.table,
        "Imgur [Imgur]",
        "My Custom Paste [CustomUploader]",
        "LAN Share [SharedFolder]",
    );
}

#[test]
fn migrated_routes_match_legacy_when_text_and_file_destinations_are_the_same() {
    let (app, hotkeys, uploaders) = text_and_file_destination_coincide();
    let migrated = migrate_from_legacy(&app, &hotkeys, &uploaders);

    // The text route and the catch-all point at one shared folder, exactly like the legacy config.
    assert_eq!(
        migrated.report.created_routes,
        ["Images -> Imgur", "Text -> LAN Share", "Other files -> LAN Share"]
    );
    assert!(migrated.report.unmapped.is_empty(), "{:?}", migrated.report.unmapped);
    assert_eq!(
        route_instance_id(&migrated.table, PremadeFileType::Text).expect("Text route"),
        route_instance_id(&migrated.table, PremadeFileType::OtherFiles).expect("Other files route")
    );

    assert_corpus_routes_like_legacy(
        &uploaders,
        &migrated.table,
        "Imgur [Imgur]",
        "LAN Share [SharedFolder]",
        "LAN Share [SharedFolder]",
    );
}
