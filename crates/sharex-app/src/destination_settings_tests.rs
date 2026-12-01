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
