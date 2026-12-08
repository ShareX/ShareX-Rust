//! The update check (AS-11, #37): `GitHubUpdateChecker` and `UpdateMessageWindow` of the C# app, for the Rust app.
//!
//! The Rust app is a different program from the C# releases, so it checks the releases of `ShareX/ShareX-Rust`
//! (pre-releases too when the update channel is Pre-release) for a version newer than this build's and offers the
//! release page. It never downloads or installs anything (DIFFERENCES.md D024). "Install dev build" is not built.
//!
//! The version comparison, the release parsing and the choice of the newest release are pure and tested. The request
//! goes through the shared http layer of `sharex-uploaders` (so the proxy settings apply) on a background thread with
//! a timeout; the startup check is silent unless a newer version exists.

use sharex_ui::border::ScaledBorder;
use sharex_ui::fonts::TextFont as _;
use gpui::{
    div, prelude::FluentBuilder, px, size, App, AppContext, Context, FocusHandle, FontWeight, InteractiveElement, IntoElement,
    KeyDownEvent, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Window,
};
use sharex_core::UpdateChannel;
use sharex_icons::app as i;
use sharex_l10n::{helpers as h, main as m, tr};
use sharex_ui::scroll_bar::ScrollBarExt;
use sharex_ui::{content_text, hsla, icon, Theme};
use sharex_uploaders::http::{self, Body, Job, Method};
use std::cmp::Ordering;
use std::time::Duration;

use crate::migration_report::{close, dialog_button};
use crate::state::AppState;
use sharex_ui::size_to_content::{fit_window, measure, text_block, Fit, Placement};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// The version of this build.
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
/// The GitHub API the releases come from.
pub const API_URL: &str = "https://api.github.com";
const REPOSITORY: &str = "ShareX/ShareX-Rust";
/// How long a request of the check may take before it counts as failed.
const TIMEOUT: Duration = Duration::from_secs(15);

/// A version number: `18.0.1`, `v1.2`, `0.2.0-rc.1`. Build metadata (`+...`) is ignored.
#[derive(Clone, Debug)]
pub struct Version {
    numbers: Vec<u64>,
    pre: Option<String>,
}

impl Version {
    /// Parses a tag or version; `None` when it is not up to four dot separated numbers with an optional
    /// `-pre-release` tag.
    pub fn parse(text: &str) -> Option<Version> {
        let text = text.trim();
        let text = text.strip_prefix('v').or_else(|| text.strip_prefix('V')).unwrap_or(text);
        let text = text.split('+').next()?;
        let (core, pre) = match text.split_once('-') {
            Some((core, pre)) if !pre.is_empty() && pre.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-') => (core, Some(pre.to_string())),
            Some(_) => return None,
            None => (text, None),
        };
        let numbers: Vec<u64> = core.split('.').map(|p| if p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()) { None } else { p.parse().ok() }).collect::<Option<_>>()?;
        if numbers.is_empty() || numbers.len() > 4 {
            return None;
        }
        Some(Version { numbers, pre })
    }

    pub fn is_pre_release(&self) -> bool {
        self.pre.is_some()
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let numbers: Vec<String> = self.numbers.iter().map(u64::to_string).collect();
        write!(f, "{}", numbers.join("."))?;
        if let Some(pre) = &self.pre {
            write!(f, "-{pre}")?;
        }
        Ok(())
    }
}

impl PartialEq for Version {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Version {}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        let len = self.numbers.len().max(other.numbers.len());
        for index in 0..len {
            let a = self.numbers.get(index).copied().unwrap_or(0);
            let b = other.numbers.get(index).copied().unwrap_or(0);
            match a.cmp(&b) {
                Ordering::Equal => {}
                other => return other,
            }
        }
        match (&self.pre, &other.pre) {
            (None, None) => Ordering::Equal,
            // A release is newer than its own pre-releases.
            (None, Some(_)) => Ordering::Greater,
            (Some(_), None) => Ordering::Less,
            (Some(a), Some(b)) => compare_pre(a, b),
        }
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Compares two pre-release tags identifier by identifier: numbers numerically and below text, text by letters, a
/// shorter tag below a longer one that starts the same.
fn compare_pre(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a.split('.'), b.split('.'));
    loop {
        match (a.next(), b.next()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) => {
                let ordering = match (x.parse::<u64>(), y.parse::<u64>()) {
                    (Ok(x), Ok(y)) => x.cmp(&y),
                    (Ok(_), Err(_)) => Ordering::Less,
                    (Err(_), Ok(_)) => Ordering::Greater,
                    (Err(_), Err(_)) => x.cmp(y),
                };
                if ordering != Ordering::Equal {
                    return ordering;
                }
            }
        }
    }
}

/// Which tags are Rust app releases. The Rust app is on the 0.x line (and will stay below the C# app's 8.x and later
/// tags), so only versions with a major number up to this are ever offered: a C# tag such as `v22.4.0` can never be
/// taken for an update. Documented in DIFFERENCES.md D024.
pub const MAX_RUST_MAJOR: u64 = 7;

/// The page of a release, built here from the tag and never taken from the response (`html_url` is not trusted).
pub fn release_page_url(tag: &str) -> String {
    let mut encoded = String::new();
    for b in tag.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            encoded.push(b as char);
        } else {
            encoded.push_str(&format!("%{b:02X}"));
        }
    }
    format!("https://github.com/{REPOSITORY}/releases/tag/{encoded}")
}

/// Drops control characters (other than newline and tab) and the invisible bidirectional and zero-width characters
/// that could make text read differently from what it is.
pub fn sanitize(text: &str) -> String {
    text.chars()
        .filter(|c| match c {
            '\n' | '\t' => true,
            '\r' => false,
            c if c.is_control() => false,
            '\u{061C}' | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2064}' | '\u{2066}'..='\u{206F}' | '\u{FEFF}' => false,
            _ => true,
        })
        .collect()
}

/// The most release notes characters the window shows.
pub const MAX_NOTES_CHARS: usize = 20_000;

/// The release notes as the window shows them: sanitized and cut at [`MAX_NOTES_CHARS`]. The second value is whether
/// they were cut.
pub fn display_notes(body: &str) -> (String, bool) {
    let clean = sanitize(body);
    let clean = clean.trim();
    match clean.char_indices().nth(MAX_NOTES_CHARS) {
        Some((end, _)) => (clean[..end].trim_end().to_string(), true),
        None => (clean.to_string(), false),
    }
}

/// One release of the GitHub API (`GitHubRelease`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub tag_name: String,
    pub html_url: String,
    pub body: String,
    pub prerelease: bool,
    pub draft: bool,
    pub published_at: String,
}

impl Release {
    pub fn version(&self) -> Option<Version> {
        Version::parse(&self.tag_name)
    }

    /// Where the Open release page button goes.
    pub fn page_url(&self) -> String {
        release_page_url(&self.tag_name)
    }
}

/// Parses the releases list of the GitHub API. Entries without a tag are dropped; `None` when the text is not a JSON
/// array.
pub fn parse_releases(json: &str) -> Option<Vec<Release>> {
    let value: serde_json::Value = serde_json::from_str(json).ok()?;
    let text = |item: &serde_json::Value, key: &str| item.get(key).and_then(|v| v.as_str()).unwrap_or("").to_string();
    let flag = |item: &serde_json::Value, key: &str| item.get(key).and_then(|v| v.as_bool()).unwrap_or(false);
    let releases = value
        .as_array()?
        .iter()
        .map(|item| Release {
            tag_name: text(item, "tag_name"),
            html_url: text(item, "html_url"),
            body: text(item, "body"),
            prerelease: flag(item, "prerelease"),
            draft: flag(item, "draft"),
            published_at: text(item, "published_at"),
        })
        .filter(|r| !r.tag_name.is_empty())
        .collect();
    Some(releases)
}

/// The newest release that is newer than `current`: drafts and tags that are not versions are skipped, and so are
/// pre-releases unless `include_pre_release`.
pub fn newest_update(releases: &[Release], current: &Version, include_pre_release: bool) -> Option<Release> {
    releases
        .iter()
        .filter(|r| !r.draft)
        .filter_map(|r| r.version().map(|v| (v, r)))
        .filter(|(v, _)| v.numbers[0] <= MAX_RUST_MAJOR)
        .filter(|(v, r)| include_pre_release || !(r.prerelease || v.is_pre_release()))
        .filter(|(v, _)| v > current)
        .max_by(|a, b| a.0.cmp(&b.0))
        .map(|(_, r)| r.clone())
}

/// The outcome of a check (`UpdateStatus`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateStatus {
    Checking,
    UpToDate,
    Failed,
    Available(Release),
}

/// Asks `base_url` (the GitHub API) for the releases and picks the update. Blocking, for at most about `timeout`: the
/// request carries its own deadline, so a server that never answers ends the call with `Failed` and the thread is free.
pub fn check(base_url: &str, job: &Job, current: &str, include_pre_release: bool, timeout: Duration) -> UpdateStatus {
    let Some(current) = Version::parse(current) else {
        log::warn!("update check: this build's version {current:?} is not a version");
        return UpdateStatus::Failed;
    };
    let url = format!("{}/repos/{REPOSITORY}/releases?per_page=30", base_url.trim_end_matches('/'));
    let headers = [("Accept".to_string(), "application/vnd.github+json".to_string())];
    let response = match http::send_with_timeout(job, Method::Get, &url, &headers, Body::None, Some(timeout)) {
        Ok(response) => response,
        Err(e) => {
            log::info!("update check failed: {e:#}");
            return UpdateStatus::Failed;
        }
    };
    if !response.is_success() {
        log::info!("update check failed: HTTP {}", response.status);
        return UpdateStatus::Failed;
    }
    match parse_releases(&response.text) {
        Some(releases) => match newest_update(&releases, &current, include_pre_release) {
            Some(release) => UpdateStatus::Available(release),
            None => UpdateStatus::UpToDate,
        },
        None => {
            log::info!("update check failed: the releases are not JSON");
            UpdateStatus::Failed
        }
    }
}

/// [`check`] on its own thread, awaitable: the caller waits on a channel, so no pool thread is blocked.
pub async fn check_on_thread(base_url: String, job: Job, current: String, include_pre_release: bool, timeout: Duration) -> UpdateStatus {
    let (sender, receiver) = async_channel::bounded(1);
    let spawned = std::thread::Builder::new().name("update-check".into()).spawn(move || {
        let _ = sender.send_blocking(check(&base_url, &job, &current, include_pre_release, timeout));
    });
    if spawned.is_err() {
        return UpdateStatus::Failed;
    }
    receiver.recv().await.unwrap_or(UpdateStatus::Failed)
}

fn include_pre_release(channel: UpdateChannel) -> bool {
    channel == UpdateChannel::PreRelease
}

/// Builds the proxy job and pre-release flag for an update check, or `None` when `SystemOptions.DisableUpdateCheck` is set.
fn check_request(config: &sharex_core::settings::ApplicationConfig) -> Option<(Job, bool)> {
    if config.disable_update_check() {
        return None;
    }
    Some((Job { proxy: crate::upload::job_proxy(config), ..Default::default() }, include_pre_release(config.update_channel)))
}

/// Runs a check with the app's proxy and update channel off the UI thread and hands the status to `done` on it.
pub fn check_in_background(cx: &mut App, done: impl FnOnce(UpdateStatus, &mut App) + 'static) {
    // `SystemOptions.DisableUpdateCheck`, read before every request: nothing is sent and `done` never runs.
    let Some((job, pre)) = check_request(&AppState::get(cx).config) else {
        return;
    };
    cx.spawn(async move |cx| {
        let status = check_on_thread(API_URL.to_string(), job, CURRENT_VERSION.to_string(), pre, TIMEOUT).await;
        cx.update(|cx| done(status, cx));
    })
    .detach();
}

/// `GitHubUpdateManager.UpdateCheckInterval`.
const AUTO_CHECK_INTERVAL: Duration = Duration::from_secs(60 * 60);

/// `AllowAutoUpdate = !SystemOptions.DisableUpdateCheck && AutoCheckUpdate`.
fn should_auto_check(config: &sharex_core::settings::ApplicationConfig) -> bool {
    !config.disable_update_check() && config.auto_check_update
}

/// `GitHubUpdateManager`'s timer and state for this run.
#[derive(Default)]
struct AutoUpdate {
    /// Which timer runs; a timer whose number is no longer this one stops at its next tick (`Dispose`).
    timer: u64,
    running: bool,
    /// `AutoUpdateEnabled = false`: an update window the timer opened was closed without opening the release page,
    /// so the timer opens no other one this run.
    declined: bool,
    /// `firstUpdateCheck` is over: later update windows open without taking the focus (`ShowActivated`).
    checked_once: bool,
}
impl gpui::Global for AutoUpdate {}

/// `ConfigureAutoUpdate` at startup, and again whenever the settings change (`ApplicationSettingsRuntime.Apply`):
/// with `AutoCheckUpdate` on, a check now and then every hour, in the background. Silent when up to date or offline;
/// a newer version opens the update window.
pub fn auto_check(cx: &mut App) {
    configure_auto_check(cx);
    let mut allowed = should_auto_check(&AppState::get(cx).config);
    cx.observe_global::<AppState>(move |cx| {
        let now = should_auto_check(&AppState::get(cx).config);
        if now != allowed {
            allowed = now;
            configure_auto_check(cx);
        }
    })
    .detach();
}

fn configure_auto_check(cx: &mut App) {
    let allowed = should_auto_check(&AppState::get(cx).config);
    let state = cx.default_global::<AutoUpdate>();
    if !allowed {
        state.running = false;
        state.timer += 1;
        return;
    }
    if state.running {
        return;
    }
    state.running = true;
    state.timer += 1;
    let timer = state.timer;
    cx.spawn(async move |cx| {
        loop {
            let current = cx.update(|cx| cx.try_global::<AutoUpdate>().is_some_and(|s| s.timer == timer));
            if !current {
                break;
            }
            cx.update(timer_tick);
            cx.background_executor().timer(AUTO_CHECK_INTERVAL).await;
        }
    })
    .detach();
}

/// `TimerCallback`: a check, unless the person declined an update this run or the update window is open.
fn timer_tick(cx: &mut App) {
    if cx.global::<AutoUpdate>().declined || update_window_open(cx) {
        return;
    }
    check_in_background(cx, |status, cx| {
        let activate = !cx.global::<AutoUpdate>().checked_once;
        cx.global_mut::<AutoUpdate>().checked_once = true;
        if let UpdateStatus::Available(release) = status
            && !cx.global::<AutoUpdate>().declined
        {
            open_window(release, Opener::Timer { activate }, cx);
        }
    });
}

/// Whether the update window is open (`UpdateMessageWindow.IsOpen`). A handle to a closed window fails to update.
fn update_window_open(cx: &mut App) -> bool {
    match cx.try_global::<OpenUpdateWindow>().and_then(|w| w.0) {
        Some(handle) => handle.update(cx, |_, _, _| ()).is_ok(),
        None => false,
    }
}

/// Who opens the update window.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Opener {
    /// The About window's link: activated, and closing it changes nothing.
    Person,
    /// The hourly check (`StartAsync(updateChecker, firstUpdateCheck)`): only the first one takes the focus, and closing
    /// it without opening the release page stops the checks for this run.
    Timer { activate: bool },
}

impl Opener {
    /// Whether the window takes the focus (`ShowActivated`).
    fn takes_focus(self) -> bool {
        self != Opener::Timer { activate: false }
    }
}

/// The text of the Current/Latest version lines (`UpdateMessageWindow.BuildMessage`).
pub fn version_lines(current: &str, release: &Release) -> (String, String) {
    let latest = release.version().map(|v| v.to_string()).unwrap_or_else(|| sanitize(&release.tag_name));
    let mut latest_line = format!("{}: {latest}", tr(h::UpdateMessageBox_UpdateMessageBox_LatestVersion));
    if release.prerelease || release.version().is_some_and(|v| v.is_pre_release()) {
        latest_line.push_str(&format!(" ({})", tr(h::UpdateChannel_PreRelease)));
    }
    (format!("{}: {}", tr(h::UpdateMessageBox_UpdateMessageBox_CurrentVersion), sanitize(current)), latest_line)
}

/// Opens the update window for `release`: the versions, the release notes and a button that opens the release page
/// in the browser.
pub fn show(release: Release, cx: &mut App) {
    open_window(release, Opener::Person, cx);
}

fn open_window(release: Release, opener: Opener, cx: &mut App) {
    let activate = opener.takes_focus();
    // One update window at a time (`UpdateMessageWindow.IsOpen`): the startup check and the About link share it. A
    // handle to a closed window fails to update, which counts as closed.
    cx.default_global::<OpenUpdateWindow>();
    if let Some(handle) = cx.global::<OpenUpdateWindow>().0
        && handle.update(cx, |_, window, _| if activate { window.activate_window() }).is_ok()
    {
        return;
    }
    cx.global_mut::<OpenUpdateWindow>().0 = None;
    let Some(opening) = sharex_ui::single_window::begin_with("update window", cx, move |window: &gpui::WindowHandle<UpdateWindow>, cx| {
        if activate {
            sharex_ui::single_window::OpenedWindow::activate(window, cx);
        }
    }) else {
        return;
    };
    // `Width="400"`, `SizeToContent="Height"`, `CanResize="False"`, `CenterScreen`: it opens at a guess and fits
    // its height to the content on the first frame.
    let bounds = sharex_ui::window_place::centered(None, size(px(WIDTH), px(300.0)), cx);
    let title = SharedString::from(tr(h::UpdateMessageBox_UpdateMessageBox_update_is_available));
    let options = gpui::WindowOptions {
        window_bounds: Some(gpui::WindowBounds::Windowed(bounds)),
        titlebar: Some(gpui::TitlebarOptions { title: Some(title.clone()), appears_transparent: false, traffic_light_position: None }),
        is_resizable: false,
        app_id: Some("ShareX".into()),
        focus: activate,
        ..Default::default()
    };
    let opened = cx.open_window(options, move |window, cx| {
        window.set_window_title(&title);
        if activate {
            window.activate_window();
        }
        // Kept as the window opens, so that a second request finds it.
        cx.global_mut::<OpenUpdateWindow>().0 = window.window_handle().downcast::<UpdateWindow>();
        cx.new(|cx| {
            if matches!(opener, Opener::Timer { .. }) {
                // `if (StartAsync(...) == DialogResult.No) AutoUpdateEnabled = false`: closed any way but Open release page.
                cx.on_release(|this: &mut UpdateWindow, cx| {
                    if !this.opened_release_page {
                        cx.default_global::<AutoUpdate>().declined = true;
                    }
                })
                .detach();
            }
            UpdateWindow {
                opened_release_page: false,
                release,
                focus: sharex_ui::focus::initial_focus(window, cx),
                height: Rc::new(Cell::new(0.0)),
                fit: Rc::new(RefCell::new(Fit::default())),
            }
        })
    });
    opening.detached(opened, "update window", cx);
}

/// The open update window.
#[derive(Default)]
struct OpenUpdateWindow(Option<gpui::WindowHandle<UpdateWindow>>);
impl gpui::Global for OpenUpdateWindow {}

/// `UpdateMessageWindow`'s `Width`.
const WIDTH: f32 = 400.0;
/// The release notes (this app's own addition, D024) scroll past this height, so a long changelog doesn't make the
/// window as tall as the screen.
const NOTES_MAX_HEIGHT: f32 = 240.0;

struct UpdateWindow {
    /// Open release page was clicked (`DialogResult.Yes`).
    opened_release_page: bool,
    release: Release,
    focus: FocusHandle,
    /// The content's natural height, measured each frame, and the window fitted to it.
    height: Rc<Cell<f32>>,
    fit: Rc<RefCell<Fit>>,
}

impl Render for UpdateWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        sharex_ui::border::set_scale(window);
        let notes_scroll = sharex_ui::focus::keyed_scroll("update-notes", window, cx);
        let theme = Theme::get(cx);
        let (p, font_family, lh) = (theme.palette.clone(), theme.font_family, theme.line_height);
        let (current, latest) = version_lines(CURRENT_VERSION, &self.release);
        let url = self.release.page_url();
        let (notes, cut) = display_notes(&self.release.body);
        // The heading row (`Grid ColumnDefinitions="Auto,*" ColumnSpacing="10"`): the download icon (21) in a 42x42
        // `Background.Panel` box with radius 6, and `HeaderText` at 20, SemiBold, in `Accent.Text`, wrapping.
        let header = div()
            .flex()
            .items_center()
            .gap(px(10.0))
            .child(
                div()
                    .size(px(42.0))
                    .flex_none()
                    .rounded(px(6.0))
                    .bg(hsla(p.background_panel))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icon(i::DOWNLOAD, 21.0, p.accent_icon)),
            )
            .child(text_block(20.0, lh).flex_1().min_w_0().text_color(hsla(p.accent_text)).child(sharex_ui::line_text::wrapping(tr(h::UpdateMessageWindow_Header))));
        // `Border.message-card` (`Background.Panel`, 1px border, radius 6, padding 14) with a `StackPanel Spacing="18"`:
        // the versions as the message (15, Normal), then this app's release notes, which scroll when long.
        let notes_part = (!notes.is_empty() || cut).then(|| {
            div()
                .id("update-notes")
                .max_h(px(NOTES_MAX_HEIGHT))
                .overflow_y_scroll()
                .track_scroll(&notes_scroll)
                .flex()
                .flex_col()
                .gap(px(6.0))
                .when(!notes.is_empty(), |d| {
                    d.child(content_text(div()).font_weight(FontWeight::NORMAL).text_color(hsla(p.text_secondary)).whitespace_normal().child(notes.clone()))
                })
                .when(cut, |d| d.child(content_text(div()).font_weight(FontWeight::NORMAL).text_color(hsla(p.text_secondary)).child(tr(m::UpdateMessageWindow_NotesCut))))
                .vertical_scroll_bar(&notes_scroll, cx)
        });
        let body = div()
            .p(px(14.0))
            .bg(hsla(p.background_panel))
            .scaled_border(1.0)
            .border_color(hsla(p.border))
            .rounded(px(6.0))
            .flex()
            .flex_col()
            .gap(px(18.0))
            .child(text_block(15.0, lh).font_weight(FontWeight::NORMAL).child(format!("{current}\n{latest}")))
            .children(notes_part);
        // `StackPanel Orientation="Horizontal" Spacing="7" HorizontalAlignment="Right"`.
        let footer = div()
            .flex()
            .justify_end()
            .gap(px(7.0))
            .child(
                content_text(dialog_button("open-release", tr(m::UpdateMessageWindow_OpenReleasePage), 96.0, true, true, &p)).on_click(cx.listener(
                    move |this, _, window, cx| {
                        this.opened_release_page = true;
                        crate::menus::open_url(&url);
                        close(window, cx);
                    },
                )),
            )
            .child(content_text(dialog_button("close", tr(h::OutputBoxWindow_Close), 96.0, false, true, &p)).on_click(cx.listener(|_, _, window, cx| close(window, cx))));
        let height = self.height.clone();
        let fit = self.fit.clone();
        div()
            .id("update-dialog")
            .track_focus(&self.focus)
            .map(sharex_ui::focus::tab_navigation)
            .size_full()
            .text_font(font_family)
            .text_size(px(13.0))
            .line_height(gpui::relative(lh))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(hsla(p.text))
            .bg(hsla(p.background_main))
            .on_key_down(cx.listener(|_, e: &KeyDownEvent, window, cx| {
                if e.keystroke.key.as_str() == "escape" {
                    close(window, cx);
                }
            }))
            // `Grid RowDefinitions="Auto,Auto,Auto" RowSpacing="14" Margin="18"`.
            .child(
                div()
                    .relative()
                    .p(px(18.0))
                    .flex()
                    .flex_col()
                    .gap(px(14.0))
                    .child(measure(self.height.clone()))
                    .child(header)
                    .child(body)
                    .child(footer)
                    .child(
                        gpui::canvas(
                            move |_, window, _| {
                                let h = height.get();
                                let fit = fit.clone();
                                if h > 0.0 && fit.borrow().needs(h, window) {
                                    window.on_next_frame(move |window, cx| fit_window(&fit, h, Placement::CenterScreen, window, cx));
                                }
                            },
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .inset_0(),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    #[test]
    fn only_the_first_hourly_update_window_takes_the_focus() {
        assert!(Opener::Person.takes_focus());
        assert!(Opener::Timer { activate: true }.takes_focus());
        assert!(!Opener::Timer { activate: false }.takes_focus());
        assert_eq!(AUTO_CHECK_INTERVAL, Duration::from_secs(3600));
    }

    const T: Duration = Duration::from_secs(5);

    fn v(text: &str) -> Version {
        Version::parse(text).unwrap()
    }

    #[test]
    fn versions_compare_by_number() {
        assert!(v("18.0.1") < v("18.0.2"));
        assert!(v("18.0.10") > v("18.0.9"));
        assert!(v("1.2") == v("1.2.0"));
        assert!(v("2.0") > v("1.99.99"));
        assert!(v("0.1.0") < v("0.1.0.1"));
    }

    #[test]
    fn a_v_prefix_and_build_metadata_are_ignored() {
        assert_eq!(v("v1.2.3"), v("1.2.3"));
        assert_eq!(v("V1.2.3+abc"), v("1.2.3"));
        assert_eq!(v("v1.2.3").to_string(), "1.2.3");
    }

    #[test]
    fn pre_releases_sort_below_their_release() {
        assert!(v("1.0.0-rc.1") < v("1.0.0"));
        assert!(v("1.0.0-alpha") < v("1.0.0-beta"));
        assert!(v("1.0.0-rc.2") < v("1.0.0-rc.10"));
        assert!(v("1.0.0-rc") < v("1.0.0-rc.1"));
        assert!(v("1.0.0-rc.1") > v("0.9.9"));
        assert!(v("1.0.0-1") < v("1.0.0-alpha"));
        assert!(v("1.0.0-rc.1").is_pre_release());
        assert_eq!(v("1.0.0-rc.1").to_string(), "1.0.0-rc.1");
    }

    #[test]
    fn malformed_versions_are_refused() {
        for bad in ["", "v", "abc", "1..2", "1.2.x", "1.2.3.4.5", "-1", "1.0-", "nightly-2026", "1,2"] {
            assert_eq!(Version::parse(bad), None, "{bad:?}");
        }
    }

    const FIXTURE: &str = r#"[
        {"tag_name":"v0.3.0-rc.1","html_url":"https://github.com/ShareX/ShareX-Rust/releases/tag/v0.3.0-rc.1","body":"RC notes","prerelease":true,"draft":false,"published_at":"2026-12-03T10:00:00Z"},
        {"tag_name":"v0.9.0","html_url":"https://github.com/ShareX/ShareX-Rust/releases/tag/v0.9.0","body":"Draft","prerelease":false,"draft":true,"published_at":null},
        {"tag_name":"v0.2.0","html_url":"https://github.com/ShareX/ShareX-Rust/releases/tag/v0.2.0","body":"- Added things\n- Fixed things","prerelease":false,"draft":false,"published_at":"2026-12-01T10:00:00Z"},
        {"tag_name":"nightly","html_url":"https://github.com/ShareX/ShareX-Rust/releases/tag/nightly","body":null,"prerelease":false,"draft":false},
        {"tag_name":"v0.1.0","html_url":"https://github.com/ShareX/ShareX-Rust/releases/tag/v0.1.0","body":"","prerelease":false,"draft":false,"published_at":"2026-11-01T10:00:00Z"},
        {"html_url":"https://example.com/no-tag"}
    ]"#;

    #[test]
    fn releases_are_parsed_from_the_api() {
        let releases = parse_releases(FIXTURE).unwrap();
        assert_eq!(releases.len(), 5);
        assert_eq!(releases[0].tag_name, "v0.3.0-rc.1");
        assert!(releases[0].prerelease);
        assert!(releases[1].draft);
        assert_eq!(releases[1].published_at, "");
        assert_eq!(releases[2].body, "- Added things\n- Fixed things");
        assert_eq!(releases[3].body, "");
        assert_eq!(parse_releases("{}"), None);
        assert_eq!(parse_releases("not json"), None);
        assert_eq!(parse_releases("[]"), Some(vec![]));
    }

    #[test]
    fn the_release_page_is_built_from_the_tag_and_ignores_the_response() {
        assert_eq!(release_page_url("v0.2.0"), "https://github.com/ShareX/ShareX-Rust/releases/tag/v0.2.0");
        assert_eq!(release_page_url("v0.2.0-rc.1"), "https://github.com/ShareX/ShareX-Rust/releases/tag/v0.2.0-rc.1");
        assert_eq!(release_page_url("a/b?c#d@e"), "https://github.com/ShareX/ShareX-Rust/releases/tag/a%2Fb%3Fc%23d%40e");
        for html_url in [
            "https://github.com.evil.example/ShareX/ShareX-Rust/releases/tag/v0.2.0",
            "http://github.com/ShareX/ShareX-Rust/releases/tag/v0.2.0",
            "file:///etc/passwd",
            "https://user:pw@github.com/x",
            "https://github.com:444/x",
        ] {
            let json = format!(r#"[{{"tag_name":"v0.2.0","html_url":"{html_url}","body":"","prerelease":false,"draft":false}}]"#);
            let release = newest_update(&parse_releases(&json).unwrap(), &v("0.1.0"), false).unwrap();
            assert_eq!(release.page_url(), "https://github.com/ShareX/ShareX-Rust/releases/tag/v0.2.0");
        }
    }

    #[test]
    fn c_sharp_tags_are_never_offered() {
        let json = r#"[{"tag_name":"v22.4.0","html_url":"","prerelease":false,"draft":false},{"tag_name":"v8.0.0","html_url":"","prerelease":false,"draft":false},{"tag_name":"v0.2.0","html_url":"","prerelease":false,"draft":false}]"#;
        let releases = parse_releases(json).unwrap();
        assert_eq!(newest_update(&releases, &v("0.1.0"), true).unwrap().tag_name, "v0.2.0");
        assert_eq!(newest_update(&releases, &v("0.2.0"), true), None);
        assert_eq!(newest_update(&releases[..2], &v("0.1.0"), true), None);
    }

    #[test]
    fn control_and_bidi_characters_are_stripped() {
        assert_eq!(sanitize("a\u{202E}b\u{0007}c\r\nd\te\u{200B}f\u{2066}g\u{FEFF}"), "abc\nd\tefg");
        assert_eq!(Version::parse("1.0.0-rc\u{202E}1"), None);
        let release = Release { tag_name: "x\u{202E}y\u{0001}".into(), html_url: String::new(), body: String::new(), prerelease: false, draft: false, published_at: String::new() };
        assert_eq!(version_lines("0.1.0", &release).1, "Latest version: xy");
    }

    #[test]
    fn long_notes_are_cut() {
        let (notes, cut) = display_notes(" short \u{202E}notes ");
        assert_eq!((notes.as_str(), cut), ("short notes", false));
        let long = "é".repeat(MAX_NOTES_CHARS + 50);
        let (notes, cut) = display_notes(&long);
        assert!(cut);
        assert_eq!(notes.chars().count(), MAX_NOTES_CHARS);
        let exact = "x".repeat(MAX_NOTES_CHARS);
        assert!(!display_notes(&exact).1);
    }

    #[test]
    fn the_newest_release_wins_and_drafts_and_odd_tags_are_skipped() {
        let releases = parse_releases(FIXTURE).unwrap();
        let found = newest_update(&releases, &v("0.1.0"), false).unwrap();
        assert_eq!(found.tag_name, "v0.2.0");
        assert_eq!(newest_update(&releases, &v("0.2.0"), false), None);
        assert_eq!(newest_update(&releases, &v("0.2.0"), true).unwrap().tag_name, "v0.3.0-rc.1");
        assert_eq!(newest_update(&releases, &v("0.3.0"), true), None);
        assert_eq!(newest_update(&[], &v("0.1.0"), true), None);
    }

    /// Serves `responses` one per connection on a local port; the thread ends after the last.
    fn serve(responses: Vec<String>, delay: Duration) -> (String, std::thread::JoinHandle<Vec<String>>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let handle = std::thread::spawn(move || {
            let mut requests = Vec::new();
            for response in responses {
                let Ok((mut stream, _)) = listener.accept() else { break };
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                requests.push(String::from_utf8_lossy(&buf[..n]).into_owned());
                std::thread::sleep(delay);
                let _ = stream.write_all(response.as_bytes());
            }
            requests
        });
        (base, handle)
    }

    fn ok(body: &str) -> String {
        format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())
    }

    #[test]
    fn check_finds_an_update_on_a_fake_server() {
        let (base, server) = serve(vec![ok(FIXTURE)], Duration::ZERO);
        let status = check(&base, &Job::default(), "0.1.0", false, T);
        match status {
            UpdateStatus::Available(release) => assert_eq!(release.tag_name, "v0.2.0"),
            other => panic!("{other:?}"),
        }
        let requests = server.join().unwrap();
        assert!(requests[0].starts_with("GET /repos/ShareX/ShareX-Rust/releases"), "{}", requests[0]);
        assert!(requests[0].to_ascii_lowercase().contains("accept: application/vnd.github+json"));
    }

    #[test]
    fn disable_update_check_stops_the_startup_check() {
        let mut config = sharex_core::settings::ApplicationConfig::default();
        // A machine whose registry sets the `DisableUpdateCheck` policy never allows the check.
        if !sharex_core::sys::disable_update_check_policy() {
            assert!(should_auto_check(&config));
        }
        config.auto_check_update = false;
        assert!(!should_auto_check(&config));
        let disabled: sharex_core::settings::ApplicationConfig =
            serde_json::from_str(r#"{"AutoCheckUpdate":true,"DisableUpdateCheck":true}"#).unwrap();
        assert!(!should_auto_check(&disabled));
    }

    #[test]
    fn disable_update_check_stops_check_request() {
        let config = sharex_core::settings::ApplicationConfig::default();
        // A machine whose registry sets the `DisableUpdateCheck` policy never makes the request.
        if !sharex_core::sys::disable_update_check_policy() {
            assert!(check_request(&config).is_some());
        }
        let disabled: sharex_core::settings::ApplicationConfig =
            serde_json::from_str(r#"{"DisableUpdateCheck":true}"#).unwrap();
        assert!(check_request(&disabled).is_none());
    }

    #[test]
    fn check_reports_up_to_date_and_failures() {
        let (base, server) = serve(vec![ok(FIXTURE)], Duration::ZERO);
        assert_eq!(check(&base, &Job::default(), "0.2.0", false, T), UpdateStatus::UpToDate);
        server.join().unwrap();

        let rate_limited = "HTTP/1.1 403 Forbidden\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}".to_string();
        let (base, server) = serve(vec![rate_limited], Duration::ZERO);
        assert_eq!(check(&base, &Job::default(), "0.1.0", false, T), UpdateStatus::Failed);
        server.join().unwrap();

        let (base, server) = serve(vec![ok("<html>")], Duration::ZERO);
        assert_eq!(check(&base, &Job::default(), "0.1.0", false, T), UpdateStatus::Failed);
        server.join().unwrap();

        // Nothing listening: offline.
        let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", closed.local_addr().unwrap());
        drop(closed);
        assert_eq!(check(&base, &Job::default(), "0.1.0", false, T), UpdateStatus::Failed);
        assert_eq!(check(&base, &Job::default(), "not a version", false, T), UpdateStatus::Failed);
    }

    #[test]
    fn a_server_that_never_answers_fails_within_the_timeout_and_frees_the_thread() {
        // Accepts and holds the connection without a byte back.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let holder = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            std::thread::sleep(Duration::from_secs(3));
            drop(stream);
        });
        let (done, finished) = std::sync::mpsc::channel();
        let started = std::time::Instant::now();
        let worker = std::thread::spawn(move || {
            let status = check(&base, &Job::default(), "0.1.0", false, Duration::from_millis(300));
            let _ = done.send(status);
        });
        let status = finished.recv_timeout(Duration::from_secs(2)).expect("the check did not end");
        assert_eq!(status, UpdateStatus::Failed);
        assert!(started.elapsed() < Duration::from_millis(2000), "{:?}", started.elapsed());
        // The worker thread itself ends, not only the answer.
        worker.join().unwrap();
        holder.join().unwrap();
    }

    #[test]
    fn the_pre_release_channel_includes_pre_releases() {
        assert!(include_pre_release(UpdateChannel::PreRelease));
        assert!(!include_pre_release(UpdateChannel::Release));
    }

    #[test]
    fn the_version_lines_name_the_pre_release_channel() {
        let releases = parse_releases(FIXTURE).unwrap();
        let (current, latest) = version_lines("0.1.0", &releases[0]);
        assert_eq!(current, "Current version: 0.1.0");
        assert_eq!(latest, "Latest version: 0.3.0-rc.1 (Pre-release)");
        let (_, latest) = version_lines("0.1.0", &releases[2]);
        assert_eq!(latest, "Latest version: 0.2.0");
    }

    #[test]
    fn this_build_has_a_version() {
        assert!(Version::parse(CURRENT_VERSION).is_some());
    }
}
