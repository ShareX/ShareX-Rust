use crate::destination_pages::{self as pages, Kind, Section};
use sharex_l10n::{tr, uploaders as s};

/// The code lines of a source file, without its comments.
fn code(source: &str) -> String {
    source.lines().filter(|l| !l.trim_start().starts_with("//")).collect::<Vec<_>>().join("\n")
}

/// Every text the window can show: its title, the navigation, each page's cards, labels, tooltips and drop-down
/// items, and every resource its account cards use.
fn window_texts() -> Vec<String> {
    let mut texts = vec![tr(s::DestinationSettingsWindow_ShareX_Destination_settings).to_string()];
    for category in pages::CATEGORIES {
        texts.push(tr(category.title).into());
        for def in category.pages {
            texts.push(def.title.text().into());
            for section in pages::sections(def) {
                let editors = match section {
                    Section::List { title, accounts } => {
                        texts.push(title);
                        pages::account_editors(accounts, 0)
                    }
                    Section::Card { title, editors } => {
                        texts.push(title);
                        editors
                    }
                };
                for editor in editors {
                    texts.push(editor.label);
                    texts.extend(editor.member.description.map(String::from));
                    if let Kind::Choice(choices) = editor.member.kind {
                        texts.extend(choices.labels());
                    }
                }
            }
        }
    }
    for source in [include_str!("destination_settings.rs"), include_str!("destination_accounts.rs")] {
        for name in code(source).split("s::").skip(1).map(|rest| rest.split(|c: char| !c.is_alphanumeric() && c != '_').next().unwrap()) {
            if let Some(text) = sharex_l10n::tr_name(s::CATALOG, name) {
                texts.push(text.into());
            }
        }
        // The literal texts the cards show.
        for literal in code(source).split('"').skip(1).step_by(2) {
            texts.push(literal.into());
        }
    }
    texts
}

/// The first release shows the C# window: nothing in it speaks of destination instances or routes (R008).
#[test]
fn the_window_has_no_instance_or_route_text() {
    let texts = window_texts();
    assert!(texts.len() > 300, "{} texts", texts.len());
    let found: Vec<&String> = texts.iter().filter(|t| {
        let lower = t.to_lowercase();
        lower.contains("instance") || lower.contains("route")
    }).collect();
    // `instance_oauth` is the module the sign-ins run through, not a text.
    let found: Vec<&&String> = found.iter().filter(|t| !t.starts_with("instance_oauth")).collect();
    assert!(found.is_empty(), "{found:?}");
}

/// The window edits `UploadersConfig` alone: it reads and writes no destination instance, route table or route window.
#[test]
fn the_window_never_touches_instances_or_routes() {
    for (file, source) in [
        ("destination_settings.rs", include_str!("destination_settings.rs")),
        ("destination_accounts.rs", include_str!("destination_accounts.rs")),
        ("destination_pages.rs", include_str!("destination_pages.rs")),
    ] {
        let code = code(source);
        for forbidden in ["destination_routes", ".routes", "FileTypeRoute", "DestinationInstance", "save_instance", "secrets::"] {
            assert!(!code.contains(forbidden), "{file} uses {forbidden}");
        }
    }
}

/// The routes screens are built only with the `routes-ui` feature.
#[test]
fn the_routes_window_is_behind_the_feature() {
    let lib = include_str!("lib.rs");
    let line = lib.lines().position(|l| l.trim() == "pub mod destination_routes;").expect("module declared");
    assert_eq!(lib.lines().nth(line - 1).map(str::trim), Some("#[cfg(feature = \"routes-ui\")]"));
    let task_settings = include_str!("task_settings.rs");
    let card = task_settings.find("fn upload_routes_card").unwrap();
    assert!(task_settings[..card].trim_end().ends_with("#[cfg(feature = \"routes-ui\")]"));
    let menus = include_str!("menus.rs");
    assert!(!menus.contains("destination_routes"), "the menus open the C# window");
}

#[test]
fn selecting_a_group_shows_its_first_page() {
    assert_eq!(super::first_page_of("image-uploaders"), "imgur");
    assert_eq!(super::first_page_of("url-shorteners"), "bitly");
    assert_eq!(super::first_page_of("dropbox"), "dropbox");
}

#[test]
fn close_cancels_all_in_flight_page_requests() {
    use std::sync::atomic::Ordering;

    let mut ui = super::DestinationUiState::default();
    for page in ["google-drive", "flickr", "mega", "lobfile", "pushbullet"] {
        ui.restart(page);
    }
    let flags: Vec<_> = ["google-drive", "flickr", "mega", "lobfile", "pushbullet"]
        .into_iter()
        .map(|p| (p, ui.cancel_flag(p)))
        .collect();
    for (p, flag) in &flags {
        assert!(!flag.load(Ordering::Relaxed), "{p} started cancelled");
    }

    ui.close();
    assert!(ui.closed());
    for (p, flag) in &flags {
        assert!(flag.load(Ordering::Relaxed), "{p} was not cancelled on close");
    }
}

#[test]
fn close_clears_transient_fields_pending_signins_and_cached_config() {
    use crate::destination_accounts::Pending;
    use sharex_uploaders::oauth::OAuthInfo;

    let mut ui = super::DestinationUiState::default();
    let config = sharex_uploaders::UploadersConfig { mega_password: "secret-pw".into(), ..Default::default() };
    let _ = ui.config_json(&config);
    ui.set_field("mega", "password", "typed-secret".into());
    ui.set_pending("flickr", Pending::OAuth1(OAuthInfo::default()));

    ui.close();
    assert!(ui.field("mega", "password").is_empty());
    assert!(ui.pending("flickr").is_none());
    assert!(ui.config_json.borrow().is_none());
}

#[test]
fn config_json_is_cached_across_reads_and_invalidated_on_mutation() {
    let mut ui = super::DestinationUiState::default();
    let mut config = sharex_uploaders::UploadersConfig { immich_url: "https://one.example".into(), ..Default::default() };

    let first = ui.config_json(&config);
    let second = ui.config_json(&config);
    assert!(std::rc::Rc::ptr_eq(&first, &second), "expected cached Rc<Value> across reads");
    assert_eq!(pages::get_text_from(&ui.config_json(&config), &[pages::Step::Key("ImmichURL")]), "https://one.example");

    config.immich_url = "https://two.example".into();
    // Still cached until invalidated (or next `settings_pages` render pass).
    assert_eq!(pages::get_text_from(&ui.config_json(&config), &[pages::Step::Key("ImmichURL")]), "https://one.example");

    ui.invalidate_config();
    assert_eq!(pages::get_text_from(&ui.config_json(&config), &[pages::Step::Key("ImmichURL")]), "https://two.example");

    config.immich_url = "https://three.example".into();
    ui.forget("immich");
    assert_eq!(pages::get_text_from(&ui.config_json(&config), &[pages::Step::Key("ImmichURL")]), "https://three.example");
}

#[test]
fn s3_dependent_row_enablement_and_close_cleanup() {
    let mut s3 = sharex_uploaders::config::AmazonS3Settings::default();
    assert!(!super::s3_custom_domain_enabled(&s3));
    assert!(!super::s3_multipart_concurrency_enabled(&s3));

    s3.use_custom_cname = true;
    s3.use_multipart_upload = true;
    assert!(super::s3_custom_domain_enabled(&s3));
    assert!(super::s3_multipart_concurrency_enabled(&s3));

    let mut ui = super::DestinationUiState::default();
    ui.s3_synced.insert("Bucket", "shots".into());
    ui.s3_open_combo = Some("Endpoints");
    assert!(ui.s3_endpoint_selected("s3.eu-central-1.amazonaws.com").is_some());
    ui.close();
    assert!(ui.s3_synced.is_empty());
    assert!(ui.s3_open_combo.is_none());
    assert!(ui.s3_endpoint_choice.is_none());
}

#[test]
fn s3_endpoint_choice_retains_selection_across_manual_endpoint_edits() {
    let mut ui = super::DestinationUiState::default();
    let frankfurt = sharex_uploaders::s3::S3_ENDPOINTS
        .iter()
        .position(|e| e.endpoint == "s3.eu-central-1.amazonaws.com")
        .unwrap();
    let wasabi = sharex_uploaders::s3::S3_ENDPOINTS
        .iter()
        .position(|e| e.name == "Wasabi")
        .unwrap();

    // Initialized once from the stored preset endpoint (`s3_endpoint_for`, case-insensitive).
    assert_eq!(ui.s3_endpoint_selected("S3.EU-CENTRAL-1.AMAZONAWS.COM"), Some(frankfurt));
    // Typing a custom endpoint keeps the initial preset selection rather than clearing the combo.
    assert_eq!(ui.s3_endpoint_selected("http://minio.example.com:9000"), Some(frankfurt));
    // Choosing another preset updates the retained selection.
    ui.set_s3_endpoint_selected(Some(wasabi));
    assert_eq!(ui.s3_endpoint_selected("custom.endpoint.example"), Some(wasabi));
    // Closing drops the cached choice so reopening starts fresh from the saved endpoint.
    ui.close();
    assert_eq!(ui.s3_endpoint_selected("custom.endpoint.example"), None);
}

#[test]
fn s3_escape_only_consumes_when_unblocked_and_open() {
    assert!(!super::should_close_s3_combo_on_escape("escape", false, false));
    assert!(!super::should_close_s3_combo_on_escape("escape", true, true));
    assert!(!super::should_close_s3_combo_on_escape("enter", false, true));
    assert!(super::should_close_s3_combo_on_escape("escape", false, true));
}
