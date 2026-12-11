//! The keys a release manifest may be signed with.
//!
//! The keyring is baked into the build: a key is fetched from the network never, because a key that comes with the
//! manifest proves nothing. A manifest names the id of the key it was signed with, and only a key in this list is
//! tried. The list grows with the build that carries the new key, and the old key stays until the longest supported
//! release line ends, so a manifest signed with the old key still verifies.
//!
//! The public key is a text file next to this module (`release-ed25519.pubkey.b64`), so it can be read and compared
//! without a tool: the fingerprint of the key is on the release page.

use crate::error::{Result, UpdaterError};
use base64::Engine;
use chrono::{DateTime, NaiveDate, Utc};
use std::sync::OnceLock;

/// A key a release manifest may be signed with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseKey {
    /// The id the manifest names (`key_id`).
    pub id: &'static str,
    /// The 32 raw bytes of the Ed25519 public key.
    pub key: [u8; 32],
    /// The day the key stops being accepted, as `YYYY-MM-DD`. `None` means it does not expire.
    pub valid_until: Option<&'static str>,
}

impl ReleaseKey {
    /// Whether the key may still be used on `now`. A key past its day is refused even when the signature is good:
    /// a key that is retired must not sign anything new.
    pub fn is_valid_at(&self, now: DateTime<Utc>) -> bool {
        let Some(valid_until) = self.valid_until else { return true };
        let Ok(date) = NaiveDate::parse_from_str(valid_until, "%Y-%m-%d") else {
            // A key whose end date cannot be read is refused: it cannot be shown to be valid.
            return false;
        };
        let Some(end) = date.and_hms_opt(23, 59, 59) else {
            return false;
        };
        now <= end.and_utc()
    }
}

/// The keys this build knows: the id, the key in base64 and the day it stops being accepted.
const RELEASE_KEYS: &[(&str, &str, Option<&str>)] = &[(
    "sharex-release-2026-01",
    include_str!("release-ed25519.pubkey.b64"),
    Some("2028-01-01"),
)];

static KEYRING: OnceLock<std::result::Result<Vec<ReleaseKey>, UpdaterError>> = OnceLock::new();

/// The keys this build knows.
pub fn keyring() -> Result<&'static [ReleaseKey]> {
    match KEYRING.get_or_init(build) {
        Ok(keys) => Ok(keys.as_slice()),
        Err(error) => Err(error.clone()),
    }
}

/// The key with that id, when this build has it.
pub fn find<'a>(keys: &'a [ReleaseKey], id: &str) -> Option<&'a ReleaseKey> {
    keys.iter().find(|key| key.id == id)
}

/// Reads the keys of the table.
fn build() -> Result<Vec<ReleaseKey>> {
    let mut keys = Vec::with_capacity(RELEASE_KEYS.len());
    for (id, encoded, valid_until) in RELEASE_KEYS {
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(encoded.trim())
            .map_err(|error| UpdaterError::UnknownKey(format!("the key {id} is not valid base64: {error}")))?;
        let key: [u8; 32] = bytes
            .try_into()
            .map_err(|_| UpdaterError::UnknownKey(format!("the key {id} is not 32 bytes long")))?;
        keys.push(ReleaseKey { id, key, valid_until: *valid_until });
    }
    Ok(keys)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_keyring_holds_the_release_key() {
        let keys = keyring().expect("the keyring reads");
        assert_eq!(keys.len(), 1);
        assert_eq!(keys[0].id, "sharex-release-2026-01");
        assert_eq!(keys[0].key.len(), 32);
        assert!(find(keys, "sharex-release-2026-01").is_some());
        assert!(find(keys, "some-other-key").is_none());
    }

    #[test]
    fn a_key_is_valid_until_its_last_day_and_not_after() {
        let keys = keyring().expect("the keyring reads");
        let key = &keys[0];
        let before = DateTime::parse_from_rfc3339("2027-12-31T00:00:00Z").unwrap().with_timezone(&Utc);
        let last_day = DateTime::parse_from_rfc3339("2028-01-01T23:59:59Z").unwrap().with_timezone(&Utc);
        let after = DateTime::parse_from_rfc3339("2028-01-02T00:00:00Z").unwrap().with_timezone(&Utc);
        assert!(key.is_valid_at(before));
        assert!(key.is_valid_at(last_day));
        assert!(!key.is_valid_at(after));
    }
}
