use sharex_uploaders::http::{Job, Method};
use sharex_uploaders::oauth::listener::{LoopbackListener, OAuthListenerError, authorize_in_browser};
use sharex_uploaders::oauth::oauth1;
use sharex_uploaders::oauth::oauth2::{self, OAuth2ClientConfig};
use sharex_uploaders::oauth::secrets::{FileSecretStore, MemorySecretStore, SecretError, SecretStore, oauth1_secret_key, oauth2_secret_key};
use sharex_uploaders::oauth::{OAuth2ChallengeMethod, OAuth2Info, OAuth2ProofKey, OAuth2Token, OAuthInfo};
use sharex_uploaders::url;
use std::io::{Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

fn serve_sequence(responses: Vec<(&'static str, &'static str)>) -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let recorded = Arc::new(Mutex::new(Vec::new()));
    let rec = recorded.clone();
    thread::spawn(move || {
        for (status, body) in responses {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = Vec::new();
            let mut tmp = [0u8; 4096];
            let mut content_length = None;
            let mut header_end = None;
            loop {
                let n = stream.read(&mut tmp).unwrap();
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&tmp[..n]);
                if header_end.is_none()
                    && let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n")
                {
                    header_end = Some(pos + 4);
                    let head = String::from_utf8_lossy(&buf[..pos]);
                    for line in head.lines() {
                        if let Some((k, v)) = line.split_once(':')
                            && k.eq_ignore_ascii_case("content-length")
                        {
                            content_length = v.trim().parse::<usize>().ok();
                        }
                    }
                }
                if let Some(end) = header_end
                    && buf.len() >= end + content_length.unwrap_or(0)
                {
                    break;
                }
            }
            rec.lock().unwrap().push(String::from_utf8_lossy(&buf).into_owned());
            let reply = format!(
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(reply.as_bytes());
        }
    });
    (format!("http://{addr}"), recorded)
}

fn http_get_raw(url_str: &str) -> String {
    let rest = url_str.strip_prefix("http://").unwrap();
    let (host_port, path) = rest.split_once('/').map(|(h, p)| (h, format!("/{p}"))).unwrap_or((rest, "/".into()));
    let mut stream = TcpStream::connect(host_port).unwrap();
    let req = format!("GET {path} HTTP/1.1\r\nHost: {host_port}\r\nConnection: close\r\n\r\n");
    stream.write_all(req.as_bytes()).unwrap();
    let mut out = String::new();
    stream.read_to_string(&mut out).unwrap();
    out
}

#[test]
fn oauth1_matches_rfc5849_test_vector_and_three_legged_flow() {
    // Official RFC 5849 §1.2 example (photos.example.net/photos).
    assert_eq!(oauth1::normalize_url("HTTP://EXAMPLE.COM:80/r%20v/X?id=123#frag"), "http://example.com/r%20v/X");
    assert_eq!(oauth1::normalize_url("https://example.com:443/path"), "https://example.com/path");
    assert_eq!(oauth1::normalize_url("https://example.com:8443/path"), "https://example.com:8443/path");

    let oauth = OAuthInfo::with_user_token("dpf43f3p2l4k3l03", "kd94hf93k423kf44", "nnch734d00sl2jdk", "pfkkdhi9sl3r4s00");
    let signed = oauth1::sign_request_with(
        "http://photos.example.net/photos",
        &[("file".into(), "vacation.jpg".into()), ("size".into(), "original".into())],
        Method::Get,
        &oauth,
        "1191242096",
        "kllo9940pd9333jh",
    )
    .unwrap();
    assert_eq!(
        signed.signature_base,
        "GET&http%3A%2F%2Fphotos.example.net%2Fphotos&file%3Dvacation.jpg%26oauth_consumer_key%3Ddpf43f3p2l4k3l03%26oauth_nonce%3Dkllo9940pd9333jh%26oauth_signature_method%3DHMAC-SHA1%26oauth_timestamp%3D1191242096%26oauth_token%3Dnnch734d00sl2jdk%26oauth_version%3D1.0%26size%3Doriginal"
    );
    assert_eq!(signed.signature, "tR3+Ty81lMeYAr/Fid0kMTYa/WM=");
    assert!(signed.authorization_header.starts_with("OAuth "));
    assert!(signed.authorization_header.contains("oauth_signature=\"tR3%2BTy81lMeYAr%2FFid0kMTYa%2FWM%3D\""));

    // 3-legged mock flow: request token -> authorize URL -> verifier exchange -> access token.
    let (base, recorded) = serve_sequence(vec![
        ("200 OK", "oauth_token=req-tok&oauth_token_secret=req-sec&oauth_callback_confirmed=true"),
        ("200 OK", "oauth_token=usr-tok&oauth_token_secret=usr-sec&username=mike"),
    ]);
    let mut flow = OAuthInfo::new("ckey", "csec");
    let mut errors = Vec::new();
    let auth_url = oauth1::fetch_authorization_url(
        &Job::default(),
        &mut errors,
        &mut flow,
        &format!("{base}/request_token"),
        "https://example.test/authorize",
        Some("oob"),
        Method::Get,
    )
    .unwrap();
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(auth_url, "https://example.test/authorize?oauth_token=req-tok&oauth_callback=oob");
    assert_eq!(flow.auth_token, "req-tok");
    assert_eq!(flow.auth_secret, "req-sec");

    let pairs = oauth1::exchange_verifier(&Job::default(), &mut errors, &mut flow, &format!("{base}/access_token"), "998877", Method::Get).unwrap();
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(flow.user_token, "usr-tok");
    assert_eq!(flow.user_secret, "usr-sec");
    assert_eq!(pairs.get("username").map(String::as_str), Some("mike"));
    assert!(flow.is_authorized());
    let reqs = recorded.lock().unwrap();
    assert!(reqs[1].contains("oauth_verifier=998877"), "{}", reqs[1]);
}

#[test]
fn pkce_matches_rfc7636_appendix_b_vector() {
    let proof = OAuth2ProofKey::from_verifier("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk", OAuth2ChallengeMethod::Sha256);
    assert_eq!(proof.challenge_method(), "S256");
    assert_eq!(proof.code_challenge, "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");

    let plain = OAuth2ProofKey::from_verifier("plain-verifier", OAuth2ChallengeMethod::Plain);
    assert_eq!(plain.challenge_method(), "plain");
    assert_eq!(plain.code_challenge, "plain-verifier");
}

#[test]
fn oauth2_loopback_browser_flow_pkce_refresh_and_userinfo() {
    let (base, recorded) = serve_sequence(vec![
        ("200 OK", r#"{"access_token":"tok-1","refresh_token":"ref-1","expires_in":3600,"token_type":"Bearer","scope":"drive"}"#),
        ("200 OK", r#"{"sub":"u42","name":"Mike","given_name":"Mike","locale":"en"}"#),
        // Refresh omits refresh_token; client must preserve "ref-1".
        ("200 OK", r#"{"access_token":"tok-2","expires_in":3600,"token_type":"Bearer"}"#),
    ]);

    let config = OAuth2ClientConfig {
        authorization_endpoint: "https://provider.example/auth".into(),
        token_endpoint: format!("{base}/token"),
        user_info_endpoint: Some(format!("{base}/userinfo")),
        scope: "drive email".into(),
        pkce: Some(OAuth2ChallengeMethod::Sha256),
        extra_auth_params: vec![("access_type".into(), "offline".into())],
        extra_token_params: Vec::new(),
    };
    let mut info = OAuth2Info::new("client-123", "secret-xyz");
    let mut errors = Vec::new();
    let captured_auth_url = Arc::new(Mutex::new(String::new()));
    let cap_clone = captured_auth_url.clone();

    let res = authorize_in_browser(
        &Job::default(),
        &mut errors,
        &mut info,
        &config,
        move |auth_url| {
            *cap_clone.lock().unwrap() = auth_url.to_string();
            let q = url::parse_query(auth_url);
            let redirect_uri = q.iter().find(|(k, _)| k == "redirect_uri").unwrap().1.clone();
            let state = q.iter().find(|(k, _)| k == "state").unwrap().1.clone();
            thread::spawn(move || {
                // First send a decoy /favicon.ico request like browsers do.
                let fav = http_get_raw(&format!("{}favicon.ico", redirect_uri));
                assert!(fav.starts_with("HTTP/1.1 404"), "{fav}");
                // Then deliver the real OAuth callback.
                let cb = http_get_raw(&format!("{redirect_uri}?code=auth-code-789&state={state}"));
                assert!(cb.starts_with("HTTP/1.1 200 OK"), "{cb}");
                assert!(cb.contains("Authorization - ShareX"), "{cb}");
            });
        },
        Duration::from_secs(5),
    );
    assert!(res.is_ok(), "flow error: {res:?}, errors: {errors:?}");
    let auth_url = captured_auth_url.lock().unwrap().clone();
    assert!(auth_url.contains("code_challenge_method=S256"), "{auth_url}");
    assert!(auth_url.contains("access_type=offline"), "{auth_url}");
    assert!(info.check_oauth());
    assert_eq!(info.token.as_ref().unwrap().access_token, "tok-1");
    assert_eq!(info.token.as_ref().unwrap().refresh_token, "ref-1");
    assert!(!info.token.as_ref().unwrap().is_expired());
    assert!(info.proof.is_none());

    // Fetch user info with Bearer token.
    let user = oauth2::fetch_user_info(&Job::default(), &mut errors, &info, &format!("{base}/userinfo")).unwrap();
    assert_eq!(user.sub, "u42");
    assert_eq!(user.name, "Mike");

    // Force expiry and verify ensure_authorized refreshes automatically and preserves refresh_token.
    info.token.as_mut().unwrap().expire_date = Some("2020-01-01T00:00:00Z".into());
    assert!(info.token.as_ref().unwrap().is_expired());
    assert!(oauth2::ensure_authorized(&Job::default(), &mut errors, &mut info, &config, Some("Google Drive")));
    assert_eq!(info.token.as_ref().unwrap().access_token, "tok-2");
    assert_eq!(info.token.as_ref().unwrap().refresh_token, "ref-1");

    let reqs = recorded.lock().unwrap();
    assert!(reqs[0].contains("code=auth-code-789") && reqs[0].contains("code_verifier="), "{}", reqs[0]);
    assert!(reqs[1].contains("Authorization: Bearer tok-1"), "{}", reqs[1]);
    assert!(reqs[2].contains("grant_type=refresh_token") && reqs[2].contains("refresh_token=ref-1"), "{}", reqs[2]);
}

#[test]
fn loopback_listener_rejects_bad_state_and_supports_cancellation() {
    // 1. Invalid state rejected.
    let listener = LoopbackListener::bind().unwrap();
    let uri = listener.redirect_uri().to_string();
    let t = thread::spawn(move || http_get_raw(&format!("{uri}?code=abc&state=wrong-state")));
    // A forged state is refused (400) and does not end the wait: it runs to its timeout.
    let err = listener.wait_for_callback(&AtomicBool::new(false), Duration::from_millis(600)).unwrap_err();
    assert_eq!(err, OAuthListenerError::Timeout);
    let page = t.join().unwrap();
    assert!(page.contains("400 Bad Request"), "{page}");

    // 2. Cancelled promptly.
    let listener2 = LoopbackListener::bind().unwrap();
    let cancel = Arc::new(AtomicBool::new(false));
    let c2 = cancel.clone();
    thread::spawn(move || {
        thread::sleep(Duration::from_millis(40));
        c2.store(true, Ordering::Relaxed);
    });
    let err2 = listener2.wait_for_callback(&cancel, Duration::from_secs(5)).unwrap_err();
    assert_eq!(err2, OAuthListenerError::Cancelled);
}

#[test]
fn secrets_stay_out_of_settings_json_and_encrypted_file_store_detects_tampering() {
    let temp_dir = std::env::temp_dir().join(format!("sharex-oauth-test-{}", sharex_uploaders::crypto::random_alphanumeric(10)));
    let secrets_path = temp_dir.join("Secrets.dat");
    let store = FileSecretStore::with_passphrase(&secrets_path, "correct-horse-battery-staple");

    // 1. Legacy C# JSON with inline secrets deserializes, migrates to SecretStore, and NEVER re-serializes secrets.
    let legacy_json = r#"{
        "Client_ID": "my-client",
        "Client_Secret": "super-secret-client-key",
        "Token": {
            "access_token": "live-access-token-abc",
            "refresh_token": "live-refresh-token-xyz",
            "expires_in": 3600,
            "token_type": "Bearer",
            "ExpireDate": "2030-01-01T00:00:00Z"
        }
    }"#;
    let mut oauth2: OAuth2Info = serde_json::from_str(legacy_json).unwrap();
    assert!(oauth2.has_inline_secrets());
    let key = oauth2_secret_key("google_drive", "inst-1");
    assert!(oauth2.migrate_inline_secrets(&store, &key).unwrap());

    // Serializing settings JSON must contain zero secret material.
    let saved_settings = serde_json::to_string(&oauth2).unwrap();
    assert!(!saved_settings.contains("super-secret-client-key"), "{saved_settings}");
    assert!(!saved_settings.contains("live-access-token-abc"), "{saved_settings}");
    assert!(!saved_settings.contains("live-refresh-token-xyz"), "{saved_settings}");
    assert!(saved_settings.contains(&key), "{saved_settings}");

    // On-disk Secrets.dat must also never contain plaintext secrets.
    let raw_secrets_file = std::fs::read_to_string(&secrets_path).unwrap();
    assert!(!raw_secrets_file.contains("super-secret-client-key"));
    assert!(!raw_secrets_file.contains("live-access-token-abc"));

    // Reloading settings JSON + hydrating from FileSecretStore restores all tokens.
    let mut reloaded: OAuth2Info = serde_json::from_str(&saved_settings).unwrap();
    assert!(!reloaded.is_authorized());
    assert!(reloaded.load_secrets(&store).unwrap());
    assert!(reloaded.check_oauth());
    assert_eq!(reloaded.client_secret, "super-secret-client-key");
    assert_eq!(reloaded.token.as_ref().unwrap().access_token, "live-access-token-abc");
    assert_eq!(reloaded.token.as_ref().unwrap().refresh_token, "live-refresh-token-xyz");

    // Wrong passphrase fails MAC verification.
    let wrong_store = FileSecretStore::with_passphrase(&secrets_path, "wrong-passphrase");
    assert!(matches!(wrong_store.get(&key), Err(SecretError::Corrupted(_))));

    // Tampering with ciphertext fails MAC verification.
    let mut tampered: serde_json::Value = serde_json::from_str(&raw_secrets_file).unwrap();
    let ct = tampered["ciphertext"].as_str().unwrap().to_string();
    let mut ct_bytes = base64::Engine::decode(&base64::engine::general_purpose::STANDARD, &ct).unwrap();
    ct_bytes[0] ^= 0xff;
    tampered["ciphertext"] = serde_json::Value::String(base64::Engine::encode(&base64::engine::general_purpose::STANDARD, &ct_bytes));
    std::fs::write(&secrets_path, serde_json::to_string(&tampered).unwrap()).unwrap();
    assert!(matches!(store.get(&key), Err(SecretError::Corrupted(_))));

    // 2. OAuth1 secrets also stay out of settings JSON and delete cleanly.
    let mem = MemorySecretStore::new();
    let mut oauth1 = OAuthInfo::with_user_token("ck", "cs-secret", "ut", "us-secret");
    let k1 = oauth1_secret_key("flickr", "inst-2");
    oauth1.save_secrets(&mem, &k1).unwrap();
    let json1 = serde_json::to_string(&oauth1).unwrap();
    assert!(!json1.contains("cs-secret") && !json1.contains("us-secret"), "{json1}");
    let mut reloaded1: OAuthInfo = serde_json::from_str(&json1).unwrap();
    assert!(reloaded1.load_secrets(&mem).unwrap());
    assert!(reloaded1.is_authorized());
    reloaded1.delete_secrets(&mem).unwrap();
    assert!(!reloaded1.is_authorized());
    assert!(mem.is_empty());

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn token_expiry_edge_cases() {
    let mut tok = OAuth2Token { access_token: "a".into(), expires_in: 60, ..Default::default() };
    // Unset or C# DateTime.MinValue is expired.
    assert!(tok.is_expired_at(1_000_000));
    tok.expire_date = Some("0001-01-01T00:00:00".into());
    assert!(tok.is_expired_at(1_000_000));
    // update_expire_date_at applies the 10-second safety margin.
    tok.update_expire_date_at(1_000_000);
    assert!(!tok.is_expired_at(1_000_049));
    assert!(!tok.is_expired_at(1_000_050));
    assert!(tok.is_expired_at(1_000_051));
}
