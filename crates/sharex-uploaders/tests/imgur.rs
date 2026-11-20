use sharex_uploaders::config::{AccountType, ImgurAlbumData, ImgurThumbnailType, UploadersConfig};
use sharex_uploaders::http::Job;
use sharex_uploaders::imgur;
use sharex_uploaders::oauth::{OAuth2Info, OAuth2Token};
use std::io::{Read as _, Write as _};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::thread;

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

#[test]
fn imgur_pin_oauth_and_albums_pagination() {
    assert_eq!(
        imgur::authorization_url("cid-1"),
        "https://api.imgur.com/oauth2/authorize?client_id=cid-1&response_type=pin"
    );

    let (base, recorded) = serve_sequence(vec![
        // 1. PIN exchange
        ("200 OK", r#"{"access_token":"img-tok-1","refresh_token":"img-ref-1","expires_in":3600,"token_type":"bearer"}"#),
        // 2. Albums page 0 (2 items == per_page -> fetches next page)
        ("200 OK", r#"{"success":true,"status":200,"data":[{"id":"alb1","title":"Screens"},{"id":"alb2","title":"Clips"}]}"#),
        // 3. Albums page 1 (1 item < per_page -> stops)
        ("200 OK", r#"{"success":true,"status":200,"data":[{"id":"alb3","title":"Archive"}]}"#),
        // 4. Album images
        ("200 OK", r#"{"success":true,"status":200,"data":[{"id":"img9","link":"https://i.imgur.com/img9.png"}]}"#),
    ]);

    let mut info = OAuth2Info::new("cid-1", "csec-1");
    let mut errors = Vec::new();
    assert!(imgur::exchange_pin_at(&Job::default(), &mut errors, &mut info, "PIN99", &base));
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(info.token.as_ref().unwrap().access_token, "img-tok-1");

    let albums = imgur::get_albums_at(&Job::default(), &mut errors, &mut info, 10, 2, &base);
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(albums.len(), 3);
    assert_eq!(albums[0].id.as_deref(), Some("alb1"));
    assert_eq!(albums[2].title.as_deref(), Some("Archive"));

    let images = imgur::get_album_images_at(&Job::default(), &mut errors, &mut info, "alb1", &base);
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(images.len(), 1);
    assert_eq!(images[0].id.as_deref(), Some("img9"));

    let reqs = recorded.lock().unwrap();
    assert!(reqs[0].contains("name=\"grant_type\"\r\n\r\npin\r\n") && reqs[0].contains("PIN99"), "{}", reqs[0]);
    assert!(reqs[1].starts_with("GET /3/account/me/albums?page=0&perPage=2 HTTP/1.1"), "{}", reqs[1]);
    assert!(reqs[1].contains("Authorization: Bearer img-tok-1"), "{}", reqs[1]);
    assert!(reqs[2].starts_with("GET /3/account/me/albums?page=1&perPage=2 HTTP/1.1"), "{}", reqs[2]);
    assert!(reqs[3].starts_with("GET /3/album/alb1/images HTTP/1.1"), "{}", reqs[3]);
}

#[test]
fn imgur_user_upload_album_and_invalid_token_refresh_retry() {
    let (base, recorded) = serve_sequence(vec![
        // 1. First upload fails with invalid token error
        ("403 Forbidden", r#"{"success":false,"status":403,"data":{"error":"The access token provided is invalid.","request":"/3/upload","method":"POST"}}"#),
        // 2. Automatic refresh token call
        ("200 OK", r#"{"access_token":"img-tok-2","refresh_token":"img-ref-2","expires_in":3600,"token_type":"bearer"}"#),
        // 3. Retried upload succeeds
        ("200 OK", r#"{"success":true,"status":200,"data":{"id":"abc123","link":"https://i.imgur.com/abc123.png","deletehash":"del99"}}"#),
    ]);

    let mut auth = OAuth2Info::new("cid-1", "csec-1");
    let mut tok = OAuth2Token {
        access_token: "stale-tok".into(),
        refresh_token: "img-ref-1".into(),
        expires_in: 3600,
        ..Default::default()
    };
    tok.update_expire_date();
    auth.token = Some(tok);

    let cfg = UploadersConfig {
        imgur_account_type: AccountType::User,
        imgur_direct_link: true,
        imgur_thumbnail_type: ImgurThumbnailType::Large_Thumbnail,
        imgur_upload_selected_album: true,
        imgur_selected_album: Some(ImgurAlbumData { id: Some("alb42".into()), ..Default::default() }),
        ..Default::default()
    };

    let res = imgur::upload_with_auth(&Job::default(), &cfg, Some(&mut auth), Arc::from(b"PNGDATA".to_vec()), "shot.png", &base);
    assert!(res.is_success, "errors: {:?}", res.errors);
    assert_eq!(res.url, "https://i.imgur.com/abc123.png");
    assert_eq!(res.thumbnail_url, "https://i.imgur.com/abc123l.jpg");
    assert_eq!(res.deletion_url, "https://imgur.com/delete/del99");
    assert_eq!(auth.token.as_ref().unwrap().access_token, "img-tok-2");

    let reqs = recorded.lock().unwrap();
    assert_eq!(reqs.len(), 3);
    assert!(reqs[0].contains("Authorization: Bearer stale-tok"), "{}", reqs[0]);
    assert!(reqs[0].contains("name=\"album\"\r\n\r\nalb42\r\n"), "{}", reqs[0]);
    assert!(reqs[1].contains("name=\"grant_type\"\r\n\r\nrefresh_token\r\n"), "{}", reqs[1]);
    assert!(reqs[2].contains("Authorization: Bearer img-tok-2"), "{}", reqs[2]);
}

#[test]
fn imgur_anonymous_video_and_missing_user_login() {
    let (base, recorded) = serve_sequence(vec![(
        "200 OK",
        r#"{"success":true,"status":200,"data":{"id":"vid7","link":"https://i.imgur.com/vid7.webm.","deletehash":"delv"}}"#,
    )]);
    let mut auth = OAuth2Info::new("anon-cid", "");
    let cfg = UploadersConfig {
        imgur_account_type: AccountType::Anonymous,
        imgur_direct_link: true,
        imgur_use_gifv: false,
        ..Default::default()
    };
    let res = imgur::upload_with_auth(&Job::default(), &cfg, Some(&mut auth), Arc::from(b"WEBM".to_vec()), "clip.webm", &base);
    assert!(res.is_success, "errors: {:?}", res.errors);
    assert_eq!(res.url, "https://i.imgur.com/vid7.webm");
    let reqs = recorded.lock().unwrap();
    assert!(reqs[0].contains("Authorization: Client-ID anon-cid"), "{}", reqs[0]);
    assert!(reqs[0].contains("name=\"video\""), "{}", reqs[0]);

    // Missing user credentials fails cleanly without network call.
    let user_cfg = UploadersConfig { imgur_account_type: AccountType::User, ..Default::default() };
    let missing = imgur::upload(&Job::default(), &user_cfg, Arc::from(b"x".to_vec()), "a.png");
    assert!(!missing.is_success);
    assert!(missing.is_error());
}
