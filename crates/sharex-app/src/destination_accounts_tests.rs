use super::*;

/// The page ids of the arms of a `match`/`switch` between `start` and `end` in `source`: every `"id" =>`.
fn arms(source: &str, start: &str, end: &str) -> Vec<String> {
    let from = source.find(start).expect("start");
    let body = &source[from..from + source[from..].find(end).expect("end")];
    body.lines()
        .filter_map(|l| {
            let l = l.trim();
            let rest = l.strip_prefix('"')?;
            let (id, after) = rest.split_once('"')?;
            after.trim_start().starts_with("=>").then(|| id.to_string())
        })
        .collect()
}

/// The pages with an account card are the ones `DestinationSettingsAccounts.Build` gives one, in its order.
#[test]
fn the_account_cards_are_on_the_csharp_pages() {
    let csharp = include_str!("../../../legacy/ShareX.UploadersLib/Presentation/DestinationSettings/DestinationSettingsAccounts.cs");
    let rust = include_str!("destination_accounts.rs");
    let mut expected = arms(csharp, "public Control? Build(string pageId)", "_ => null");
    let mut actual = arms(rust, "pub(crate) fn card(", "_ => return None");
    expected.sort();
    actual.sort();
    assert_eq!(actual, expected);
    for id in &actual {
        assert!(crate::destination_pages::page(id).is_some(), "{id} is a page");
    }
}

fn authorized(id: &str) -> OAuth2Info {
    let mut info = OAuth2Info::new(id, "client-secret");
    info.token = Some(sharex_uploaders::oauth::OAuth2Token { access_token: "access".into(), refresh_token: "refresh".into(), ..Default::default() });
    info
}

#[test]
fn disconnect_drops_the_tokens_and_keeps_the_client() {
    let info = authorized("client-id");
    assert!(info.is_authorized());
    let out = signed_out(Some(&info)).unwrap();
    assert!(!out.is_authorized());
    assert_eq!((out.client_id.as_str(), out.client_secret.as_str()), ("client-id", "client-secret"));
    assert!(signed_out(None).is_none());
    assert!(signed_out(Some(&OAuth2Info::new(String::new(), String::new()))).is_none());
}

#[test]
fn disconnect_of_an_oauth1_account_keeps_the_consumer() {
    let mut info = OAuthInfo::new("consumer", "consumer-secret");
    info.user_token = "token".into();
    info.user_secret = "secret".into();
    let out = signed_out_v1(Some(&info)).unwrap();
    assert!(!out.is_authorized());
    assert_eq!(out.consumer_key, "consumer");
}

#[test]
fn a_sign_in_without_a_client_reports_authorization_failed() {
    let config = UploadersConfig::default();
    for provider in [CodeProvider::Imgur, CodeProvider::Gist, CodeProvider::Dropbox, CodeProvider::OneDrive, CodeProvider::Box, CodeProvider::Bitly] {
        let Err(e) = begin_code(provider, &config) else { panic!("{provider:?} began without a client") };
        assert_eq!(e, tr(s::DestinationSettings_Authorization_failed), "{provider:?}");
    }
}

#[test]
fn a_sign_in_opens_the_providers_page_with_the_accounts_client() {
    let config = UploadersConfig {
        dropbox_oauth2_info: Some(OAuth2Info::new("dropbox-client", "s")),
        bitly_oauth2_info: Some(OAuth2Info::new("bitly-client", "s")),
        ..Default::default()
    };
    let (pending, url) = begin_code(CodeProvider::Dropbox, &config).unwrap();
    assert!(matches!(pending, Pending::Code(_)));
    assert!(url.contains("dropbox-client"), "{url}");
    let (pending, url) = begin_code(CodeProvider::Bitly, &config).unwrap();
    assert!(matches!(pending, Pending::Bitly(_)));
    assert!(url.contains("bitly-client"), "{url}");
}

/// The tokens go where the uploader that uploads without routes reads them: the account in `UploadersConfig`.
#[test]
fn a_code_provider_stores_its_account_in_uploaders_config() {
    let mut config = UploadersConfig::default();
    for provider in [CodeProvider::Imgur, CodeProvider::Gist, CodeProvider::Dropbox, CodeProvider::OneDrive, CodeProvider::Box, CodeProvider::Bitly] {
        *provider.account(&mut config) = Some(authorized(provider.uploader()));
    }
    assert_eq!(config.imgur_oauth2_info.as_ref().unwrap().client_id, "Imgur");
    assert_eq!(config.gist_oauth2_info.as_ref().unwrap().client_id, "Gist");
    assert_eq!(config.dropbox_oauth2_info.as_ref().unwrap().client_id, "Dropbox");
    assert_eq!(config.onedrive_v2_oauth2_info.as_ref().unwrap().client_id, "OneDrive");
    assert_eq!(config.box_oauth2_info.as_ref().unwrap().client_id, "Box");
    assert_eq!(config.bitly_oauth2_info.as_ref().unwrap().client_id, "Bitly");
}

/// A signed-in account is saved in `UploadersConfig.json` with its tokens, as C# ShareX saves it.
#[test]
fn a_signed_in_account_survives_save_and_reload() {
    let dir = scratch(line!());
    let path = dir.join("UploadersConfig.json");
    let mut config = UploadersConfig { dropbox_oauth2_info: Some(authorized("dropbox-client")), ..Default::default() };
    GoogleProvider::YouTube.set_account(&mut config, Some(authorized("google-client")), Some(OAuthUserInfo { name: "Example".into(), ..Default::default() }));
    config.save(&path, None).unwrap();
    let loaded = UploadersConfig::load(&path, None);
    assert!(loaded.dropbox_oauth2_info.as_ref().is_some_and(OAuth2Info::is_authorized));
    assert!(loaded.youtube_oauth2_info.as_ref().is_some_and(OAuth2Info::is_authorized));
    assert_eq!(loaded.youtube_user_info.as_ref().map(|u| u.name.as_str()), Some("Example"));
}

/// C# signs the three Google accounts in with one client: an account without one uses another's.
#[test]
fn a_google_account_uses_another_google_accounts_client() {
    let mut config = UploadersConfig::default();
    assert!(GoogleProvider::Drive.client(&config).is_none());
    config.youtube_oauth2_info = Some(OAuth2Info::new("google-client", "s"));
    assert_eq!(GoogleProvider::Drive.client(&config).map(|c| c.0), Some("google-client".into()));
    config.google_drive_oauth2_info = Some(OAuth2Info::new("drive-client", "s"));
    assert_eq!(GoogleProvider::Drive.client(&config).map(|c| c.0), Some("drive-client".into()));
}

#[test]
fn a_mega_disconnect_drops_the_session() {
    let mut config = UploadersConfig { mega_session_id: "session".into(), mega_master_key: "key".into(), ..Default::default() };
    disconnect_mega(&mut config);
    assert!(config.mega_session_id.is_empty() && config.mega_master_key.is_empty());
}

/// An empty folder of this test's own, under the system's temporary folder.
fn scratch(id: u32) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("sharex-{}-{}-{id}", module_path!().replace("::", "-"), std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}
