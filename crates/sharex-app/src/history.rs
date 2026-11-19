//! Opens the history windows (`TaskHelpers.OpenHistory`) with the application's actions for their items.

use crate::state::AppState;
use gpui::App;
use sharex_history_ui::HistoryServices;
use std::rc::Rc;

fn services() -> HistoryServices {
    HistoryServices { edit_image: Some(Rc::new(|path, cx| crate::jobs::annotate_image_from_file(path, cx))), ..Default::default() }
}

pub fn open_history(cx: &mut App) {
    let state = AppState::get(cx);
    let settings = state.config.history_settings.clone();
    let db = state.paths.history_file();
    let result = sharex_history_ui::open_history_window(db, settings, services(), |s, cx| AppState::get_mut(cx).config.history_settings = s, cx);
    if let Err(e) = result {
        log::error!("{e:#}");
    }
}

pub fn open_image_history(cx: &mut App) {
    let state = AppState::get(cx);
    let settings = state.config.image_history_settings.clone();
    let db = state.paths.history_file();
    let result = sharex_history_ui::open_image_history_window(db, settings, services(), |s, cx| AppState::get_mut(cx).config.image_history_settings = s, cx);
    if let Err(e) = result {
        log::error!("{e:#}");
    }
}

/// `TaskHelpers.OpenStats`.
pub fn open_stats(cx: &mut App) {
    let db = AppState::get(cx).paths.history_file();
    sharex_history_ui::open_stats_window(db, cx);
}
