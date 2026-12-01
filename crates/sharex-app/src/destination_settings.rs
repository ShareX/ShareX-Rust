//! The Destination settings window, as the C# app has it
//! (`legacy/ShareX.UploadersLib/Presentation/DestinationSettings/DestinationSettingsWindow.axaml`): the uploaders in a
//! list on the left, grouped as image, text, file uploaders and URL shorteners, and the selected uploader's settings.
//!
//! The window edits `AppState::uploaders` (`UploadersConfig`) as it is typed into, and saves `UploadersConfig.json` when
//! it closes (`TaskHelpers.OpenUploadersConfigWindow`). It never reads or writes destination instances or routes; their
//! screens (R008) are in `destination_routes`, built only with the `routes-ui` feature.
//!
//! The pages come from [`crate::destination_pages`] and the account cards from [`crate::destination_accounts`]; this
//! file turns them into the rows of a settings window ([`sharex_ui::settings`]).

use crate::destination_accounts::{self as accounts, Pending};
use crate::destination_pages::{self as pages, Accounts, Editor, Kind, Section, Step};
use crate::state::AppState;
use gpui::{
    App, AppContext, Entity, FontWeight, Global, InteractiveElement, IntoElement, ParentElement, SharedString, StatefulInteractiveElement,
    Styled, WindowHandle, div, prelude::FluentBuilder, px,
};
use serde_json::Value;
use sharex_l10n::{tr, uploaders as s};
use sharex_ui::scroll_bar::ScrollBarExt;
use sharex_ui::settings::{Card, Page, Row, SettingsView};
use sharex_ui::{Theme, hsla};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// The label column of a row (`Grid ColumnDefinitions="210,*"`).
pub(crate) const LABEL_WIDTH: f32 = 210.0;
/// The page's `MaxWidth`.
const PAGE_MAX_WIDTH: f32 = 780.0;

/// What the window keeps besides the settings.
#[derive(Default)]
pub(crate) struct DestinationUiState {
    /// The selected account of each account list, by the list's property. Absent: the first one, as a list opens.
    selected: HashMap<&'static str, Option<usize>>,
    /// The boxes whose text no setting keeps (a code, a user name, a password), by page and name.
    fields: HashMap<(&'static str, &'static str), String>,
    /// What each page's account card reports instead of whether it is connected.
    status: HashMap<&'static str, (String, Option<bool>)>,
    /// The sign-ins waiting for their code.
    pending: HashMap<&'static str, Pending>,
    /// Each page's latest request, and the flag that cancels it.
    requests: HashMap<&'static str, (u64, Arc<AtomicBool>)>,
    /// Cached `serde_json::Value` of `AppState::uploaders` so rendering a page does not serialize all 48 uploaders per row.
    config_json: std::cell::RefCell<Option<Rc<Value>>>,
    closed: bool,
}

impl DestinationUiState {
    pub(crate) fn config_json(&self, config: &sharex_uploaders::UploadersConfig) -> Rc<Value> {
        let mut cached = self.config_json.borrow_mut();
        cached.get_or_insert_with(|| Rc::new(pages::json_of(config).unwrap_or(Value::Null))).clone()
    }

    pub(crate) fn invalidate_config(&self) {
        *self.config_json.borrow_mut() = None;
    }

    pub(crate) fn field(&self, page: &'static str, name: &'static str) -> String {
        self.fields.get(&(page, name)).cloned().unwrap_or_default()
    }

    pub(crate) fn set_field(&mut self, page: &'static str, name: &'static str, value: String) {
        self.fields.insert((page, name), value);
    }

    pub(crate) fn set_status(&mut self, page: &'static str, text: String, connected: Option<bool>) {
        self.status.insert(page, (text, connected));
    }

    pub(crate) fn pending(&self, page: &'static str) -> Option<Pending> {
        self.pending.get(page).cloned()
    }

    pub(crate) fn set_pending(&mut self, page: &'static str, pending: Pending) {
        self.pending.insert(page, pending);
    }

    /// Starts a new request on `page`: the one before is cancelled and its result will be dropped.
    pub(crate) fn restart(&mut self, page: &'static str) -> u64 {
        let entry = self.requests.entry(page).or_default();
        entry.1.store(true, Ordering::Relaxed);
        *entry = (entry.0 + 1, Arc::default());
        entry.0
    }

    pub(crate) fn cancel_flag(&self, page: &'static str) -> Arc<AtomicBool> {
        self.requests.get(page).map(|r| r.1.clone()).unwrap_or_default()
    }

    pub(crate) fn is_current(&self, page: &'static str, generation: u64) -> bool {
        self.requests.get(page).is_some_and(|r| r.0 == generation)
    }

    /// Disconnect: drops the page's request, waiting sign-in, typed code and status line.
    pub(crate) fn forget(&mut self, page: &'static str) {
        self.invalidate_config();
        self.restart(page);
        self.pending.remove(page);
        self.status.remove(page);
        self.fields.remove(&(page, "code"));
    }

    pub(crate) fn closed(&self) -> bool {
        self.closed
    }

    /// The window closed: every in-flight sign-in or login request is cancelled and transient fields cleared.
    pub(crate) fn close(&mut self) {
        self.closed = true;
        for (_, cancel) in self.requests.values() {
            cancel.store(true, Ordering::Relaxed);
        }
        self.fields.clear();
        self.pending.clear();
        self.invalidate_config();
    }

    /// The selected account of a list of `len` accounts.
    fn selected(&self, accounts: Accounts, len: usize) -> Option<usize> {
        match self.selected.get(accounts.property()) {
            Some(selected) => selected.filter(|i| *i < len),
            None => (len > 0).then_some(0),
        }
    }

    fn select(&mut self, accounts: Accounts, index: Option<usize>) {
        self.selected.insert(accounts.property(), index);
    }
}

/// A status line under `label` (`TextBlock.hint`, green when connected and red when not): the page's own report while it
/// has one, else what `computed` reads from the settings.
pub(crate) fn status_row(
    ui: &Entity<DestinationUiState>,
    page: &'static str,
    label: sharex_l10n::Key,
    computed: impl Fn(&App) -> (String, Option<bool>) + 'static,
) -> Row {
    let ui = ui.clone();
    Row::labeled(tr(label), move |_, cx| {
        let (text, connected) = ui.read(cx).status.get(page).cloned().unwrap_or_else(|| computed(cx));
        let p = Theme::get(cx).palette.clone();
        let color = match connected {
            Some(true) => p.status_success,
            Some(false) => p.status_error,
            None => p.text_secondary,
        };
        div().flex_1().min_w_0().text_size(px(12.0)).text_color(hsla(color)).child(SharedString::from(text)).into_any_element()
    })
}

fn write(ui: &Entity<DestinationUiState>, path: &[Step], value: Value, cx: &mut App) {
    if let Err(e) = pages::set(&mut AppState::get_mut(cx).uploaders, path, value) {
        log::warn!("destination settings: {e}");
    } else {
        ui.read(cx).invalidate_config();
    }
}

/// Where an editor's value is now. An account's editor follows the account the list has selected, because the box it
/// edits through stays when the selection changes.
fn path_of(editor_path: &[Step], account: Option<(Entity<DestinationUiState>, Accounts)>) -> impl Fn(&App) -> Option<Vec<Step>> + Clone + 'static {
    let path = editor_path.to_vec();
    move |cx| {
        let mut path = path.clone();
        if let Some((ui, accounts)) = &account {
            let selected = ui.read(cx).selected(*accounts, accounts.len(&AppState::get(cx).uploaders))?;
            if let Some(Step::Index(index)) = path.get_mut(1) {
                *index = selected;
            }
        }
        Some(path)
    }
}

/// The row of one editor (`EditorRow`): a check box with the label, or the label and a colon beside the editor, with the
/// property's description as its tooltip.
fn editor_row(ui: &Entity<DestinationUiState>, editor: &Editor, account: Option<Accounts>, config: &sharex_uploaders::UploadersConfig) -> Option<Row> {
    let label = format!("{}:", editor.label);
    let account_ctx = account.map(|a| (ui.clone(), a));
    let (get_path, set_path) = (path_of(&editor.path, account_ctx.clone()), path_of(&editor.path, account_ctx.clone()));
    let text_ui = ui.clone();
    let text = move |cx: &App| {
        get_path(cx)
            .map(|p| pages::get_text_from(&text_ui.read(cx).config_json(&AppState::get(cx).uploaders), &p))
            .unwrap_or_default()
    };
    let (get_path, kind) = (path_of(&editor.path, account_ctx), editor.member.kind);
    let row = match kind {
        Kind::Bool => {
            let (get, get_ui, set_ui) = (get_path.clone(), ui.clone(), ui.clone());
            Row::check(
                editor.label.clone(),
                move |cx| get(cx).is_some_and(|p| pages::get_bool_from(&get_ui.read(cx).config_json(&AppState::get(cx).uploaders), &p)),
                move |value, cx| {
                    if let Some(path) = set_path(cx) {
                        write(&set_ui, &path, Value::Bool(value), cx);
                    }
                },
            )
        }
        Kind::Text => {
            let set_ui = ui.clone();
            let row = Row::text(label, text, move |value, cx| {
                if let Some(path) = set_path(cx) {
                    write(&set_ui, &path, Value::String(value), cx);
                }
            });
            if pages::is_secret(editor.member) { row.password() } else { row }
        }
        Kind::Int { min, max } => number_row(ui, label, min as f64, max as f64, kind, get_path, set_path),
        Kind::Float => number_row(ui, label, -1_000_000_000.0, 1_000_000_000.0, kind, get_path, set_path),
        Kind::Choice(choices) => {
            let (get, get_ui, set_ui) = (get_path.clone(), ui.clone(), ui.clone());
            Row::combo(
                label,
                choices.labels().into_iter().map(SharedString::from).collect(),
                move |cx| {
                    let value = get(cx)
                        .map(|p| pages::get_from(&get_ui.read(cx).config_json(&AppState::get(cx).uploaders), &p))
                        .unwrap_or(Value::Null);
                    // A shared folder from before `RemoteProtocol` was kept uploads over http.
                    choices.index_of(value.as_str().unwrap_or("http"))
                },
                move |index, cx| {
                    if let (Some(path), Some((value, _))) = (set_path(cx), choices.values.get(index)) {
                        write(&set_ui, &path, Value::String((*value).into()), cx);
                    }
                },
            )
        }
        Kind::Selection(list) => {
            let (get, get_ui, set_ui) = (get_path.clone(), ui.clone(), ui.clone());
            Row::combo(
                label,
                list.titles(config).into_iter().map(SharedString::from).collect(),
                move |cx| {
                    let cfg = &AppState::get(cx).uploaders;
                    get(cx).and_then(|p| pages::selected_index_from(&get_ui.read(cx).config_json(cfg), list.len(cfg), &p)).unwrap_or(0)
                },
                move |index, cx| {
                    if let Some(path) = set_path(cx) {
                        write(&set_ui, &path, Value::from(index), cx);
                    }
                },
            )
        }
        Kind::Object(_) | Kind::List(_) | Kind::UserInfo | Kind::Hidden => return None,
    };
    Some(match editor.member.description {
        Some(description) => row.tooltip(description),
        None => row,
    })
}

fn number_row(
    ui: &Entity<DestinationUiState>,
    label: String,
    min: f64,
    max: f64,
    kind: Kind,
    get_path: impl Fn(&App) -> Option<Vec<Step>> + 'static,
    set_path: impl Fn(&App) -> Option<Vec<Step>> + 'static,
) -> Row {
    let (get_ui, set_ui) = (ui.clone(), ui.clone());
    Row::number(
        label,
        min,
        max,
        move |cx| {
            get_path(cx)
                .map(|p| pages::get_number_from(&get_ui.read(cx).config_json(&AppState::get(cx).uploaders), &p))
                .unwrap_or(0.0)
        },
        move |value, cx| {
            let Some(path) = set_path(cx) else { return };
            if let Err(e) = pages::set_number(&mut AppState::get_mut(cx).uploaders, kind, &path, value) {
                log::warn!("destination settings: {e}");
            } else {
                set_ui.read(cx).invalidate_config();
            }
        },
    )
}

/// The list of accounts (`ListBox.settings-list`, 150 to 230 high).
fn account_list(ui: &Entity<DestinationUiState>, accounts: Accounts, title: String) -> Row {
    let ui = ui.clone();
    Row::Custom(Rc::new(move |window, cx| {
        let id = accounts.property();
        let scroll = sharex_ui::focus::keyed_scroll(id, window, cx);
        let focus = sharex_ui::focus::list_focus(id, window, cx);
        let ring = sharex_ui::focus::keyboard_focused(&focus, window, cx);
        let titles = accounts.titles(&AppState::get(cx).uploaders);
        let selected = ui.read(cx).selected(accounts, titles.len());
        let p = Theme::get(cx).palette.clone();
        let hover = hsla(p.control_background_hover);
        let list_focused = focus.is_focused(window);

        let pick = {
            let ui = ui.clone();
            Rc::new(move |index: usize, cx: &mut App| {
                ui.update(cx, |ui, cx| {
                    ui.select(accounts, Some(index));
                    cx.notify();
                });
                cx.refresh_windows();
            })
        };
        let key_pick = {
            let pick = pick.clone();
            let scroll = scroll.clone();
            move |index: usize, _: &mut gpui::Window, cx: &mut App| {
                scroll.scroll_to_item(index);
                pick(index, cx);
            }
        };
        let list = sharex_ui::a11y::list_box(div().id(id), titles.len())
            .aria_label(SharedString::from(title.clone()))
            .min_h(px(150.0))
            .max_h(px(230.0))
            .overflow_y_scroll()
            .track_scroll(&scroll)
            .rounded(px(4.0))
            .border_1()
            .border_color(hsla(p.border))
            .bg(hsla(p.background_main))
            .flex()
            .flex_col();
        let mut list = sharex_ui::focus::list_keys(list, &focus, titles.len(), selected, sharex_ui::focus::ListKind::Vertical, key_pick);
        for (index, title) in titles.into_iter().enumerate() {
            let is_selected = selected == Some(index);
            let a11y = sharex_ui::a11y::OptionA11y::new(title.clone(), index, is_selected, is_selected && list_focused);
            let pick = pick.clone();
            let item = a11y
                .apply(div().id((id, index)))
                .relative()
                .flex_none()
                // Fluent's `ListBoxItem` padding, 12,9,12,12.
                .px(px(12.0))
                .pt(px(9.0))
                .pb(px(12.0))
                // The item's default `TextBlock`: ShareX's SemiBold in `Text.Secondary`, `Accent.Foreground` when selected.
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(hsla(if is_selected { p.accent_foreground } else { p.text_secondary }))
                .when(is_selected, |d| d.bg(sharex_ui::accent_gradient(&p)))
                .when(!is_selected, |d| d.hover(move |s| s.bg(hover)))
                .child(SharedString::from(title))
                .when(is_selected && ring, |d| d.child(sharex_ui::combo::focus_ring(&p)));
            list = list.child(sharex_ui::focus::select_on_press(sharex_ui::focus::list_item(item), &focus, index, selected, move |_, cx| pick(index, cx)));
        }
        list.vertical_scroll_bar_inside_border(&scroll, 1.0, cx).into_any_element()
    }))
}

/// Add, Duplicate and Remove under an account list.
fn account_buttons(ui: &Entity<DestinationUiState>, list: Accounts) -> Row {
    let (add, duplicate, remove) = (ui.clone(), ui.clone(), ui.clone());
    Row::buttons(vec![
        (
            tr(s::DestinationSettings_Add).into(),
            Rc::new(move |_: &mut gpui::Window, cx: &mut App| {
                list.add(&mut AppState::get_mut(cx).uploaders);
                let last = list.len(&AppState::get(cx).uploaders).checked_sub(1);
                add.update(cx, |ui, _| {
                    ui.invalidate_config();
                    ui.select(list, last);
                });
                cx.refresh_windows();
            }),
        ),
        (
            tr(s::DestinationSettings_Duplicate).into(),
            Rc::new(move |_: &mut gpui::Window, cx: &mut App| {
                let len = list.len(&AppState::get(cx).uploaders);
                let Some(selected) = duplicate.read(cx).selected(list, len) else { return };
                list.duplicate(&mut AppState::get_mut(cx).uploaders, selected);
                duplicate.update(cx, |ui, _| {
                    ui.invalidate_config();
                    ui.select(list, Some(len));
                });
                cx.refresh_windows();
            }),
        ),
        (
            tr(s::DestinationSettings_Remove).into(),
            Rc::new(move |_: &mut gpui::Window, cx: &mut App| {
                let len = list.len(&AppState::get(cx).uploaders);
                let Some(selected) = remove.read(cx).selected(list, len) else { return };
                list.remove(&mut AppState::get_mut(cx).uploaders, selected);
                // C# leaves nothing selected after a removal.
                remove.update(cx, |ui, _| {
                    ui.invalidate_config();
                    ui.select(list, None);
                });
                cx.refresh_windows();
            }),
        ),
    ])
}

/// The FTP account's "URL preview:" line (`FTPAccount.PreviewHttpPath`).
fn ftp_preview(ui: &Entity<DestinationUiState>) -> Row {
    let ui = ui.clone();
    Row::labeled(format!("{}:", crate::destination_form::format_label("URLPreview")), move |_, cx| {
        let config = &AppState::get(cx).uploaders;
        let text = ui
            .read(cx)
            .selected(Accounts::Ftp, config.ftp_account_list.len())
            .and_then(|i| config.ftp_account_list.get(i))
            .and_then(|a| a.uri_path("example.png", None).ok())
            .unwrap_or_default();
        let p = Theme::get(cx).palette.clone();
        div().flex_1().min_w_0().my(px(6.0)).text_size(px(12.0)).text_color(hsla(p.text_secondary)).child(SharedString::from(text)).into_any_element()
    })
}

/// A gap of `gap` between two rows of a card whose rows are `spacing` apart.
fn gap_row(gap: f32, spacing: f32) -> Row {
    Row::Custom(Rc::new(move |_, _| div().h(px(0.0)).mt(px(gap - 2.0 * spacing)).into_any_element()))
}

/// The card of an account list (`BuildListEditor`): the list, its buttons and the selected account's rows. The list, the
/// buttons and the rows are 6 apart (`StackPanel Spacing = 6`), the rows 4 (`details`, `Spacing = 4`).
fn account_card(ui: &Entity<DestinationUiState>, title: String, list: Accounts, config: &sharex_uploaders::UploadersConfig, selected: Option<usize>) -> Card {
    const SPACING: f32 = 4.0;
    // The details panel is there, empty, when nothing is selected: the card still ends 6 below the buttons.
    let after_buttons = if selected.is_some() { 6.0 } else { 6.0 + SPACING };
    let mut rows = vec![account_list(ui, list, title.clone()), gap_row(6.0, SPACING), account_buttons(ui, list), gap_row(after_buttons, SPACING)];
    if let Some(selected) = selected {
        for editor in pages::account_editors(list, selected) {
            rows.extend(editor_row(ui, &editor, Some(list), config));
            if list == Accounts::Ftp && editor.member.name == pages::PREVIEW_AFTER {
                rows.push(ftp_preview(ui));
            }
        }
    }
    // The titles are searched too.
    Card::new(title, rows).search_terms(list.titles(config).into_iter().map(SharedString::from).collect()).spacing(SPACING)
}

/// The cards of page `def`: the account card, then the cards of its settings.
fn page_cards(def: &pages::PageDef, ui: &Entity<DestinationUiState>, cx: &App) -> Vec<Card> {
    let config = &AppState::get(cx).uploaders;
    let mut cards: Vec<Card> = accounts::card(def.id, ui, config).into_iter().collect();
    for section in pages::sections(def) {
        cards.push(match section {
            Section::List { title, accounts } => {
                let selected = ui.read(cx).selected(accounts, accounts.len(config));
                account_card(ui, title, accounts, config, selected)
            }
            Section::Card { title, editors } => Card::new(title, editors.iter().filter_map(|e| editor_row(ui, e, None, config)).collect()),
        });
    }
    if cards.is_empty() {
        cards.push(Card::new(tr(s::DestinationSettings_Settings), vec![Row::hint(tr(s::DestinationSettings_No_additional_configuration_required))]));
    }
    cards.into_iter().map(|c| c.label_width(LABEL_WIDTH)).collect()
}

/// The window's pages: each group, then its uploaders under it.
pub(crate) fn settings_pages(ui: &Entity<DestinationUiState>, cx: &App) -> Vec<Page> {
    // Drop any previous frame's snapshot so external changes (Settings import/reset, EmailLastTo) never stay stale,
    // while all row getters within this render frame share one serialized `Rc<Value>`.
    ui.read(cx).invalidate_config();
    let mut all = Vec::new();
    for category in pages::CATEGORIES {
        all.push(Page { id: category.id, level: 0, icon: category.icon, title: tr(category.title).into(), cards: Vec::new() });
        for def in category.pages {
            all.push(Page { id: def.id, level: 1, icon: category.icon, title: def.title.text().into(), cards: page_cards(def, ui, cx) });
        }
    }
    all
}

/// Selecting a group shows its first uploader (`DestinationSettingsViewModel.SelectedNavigationItem`).
fn first_page_of(id: &'static str) -> &'static str {
    pages::CATEGORIES.iter().find(|c| c.id == id).and_then(|c| c.pages.first()).map_or(id, |p| p.id)
}

#[derive(Default)]
struct OpenWindow(Option<WindowHandle<SettingsView>>);
impl Global for OpenWindow {}

/// Closing saves the uploader settings (`TaskHelpers.OpenUploadersConfigWindow`'s closed callback).
fn closing(ui: &Entity<DestinationUiState>, cx: &mut App) -> bool {
    ui.update(cx, |ui, _| ui.close());
    AppState::get_mut(cx).save_uploaders();
    cx.default_global::<OpenWindow>().0 = None;
    crate::main_window::refresh(cx);
    cx.refresh_windows();
    true
}

/// Opens the Destination settings window, or activates it if it is open.
pub fn open(cx: &mut App) {
    cx.default_global::<OpenWindow>();
    if let Some(handle) = cx.global::<OpenWindow>().0
        && handle.update(cx, |_, window, _| window.activate_window()).is_ok()
    {
        return;
    }
    let bounds = gpui::Bounds::centered(None, gpui::size(px(1100.0), px(760.0)), cx);
    let title = SharedString::from(tr(s::DestinationSettingsWindow_ShareX_Destination_settings));
    let options = gpui::WindowOptions {
        window_bounds: Some(gpui::WindowBounds::Windowed(bounds)),
        titlebar: Some(gpui::TitlebarOptions { title: Some(title.clone()), appears_transparent: false, traffic_light_position: None }),
        window_min_size: Some(gpui::size(px(880.0), px(620.0))),
        app_id: Some("ShareX".into()),
        ..Default::default()
    };
    pages::clamp_selections(&mut AppState::get_mut(cx).uploaders);
    let ui = cx.new(|_| DestinationUiState::default());
    let result = cx.open_window(options, move |window, cx| {
        window.set_window_title(&title);
        cx.new(|cx| {
            let (for_pages, for_select) = (ui.clone(), ui.clone());
            let mut view = SettingsView::new(move |cx| settings_pages(&for_pages, cx), crate::main_window::refresh, window, cx);
            view.section_title_top = 1.0;
            view.button_spacing = 6.0;
            view.density = Some(sharex_theme::Density::default());
            view.max_page_width = Some(PAGE_MAX_WIDTH);
            view.nav_icons = false;
            view.redirect = Some(Rc::new(first_page_of));
            view.on_select = Some(Rc::new(move |id, cx| {
                if pages::clamp_page_selections(id, &mut AppState::get_mut(cx).uploaders) {
                    for_select.update(cx, |ui, _| ui.invalidate_config());
                }
            }));
            view.on_close(window, cx, move |_, cx| closing(&ui, cx));
            view
        })
    });
    match result {
        Ok(handle) => cx.global_mut::<OpenWindow>().0 = Some(handle),
        Err(e) => log::error!("opening destination settings window failed: {e:#}"),
    }
}

#[cfg(test)]
#[path = "destination_settings_tests.rs"]
mod tests;
