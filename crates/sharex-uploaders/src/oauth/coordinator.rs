//! The refreshes that the uploads running at the same time share (#1810).
//!
//! Box takes a refresh token once and gives a new one back, so of the uploads that start with the same expired
//! token only one can refresh it: the others are refused with "Refreshing the access token failed." A batch of
//! uploads (a multi-file drop, say) starts with the same token, so all but the first one failed.
//!
//! The [`RefreshCoordinator`] lets those uploads share the one refresh: the first one refreshes, the others wait
//! for it and take the token it got. The coordinator is carried by the uploader settings
//! ([`crate::UploadersConfig`]), which every upload task copies when it starts, so the copies of a batch share one
//! coordinator. It is not part of the settings file: it holds no setting, only the tokens the uploads of this
//! process refreshed.

use super::OAuth2Token;
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};

/// How many refreshes are remembered. Every refresh that worked gives a new refresh token, so the oldest ones are
/// forgotten when there are more than this. A batch of uploads holds the same refresh token, so a few are enough.
const MAX_REFRESHES: usize = 16;

/// The refreshes the uploads of a process share.
#[derive(Clone, Default)]
pub struct RefreshCoordinator {
    refreshes: Arc<Mutex<Refreshes>>,
}

/// The refreshes by the refresh token they used.
#[derive(Default)]
struct Refreshes {
    by_token: HashMap<String, Arc<Refresh>>,
    /// The refreshes in the order they were started, to forget the oldest when there are too many.
    order: VecDeque<String>,
}

/// The refresh of one refresh token: the token it produced.
#[derive(Default)]
struct Refresh {
    token: Mutex<Option<OAuth2Token>>,
}

impl RefreshCoordinator {
    /// The token a refresh of `refresh_token` produced: `refresh` is called when no upload has refreshed this
    /// refresh token yet, and the token it produced is the one the uploads that come after it get.
    ///
    /// The refresh runs while the lock of its refresh token is held, so only one upload refreshes a refresh token
    /// at a time and the others wait for it. A refresh that failed is not remembered: the next upload tries again.
    ///
    /// The refresh is made with the refresh token that is given, and the token it produces carries the refresh token
    /// the account has then. When the token the coordinator holds has expired since it was refreshed, it is
    /// refreshed again with the refresh token it carries, which is the one the account still has: the refresh token
    /// it was made with is the one the account does not have any more.
    pub fn refresh(&self, refresh_token: &str, mut refresh: impl FnMut(&str) -> Option<OAuth2Token>) -> Option<OAuth2Token> {
        let mut current = refresh_token.to_string();
        let mut visited = Vec::new();
        // Follow rotated refresh tokens up to MAX_REFRESHES + 1 hops so a chain of expired tokens reaches the latest
        // usable token (or refreshes from the latest refresh token), while `visited` prevents cycles.
        for _ in 0..=MAX_REFRESHES {
            if visited.iter().any(|seen| seen == &current) {
                return None;
            }
            visited.push(current.clone());
            let entry = self.entry(&current);
            let mut token = entry.token.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            let Some(kept) = token.as_ref() else {
                // No upload has refreshed this refresh token yet (or the last one failed): this upload refreshes it.
                let refreshed = refresh(&current);
                *token = refreshed.clone();
                return refreshed;
            };
            if is_usable(kept) {
                return Some(kept.clone());
            }
            // The token expired: the refresh token it carries is the one the account has now.
            let next = kept.refresh_token.clone();
            if next.is_empty() || next == current || visited.iter().any(|seen| seen == &next) {
                // There is no other unvisited refresh token to refresh with, so the token is used as it is.
                return Some(kept.clone());
            }
            current = next;
        }
        None
    }

    #[cfg(test)]
    pub(crate) fn shares_state_with(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.refreshes, &other.refreshes)
    }

    /// The refresh of `refresh_token`, made when there is none yet.
    fn entry(&self, refresh_token: &str) -> Arc<Refresh> {
        let mut refreshes = self.refreshes.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(entry) = refreshes.by_token.get(refresh_token) {
            return Arc::clone(entry);
        }
        let entry = Arc::new(Refresh::default());
        refreshes.by_token.insert(refresh_token.to_string(), Arc::clone(&entry));
        refreshes.order.push_back(refresh_token.to_string());
        while refreshes.order.len() > MAX_REFRESHES {
            if let Some(oldest) = refreshes.order.pop_front() {
                refreshes.by_token.remove(&oldest);
            }
        }
        entry
    }
}

/// Whether a token the coordinator holds can still be used: a token that does not say when it expires was just
/// refreshed, so it is used; a token that says is used while it is good.
fn is_usable(token: &OAuth2Token) -> bool {
    token.expire_date_unix().is_none() || !token.is_expired()
}

/// The coordinator is not a setting: two settings that differ only in the coordinator they carry are the same
/// settings.
impl PartialEq for RefreshCoordinator {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

impl std::fmt::Debug for RefreshCoordinator {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RefreshCoordinator").finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::thread;

    fn token(access: &str, refresh: &str) -> OAuth2Token {
        OAuth2Token {
            access_token: access.into(),
            refresh_token: refresh.into(),
            expires_in: 3600,
            ..Default::default()
        }
    }

    /// The uploads that start with the same refresh token share one refresh: the first one refreshes, the others
    /// take the token it got.
    #[test]
    fn one_refresh_is_shared_by_the_uploads_that_start_together() {
        let coordinator = RefreshCoordinator::default();
        let refreshes = Arc::new(AtomicUsize::new(0));
        let mut handles = Vec::new();
        for _ in 0..8 {
            let coordinator = coordinator.clone();
            let refreshes = refreshes.clone();
            handles.push(thread::spawn(move || {
                coordinator.refresh("refresh-1", |_| {
                    refreshes.fetch_add(1, Ordering::SeqCst);
                    Some(token("access-2", "refresh-2"))
                })
            }));
        }
        for handle in handles {
            let refreshed = handle.join().unwrap().expect("the refresh worked");
            assert_eq!(refreshed, token("access-2", "refresh-2"));
        }
        assert_eq!(refreshes.load(Ordering::SeqCst), 1, "the token is refreshed once");
    }

    /// A refresh that failed is not remembered: the next upload tries again, so a network error does not keep the
    /// account from being signed in.
    #[test]
    fn a_refresh_that_failed_is_tried_again() {
        let coordinator = RefreshCoordinator::default();
        assert!(coordinator.refresh("refresh-1", |_| None).is_none());
        let refreshed = coordinator
            .refresh("refresh-1", |_| Some(token("access-2", "refresh-2")))
            .expect("the second refresh worked");
        assert_eq!(refreshed, token("access-2", "refresh-2"));
        // The token of the refresh that worked is the one the uploads after it get.
        assert_eq!(coordinator.refresh("refresh-1", |_| None), Some(token("access-2", "refresh-2")));
    }

    /// Two accounts with a refresh token of their own do not wait for each other.
    #[test]
    fn a_refresh_token_is_refreshed_on_its_own() {
        let coordinator = RefreshCoordinator::default();
        let first = coordinator.refresh("refresh-1", |_| Some(token("access-1", "refresh-2"))).unwrap();
        let second = coordinator.refresh("refresh-2", |_| Some(token("access-2", "refresh-3"))).unwrap();
        assert_eq!(first, token("access-1", "refresh-2"));
        assert_eq!(second, token("access-2", "refresh-3"));
    }

    /// The refreshes are forgotten when there are more than the coordinator keeps, so the tokens of the accounts do
    /// not pile up in memory.
    #[test]
    fn the_oldest_refreshes_are_forgotten() {
        let coordinator = RefreshCoordinator::default();
        for i in 0..(MAX_REFRESHES + 1) {
            let refreshed = coordinator
                .refresh(&format!("refresh-{i}"), |_| Some(token("access", "refresh-new")))
                .unwrap();
            assert_eq!(refreshed, token("access", "refresh-new"));
        }
        // The first one was forgotten: it is refreshed again.
        let calls = Arc::new(AtomicUsize::new(0));
        let counter = calls.clone();
        coordinator.refresh("refresh-0", |_| {
            counter.fetch_add(1, Ordering::SeqCst);
            Some(token("access-0", "refresh-0-new"))
        });
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        // The one that was kept is not refreshed again.
        assert!(coordinator.refresh(&format!("refresh-{}", MAX_REFRESHES), |_| None).is_some());
    }

    /// The token the coordinator holds has expired since it was refreshed: it is refreshed again, with the refresh
    /// token it carries, which is the one the account has now. The refresh token it was made with is the one the
    /// account does not have any more, so refreshing with it would be refused.
    #[test]
    fn an_expired_token_is_refreshed_again_with_the_refresh_token_it_carries() {
        let coordinator = RefreshCoordinator::default();
        // The token of the first refresh has expired since it was refreshed.
        let mut expired = token("access-2", "refresh-3");
        expired.update_expire_date_at(1);
        assert!(expired.is_expired());
        let refreshed = coordinator
            .refresh("refresh-1", |used| {
                assert_eq!(used, "refresh-1", "the first refresh uses the refresh token it was given");
                Some(expired.clone())
            })
            .unwrap();
        assert_eq!(refreshed, expired);

        // The upload that comes after finds the expired token: it is refreshed again, with the refresh token the
        // expired one carries, and not with the one the account does not have any more.
        let refreshed = coordinator
            .refresh("refresh-1", |used| {
                assert_eq!(used, "refresh-3", "the refresh uses the refresh token the last refresh gave");
                Some(token("access-3", "refresh-4"))
            })
            .unwrap();
        assert_eq!(refreshed, token("access-3", "refresh-4"));
    }

    /// Multiple successive expirations (`r1 -> r2 -> r3 -> r4`) follow the whole chain to the latest usable token
    /// instead of stopping after two hops.
    #[test]
    fn three_rotations_follow_the_chain_to_the_latest_usable_token() {
        let coordinator = RefreshCoordinator::default();

        let mut expired1 = token("access-2", "r2");
        expired1.update_expire_date_at(1);
        assert!(expired1.is_expired());
        assert_eq!(
            coordinator.refresh("r1", |used| {
                assert_eq!(used, "r1");
                Some(expired1.clone())
            }),
            Some(expired1)
        );

        let mut expired2 = token("access-3", "r3");
        expired2.update_expire_date_at(1);
        assert!(expired2.is_expired());
        assert_eq!(
            coordinator.refresh("r1", |used| {
                assert_eq!(used, "r2");
                Some(expired2.clone())
            }),
            Some(expired2)
        );

        let fresh = token("access-4", "r4");
        assert_eq!(
            coordinator.refresh("r1", |used| {
                assert_eq!(used, "r3");
                Some(fresh.clone())
            }),
            Some(fresh.clone())
        );

        // A stale caller starting from r1 follows r1 -> r2 -> r3 and gets the usable token without refreshing again.
        assert_eq!(
            coordinator.refresh("r1", |_| panic!("should reuse the usable token at the end of the chain")),
            Some(fresh)
        );
    }
}
