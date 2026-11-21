//! Opens the history windows (`TaskHelpers.OpenHistory`) with the application's actions for their items.

use crate::state::AppState;
use gpui::App;
use sharex_history_ui::HistoryServices;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

static PREVIEW_TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

fn download_preview_image(proxy: Option<sharex_uploaders::http::ProxySettings>, url: &str) -> anyhow::Result<Vec<u8>> {
    let job = sharex_uploaders::Job { proxy, ..Default::default() };
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let seq = PREVIEW_TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let temp_path = std::env::temp_dir().join(format!("sharex-history-preview-{}-{nonce}-{seq}.tmp", std::process::id()));
    let result = sharex_uploaders::http::download_file(&job, url, &temp_path).and_then(|()| Ok(std::fs::read(&temp_path)?));
    let _ = std::fs::remove_file(&temp_path);
    result
}

fn services(cx: &App) -> HistoryServices {
    let proxy = crate::upload::job_proxy(&AppState::get(cx).config);
    HistoryServices {
        edit_image: Some(Rc::new(|path, cx| crate::jobs::annotate_image_from_file(path, cx))),
        download_image: Some(Arc::new(move |url| download_preview_image(proxy.clone(), url))),
        ..Default::default()
    }
}

pub fn open_history(cx: &mut App) {
    let state = AppState::get(cx);
    let settings = state.config.history_settings.clone();
    let db = state.paths.history_file();
    let services = services(cx);
    let result = sharex_history_ui::open_history_window(db, settings, services, |s, cx| AppState::get_mut(cx).config.history_settings = s, cx);
    if let Err(e) = result {
        log::error!("{e:#}");
    }
}

pub fn open_image_history(cx: &mut App) {
    let state = AppState::get(cx);
    let settings = state.config.image_history_settings.clone();
    let db = state.paths.history_file();
    let services = services(cx);
    let result = sharex_history_ui::open_image_history_window(db, settings, services, |s, cx| AppState::get_mut(cx).config.image_history_settings = s, cx);
    if let Err(e) = result {
        log::error!("{e:#}");
    }
}

/// `TaskHelpers.OpenStats`.
pub fn open_stats(cx: &mut App) {
    let db = AppState::get(cx).paths.history_file();
    sharex_history_ui::open_stats_window(db, cx);
}
