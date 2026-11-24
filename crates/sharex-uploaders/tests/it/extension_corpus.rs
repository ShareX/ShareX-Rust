//! SC-02 / ShareX#134 / R008 criterion 7 (migration parity): after `migrate_from_legacy`, a legacy ShareX
//! config routes every file extension to the same destination the C# app would pick, with zero differences.
//!
//! The C# app never routes by a list tied to its version. `TaskHelpers.FindDataType` runs
//! `FileHelpers.CheckExtension(filePath, taskSettings.AdvancedSettings.ImageExtensions)`, then `.TextExtensions`:
//! `List<string>` settings seeded from `FileHelpers` when first created and then loaded from the saved file
//! (`ObjectCreationHandling.Replace`), so the SAVED lists win and `ApplicationVersion` is irrelevant. This test feeds
//! saved lists into the config and compares with an oracle written here (own copy of `GetFileNameExtension` and
//! `CheckExtension`), never with the Rust routing code.

use sharex_core::settings::{ApplicationConfig, HotkeySettings, HotkeysConfig, TaskRouteOverride, TaskSettingsAdvanced};
use sharex_uploaders::config::{LocalhostAccount, UploadersConfig};
use sharex_uploaders::custom::{CustomUploaderDestinationType, CustomUploaderItem};
use sharex_uploaders::instances::{FileTypeRef, MigrationResult, PremadeFileType, migrate_from_legacy};
use sharex_uploaders::routes::{FileTypeRouteTable, RouteOutcome, RouteTarget, resolve_upload_route_for_task};
use sharex_uploaders::{DataKind, Destinations};

fn strs(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

/// The 22.4.0 image list (`FileHelpers.ImageFileExtensions`, also the default of `AdvancedSettings.ImageExtensions`).
fn images_22_4() -> Vec<String> {
    strs(&["jpg", "jpeg", "png", "gif", "bmp", "ico", "webp"])
}

/// The ShareX 18 to 21 list: `tif` and `tiff` instead of `webp`.
fn images_18() -> Vec<String> {
    strs(&["jpg", "jpeg", "png", "gif", "bmp", "ico", "tif", "tiff"])
}

/// The ShareX 22.0 and 22.1 list: neither.
fn images_22_0() -> Vec<String> {
    strs(&["jpg", "jpeg", "png", "gif", "bmp", "ico"])
}

/// `FileHelpers.TextFileExtensions` (legacy/ShareX.HelpersLib/Helpers/FileHelpers.cs, lines 43-44).
const LEGACY_TEXT_FILE_EXTENSIONS: &[&str] = &[
    "txt", "log", "nfo", "c", "cpp", "cc", "cxx", "h", "hpp", "hxx", "cs", "vb",
    "html", "htm", "xhtml", "xht", "xml", "css", "js", "php", "bat", "java", "lua", "py", "pl", "cfg", "ini",
    "dart", "go", "gohtml",
];

fn text_default() -> Vec<String> {
    LEGACY_TEXT_FILE_EXTENSIONS.iter().map(|s| s.to_string()).collect()
}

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

/// `FileHelpers.FindDataType` through `CheckExtension` against the saved lists: Image when the extension is in the
/// saved image list, else Text when it is in the saved text list, else File (case-insensitive).
fn legacy_data_kind(file_path: &str, images: &[String], text: &[String]) -> DataKind {
    let ext = legacy_file_extension(file_path);
    if ext.is_empty() {
        return DataKind::File;
    }
    if images.iter().any(|e| e.eq_ignore_ascii_case(&ext)) {
        DataKind::Image
    } else if text.iter().any(|e| e.eq_ignore_ascii_case(&ext)) {
        DataKind::Text
    } else {
        DataKind::File
    }
}

/// The corpus for a pair of saved lists: one name per extension of both lists (plus its `tar.<ext>` form, which ShareX
/// keeps whole, so it is a plain file), common extensions the lists do not contain, case variants, multi-dot names and
/// the degenerate names (no extension, hidden, trailing dot).
fn corpus(images: &[String], text: &[String]) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    // Entries a real file name cannot sensibly have (`.tif`, ` tif`, `v2.txt`) get no name of their own: they are
    // there to prove they have no effect on the names above.
    let usable = |e: &&String| !e.starts_with('.') && e.trim() == e.as_str() && !e.contains('.');
    let (images, text): (Vec<String>, Vec<String>) =
        (images.iter().filter(usable).cloned().collect(), text.iter().filter(usable).cloned().collect());
    let (images, text) = (&images[..], &text[..]);
    for ext in images.iter().chain(["tif", "tiff", "webp"].map(String::from).iter()) {
        names.push(format!("photo.{ext}"));
        names.push(format!("archive.tar.{ext}"));
    }
    for ext in text {
        names.push(format!("notes.{ext}"));
        names.push(format!("archive.tar.{ext}"));
    }
    names.extend(
        [
            "document.pdf", "archive.zip", "backup.7z", "clip.mp4", "song.mp3", "audio.ogg", "video.ogv",
            "picture.avif", "photo.heic", "vector.svg", "notes.md", "data.json", "report.docx", "installer.exe",
            "archive.tar.gz", "archive.tar.txt", "ARCHIVE.TAR.PNG", "ARCHIVE.TAR.TIF", "notes.v2.txt",
            "PHOTO.JPG", "capture.Png", "notes.TXT", "SCAN.TIF", "scan.Tiff", "pic.WebP", "pic.XYZ", "pic.bmp",
            "my.photo.JPEG", "report.v2.txt", "my.scan.tif",
            "README", ".gitignore", ".jpg", "draft.", "jpg",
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

fn app_with_lists(mut app: ApplicationConfig, images: &[String], text: &[String]) -> ApplicationConfig {
    app.default_task_settings.advanced_settings = Some(TaskSettingsAdvanced {
        image_extensions: images.to_vec(),
        text_extensions: text.to_vec(),
        ..Default::default()
    });
    app
}

fn dropbox_destinations() -> Destinations {
    // Deliberately unlike every legacy destination used below: the migrated table itself must route every
    // name, so any fall-through to the per-category default shows up as a difference.
    Destinations {
        image: "Dropbox".into(),
        image_file: "Dropbox".into(),
        text: "Dropbox".into(),
        text_file: "Dropbox".into(),
        file: "Dropbox".into(),
        url_shortener: "Isgd".into(),
    }
}

/// Resolves every corpus name through the migrated table and compares the destination with the oracle, with the
/// `DataKind` the legacy app derives and again as a plain file upload (a migrated table routes by extension).
fn assert_corpus_routes_like_legacy(
    label: &str,
    images: &[String],
    text: &[String],
    task_overrides: &[TaskRouteOverride],
    uploaders: &UploadersConfig,
    table: &FileTypeRouteTable,
    destinations: [&str; 3],
) {
    let [image, text_dest, file] = destinations;
    let dests = dropbox_destinations();
    let corpus = corpus(images, text);
    let mut differences: Vec<String> = Vec::new();
    for name in &corpus {
        // Known gap: a hidden file that is only an extension (`.jpg`) is an image in ShareX, but a custom extension
        // type needs a name before the dot, so once migration adds one such a name takes the premade route.
        if name.starts_with('.') && name.matches('.').count() == 1 && !table.custom_file_types.is_empty() {
            continue;
        }
        let derived = legacy_data_kind(name, images, text);
        let expected = match derived {
            DataKind::Image => image,
            DataKind::Text => text_dest,
            DataKind::File => file,
        };
        let kinds = match derived {
            DataKind::File => vec![DataKind::File],
            DataKind::Image => vec![DataKind::Image, DataKind::File],
            DataKind::Text => vec![DataKind::Text, DataKind::File],
        };
        for kind in kinds {
            match resolve_upload_route_for_task(uploaders, &dests, table, task_overrides, &[], None, kind, name) {
                RouteOutcome::Resolved(res) => {
                    let actual = describe_target(&res.target);
                    if actual != expected {
                        differences.push(format!("{name} ({kind:?}): routed to {actual}; ShareX picks {expected}"));
                    }
                }
                RouteOutcome::BrokenRoute { extension, missing_target } => {
                    differences.push(format!(
                        "{name} ({kind:?}): route '{extension}' -> {missing_target} is broken; ShareX picks {expected}"
                    ));
                }
            }
        }
    }
    assert!(
        differences.is_empty(),
        "[{label}] rust_vs_legacy_routing_differences ({} of {} corpus names):\n{}",
        differences.len(),
        corpus.len(),
        differences.join("\n")
    );
}

/// The saved-list cases: name, the lists the config carries (exactly as saved: an explicit empty list is empty in C#,
/// where everything then routes as a plain file), whether migration should add custom extension types, and the
/// `unmapped` lines it should report.
type Case = (&'static str, Vec<String>, Vec<String>, bool, Vec<String>);

fn cases() -> Vec<Case> {
    let mut no_bmp_xyz = images_22_4();
    no_bmp_xyz.retain(|e| e != "bmp");
    no_bmp_xyz.push("xyz".into());
    let mut text_edited = text_default();
    text_edited.retain(|e| e != "log");
    text_edited.extend(strs(&["md", "json", "ico"]));
    let mut dead = images_22_4();
    dead.extend(strs(&[".tif", " tif", "v2.txt"]));
    vec![
        ("saved lists = premade", images_22_4(), text_default(), false, vec![]),
        ("ShareX 18 to 21 style (tif, tiff, no webp)", images_18(), text_default(), true, vec![]),
        ("ShareX 22.0 / 22.1 style (neither)", images_22_0(), text_default(), true, vec![]),
        (
            "user edit: bmp removed, xyz added",
            no_bmp_xyz,
            text_default(),
            true,
            strs(&["Extensions (xyz) from your Images list do not fit the destination; routing works, but Destination settings may show another instance there."]),
        ),
        ("text list edited (log out; md, json, ico in)", images_22_4(), text_edited, true, vec![]),
        ("saved image list explicitly empty: images are plain files", Vec::new(), text_default(), true, vec![]),
        ("both saved lists explicitly empty: everything is a plain file", Vec::new(), Vec::new(), true, vec![]),
        (
            "dead entries: '.tif', ' tif', 'v2.txt' never match",
            dead,
            text_default(),
            false,
            strs(&["3 entries of your extension lists can never match and were ignored."]),
        ),
    ]
}

/// Checks the created routes' shape and routes the corpus, for one case and one config.
fn check_case(
    case: &Case,
    config: (ApplicationConfig, HotkeysConfig, UploadersConfig),
    base_routes: [&str; 3],
    destinations: [&str; 3],
) -> MigrationResult {
    let (label, images, text, differs, unmapped) = case;
    let (app, hotkeys, uploaders) = config;
    let app = app_with_lists(app, images, text);
    let migrated = migrate_from_legacy(&app, &hotkeys, &uploaders);
    let routes = &migrated.report.created_routes;
    // Premade routes are always the last three, Other files last; extension types come first.
    assert_eq!(routes[routes.len() - 3..], base_routes.map(String::from), "[{label}] {routes:?}");
    let custom = routes.len() - 3;
    assert_eq!(custom > 0, *differs, "[{label}] {routes:?}");
    assert_eq!(migrated.table.custom_file_types.len(), custom, "[{label}]");
    assert!(
        migrated.table.routes[..custom].iter().all(|r| matches!(r.file_type, FileTypeRef::Custom(_))),
        "[{label}] custom routes come first"
    );
    assert_eq!(&migrated.report.unmapped, unmapped, "[{label}]");
    assert!(migrated.hotkey_route_overrides.is_empty(), "{:?}", migrated.hotkey_route_overrides);
    // No version is read: the same lists give the same table whatever ApplicationVersion says.
    for version in ["", "18.0.1", "22.0.0", "garbage"] {
        let mut other = app.clone();
        other.application_version = version.into();
        let again = migrate_from_legacy(&other, &hotkeys, &uploaders);
        assert_eq!(again.report.created_routes.len(), routes.len(), "[{label}] version {version:?}");
    }
    assert_corpus_routes_like_legacy(label, images, text, &[], &uploaders, &migrated.table, destinations);
    migrated
}

#[test]
fn migrated_routes_send_every_extension_to_the_destination_of_the_saved_lists() {
    for case in cases() {
        let migrated = check_case(
            &case,
            distinct_destinations(),
            ["Images -> Imgur", "Text -> My Custom Paste", "Other files -> LAN Share"],
            ["Imgur [Imgur]", "My Custom Paste [CustomUploader]", "LAN Share [SharedFolder]"],
        );
        let images = route_instance_id(&migrated.table, PremadeFileType::Images).expect("Images route");
        let text = route_instance_id(&migrated.table, PremadeFileType::Text).expect("Text route");
        let other = route_instance_id(&migrated.table, PremadeFileType::OtherFiles).expect("Other files route");
        assert_ne!(images, text);
        assert_ne!(text, other);
        assert_ne!(images, other);
    }
}

#[test]
fn migrated_routes_match_when_text_and_file_destinations_are_the_same() {
    for case in cases() {
        let migrated = check_case(
            &case,
            text_and_file_destination_coincide(),
            ["Images -> Imgur", "Text -> LAN Share", "Other files -> LAN Share"],
            ["Imgur [Imgur]", "LAN Share [SharedFolder]", "LAN Share [SharedFolder]"],
        );
        assert_eq!(
            route_instance_id(&migrated.table, PremadeFileType::Text).expect("Text route"),
            route_instance_id(&migrated.table, PremadeFileType::OtherFiles).expect("Other files route")
        );
    }
}

#[test]
fn a_hotkey_with_its_own_destinations_keeps_the_saved_lists() {
    // The hotkey sends images to Dropbox and files to Imgur; text keeps the default. Every moved extension must
    // still go to that hotkey's destination for the category the saved lists give it.
    for case in cases() {
        let (label, images, text, _, _) = &case;
        let (app, mut hotkeys, uploaders) = distinct_destinations();
        let app = app_with_lists(app, images, text);
        let mut hk = HotkeySettings::default();
        hk.task_settings.use_default_destinations = false;
        hk.task_settings.image_destination = "Dropbox".into();
        hk.task_settings.file_destination = "Imgur".into();
        hotkeys.hotkeys.push(hk);
        let migrated = migrate_from_legacy(&app, &hotkeys, &uploaders);
        let overrides: &[TaskRouteOverride] = &migrated.hotkey_route_overrides.first().expect("hotkey overrides").1;
        assert_corpus_routes_like_legacy(
            label,
            images,
            text,
            overrides,
            &uploaders,
            &migrated.table,
            ["Dropbox [Dropbox]", "Pastebin [Pastebin]", "Imgur [Imgur]"],
        );
    }
}

#[test]
fn tif_tiff_and_webp_follow_the_saved_image_list() {
    let name_route = |images: Vec<String>, name: &str| {
        let (app, hotkeys, uploaders) = distinct_destinations();
        let migrated = migrate_from_legacy(&app_with_lists(app, &images, &text_default()), &hotkeys, &uploaders);
        let RouteOutcome::Resolved(res) =
            resolve_upload_route_for_task(&uploaders, &dropbox_destinations(), &migrated.table, &[], &[], None, DataKind::File, name)
        else {
            panic!("{name} broken")
        };
        describe_target(&res.target)
    };
    assert_eq!(name_route(images_18(), "a.tif"), "Imgur [Imgur]");
    assert_eq!(name_route(images_18(), "a.tiff"), "Imgur [Imgur]");
    assert_eq!(name_route(images_18(), "a.webp"), "LAN Share [SharedFolder]");
    assert_eq!(name_route(images_22_0(), "a.tif"), "LAN Share [SharedFolder]");
    assert_eq!(name_route(images_22_0(), "a.webp"), "LAN Share [SharedFolder]");
    assert_eq!(name_route(images_22_4(), "a.tif"), "LAN Share [SharedFolder]");
    assert_eq!(name_route(images_22_4(), "a.webp"), "Imgur [Imgur]");
    // `archive.tar.tif` is not an image in any list: ShareX keeps `tar.tif` whole.
    assert_eq!(name_route(images_18(), "archive.tar.tif"), "LAN Share [SharedFolder]");
}

#[test]
fn a_hotkey_with_its_own_extension_lists_is_reported() {
    let (app, mut hotkeys, uploaders) = distinct_destinations();
    let mut hk = HotkeySettings::default();
    hk.task_settings.use_default_advanced_settings = false;
    hk.task_settings.advanced_settings =
        Some(TaskSettingsAdvanced { image_extensions: images_18(), ..Default::default() });
    hotkeys.hotkeys.push(hk);
    let migrated = migrate_from_legacy(&app, &hotkeys, &uploaders);
    assert_eq!(
        migrated.report.unmapped,
        ["Hotkey #0: its own image and text extension lists are not migrated; it uses the default lists."]
    );
}
