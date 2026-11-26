//! SFTP against an in-process fake SSH server (russh's server API with a small in-memory SFTP filesystem on a loopback
//! port). No real server, account or key is used: the host keys are made from fixed seeds and the passwords are test
//! values.

use russh::keys::ssh_key::private::Ed25519Keypair;
use russh::keys::PrivateKey;
use russh::server::{Auth, ChannelOpenHandle, Msg, Server as _, Session, VerifiedPublicKey};
use russh::{Channel, ChannelId};
use russh_sftp::protocol::{Attrs, File, FileAttributes, Handle, Name, OpenFlags, SftpHandle, SftpString, Status, StatusCode};
use sharex_uploaders::ftp::{FtpAccount, FtpProtocol};
use sharex_uploaders::http::Job;
use sharex_uploaders::remote::{test_connection, upload, TransferOptions};
use std::collections::{BTreeMap, BTreeSet};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

const USER: &str = "tester";
const PASSWORD: &str = "sftp-secret-4321";

#[derive(Default)]
struct Fs {
    files: BTreeMap<String, Vec<u8>>,
    dirs: BTreeSet<String>,
}

#[derive(Clone)]
struct Fake {
    fs: Arc<Mutex<Fs>>,
}

struct Ssh {
    fs: Arc<Mutex<Fs>>,
    channels: Arc<tokio::sync::Mutex<std::collections::HashMap<ChannelId, Channel<Msg>>>>,
}

impl russh::server::Server for Fake {
    type Handler = Ssh;
    fn new_client(&mut self, _: Option<std::net::SocketAddr>) -> Ssh {
        Ssh { fs: self.fs.clone(), channels: Default::default() }
    }
}

impl russh::server::Handler for Ssh {
    type Error = anyhow::Error;

    async fn auth_password(&mut self, user: &str, password: &str) -> Result<Auth, Self::Error> {
        Ok(if user == USER && password == PASSWORD { Auth::Accept } else { Auth::reject() })
    }

    async fn auth_publickey(&mut self, user: &str, _key: VerifiedPublicKey<'_>) -> Result<Auth, Self::Error> {
        Ok(if user == USER { Auth::Accept } else { Auth::reject() })
    }

    async fn channel_open_session(&mut self, channel: Channel<Msg>, reply: ChannelOpenHandle, _: &mut Session) -> Result<(), Self::Error> {
        self.channels.lock().await.insert(channel.id(), channel);
        reply.accept().await;
        Ok(())
    }

    async fn subsystem_request(&mut self, id: ChannelId, name: &str, session: &mut Session) -> Result<(), Self::Error> {
        if name == "sftp" {
            let channel = self.channels.lock().await.remove(&id).unwrap();
            session.channel_success(id)?;
            russh_sftp::server::run(channel.into_stream(), Files { fs: self.fs.clone() }).await;
        } else {
            session.channel_failure(id)?;
        }
        Ok(())
    }
}

struct Files {
    fs: Arc<Mutex<Fs>>,
}

fn ok(id: u32) -> Status {
    Status { id, status_code: StatusCode::Ok, error_message: "Ok".into(), language_tag: "en-US".into() }
}

fn text(p: &SftpString) -> String {
    String::from_utf8_lossy(p.as_bytes()).into_owned()
}

impl russh_sftp::server::Handler for Files {
    type Error = StatusCode;

    fn unimplemented(&self) -> Self::Error {
        StatusCode::OpUnsupported
    }

    async fn open(&mut self, id: u32, filename: SftpString, _: OpenFlags, _: FileAttributes) -> Result<Handle, Self::Error> {
        let path = text(&filename);
        let mut fs = self.fs.lock().unwrap();
        if let Some((dir, _)) = path.rsplit_once('/')
            && !dir.is_empty()
            && !fs.dirs.contains(dir)
        {
            return Err(StatusCode::NoSuchFile);
        }
        fs.files.insert(path, Vec::new());
        Ok(Handle { id, handle: filename.into() })
    }

    async fn write(&mut self, id: u32, handle: SftpHandle, offset: u64, data: Vec<u8>) -> Result<Status, Self::Error> {
        let path = String::from_utf8_lossy(handle.as_bytes()).into_owned();
        let mut fs = self.fs.lock().unwrap();
        let file = fs.files.get_mut(&path).ok_or(StatusCode::NoSuchFile)?;
        let end = offset as usize + data.len();
        if file.len() < end {
            file.resize(end, 0);
        }
        file[offset as usize..end].copy_from_slice(&data);
        Ok(ok(id))
    }

    async fn close(&mut self, id: u32, _: SftpHandle) -> Result<Status, Self::Error> {
        Ok(ok(id))
    }

    async fn mkdir(&mut self, id: u32, path: SftpString, _: FileAttributes) -> Result<Status, Self::Error> {
        self.fs.lock().unwrap().dirs.insert(text(&path));
        Ok(ok(id))
    }

    async fn stat(&mut self, id: u32, path: SftpString) -> Result<Attrs, Self::Error> {
        let p = text(&path);
        let fs = self.fs.lock().unwrap();
        if fs.dirs.contains(&p) || fs.files.contains_key(&p) {
            Ok(Attrs { id, attrs: FileAttributes::default() })
        } else {
            Err(StatusCode::NoSuchFile)
        }
    }

    async fn realpath(&mut self, id: u32, path: SftpString) -> Result<Name, Self::Error> {
        Ok(Name { id, files: vec![File::dummy(path)] })
    }
}

struct Server {
    port: u16,
    fs: Arc<Mutex<Fs>>,
}

fn host_key(seed: u8) -> PrivateKey {
    PrivateKey::from(Ed25519Keypair::from_seed(&[seed; 32]))
}

fn start(seed: u8) -> Server {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port();
    let fs: Arc<Mutex<Fs>> = Arc::default();
    let mut server = Fake { fs: fs.clone() };
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        rt.block_on(async move {
            let listener = tokio::net::TcpListener::from_std(listener).unwrap();
            let config = Arc::new(russh::server::Config { keys: vec![host_key(seed)], ..Default::default() });
            let _ = server.run_on_socket(config, &listener).await;
        });
    });
    Server { port, fs }
}

fn account(port: u16) -> FtpAccount {
    FtpAccount {
        name: Some("Fake".into()),
        protocol: FtpProtocol::SFTP,
        host: Some("127.0.0.1".into()),
        port: port as i32,
        username: Some(USER.into()),
        password: Some(PASSWORD.into()),
        sub_folder_path: Some("up/sub".into()),
        http_home_path: Some("files.example.com".into()),
        ..Default::default()
    }
}

fn known_hosts(name: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("sharex-sftp-it-{}-{name}", std::process::id()));
    let _ = std::fs::remove_file(&p);
    p
}

fn opts(path: &std::path::Path) -> TransferOptions {
    TransferOptions { known_hosts: Some(path.to_path_buf()), timeout: std::time::Duration::from_secs(10), ..Default::default() }
}

#[test]
fn the_first_key_is_remembered_the_same_key_is_trusted_and_a_changed_key_is_refused() {
    let hosts = known_hosts("tofu");
    let a = start(1);
    let first = test_connection(&Job::default(), &account(a.port), &opts(&hosts));
    assert!(first.ok, "{}", first.message);
    let info = first.host_key.expect("the key is reported");
    assert!(info.newly_trusted && info.fingerprint.starts_with("SHA256:"));
    let again = test_connection(&Job::default(), &account(a.port), &opts(&hosts));
    assert!(again.ok && !again.host_key.unwrap().newly_trusted, "{}", again.message);

    // Another server answers on the same name and port: swap the remembered fingerprint to simulate it.
    let text = std::fs::read_to_string(&hosts).unwrap();
    let forged = text.replace(&info.fingerprint, "SHA256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA");
    std::fs::write(&hosts, forged).unwrap();
    let changed = test_connection(&Job::default(), &account(a.port), &opts(&hosts));
    assert!(!changed.ok && changed.message.contains("has changed"), "{}", changed.message);
    assert!(std::fs::read_to_string(&hosts).unwrap().contains("AAAAAAAA"), "a changed key must not overwrite the remembered one");
    let _ = std::fs::remove_file(hosts);
}

#[test]
fn without_a_known_hosts_file_the_connection_is_refused() {
    let a = start(2);
    let t = test_connection(&Job::default(), &account(a.port), &TransferOptions::default());
    assert!(!t.ok && t.message.contains("remember"), "{}", t.message);
}

#[test]
fn a_wrong_password_is_refused_and_never_shown() {
    let hosts = known_hosts("pw");
    let a = start(3);
    let mut acct = account(a.port);
    acct.password = Some("not-the-password-1".into());
    let t = test_connection(&Job::default(), &acct, &opts(&hosts));
    assert!(!t.ok && !t.message.contains("not-the-password-1"), "{}", t.message);
    let _ = std::fs::remove_file(hosts);
}

#[test]
fn uploads_a_file_creating_directories_and_builds_the_url() {
    let hosts = known_hosts("up");
    let s = start(4);
    let data: Vec<u8> = (0..=255u8).cycle().take(200_000).collect();
    let seen = Arc::new(std::sync::atomic::AtomicU64::new(0));
    let s2 = seen.clone();
    let job = Job { progress: Some(Arc::new(move |p| s2.store(p.position, std::sync::atomic::Ordering::SeqCst))), ..Default::default() };
    let r = upload(&job, &account(s.port), &opts(&hosts), &data, "a.png");
    assert!(r.is_success, "{:?}", r.errors);
    assert_eq!(r.url, "http://files.example.com/up/sub/a.png");
    let fs = s.fs.lock().unwrap();
    assert_eq!(fs.files.get("up/sub/a.png"), Some(&data));
    assert!(fs.dirs.contains("up") && fs.dirs.contains("up/sub"));
    assert_eq!(seen.load(std::sync::atomic::Ordering::SeqCst), data.len() as u64);
    let _ = std::fs::remove_file(hosts);
}

#[test]
fn an_account_without_credentials_or_with_a_missing_key_file_is_refused_before_connecting() {
    let hosts = known_hosts("cred");
    let mut a = account(1);
    a.password = None;
    let t = test_connection(&Job::default(), &a, &opts(&hosts));
    assert!(!t.ok && t.message.contains("credentials"), "{}", t.message);
    a.keypath = Some("/no/such/key".into());
    let t = test_connection(&Job::default(), &a, &opts(&hosts));
    assert!(!t.ok && t.message.contains("not found"), "{}", t.message);
}

fn temp_file(name: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("sharex-sftp-key-{}-{name}", std::process::id()));
    let _ = std::fs::remove_file(&p);
    p
}

fn key_account(port: u16, key: &std::path::Path, passphrase: Option<&str>) -> FtpAccount {
    FtpAccount { password: None, keypath: Some(key.to_string_lossy().into_owned()), passphrase: passphrase.map(str::to_string), ..account(port) }
}

/// Makes a throwaway key with `ssh-keygen` (the test is skipped on a machine without it).
fn keygen(kind: &str, bits: &str, passphrase: &str, name: &str) -> Option<PathBuf> {
    let path = temp_file(name);
    let ok = std::process::Command::new("ssh-keygen").args(["-q", "-t", kind, "-b", bits, "-N", passphrase, "-C", "sharex-test", "-f"]).arg(&path).status().ok()?.success();
    ok.then_some(path)
}

#[test]
fn a_key_file_logs_in_ed25519_rsa_and_with_a_passphrase() {
    let hosts = known_hosts("keys");
    let s = start(5);
    // An Ed25519 key written by the library itself, no ssh-keygen needed.
    let ed = temp_file("ed25519");
    let pem = host_key(9).to_openssh(russh::keys::ssh_key::LineEnding::LF).unwrap();
    std::fs::write(&ed, pem.as_bytes()).unwrap();
    let t = test_connection(&Job::default(), &key_account(s.port, &ed, None), &opts(&hosts));
    assert!(t.ok, "{}", t.message);
    let _ = std::fs::remove_file(&ed);

    // RSA (needs the `rsa` feature of russh) and an encrypted key, when ssh-keygen is there.
    if let Some(rsa) = keygen("rsa", "2048", "", "rsa") {
        let t = test_connection(&Job::default(), &key_account(s.port, &rsa, None), &opts(&hosts));
        assert!(t.ok, "RSA key: {}", t.message);
        let _ = std::fs::remove_file(&rsa);
    } else {
        eprintln!("ssh-keygen is not available: the RSA key case was skipped");
    }
    if let Some(enc) = keygen("ed25519", "256", "test-passphrase-77", "enc") {
        let ok = test_connection(&Job::default(), &key_account(s.port, &enc, Some("test-passphrase-77")), &opts(&hosts));
        assert!(ok.ok, "{}", ok.message);
        let missing = test_connection(&Job::default(), &key_account(s.port, &enc, None), &opts(&hosts));
        assert!(!missing.ok && missing.message.contains("passphrase"), "{}", missing.message);
        let wrong = test_connection(&Job::default(), &key_account(s.port, &enc, Some("wrong-pass-123")), &opts(&hosts));
        assert!(!wrong.ok && !wrong.message.contains("wrong-pass-123"), "{}", wrong.message);
        let _ = std::fs::remove_file(&enc);
    }
    let _ = std::fs::remove_file(hosts);
}

#[test]
fn a_file_that_is_not_a_key_says_so_without_echoing_it() {
    let hosts = known_hosts("notkey");
    let junk = temp_file("junk");
    std::fs::write(&junk, "this is not a private key, secret-looking-text").unwrap();
    let t = test_connection(&Job::default(), &key_account(1, &junk, None), &opts(&hosts));
    assert!(!t.ok && t.message.contains("key") && !t.message.contains("secret-looking-text"), "{}", t.message);
    let _ = std::fs::remove_file(junk);
}

#[test]
fn a_host_with_a_space_is_refused() {
    let mut a = account(22);
    a.host = Some("example.com evil".into());
    let t = test_connection(&Job::default(), &a, &TransferOptions::default());
    assert!(!t.ok && t.message.contains("spaces"), "{}", t.message);
}

#[test]
fn a_windows_encrypted_passphrase_is_never_used() {
    let mut a = account(22);
    a.password = None;
    a.keypath = Some("/tmp/whatever".into());
    a.passphrase = Some("$DPAPIEncrypted$AQAAA".into());
    let t = test_connection(&Job::default(), &a, &TransferOptions::default());
    assert!(!t.ok && t.message.contains("again"), "{}", t.message);
}

#[test]
fn an_sftp_transfer_inside_an_async_runtime_is_an_error_not_a_panic() {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let t = rt.block_on(async { test_connection(&Job::default(), &account(1), &TransferOptions { known_hosts: Some(known_hosts("rt")), ..Default::default() }) });
    assert!(!t.ok && t.message.contains("async runtime"), "{}", t.message);
}
