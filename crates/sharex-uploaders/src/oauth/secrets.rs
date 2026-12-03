//! Secret storage for OAuth tokens and uploader credentials (R008 §3.9).
//!
//! Secrets are kept out of `UploadersConfig.json`. [`PlatformSecretStore`] stores them in the native OS store
//! (Windows Credential Manager, macOS Keychain, Linux Secret Service) and automatically falls back to an
//! authenticated encrypted file ([`FileSecretStore`]) when the OS store is unavailable (for example on headless
//! Linux desktops without a Secret Service daemon).

use crate::crypto;
use crate::sys::{self, OsSecretError};
use base64::Engine as _;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub const DEFAULT_SERVICE_NAME: &str = "ShareX";
const FILE_MAGIC: &str = "SHXSEC1";
const PBKDF2_ITERS: u32 = 100_000;

/// Errors returned by a [`SecretStore`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SecretError {
    Unavailable(String),
    Io(String),
    Corrupted(String),
    Backend(String),
}

impl std::fmt::Display for SecretError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unavailable(m) => write!(f, "secret store unavailable: {m}"),
            Self::Io(m) => write!(f, "secret store I/O error: {m}"),
            Self::Corrupted(m) => write!(f, "secret store data is corrupted or key mismatch: {m}"),
            Self::Backend(m) => write!(f, "secret store error: {m}"),
        }
    }
}

impl std::error::Error for SecretError {}

impl From<OsSecretError> for SecretError {
    fn from(err: OsSecretError) -> Self {
        match err {
            OsSecretError::Unavailable(m) => Self::Unavailable(m),
            OsSecretError::Backend(m) => Self::Backend(m),
        }
    }
}

/// Key-value secret store keeping credentials out of settings JSON files (R008 §3.9).
pub trait SecretStore: Send + Sync {
    fn get(&self, key: &str) -> Result<Option<String>, SecretError>;
    fn set(&self, key: &str, value: &str) -> Result<(), SecretError>;
    fn delete(&self, key: &str) -> Result<(), SecretError>;
}

/// Canonical secret key for an OAuth 2.0 account or destination instance.
pub fn oauth2_secret_key(service: &str, instance_id: &str) -> String {
    format!("oauth2:{service}:{instance_id}")
}

/// Canonical secret key for an OAuth 1.0a account or destination instance.
pub fn oauth1_secret_key(service: &str, instance_id: &str) -> String {
    format!("oauth1:{service}:{instance_id}")
}

/// In-memory secret store for tests and `-sandbox` mode.
#[derive(Default)]
pub struct MemorySecretStore {
    entries: Mutex<BTreeMap<String, String>>,
}

impl MemorySecretStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.entries.lock().map(|m| m.len()).unwrap_or(0)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl SecretStore for MemorySecretStore {
    fn get(&self, key: &str) -> Result<Option<String>, SecretError> {
        let guard = self.entries.lock().map_err(|_| SecretError::Backend("lock poisoned".into()))?;
        Ok(guard.get(key).cloned())
    }

    fn set(&self, key: &str, value: &str) -> Result<(), SecretError> {
        let mut guard = self.entries.lock().map_err(|_| SecretError::Backend("lock poisoned".into()))?;
        guard.insert(key.to_string(), value.to_string());
        Ok(())
    }

    fn delete(&self, key: &str) -> Result<(), SecretError> {
        let mut guard = self.entries.lock().map_err(|_| SecretError::Backend("lock poisoned".into()))?;
        guard.remove(key);
        Ok(())
    }
}

#[derive(Serialize, Deserialize)]
struct EncryptedEnvelope {
    version: String,
    kdf: String,
    iterations: u32,
    salt: String,
    nonce: String,
    ciphertext: String,
    mac: String,
}

enum KeySource {
    RawKey([u8; 32]),
    Passphrase(String),
}

/// Authenticated encrypted file secret store (`Secrets.dat`), separate from `UploadersConfig.json`.
///
/// Uses Encrypt-then-MAC: a SHA-256 CTR keystream with a fresh 16-byte CSPRNG nonce per save,
/// authenticated by HMAC-SHA256 over the header fields and ciphertext. Permissions are set to `0600` on Unix.
pub struct FileSecretStore {
    path: PathBuf,
    key_source: KeySource,
    lock: Mutex<()>,
}

impl FileSecretStore {
    /// Creates a store at `path` protected by a machine- and user-scoped derived key.
    pub fn default_at(path: impl Into<PathBuf>) -> Self {
        let path = path.into();
        let key = derive_local_key(&path);
        Self { path, key_source: KeySource::RawKey(key), lock: Mutex::new(()) }
    }

    /// Creates a store in `<personal_folder>/Secrets.dat`.
    pub fn for_personal_folder(personal_folder: &Path) -> Self {
        Self::default_at(personal_folder.join("Secrets.dat"))
    }

    /// Creates a store protected by a caller-provided 32-byte key.
    pub fn with_key(path: impl Into<PathBuf>, key: [u8; 32]) -> Self {
        Self { path: path.into(), key_source: KeySource::RawKey(key), lock: Mutex::new(()) }
    }

    /// Creates a store protected by a passphrase via PBKDF2-HMAC-SHA256 (suitable for portable encrypted export).
    pub fn with_passphrase(path: impl Into<PathBuf>, passphrase: impl Into<String>) -> Self {
        Self { path: path.into(), key_source: KeySource::Passphrase(passphrase.into()), lock: Mutex::new(()) }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn load_map(&self) -> Result<BTreeMap<String, String>, SecretError> {
        if !self.path.exists() {
            return Ok(BTreeMap::new());
        }
        let raw = std::fs::read_to_string(&self.path).map_err(|e| SecretError::Io(e.to_string()))?;
        let env: EncryptedEnvelope =
            serde_json::from_str(&raw).map_err(|e| SecretError::Corrupted(format!("invalid envelope: {e}")))?;
        if env.version != FILE_MAGIC {
            return Err(SecretError::Corrupted(format!("unsupported version '{}'", env.version)));
        }

        let b64 = base64::engine::general_purpose::STANDARD;
        let salt = b64.decode(&env.salt).map_err(|e| SecretError::Corrupted(format!("bad salt: {e}")))?;
        let nonce = b64.decode(&env.nonce).map_err(|e| SecretError::Corrupted(format!("bad nonce: {e}")))?;
        let ciphertext = b64.decode(&env.ciphertext).map_err(|e| SecretError::Corrupted(format!("bad ciphertext: {e}")))?;
        let tag = b64.decode(&env.mac).map_err(|e| SecretError::Corrupted(format!("bad mac: {e}")))?;

        let master = self.derive_master_key(&salt, env.iterations)?;
        let (enc_key, mac_key) = split_keys(&master);
        let expected_tag = compute_mac(&mac_key, &env.version, &env.kdf, env.iterations, &salt, &nonce, &ciphertext);
        if !crypto::constant_time_eq(&tag, &expected_tag) {
            return Err(SecretError::Corrupted("MAC verification failed".into()));
        }

        let plaintext = xor_sha256_ctr(&enc_key, &nonce, &ciphertext);
        serde_json::from_slice(&plaintext).map_err(|e| SecretError::Corrupted(format!("invalid payload: {e}")))
    }

    fn save_map(&self, map: &BTreeMap<String, String>) -> Result<(), SecretError> {
        if let Some(parent) = self.path.parent()
            && !parent.as_os_str().is_empty()
        {
            sharex_core::sys::create_dir_all_owner_only(parent).map_err(|e| SecretError::Io(e.to_string()))?;
        }
        let plaintext = serde_json::to_vec(map).map_err(|e| SecretError::Backend(e.to_string()))?;
        let salt = crypto::random_bytes(16);
        let nonce = crypto::random_bytes(16);
        let (kdf, iterations) = match &self.key_source {
            KeySource::RawKey(_) => ("hkdf-sha256", 1),
            KeySource::Passphrase(_) => ("pbkdf2-hmac-sha256", PBKDF2_ITERS),
        };
        let master = self.derive_master_key(&salt, iterations)?;
        let (enc_key, mac_key) = split_keys(&master);
        let ciphertext = xor_sha256_ctr(&enc_key, &nonce, &plaintext);
        let tag = compute_mac(&mac_key, FILE_MAGIC, kdf, iterations, &salt, &nonce, &ciphertext);

        let b64 = base64::engine::general_purpose::STANDARD;
        let env = EncryptedEnvelope {
            version: FILE_MAGIC.into(),
            kdf: kdf.into(),
            iterations,
            salt: b64.encode(&salt),
            nonce: b64.encode(&nonce),
            ciphertext: b64.encode(&ciphertext),
            mac: b64.encode(tag),
        };
        let json = serde_json::to_string_pretty(&env).map_err(|e| SecretError::Backend(e.to_string()))?;

        // Atomic write via owner-only (`0600`) sibling temp file.
        let tmp = self.path.with_extension(format!("tmp.{}", crypto::random_alphanumeric(8)));
        sharex_core::sys::write_owner_only(&tmp, json.as_bytes()).map_err(|e| SecretError::Io(e.to_string()))?;
        std::fs::rename(&tmp, &self.path).map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            SecretError::Io(e.to_string())
        })?;
        sharex_core::sys::set_owner_only_permissions(&self.path).map_err(|e| SecretError::Io(e.to_string()))?;
        Ok(())
    }

    fn derive_master_key(&self, salt: &[u8], iterations: u32) -> Result<[u8; 32], SecretError> {
        match &self.key_source {
            KeySource::RawKey(key) => Ok(crypto::hmac_sha256(key, salt)),
            KeySource::Passphrase(pass) => {
                if iterations == 0 {
                    return Err(SecretError::Corrupted("zero PBKDF2 iterations".into()));
                }
                Ok(pbkdf2_hmac_sha256(pass.as_bytes(), salt, iterations))
            }
        }
    }
}

impl SecretStore for FileSecretStore {
    fn get(&self, key: &str) -> Result<Option<String>, SecretError> {
        let _guard = self.lock.lock().map_err(|_| SecretError::Backend("lock poisoned".into()))?;
        Ok(self.load_map()?.remove(key))
    }

    fn set(&self, key: &str, value: &str) -> Result<(), SecretError> {
        let _guard = self.lock.lock().map_err(|_| SecretError::Backend("lock poisoned".into()))?;
        let mut map = self.load_map()?;
        map.insert(key.to_string(), value.to_string());
        self.save_map(&map)
    }

    fn delete(&self, key: &str) -> Result<(), SecretError> {
        let _guard = self.lock.lock().map_err(|_| SecretError::Backend("lock poisoned".into()))?;
        let mut map = self.load_map()?;
        if map.remove(key).is_some() {
            self.save_map(&map)?;
        }
        Ok(())
    }
}

/// Platform secret store: uses the native OS store (Windows Credential Manager, macOS Keychain, Linux Secret Service)
/// and falls back transparently to [`FileSecretStore`] when the OS store is unavailable.
pub struct PlatformSecretStore {
    service: String,
    fallback: FileSecretStore,
}

impl PlatformSecretStore {
    pub fn new(service: impl Into<String>, fallback_path: impl Into<PathBuf>) -> Self {
        Self { service: service.into(), fallback: FileSecretStore::default_at(fallback_path) }
    }

    pub fn for_personal_folder(personal_folder: &Path) -> Self {
        Self::new(DEFAULT_SERVICE_NAME, personal_folder.join("Secrets.dat"))
    }

    fn set_with_os(
        &self,
        key: &str,
        value: &str,
        os_set: impl FnOnce(&str, &str, &str) -> Result<(), OsSecretError>,
    ) -> Result<(), SecretError> {
        match os_set(&self.service, key, value) {
            Ok(()) => self.fallback.delete(key),
            Err(OsSecretError::Unavailable(_)) => self.fallback.set(key, value),
            Err(e) => Err(e.into()),
        }
    }
}

impl SecretStore for PlatformSecretStore {
    fn get(&self, key: &str) -> Result<Option<String>, SecretError> {
        match sys::os_secret_get(&self.service, key) {
            Ok(Some(v)) => Ok(Some(v)),
            Ok(None) => self.fallback.get(key),
            Err(OsSecretError::Unavailable(_)) => self.fallback.get(key),
            Err(e) => Err(e.into()),
        }
    }

    fn set(&self, key: &str, value: &str) -> Result<(), SecretError> {
        self.set_with_os(key, value, sys::os_secret_set)
    }

    fn delete(&self, key: &str) -> Result<(), SecretError> {
        let os_res = sys::os_secret_delete(&self.service, key);
        let fb_res = self.fallback.delete(key);
        match os_res {
            Ok(()) | Err(OsSecretError::Unavailable(_)) => fb_res,
            Err(e) => Err(e.into()),
        }
    }
}

fn split_keys(master: &[u8; 32]) -> ([u8; 32], [u8; 32]) {
    let enc = crypto::hmac_sha256(master, b"sharex-secrets-enc-v1");
    let mac = crypto::hmac_sha256(master, b"sharex-secrets-mac-v1");
    (enc, mac)
}

fn compute_mac(mac_key: &[u8; 32], version: &str, kdf: &str, iterations: u32, salt: &[u8], nonce: &[u8], ct: &[u8]) -> [u8; 32] {
    let mut msg = Vec::with_capacity(version.len() + kdf.len() + salt.len() + nonce.len() + ct.len() + 16);
    msg.extend_from_slice(version.as_bytes());
    msg.push(0);
    msg.extend_from_slice(kdf.as_bytes());
    msg.push(0);
    msg.extend_from_slice(&iterations.to_be_bytes());
    msg.extend_from_slice(&(salt.len() as u32).to_be_bytes());
    msg.extend_from_slice(salt);
    msg.extend_from_slice(&(nonce.len() as u32).to_be_bytes());
    msg.extend_from_slice(nonce);
    msg.extend_from_slice(ct);
    crypto::hmac_sha256(mac_key, &msg)
}

fn xor_sha256_ctr(enc_key: &[u8; 32], nonce: &[u8], data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    for (counter, chunk) in (0_u64..).zip(data.chunks(32)) {
        let mut block_in = Vec::with_capacity(nonce.len() + 8);
        block_in.extend_from_slice(nonce);
        block_in.extend_from_slice(&counter.to_be_bytes());
        let keystream = crypto::hmac_sha256(enc_key, &block_in);
        for (&b, &k) in chunk.iter().zip(keystream.iter()) {
            out.push(b ^ k);
        }
    }
    out
}

/// RFC 2898 PBKDF2-HMAC-SHA256 deriving a 32-byte key (single block, `dkLen = 32`).
pub(crate) fn pbkdf2_hmac_sha256(password: &[u8], salt: &[u8], iterations: u32) -> [u8; 32] {
    let mut first = Vec::with_capacity(salt.len() + 4);
    first.extend_from_slice(salt);
    first.extend_from_slice(&1u32.to_be_bytes());
    let mut u = crypto::hmac_sha256(password, &first);
    let mut acc = u;
    for _ in 1..iterations {
        u = crypto::hmac_sha256(password, &u);
        for (a, b) in acc.iter_mut().zip(u.iter()) {
            *a ^= *b;
        }
    }
    acc
}

fn derive_local_key(path: &Path) -> [u8; 32] {
    let mut material = Vec::new();
    material.extend_from_slice(b"ShareX-LocalSecretStore-v1\0");
    if let Ok(mid) = std::fs::read_to_string("/etc/machine-id") {
        material.extend_from_slice(mid.trim().as_bytes());
        material.push(0);
    }
    for var in ["USER", "USERNAME", "LOGNAME", "HOME", "USERPROFILE", "COMPUTERNAME", "HOSTNAME"] {
        if let Ok(val) = std::env::var(var) {
            material.extend_from_slice(var.as_bytes());
            material.push(b'=');
            material.extend_from_slice(val.as_bytes());
            material.push(0);
        }
    }
    material.extend_from_slice(path.to_string_lossy().as_bytes());
    crypto::sha256(&material)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn platform_secret_store_set_deletes_stale_fallback_when_os_store_succeeds() {
        let dir = std::env::temp_dir().join(format!("sharex-secrets-fb-{}-{}", std::process::id(), fastrand::u64(..)));
        std::fs::create_dir_all(&dir).unwrap();
        let store = PlatformSecretStore::new("ShareX-Test", dir.join("Secrets.dat"));

        // Seed a stale fallback entry via Unavailable.
        store
            .set_with_os("k1", "stale-secret", |_, _, _| Err(OsSecretError::Unavailable("no daemon".into())))
            .unwrap();
        assert_eq!(store.fallback.get("k1").unwrap().as_deref(), Some("stale-secret"));

        // Backend error must propagate without mutating fallback.
        let err = store
            .set_with_os("k1", "new-secret", |_, _, _| Err(OsSecretError::Backend("locked".into())))
            .unwrap_err();
        assert!(matches!(err, SecretError::Backend(_)));
        assert_eq!(store.fallback.get("k1").unwrap().as_deref(), Some("stale-secret"));

        // Once OS secret store succeeds, the stale fallback entry is deleted.
        store.set_with_os("k1", "new-secret", |_, _, _| Ok(())).unwrap();
        assert_eq!(store.fallback.get("k1").unwrap(), None);

        // First-time OS write when no fallback file exists also succeeds.
        let missing_dir = dir.join("missing");
        let fresh_store = PlatformSecretStore::new("ShareX-Test", missing_dir.join("Secrets.dat"));
        fresh_store.set_with_os("k1", "new-secret", |_, _, _| Ok(())).unwrap();

        // Failing fallback deletion propagates instead of silently succeeding.
        let corrupt_path = dir.join("CorruptSecrets.dat");
        std::fs::write(&corrupt_path, "not valid json").unwrap();
        let corrupt_store = PlatformSecretStore::new("ShareX-Test", &corrupt_path);
        let del_err = corrupt_store.set_with_os("k1", "new-secret", |_, _, _| Ok(())).unwrap_err();
        assert!(matches!(del_err, SecretError::Corrupted(_)), "unexpected error: {del_err:?}");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
