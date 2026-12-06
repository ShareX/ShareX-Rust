//! The Image history window's thumbnail grid (`ImageHistoryWindow`): cards with the file name and a thumbnail,
//! loaded in batches as the list scrolls, with thumbnails loaded in the background. On Windows every file shows the
//! shell's thumbnail of it, as `ImageHistoryThumbnailLoader` asks for one first; a video file has a play icon over it.

use sharex_ui::border::ScaledBorder;
use crate::history_window::{HistoryView, WindowSettings};
use crate::widgets::empty_state;
use crate::{file_exists, is_image, is_text, is_video};
use gpui::{
    div, prelude::FluentBuilder, px, uniform_list, AnyElement, Context, FontWeight, InteractiveElement, IntoElement, Modifiers,
    MouseButton, MouseDownEvent, ParentElement, RenderImage, ScrollStrategy, StatefulInteractiveElement, Styled, StyledImage, Window,
};
use sharex_core::settings::history::ImageHistoryThumbnailHeaderPosition as HeaderPosition;
use sharex_core::settings::ImageHistorySettings;
use sharex_history::{HistoryItem, Wildcard};
use sharex_icons::app as i;
use sharex_l10n::{history as s, tr};
use sharex_theme::Rgba8;
use sharex_ui::layout_round::{round, round_up};
use sharex_ui::{hsla, icon, Theme};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;

/// Thumbnails decoded at the same time.
const MAX_LOADS: usize = 4;
/// Thumbnails kept in memory; the ones out of view are dropped beyond this.
const MAX_THUMBNAILS: usize = 300;
/// The card around a thumbnail: 4px margins, 1px borders and 4px padding on both sides.
const CARD_CHROME: f32 = 18.0;
/// `ShowPlayIcon`'s circle: 50 x 50, `#B8181818`, corner radius 25, with an 18px `#A9A9A9` play icon in it.
const PLAY_ICON_SIZE: f32 = 50.0;
const PLAY_ICON_BACKGROUND: u32 = 0xB8181818;
const PLAY_GLYPH_SIZE: f32 = 18.0;
const PLAY_GLYPH_COLOR: u32 = 0xFFA9A9A9;

enum Thumb {
    /// Waiting for the load with this request number.
    Loading(u64),
    Ready(Arc<RenderImage>, f32, f32),
    Failed,
}

#[derive(Default)]
pub(crate) struct Grid {
    /// How many of the filtered items are shown (`LoadNextBatch`).
    pub loaded_count: usize,
    pub columns: usize,
    thumbs: HashMap<i64, Thumb>,
    queue: VecDeque<(i64, u64, PathBuf, Source, u32, u32)>,
    in_flight: usize,
    /// The number of the last thumbnail request, so a load only fills the entry that asked for it.
    last_request: u64,
    /// The items laid out in the last frame: the row GPUI measures and the rows in view.
    visible: HashSet<i64>,
    /// Ctrl or Shift was held when the card was pressed, so releasing it does not open the item.
    suppress_open: bool,
}

/// `ApplyFilterAsync` of the Image history window.
fn image_filter(items: &[HistoryItem], search: &str, settings: &ImageHistorySettings, favorites: bool) -> Vec<usize> {
    let search = search.trim();
    let pattern = (!search.is_empty()).then(|| Wildcard::new(search));
    items
        .iter()
        .enumerate()
        .filter(|(_, item)| {
            if item.file_path.trim().is_empty() || (favorites && !item.favorite()) {
                return false;
            }
            if settings.image_only && !is_image(&item.file_path) && !is_video(&item.file_path) {
                return false;
            }
            if settings.filter_missing_files && !file_exists(&item.file_path) {
                return false;
            }
            match &pattern {
                Some(p) => p.is_match(&item.file_name) || item.tags.values().flatten().any(|v| !v.is_empty() && p.is_match(v)),
                None => true,
            }
        })
        .map(|(i, _)| i)
        .collect()
}

/// How an entry's thumbnail is loaded, in `ImageHistoryThumbnailLoader.LoadCore`'s order.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Source {
    /// Ask the system for its thumbnail first (`NativeMethods.GetFileThumbnail`): for every file, where there is one.
    shell: bool,
    /// Decode the file when the system gives none. `LoadCore` never decodes a video file, and a file the decoder
    /// cannot read keeps the placeholder, so only image files are decoded.
    decode: bool,
}

/// How an entry's thumbnail is loaded, by its file path, when `shell` says the system makes thumbnails
/// ([`sharex_ui::FILE_THUMBNAILS`]): on Windows every file on disk asks the shell first, so an image shows the shell's
/// picture and any other file its file type's icon; elsewhere only an image file is decoded. `LoadAsync` loads
/// nothing for a missing file, so it keeps the placeholder.
fn thumbnail_source(path: &str, shell: bool, exists: impl Fn(&str) -> bool) -> Option<Source> {
    let source = Source { shell, decode: is_image(path) };
    (!path.trim().is_empty() && (source.shell || source.decode) && exists(path)).then_some(source)
}

/// `LoadCore`'s order: the system's thumbnail when it gives one, else the decoded file when the entry may be
/// decoded, else nothing (the placeholder).
fn load_in_order<T>(source: Source, shell: impl FnOnce() -> Option<T>, decode: impl FnOnce() -> anyhow::Result<T>) -> anyhow::Result<T> {
    if let Some(thumbnail) = source.shell.then(shell).flatten() {
        return Ok(thumbnail);
    }
    if source.decode {
        return decode();
    }
    Err(anyhow::anyhow!("no thumbnail"))
}

/// `ImageHistoryEntry.ShowPlayIcon`: a video file's thumbnail has a play icon over it (`HasThumbnail && IsVideo`).
fn show_play_icon(path: &str, has_thumbnail: bool) -> bool {
    has_thumbnail && is_video(path)
}

/// The size in device pixels a thumbnail is loaded at (`LoadAsync`): the layout size times the window's scaling
/// when it is above 1, rounded up.
fn load_size(width: f32, height: f32, scale: f32) -> (u32, u32) {
    let scale = if scale.is_finite() && scale > 1.0 { scale } else { 1.0 };
    ((width * scale).ceil() as u32, (height * scale).ceil() as u32)
}

/// The size `BitmapConversionHelpers.CreatePreview` makes of the shell's thumbnail: within `max_w` x `max_h` with
/// its aspect ratio, never larger, rounded half to even as .NET's `Math.Round`.
fn preview_size(width: u32, height: u32, max_w: u32, max_h: u32) -> (u32, u32) {
    if width == 0 || height == 0 {
        return (1, 1);
    }
    let scale = (max_w as f64 / width as f64).min(max_h as f64 / height as f64).min(1.0);
    (((width as f64 * scale).round_ties_even() as u32).max(1), ((height as f64 * scale).round_ties_even() as u32).max(1))
}

/// Where a `size` box goes in `space`: centred, on whole device pixels as Avalonia's layout rounding places it. Avalonia
/// centres the box's desired size, which it rounds up to device pixels, so at 125% a 111px high thumbnail (138.75 device
/// pixels) centres as 139 in a 188 pixel box: 24, not 25 (#1087). The box itself is drawn at its exact size.
fn centered_offset(space: f32, size: f32, scale: f32) -> f32 {
    let scale = if scale > 0.0 { scale } else { 1.0 };
    let desired = (sharex_ui::layout_round::round_up(size, scale) * scale).round();
    // A whole device length stays whole through the f32 round trip, so a half pixel stays a half.
    let space = space * scale;
    let space = if (space - space.round()).abs() < 1e-3 { space.round() } else { space };
    ((space - desired) / 2.0).round_ties_even() / scale
}

/// An RGBA image as a GPUI image (GPUI takes BGRA), with its size.
fn to_render_image(mut rgba: image::RgbaImage) -> (Arc<RenderImage>, u32, u32) {
    let (w, h) = rgba.dimensions();
    for px in rgba.pixels_mut() {
        px.0.swap(0, 2);
    }
    (Arc::new(RenderImage::new([image::Frame::new(rgba)])), w, h)
}

/// Decodes a thumbnail that fits `width` x `height` pixels, as a GPUI image.
fn load_thumbnail(path: &std::path::Path, width: u32, height: u32) -> anyhow::Result<(Arc<RenderImage>, u32, u32)> {
    let img = image::open(path)?;
    let img = if img.width() > width || img.height() > height { img.thumbnail(width, height) } else { img };
    Ok(to_render_image(img.to_rgba8()))
}

/// The system's thumbnail of a file at `width` x `height` pixels, made opaque and fitted as `CreatePreview` fits it.
/// On macOS, X11 and Wayland there is none, as the C# call fails there.
fn load_shell_thumbnail(path: &std::path::Path, width: u32, height: u32) -> Option<(Arc<RenderImage>, u32, u32)> {
    let thumbnail = sharex_ui::file_thumbnail(path, width, height)?;
    let (w, h) = preview_size(thumbnail.width(), thumbnail.height(), width, height);
    // The shell fits the width only (a 4:3 picture comes back 250 x 188 for 250 x 150) and gives a file type's icon
    // square, so most thumbnails are shrunk here, with `CreatePreview`'s Mitchell cubic.
    let thumbnail = if (w, h) == thumbnail.dimensions() { thumbnail } else { crate::preview::resize_mitchell(&thumbnail, w, h) };
    Some(to_render_image(thumbnail))
}

impl HistoryView {
    pub(crate) fn image_settings(&self) -> ImageHistorySettings {
        match &self.kind {
            WindowSettings::Images(s) => s.clone(),
            WindowSettings::History(_) => ImageHistorySettings::default(),
        }
    }

    pub(crate) fn apply_image_filter(&mut self, cx: &mut Context<Self>) {
        let settings = self.image_settings();
        let search = self.search.read(cx).value().to_string();
        self.filtered = image_filter(&self.items, &search, &settings, self.settings.favorites);
        if let Some(grid) = self.grid.as_mut() {
            for (_, thumb) in grid.thumbs.drain() {
                if let Thumb::Ready(img, _, _) = thumb {
                    self.stale_images.push(img);
                }
            }
            grid.queue.clear();
            grid.loaded_count = 0;
        }
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        self.load_next_batch(cx);
    }

    /// Shows the next batch of items (`LoadNextBatch`).
    fn load_next_batch(&mut self, cx: &mut Context<Self>) {
        let batch = self.image_settings().max_item_count;
        let total = self.filtered.len();
        if let Some(grid) = self.grid.as_mut() {
            if grid.loaded_count < total {
                grid.loaded_count = if batch <= 0 { total } else { (grid.loaded_count + batch as usize).min(total) };
                cx.notify();
            }
        }
    }

    /// Queues the thumbnail of an item; `cards` starts the loads once it knows which items are in view.
    fn request_thumbnail(&mut self, item: &HistoryItem, source: Source, width: u32, height: u32) {
        let Some(grid) = self.grid.as_mut() else { return };
        if grid.thumbs.contains_key(&item.id) {
            return;
        }
        grid.last_request += 1;
        grid.thumbs.insert(item.id, Thumb::Loading(grid.last_request));
        grid.queue.push_back((item.id, grid.last_request, PathBuf::from(&item.file_path), source, width, height));
    }

    fn pump_thumbnails(&mut self, cx: &mut Context<Self>) {
        let Some(grid) = self.grid.as_mut() else { return };
        while grid.in_flight < MAX_LOADS {
            let Some((id, request, path, source, w, h)) = grid.queue.pop_front() else { break };
            if !matches!(grid.thumbs.get(&id), Some(Thumb::Loading(r)) if *r == request) {
                continue;
            }
            // Items scrolled out of view before their turn are loaded when they come back.
            if !grid.visible.contains(&id) {
                grid.thumbs.remove(&id);
                continue;
            }
            grid.in_flight += 1;
            // Off the UI thread: the shell reads a file it has not seen before to make its thumbnail.
            let task = sharex_ui::large_stack::spawn_fallible("history-grid-thumb", move || {
                load_in_order(source, || load_shell_thumbnail(&path, w, h), || load_thumbnail(&path, w, h))
            });
            cx.spawn(async move |this, cx| {
                let result = task.await;
                let _ = this.update(cx, |this, cx| {
                    if let Some(grid) = this.grid.as_mut() {
                        grid.in_flight -= 1;
                        // Only the load the item is still waiting for; a stale one releases its image.
                        let wanted = matches!(grid.thumbs.get(&id), Some(Thumb::Loading(r)) if *r == request);
                        match result {
                            Ok((img, w, h)) if wanted => {
                                grid.thumbs.insert(id, Thumb::Ready(img, w as f32, h as f32));
                            }
                            Ok((img, _, _)) => this.stale_images.push(img),
                            Err(_) if wanted => {
                                grid.thumbs.insert(id, Thumb::Failed);
                            }
                            Err(_) => {}
                        }
                    }
                    this.pump_thumbnails(cx);
                    cx.notify();
                });
            })
            .detach();
        }
    }

    /// Drops the thumbnails out of view when there are too many.
    fn trim_thumbnails(&mut self) {
        let Some(grid) = self.grid.as_mut() else { return };
        if grid.thumbs.len() <= MAX_THUMBNAILS {
            return;
        }
        let visible = grid.visible.clone();
        let ids: Vec<i64> = grid.thumbs.keys().filter(|id| !visible.contains(id)).copied().collect();
        for id in ids {
            if let Some(Thumb::Ready(img, _, _)) = grid.thumbs.remove(&id) {
                self.stale_images.push(img);
            }
        }
    }

    /// Selects a card by its position among the shown items.
    fn select_card(&mut self, index: usize, modifiers: Modifiers, cx: &mut Context<Self>) {
        let Some(&item) = self.filtered.get(index) else { return };
        let id = self.items[item].id;
        if modifiers.shift && self.anchor.is_some() {
            let anchor = self.anchor.unwrap_or(index);
            let (a, b) = if anchor <= index { (anchor, index) } else { (index, anchor) };
            self.selection = (a..=b).map(|r| self.items[self.filtered[r]].id).collect();
        } else if sharex_ui::keys::ctrl_held(&modifiers) {
            if !self.selection.remove(&id) {
                self.selection.insert(id);
            }
            self.anchor = Some(index);
        } else {
            self.selection.clear();
            self.selection.insert(id);
            self.anchor = Some(index);
        }
        self.cursor = Some(index);
        cx.notify();
    }

    /// Arrow keys, Home and End in the grid (`OnWindowKeyDown`).
    pub(crate) fn move_card(&mut self, key: &str, shift: bool, cx: &mut Context<Self>) -> bool {
        let Some(grid) = self.grid.as_ref() else { return false };
        let count = grid.loaded_count;
        if count == 0 {
            return false;
        }
        let columns = grid.columns.max(1) as isize;
        let current = self.filtered[..count].iter().position(|&i| self.selection.contains(&self.items[i].id)).unwrap_or(0) as isize;
        let next = match key {
            "left" => current - 1,
            "right" => current + 1,
            "up" => current - columns,
            "down" => current + columns,
            "home" => 0,
            "end" => count as isize - 1,
            _ => return false,
        };
        let next = next.clamp(0, count as isize - 1) as usize;
        self.select_card(next, Modifiers { shift, ..Default::default() }, cx);
        self.scroll.scroll_to_item(next / columns as usize, ScrollStrategy::Nearest);
        true
    }

    /// Opens the primary item: images in the image viewer, text and video files with their application, other
    /// files after a confirmation (`OpenSelectedItem`).
    pub(crate) fn open_selected_item(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = self.primary_item() else { return };
        if !file_exists(&item.file_path) {
            return;
        }
        let path = item.file_path.clone();
        if is_image(&path) {
            if self.services.show_images.is_some() {
                self.show_selected_image(cx);
            } else {
                sharex_core::shell::open_path(std::path::Path::new(&path));
            }
        } else if is_text(&path) || is_video(&path) {
            sharex_core::shell::open_path(std::path::Path::new(&path));
        } else {
            self.confirm_open_file(path, window, cx);
        }
    }

    fn cards(&mut self, range: std::ops::Range<usize>, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let ring = sharex_ui::focus::keyboard_focused(&self.list_focus, window, cx);
        let p = Theme::get(cx).palette.clone();
        let settings = self.image_settings();
        let (tw, th) = (settings.thumbnail_size.width.max(32) as f32, settings.thumbnail_size.height.max(32) as f32);
        let header = settings.thumbnail_header_position;
        // Avalonia rounds each element on its own: the thumbnail's box (a `Width`/`Height`) and the name's line up to
        // device pixels, the card's margin and padding to the nearest (halves to even), so at 125% the 250x150 box is
        // 313x188 device pixels and the 4px margin 5 (#1087).
        let layout_scale = if self.scale_factor > 0.0 { self.scale_factor } else { 1.0 };
        let (box_w, box_h) = (round_up(tw, layout_scale), round_up(th, layout_scale));
        // The name's line: 18 at 100%, as it always was (Segoe UI's 17.3 rounded up), and the theme font's line rounded
        // up at other scales.
        let name_line = if layout_scale == 1.0 { 18.0 } else { let t = Theme::get(cx); round_up(t.font_size * t.line_height, layout_scale) };
        let card_edge = round(4.0, layout_scale);
        // The name and the thumbnail are a `StackPanel Spacing="3"`, whose offsets and height round as a whole.
        let shown = match header {
            HeaderPosition::Top => vec![name_line, box_h],
            HeaderPosition::Bottom => vec![box_h, name_line],
            HeaderPosition::None => vec![box_h],
        };
        let (gaps, stack_height) = sharex_ui::layout_round::stack(&shown, 3.0, layout_scale);
        let stack_gap = gaps.first().copied().unwrap_or(0.0);
        let scale = 1.0_f32.max(self.scale_factor);
        let (columns, loaded) = self.grid.as_ref().map(|g| (g.columns.max(1), g.loaded_count)).unwrap_or((1, 0));
        let rows = loaded.div_ceil(columns);
        // Load the next batch when the last row comes into view (`OnScrollChanged`, `CheckLoadMoreIfViewportNotFilled`).
        if settings.auto_load_more_items && range.end >= rows && loaded < self.filtered.len() {
            self.load_next_batch(cx);
        }
        let mut visible = HashSet::new();
        let mut out = Vec::new();
        for row in range {
            // Each row is a `ListBoxItem` (`ThumbnailRows`) as wide as the list, so a press anywhere on it, between the
            // cards or beside the last one, focuses the list.
            let mut line = sharex_ui::focus::list_item(div().w_full().flex());
            for index in row * columns..((row + 1) * columns).min(loaded) {
                let item = self.items[self.filtered[index]].clone();
                visible.insert(item.id);
                // The file is checked on disk only until the item has a thumbnail entry.
                let requested = self.grid.as_ref().is_some_and(|g| g.thumbs.contains_key(&item.id));
                if let Some(source) = (!requested).then(|| thumbnail_source(&item.file_path, sharex_ui::FILE_THUMBNAILS, file_exists)).flatten() {
                    let (w, h) = load_size(tw, th, scale);
                    self.request_thumbnail(&item, source, w, h);
                }
                let selected = self.selection.contains(&item.id);
                let thumb = self.grid.as_ref().and_then(|g| g.thumbs.get(&item.id));
                let video = is_video(&item.file_path);
                let play_icon = show_play_icon(&item.file_path, matches!(thumb, Some(Thumb::Ready(..))));
                let mut frame = div().w(px(box_w)).h(px(box_h)).relative().overflow_hidden().rounded(px(4.0)).bg(hsla(p.background_panel)).flex().items_center().justify_center();
                frame = match thumb {
                    // `Stretch="Uniform" StretchDirection="DownOnly"`, centred on whole device pixels: a 199px wide
                    // thumbnail in a 250px box starts at 26, not 25. The reference's bitmaps are 96 DPI, so a pixel
                    // of the thumbnail is a layout unit before it is fitted, at any scaling.
                    Some(Thumb::Ready(img, w, h)) => {
                        let fit = (tw / w).min(th / h).min(1.0);
                        let (w, h) = (w * fit, h * fit);
                        frame.child(
                            gpui::img(gpui::ImageSource::Render(img.clone()))
                                .absolute()
                                .left(px(centered_offset(box_w, w, self.scale_factor)))
                                .top(px(centered_offset(box_h, h, self.scale_factor)))
                                .w(px(w))
                                .h(px(h))
                                .object_fit(gpui::ObjectFit::Fill),
                        )
                    }
                    other => {
                        let loading = matches!(other, Some(Thumb::Loading(_)));
                        frame.child(
                            div()
                                .flex()
                                .flex_col()
                                .items_center()
                                .gap(px(6.0))
                                .child(icon(if video { i::FILE_VIDEO } else { i::IMAGE }, 30.0, p.text_secondary))
                                .when(loading, |d| d.child(div().font_weight(FontWeight::NORMAL).text_color(hsla(p.text_secondary)).child(tr(s::HistoryWindows_Loading)))),
                        )
                    }
                };
                if play_icon {
                    frame = frame.child(
                        div()
                            .absolute()
                            .left(px(centered_offset(box_w, PLAY_ICON_SIZE, self.scale_factor)))
                            .top(px(centered_offset(box_h, PLAY_ICON_SIZE, self.scale_factor)))
                            .size(px(PLAY_ICON_SIZE))
                            .rounded(px(PLAY_ICON_SIZE / 2.0))
                            .bg(hsla(Rgba8::argb(PLAY_ICON_BACKGROUND)))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icon(i::PLAY, PLAY_GLYPH_SIZE, Rgba8::argb(PLAY_GLYPH_COLOR))),
                    );
                }
                if item.favorite() {
                    frame = frame.child(div().absolute().top(px(6.0)).right(px(6.0)).child(icon(i::STAR, 14.0, p.accent_icon)));
                }
                let name = || {
                    div()
                        .w(px(box_w))
                        .h(px(name_line))
                        .text_center()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .font_weight(FontWeight::NORMAL)
                        .text_color(hsla(p.text))
                        .child(item.file_name.clone())
                };
                let hover_bg = hsla(p.control_background_hover);
                let accent_border = hsla(p.accent_border);
                // Keyed by card index, as the card elements are; the window's pointer state ([`HistoryView::pointer`]).
                let key: gpui::SharedString = index.to_string().into();
                let pointer_over = self.pointer.as_ref().is_some_and(|pointer| sharex_ui::list_item::is_pointer_over(&key, pointer, window, cx));
                let a11y = crate::history_window::item_a11y(&item, index, selected, self.cursor == Some(index));
                let card = sharex_ui::a11y::on_focus_request(a11y.apply(div().id(("card", index))), {
                    let view = cx.entity().downgrade();
                    move |window, cx| {
                        let _ = view.update(cx, |this, cx| this.focus_item(index, window, cx));
                    }
                })
                    .m(px(card_edge))
                    .p(px(card_edge))
                    .rounded(px(6.0))
                    .scaled_border(1.0)
                    .border_color(hsla(if selected { p.accent_border } else { p.border }))
                    .bg(hsla(if selected { p.control_background_hover } else { p.control_background }))
                    // `Border.thumbnail-card:pointerover`, which a key press doesn't drop and a press held on another card
                    // holds off.
                    .when(pointer_over, |d| d.bg(hover_bg).border_color(accent_border))
                    .relative()
                    .children(self.pointer.as_ref().map(|pointer| sharex_ui::list_item::pointer_area(key, pointer)))
                    .cursor_pointer()
                    .flex()
                    .flex_col()
                    .h(px(stack_height + 2.0 * card_edge + 2.0 * sharex_ui::border::width_at(1.0, layout_scale)))
                    .when(header == HeaderPosition::Top, |d| d.child(name()))
                    .child(frame.when(header == HeaderPosition::Top, |d| d.mt(px(stack_gap))))
                    .when(header == HeaderPosition::Bottom, |d| d.child(name().mt(px(stack_gap))))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                            sharex_ui::focus::list_clicked(&this.list_focus, index, this.cursor, window, cx);
                            this.popup = None;
                            if let Some(g) = this.grid.as_mut() {
                                g.suppress_open = sharex_ui::keys::ctrl_held(&e.modifiers) || e.modifiers.shift;
                            }
                            this.select_card(index, e.modifiers, cx);
                            this.file_drag.press(e.position);
                        }),
                    )
                    .on_click(cx.listener(move |this, e: &gpui::ClickEvent, window, cx| {
                        // A press that became a drag is not a click (`wasDragging`).
                        let suppress = this.grid.as_ref().is_some_and(|g| g.suppress_open) || this.file_drag.passed();
                        if !suppress && e.click_count() == 1 {
                            this.open_selected_item(window, cx);
                        }
                    }))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                            sharex_ui::focus::list_clicked(&this.list_focus, index, this.cursor, window, cx);
                            let id = this.items[this.filtered[index]].id;
                            if !this.selection.contains(&id) {
                                this.select_card(index, Modifiers::default(), cx);
                            }
                            this.open_context_menu(e.position, cx);
                        }),
                    );
                line = line.child(card);
            }
            // `ThumbnailRows` is a `ListBox` of rows: Tab into it shows the adorner on the row with the keyboard's card.
            let cursor_row = sharex_ui::focus::keyboard_item(self.cursor, loaded).map(|c| c / columns);
            out.push(line.when(ring && cursor_row == Some(row), |d| d.relative().child(sharex_ui::combo::focus_ring(&p))).into_any_element());
        }
        // GPUI lays out the first row alone to measure it before the rows in view, so this frame's items add up.
        if let Some(grid) = self.grid.as_mut() {
            grid.visible.extend(visible);
        }
        self.pump_thumbnails(cx);
        out
    }

    /// The Image history window's content: the toolbar and the thumbnail grid.
    pub(crate) fn image_layout(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p = Theme::get(cx).palette.clone();
        self.scale_factor = window.scale_factor();
        // Trimmed by every item the last frame laid out, then counted again for this one.
        self.trim_thumbnails();
        if let Some(grid) = self.grid.as_mut() {
            grid.visible.clear();
        }
        let settings = self.image_settings();
        let tw = settings.thumbnail_size.width.max(32) as f32;
        // The grid is inside the window's 6px margin; a card is the thumbnail plus its chrome.
        let width = f32::from(window.viewport_size().width) - 12.0 - sharex_ui::scroll_bar::reserved_width(&self.scroll, cx);
        let columns = ((width / (tw + CARD_CHROME)).floor() as usize).max(1);
        let loaded = match self.grid.as_mut() {
            Some(g) => {
                g.columns = columns;
                g.loaded_count
            }
            None => 0,
        };
        let rows = loaded.div_ceil(columns);
        // The docked toolbar: padding 8 above and below a 40px search box, and its 1px bottom border.
        let scale = window.scale_factor();
        let toolbar_height = 2.0 * round(8.0, scale) + round_up(40.0, scale) + sharex_ui::border::width_at(1.0, scale);
        let list = uniform_list("image-history", rows, cx.processor(|this, range, window, cx| this.cards(range, window, cx))).track_scroll(&self.scroll).size_full();
        let list = sharex_ui::scroll_bar::reserve(list, &self.scroll, cx);
        let empty_text = if self.items.is_empty() { tr(s::HistoryWindows_No_image_history_items) } else { tr(s::ImageHistoryWindow_NoItemsMatchCurrentFilter) };
        let empty = self.loaded && self.filtered.is_empty();
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(div().px(px(round(10.0, scale))).child(self.toolbar(cx)))
            .child(
                // One list of cards for screen readers; the rows are layout only.
                sharex_ui::a11y::list_box(div().id("image-grid"), loaded)
                    .map(|d| sharex_ui::focus::list_area(d, &self.list_focus))
                    .flex_1()
                    .min_h_0()
                    // `Margin="6"` in the row under the toolbar: the top edge rounds from where the row starts.
                    .m(px(round(6.0, scale)))
                    .mt(px(sharex_ui::layout_round::margin_at(toolbar_height, 6.0, scale)))
                    .relative()
                    .child(list)
                    .child(sharex_ui::scroll_bar::vertical(&self.scroll))
                    .children(self.pointer.as_ref().map(sharex_ui::list_item::exit_tracker))
                    .when(!self.loaded, |d| d.child(empty_state(i::LOADING, 44.0, p.accent_icon, tr(s::HistoryWindows_Loading), &p)))
                    .when(empty, |d| d.child(empty_state(i::IMAGES, 44.0, p.text_secondary, empty_text, &p))),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter() {
        let items = vec![
            HistoryItem { file_name: "a.png".into(), file_path: "C:\\a.png".into(), ..Default::default() },
            HistoryItem { file_name: "b.txt".into(), file_path: "C:\\b.txt".into(), ..Default::default() },
            HistoryItem { file_name: "c.png".into(), ..Default::default() },
        ];
        let mut s = ImageHistorySettings::default();
        assert_eq!(image_filter(&items, "", &s, false), vec![0]);
        s.image_only = false;
        assert_eq!(image_filter(&items, "", &s, false), vec![0, 1]);
        assert_eq!(image_filter(&items, " b ", &s, false), vec![1]);
    }

    const SHELL_THEN_DECODE: Source = Source { shell: true, decode: true };
    const SHELL_ONLY: Source = Source { shell: true, decode: false };
    const DECODE_ONLY: Source = Source { shell: false, decode: true };

    #[test]
    fn with_shell_thumbnails_every_file_on_disk_asks_the_shell_first() {
        let on_disk = |_: &str| true;
        assert_eq!(thumbnail_source("C:\\a.png", true, on_disk), Some(SHELL_THEN_DECODE));
        assert_eq!(thumbnail_source("C:\\photo.JPG", true, on_disk), Some(SHELL_THEN_DECODE));
        // A video file is never decoded; a text file or a zip shows the shell's icon, else the placeholder.
        assert_eq!(thumbnail_source("C:\\clip.mp4", true, on_disk), Some(SHELL_ONLY));
        assert_eq!(thumbnail_source("C:\\notes.txt", true, on_disk), Some(SHELL_ONLY));
        assert_eq!(thumbnail_source("C:\\files.zip", true, on_disk), Some(SHELL_ONLY));
        assert_eq!(thumbnail_source("", true, on_disk), None);
        assert_eq!(thumbnail_source("  ", true, on_disk), None);
        // `LoadAsync` loads nothing for a missing file.
        assert_eq!(thumbnail_source("C:\\a.png", true, |_| false), None);
        assert_eq!(thumbnail_source("C:\\notes.txt", true, |_| false), None);
    }

    #[test]
    fn without_shell_thumbnails_only_images_are_decoded() {
        let on_disk = |_: &str| true;
        assert_eq!(thumbnail_source("/home/me/a.png", false, on_disk), Some(DECODE_ONLY));
        assert_eq!(thumbnail_source("/home/me/clip.WEBM", false, on_disk), None);
        assert_eq!(thumbnail_source("/home/me/notes.txt", false, on_disk), None);
        assert_eq!(thumbnail_source("/home/me/a.png", false, |_| false), None);
    }

    #[test]
    fn the_shell_comes_first_and_decoding_only_when_it_gives_nothing() {
        let decode_called = std::cell::Cell::new(false);
        let decode = || {
            decode_called.set(true);
            Ok("decoded")
        };
        assert_eq!(load_in_order(SHELL_THEN_DECODE, || Some("shell"), decode).unwrap(), "shell");
        assert!(!decode_called.get());
        assert_eq!(load_in_order(SHELL_THEN_DECODE, || None, decode).unwrap(), "decoded");
        assert!(decode_called.get());
        // A video or another file with no shell thumbnail keeps the placeholder.
        assert!(load_in_order(SHELL_ONLY, || None::<&str>, || Ok("decoded")).is_err());
        // Without shell thumbnails the shell is not asked.
        let not_asked = || -> Option<&str> { panic!("asked the shell") };
        assert_eq!(load_in_order(DECODE_ONLY, not_asked, || Ok("decoded")).unwrap(), "decoded");
        assert!(load_in_order(SHELL_THEN_DECODE, || None::<&str>, || anyhow::bail!("not an image")).is_err());
    }

    /// Times the two ways a thumbnail loads, on each file in `SHAREX_THUMBNAIL_FILE` (separated by `;`) at the
    /// default 250 x 150, and prints the size the shell returned before it is fitted (`cargo test -p
    /// sharex-history-ui -- --ignored --nocapture thumbnail_load_timing`).
    #[test]
    #[ignore]
    fn thumbnail_load_timing() {
        let files = std::env::var("SHAREX_THUMBNAIL_FILE").expect("SHAREX_THUMBNAIL_FILE");
        for path in files.split(';').map(std::path::PathBuf::from) {
            for run in 0..3 {
                let start = std::time::Instant::now();
                let raw = sharex_ui::file_thumbnail(&path, 250, 150).map(|i| i.dimensions());
                let raw_time = start.elapsed();
                let start = std::time::Instant::now();
                let shell = load_shell_thumbnail(&path, 250, 150).map(|(_, w, h)| (w, h));
                let shell_time = start.elapsed();
                let start = std::time::Instant::now();
                let decoded = load_thumbnail(&path, 250, 150).ok().map(|(_, w, h)| (w, h));
                println!(
                    "{} run {run}: shell raw {raw:?} in {raw_time:?}, fitted {shell:?} in {shell_time:?}, decoded {decoded:?} in {:?}",
                    path.file_name().unwrap_or_default().to_string_lossy(),
                    start.elapsed()
                );
            }
        }
    }

    #[test]
    fn play_icon_shows_over_a_video_thumbnail_only() {
        assert!(show_play_icon("C:\\clip.mp4", true));
        // No thumbnail yet, or none on this system: the video placeholder shows without the play icon.
        assert!(!show_play_icon("C:\\clip.mp4", false));
        assert!(!show_play_icon("C:\\a.png", true));
        assert!(!show_play_icon("", true));
    }

    #[test]
    fn load_size_is_rounded_up_at_the_scaling_above_one() {
        assert_eq!(load_size(200.0, 150.0, 1.0), (200, 150));
        assert_eq!(load_size(200.0, 150.0, 0.5), (200, 150));
        assert_eq!(load_size(200.0, 150.0, f32::NAN), (200, 150));
        assert_eq!(load_size(200.0, 150.0, 1.25), (250, 188));
        assert_eq!(load_size(201.0, 151.0, 1.5), (302, 227));
    }

    #[test]
    fn preview_size_fits_without_enlarging() {
        // A landscape video at 16:9 in a 200 x 150 box.
        assert_eq!(preview_size(256, 144, 200, 150), (200, 112));
        // The shell can return a portrait thumbnail larger than asked.
        assert_eq!(preview_size(113, 200, 200, 150), (85, 150));
        assert_eq!(preview_size(100, 50, 200, 150), (100, 50));
        // Half to even: 2.5 -> 2.
        assert_eq!(preview_size(10, 5, 5, 5), (5, 2));
        assert_eq!(preview_size(0, 10, 200, 150), (1, 1));
    }

    #[test]
    fn thumbnails_and_the_play_icon_are_centred_on_whole_pixels() {
        assert_eq!(centered_offset(200.0, PLAY_ICON_SIZE, 1.0), 75.0);
        assert_eq!(centered_offset(150.0, PLAY_ICON_SIZE, 1.0), 50.0);
        // 23.5 rounds half to even.
        assert_eq!(centered_offset(97.0, PLAY_ICON_SIZE, 1.0), 24.0);
        assert!((centered_offset(97.0, PLAY_ICON_SIZE, 1.5) - 35.0 / 1.5).abs() < 1e-4);
        // A 4:3 video's shell thumbnail (250 x 188, fitted to 199 x 150) in the 250 x 150 box, as the reference
        // places it.
        assert_eq!(centered_offset(250.0, 199.0, 1.0), 26.0);
        assert_eq!(centered_offset(250.0, 85.0, 1.0), 82.0);
        // At 125% (#1087): a 111px high thumbnail is 138.75 device pixels, centred as 139 in the 188 pixel box (150
        // rounded up): 24.5, to even 24, as measured on the reference.
        assert!((centered_offset(188.0 / 1.25, 111.0, 1.25) * 1.25 - 24.0).abs() < 1e-4);
        // A half pixel that the f32 round trip would nudge below .5 at 175%: (188 - 121) / 2 = 33.5, to even 34.
        assert!((centered_offset(188.0 / 1.75, 121.0 / 1.75, 1.75) * 1.75 - 34.0).abs() < 1e-3);
    }
}
