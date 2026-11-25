//! The Image history window's thumbnail grid (`ImageHistoryWindow`): cards with the file name and a thumbnail,
//! loaded in batches as the list scrolls, with thumbnails decoded in the background.

use crate::history_window::{HistoryView, WindowSettings};
use crate::widgets::empty_state;
use crate::{file_exists, is_image, is_text, is_video};
use gpui::component::scroll::Scrollbar;
use gpui::{
    div, prelude::FluentBuilder, px, uniform_list, AnyElement, Context, FontWeight, InteractiveElement, IntoElement, Modifiers,
    MouseButton, MouseDownEvent, ParentElement, RenderImage, ScrollStrategy, StatefulInteractiveElement, Styled, StyledImage, Window,
};
use sharex_core::settings::history::ImageHistoryThumbnailHeaderPosition as HeaderPosition;
use sharex_core::settings::ImageHistorySettings;
use sharex_history::{HistoryItem, Wildcard};
use sharex_icons::app as i;
use sharex_l10n::{history as s, tr};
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

enum Thumb {
    Loading,
    Ready(Arc<RenderImage>, f32, f32),
    Failed,
}

#[derive(Default)]
pub(crate) struct Grid {
    /// How many of the filtered items are shown (`LoadNextBatch`).
    pub loaded_count: usize,
    pub columns: usize,
    thumbs: HashMap<i64, Thumb>,
    queue: VecDeque<(i64, PathBuf, u32, u32)>,
    in_flight: usize,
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

/// Decodes a thumbnail that fits `width` x `height` pixels, as a GPUI image.
fn load_thumbnail(path: &std::path::Path, width: u32, height: u32) -> anyhow::Result<(Arc<RenderImage>, u32, u32)> {
    let img = image::open(path)?;
    let img = if img.width() > width || img.height() > height { img.thumbnail(width, height) } else { img };
    let mut rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    for px in rgba.pixels_mut() {
        px.0.swap(0, 2);
    }
    Ok((Arc::new(RenderImage::new([image::Frame::new(rgba)])), w, h))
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

    /// Queues the thumbnail of an item and starts loading if fewer than `MAX_LOADS` are loading.
    fn request_thumbnail(&mut self, item: &HistoryItem, width: u32, height: u32, cx: &mut Context<Self>) {
        let Some(grid) = self.grid.as_mut() else { return };
        if grid.thumbs.contains_key(&item.id) {
            return;
        }
        grid.thumbs.insert(item.id, Thumb::Loading);
        grid.queue.push_back((item.id, PathBuf::from(&item.file_path), width, height));
        self.pump_thumbnails(cx);
    }

    fn pump_thumbnails(&mut self, cx: &mut Context<Self>) {
        let Some(grid) = self.grid.as_mut() else { return };
        while grid.in_flight < MAX_LOADS {
            let Some((id, path, w, h)) = grid.queue.pop_front() else { break };
            // Items scrolled out of view before their turn are loaded when they come back.
            if !grid.visible.contains(&id) {
                grid.thumbs.remove(&id);
                continue;
            }
            grid.in_flight += 1;
            let task = cx.background_executor().spawn(async move {
                if is_video(&path.to_string_lossy()) {
                    return Err(anyhow::anyhow!("video thumbnails are not supported"));
                }
                load_thumbnail(&path, w, h)
            });
            cx.spawn(async move |this, cx| {
                let result = task.await;
                let _ = this.update(cx, |this, cx| {
                    if let Some(grid) = this.grid.as_mut() {
                        grid.in_flight -= 1;
                        if grid.thumbs.contains_key(&id) {
                            let thumb = match result {
                                Ok((img, w, h)) => Thumb::Ready(img, w as f32, h as f32),
                                Err(_) => Thumb::Failed,
                            };
                            grid.thumbs.insert(id, thumb);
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
        } else if modifiers.control || modifiers.platform {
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

    fn cards(&mut self, range: std::ops::Range<usize>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let p = Theme::get(cx).palette.clone();
        let settings = self.image_settings();
        let (tw, th) = (settings.thumbnail_size.width.max(32) as f32, settings.thumbnail_size.height.max(32) as f32);
        let header = settings.thumbnail_header_position;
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
            let mut line = div().flex();
            for index in row * columns..((row + 1) * columns).min(loaded) {
                let item = self.items[self.filtered[index]].clone();
                visible.insert(item.id);
                if is_image(&item.file_path) && file_exists(&item.file_path) {
                    self.request_thumbnail(&item, (tw * scale) as u32, (th * scale) as u32, cx);
                }
                let selected = self.selection.contains(&item.id);
                let thumb = self.grid.as_ref().and_then(|g| g.thumbs.get(&item.id));
                let video = is_video(&item.file_path);
                let mut frame = div().w(px(tw)).h(px(th)).relative().overflow_hidden().rounded(px(4.0)).bg(hsla(p.background_panel)).flex().items_center().justify_center();
                frame = match thumb {
                    // `Stretch="Uniform" StretchDirection="DownOnly"`.
                    Some(Thumb::Ready(img, w, h)) => {
                        let (w, h) = (w / scale, h / scale);
                        let fit = (tw / w).min(th / h).min(1.0);
                        frame.child(gpui::img(gpui::ImageSource::Render(img.clone())).w(px(w * fit)).h(px(h * fit)).object_fit(gpui::ObjectFit::Fill))
                    }
                    other => {
                        let loading = matches!(other, Some(Thumb::Loading));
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
                if item.favorite() {
                    frame = frame.child(div().absolute().top(px(6.0)).right(px(6.0)).child(icon(i::STAR, 14.0, p.accent_icon)));
                }
                let name = || {
                    div()
                        .w(px(tw))
                        .h(px(18.0))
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
                let card = Self::native_drag_source(div().id(("card", index)), cx)
                    .m(px(4.0))
                    .p(px(4.0))
                    .rounded(px(6.0))
                    .border_1()
                    .border_color(hsla(if selected { p.accent_border } else { p.border }))
                    .bg(hsla(if selected { p.control_background_hover } else { p.control_background }))
                    .hover(move |s| s.bg(hover_bg).border_color(accent_border))
                    .cursor_pointer()
                    .flex()
                    .flex_col()
                    .gap(px(3.0))
                    .when(header == HeaderPosition::Top, |d| d.child(name()))
                    .child(frame)
                    .when(header == HeaderPosition::Bottom, |d| d.child(name()))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                            window.focus(&this.focus, cx);
                            this.popup = None;
                            if let Some(g) = this.grid.as_mut() {
                                g.suppress_open = e.modifiers.control || e.modifiers.shift || e.modifiers.platform;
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
                            window.focus(&this.focus, cx);
                            let id = this.items[this.filtered[index]].id;
                            if !this.selection.contains(&id) {
                                this.select_card(index, Modifiers::default(), cx);
                            }
                            this.open_context_menu(e.position, cx);
                        }),
                    );
                line = line.child(card);
            }
            out.push(line.into_any_element());
        }
        if let Some(grid) = self.grid.as_mut() {
            grid.visible = visible;
        }
        self.trim_thumbnails();
        out
    }

    /// The Image history window's content: the toolbar and the thumbnail grid.
    pub(crate) fn image_layout(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p = Theme::get(cx).palette.clone();
        self.scale_factor = window.scale_factor();
        let settings = self.image_settings();
        let tw = settings.thumbnail_size.width.max(32) as f32;
        // The grid is inside the window's 6px margin; a card is the thumbnail plus its chrome.
        let width = f32::from(window.viewport_size().width) - 12.0;
        let columns = ((width / (tw + CARD_CHROME)).floor() as usize).max(1);
        let loaded = match self.grid.as_mut() {
            Some(g) => {
                g.columns = columns;
                g.loaded_count
            }
            None => 0,
        };
        let rows = loaded.div_ceil(columns);
        let list = uniform_list("image-history", rows, cx.processor(|this, range, _, cx| this.cards(range, cx))).track_scroll(&self.scroll).size_full();
        let empty_text = if self.items.is_empty() { tr(s::HistoryWindows_No_image_history_items) } else { tr(s::ImageHistoryWindow_NoItemsMatchCurrentFilter) };
        let empty = self.loaded && self.filtered.is_empty();
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(div().px(px(10.0)).child(self.toolbar(cx)))
            .child(
                div()
                    .id("image-grid")
                    .flex_1()
                    .min_h_0()
                    .m(px(6.0))
                    .relative()
                    .child(list)
                    .child(Scrollbar::vertical(&self.scroll))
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
}
