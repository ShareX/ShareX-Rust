//! A token a built-in uploader refreshed during an upload, handed back so the caller can store it (#1799).
//!
//! The built-in uploaders work on a clone of the account (`UploadersConfig` is shared, read only, by the upload
//! thread). C# keeps the refreshed token in the config object itself (`OAuth2Info.Token`) and the next save writes it;
//! here the upload returns it on [`crate::UploadResult::refreshed_oauth`] and the caller stores it with
//! [`RefreshedOAuth::store_into`], then saves. Box rotates the refresh token on every refresh, so dropping it breaks
//! the account at the next refresh.

use super::{OAuth2Info, OAuth2Token};
use crate::UploadersConfig;

/// The built-in accounts whose uploads refresh an expired access token.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OAuthAccount {
    Imgur,
    OneDrive,
    GoogleDrive,
    Box,
    YouTube,
    GoogleCloudStorage,
}

impl OAuthAccount {
    pub const ALL: [OAuthAccount; 6] = [Self::Imgur, Self::OneDrive, Self::GoogleDrive, Self::Box, Self::YouTube, Self::GoogleCloudStorage];

    /// The account's settings in `config`.
    pub fn info(self, config: &UploadersConfig) -> &Option<OAuth2Info> {
        match self {
            Self::Imgur => &config.imgur_oauth2_info,
            Self::OneDrive => &config.onedrive_v2_oauth2_info,
            Self::GoogleDrive => &config.google_drive_oauth2_info,
            Self::Box => &config.box_oauth2_info,
            Self::YouTube => &config.youtube_oauth2_info,
            Self::GoogleCloudStorage => &config.google_cloud_storage_oauth2_info,
        }
    }

    /// The account's settings in `config`, to change.
    pub fn info_mut(self, config: &mut UploadersConfig) -> &mut Option<OAuth2Info> {
        match self {
            Self::Imgur => &mut config.imgur_oauth2_info,
            Self::OneDrive => &mut config.onedrive_v2_oauth2_info,
            Self::GoogleDrive => &mut config.google_drive_oauth2_info,
            Self::Box => &mut config.box_oauth2_info,
            Self::YouTube => &mut config.youtube_oauth2_info,
            Self::GoogleCloudStorage => &mut config.google_cloud_storage_oauth2_info,
        }
    }
}

/// A token refreshed during an upload: the account, the token the upload started from, and the one it ended with.
/// `Debug` redacts both tokens (`OAuth2Token`'s own `Debug`).
#[derive(Clone, Debug, PartialEq)]
pub struct RefreshedOAuth {
    pub account: OAuthAccount,
    /// The token in the settings the upload read, which the stored account must still hold for the new one to replace it.
    pub initial_token: Option<OAuth2Token>,
    pub token: OAuth2Token,
}

impl RefreshedOAuth {
    /// What an upload that started from `before` and ended with `after` refreshed, if anything.
    pub fn detect(account: OAuthAccount, before: Option<&OAuth2Info>, after: Option<&OAuth2Info>) -> Option<Self> {
        let initial_token = before?.token.clone();
        let token = after?.token.clone()?;
        (Some(&token) != initial_token.as_ref()).then_some(Self { account, initial_token, token })
    }

    /// Takes in a later refresh of the same account (a retry that refreshed again): the token the first upload started
    /// from stays the one to compare with, the latest token is the one to store. A refresh of another account (which one
    /// upload never makes) replaces this one.
    pub fn merge(self, later: Self) -> Self {
        if later.account == self.account { Self { initial_token: self.initial_token, ..later } } else { later }
    }

    /// Puts the new token into `config` unconditionally: for the upload's own copy of the settings, so a retry starts
    /// from it instead of sending a refresh token the service already replaced.
    pub fn apply_to_snapshot(&self, config: &mut UploadersConfig) {
        if let Some(info) = self.account.info_mut(config).as_mut() {
            info.token = Some(self.token.clone());
        }
    }

    /// Stores the new token in `config` when its account still holds the token the upload started from (a
    /// compare-and-swap), so a sign-out, a new sign-in or another refresh made meanwhile wins. Returns whether it changed
    /// `config`, i.e. whether the caller should save it.
    pub fn store_into(&self, config: &mut UploadersConfig) -> bool {
        store_refreshed_token(self.account.info_mut(config), &self.initial_token, Some(self.token.clone()))
    }
}

/// Runs a built-in upload on a copy of `account`'s settings and reports on the result the token it refreshed, if any.
pub fn upload_refreshing(
    account: OAuthAccount,
    config: &UploadersConfig,
    upload: impl FnOnce(Option<&mut OAuth2Info>) -> crate::UploadResult,
) -> crate::UploadResult {
    let before = account.info(config).as_ref();
    let mut auth = before.cloned();
    let mut result = upload(auth.as_mut());
    result.refreshed_oauth = RefreshedOAuth::detect(account, before, auth.as_ref());
    result
}

/// Stores a refreshed token in `stored` when it still holds `initial_token`. Keeps everything else (client ID and
/// secret, edits made meanwhile) and never brings back an account that was disconnected or signed in again.
pub fn store_refreshed_token(stored: &mut Option<OAuth2Info>, initial_token: &Option<OAuth2Token>, updated_token: Option<OAuth2Token>) -> bool {
    let Some(current) = stored.as_mut() else {
        return false;
    };
    if updated_token.is_none() || updated_token == *initial_token || current.token != *initial_token {
        return false;
    }
    current.token = updated_token;
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn token(access: &str, refresh: &str) -> OAuth2Token {
        OAuth2Token { access_token: access.into(), refresh_token: refresh.into(), expires_in: 3600, ..Default::default() }
    }

    fn info(t: Option<OAuth2Token>) -> OAuth2Info {
        OAuth2Info { token: t, ..OAuth2Info::new("id", "secret") }
    }

    #[test]
    fn detect_reports_only_a_changed_token() {
        let a = info(Some(token("a", "r1")));
        let b = info(Some(token("b", "r2")));
        assert_eq!(RefreshedOAuth::detect(OAuthAccount::Box, Some(&a), Some(&a)), None);
        assert_eq!(RefreshedOAuth::detect(OAuthAccount::Box, None, Some(&b)), None);
        assert_eq!(RefreshedOAuth::detect(OAuthAccount::Box, Some(&a), None), None);
        assert_eq!(RefreshedOAuth::detect(OAuthAccount::Box, Some(&a), Some(&info(None))), None);
        let r = RefreshedOAuth::detect(OAuthAccount::Box, Some(&a), Some(&b)).unwrap();
        assert_eq!((r.initial_token, r.token), (Some(token("a", "r1")), token("b", "r2")));
    }

    #[test]
    fn merge_keeps_the_first_start_and_the_last_token() {
        let first = RefreshedOAuth { account: OAuthAccount::Box, initial_token: Some(token("a", "r1")), token: token("b", "r2") };
        let second = RefreshedOAuth { account: OAuthAccount::Box, initial_token: Some(token("b", "r2")), token: token("c", "r3") };
        let merged = first.clone().merge(second);
        assert_eq!((merged.initial_token, merged.token), (Some(token("a", "r1")), token("c", "r3")));
        let other = RefreshedOAuth { account: OAuthAccount::Imgur, ..first.clone() };
        assert_eq!(first.merge(other.clone()), other);
    }

    #[test]
    fn store_into_is_a_compare_and_swap_on_the_right_account() {
        for account in OAuthAccount::ALL {
            let refreshed = RefreshedOAuth { account, initial_token: Some(token("a", "r1")), token: token("b", "r2") };
            let mut config = UploadersConfig::default();
            *account.info_mut(&mut config) = Some(info(Some(token("a", "r1"))));
            assert!(refreshed.store_into(&mut config), "{account:?}");
            assert_eq!(account.info(&config).as_ref().unwrap().token, Some(token("b", "r2")));
            assert_eq!(account.info(&config).as_ref().unwrap().client_secret, "secret");
            // Only that account changed.
            for other in OAuthAccount::ALL.into_iter().filter(|o| *o != account) {
                assert!(other.info(&config).is_none());
            }
            // Stored again: nothing left to change.
            assert!(!refreshed.store_into(&mut config));
            // Signed out meanwhile: stays signed out.
            let mut signed_out = UploadersConfig::default();
            *account.info_mut(&mut signed_out) = Some(info(None));
            assert!(!refreshed.store_into(&mut signed_out));
            assert_eq!(account.info(&signed_out).as_ref().unwrap().token, None);
            // Account removed meanwhile: not brought back.
            let mut removed = UploadersConfig::default();
            assert!(!refreshed.store_into(&mut removed));
            assert!(account.info(&removed).is_none());
            // Signed in again meanwhile: the new sign-in wins.
            let mut relogged = UploadersConfig::default();
            *account.info_mut(&mut relogged) = Some(info(Some(token("x", "rx"))));
            assert!(!refreshed.store_into(&mut relogged));
            assert_eq!(account.info(&relogged).as_ref().unwrap().token, Some(token("x", "rx")));
        }
    }

    #[test]
    fn apply_to_snapshot_sets_the_token_without_comparing() {
        let refreshed = RefreshedOAuth { account: OAuthAccount::Box, initial_token: Some(token("a", "r1")), token: token("b", "r2") };
        let mut config = UploadersConfig { box_oauth2_info: Some(info(Some(token("z", "rz")))), ..Default::default() };
        refreshed.apply_to_snapshot(&mut config);
        assert_eq!(config.box_oauth2_info.unwrap().token, Some(token("b", "r2")));
        let mut empty = UploadersConfig::default();
        refreshed.apply_to_snapshot(&mut empty);
        assert!(empty.box_oauth2_info.is_none());
    }
}
