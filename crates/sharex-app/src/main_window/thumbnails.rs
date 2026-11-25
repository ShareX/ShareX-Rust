//! The task thumbnail view (`TaskViewMode.ThumbnailView`): the `ThumbnailList` of `MainWindow.axaml`, with
//! `ThumbnailItemViewModel`, `ThumbnailRowViewModel` and the thumbnail handlers of `MainWindow.axaml.cs`.
//!
//! Cards are grouped into rows of as many as fit, and only the rows on screen are built, as in the reference. The
//! thumbnails are decoded off the UI thread, at the window's pixel density, and an animated GIF or WebP plays while
//! the pointer is over its thumbnail. A video file shows the system's thumbnail of it with a play icon over it, on
//! Windows, where the shell makes one.

use super::MainWindow;
use crate::state::AppState;
use crate::tasks::TaskItem;
use gpui::component::scroll::Scrollbar;
use gpui::{
    canvas, div, img, prelude::FluentBuilder, px, uniform_list, AnyElement, App, Context, ImageSource, InteractiveElement, IntoElement,
    KeyDownEvent, MouseButton, MouseDownEvent, ObjectFit, ParentElement, RenderImage, ScrollStrategy, StatefulInteractiveElement, Styled,
    StyledImage, Window,
};
use sharex_core::drawing::DSize;
use sharex_core::files::{is_image_file, is_text_file, is_video_file};
use sharex_core::{TaskStatus, ThumbnailTitleLocation, ThumbnailViewClickAction};
use sharex_icons::app as i;
use sharex_l10n::{main as m, tr};
use sharex_theme::Rgba8;
use sharex_ui::{hsla, icon, Theme};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// `ThumbnailItemViewModel.Width` and `Height`: the thumbnail is at least 96 x 72.
const MIN_WIDTH: i32 = 96;
const MIN_HEIGHT: i32 = 72;
/// `ItemsControl#ThumbnailList Margin="6"`.
const LIST_MARGIN: f32 = 6.0;
/// `Border.thumbnail-card`: margin 4, border 1, padding 4.
const CARD_MARGIN: f32 = 4.0;
const CARD_BORDER: f32 = 1.0;
const CARD_PADDING: f32 = 4.0;
/// `StackPanel Spacing="3"` between the title and the thumbnail.
const TITLE_SPACING: f32 = 3.0;
/// A 13px single-line `TextBlock` is 18px high: Avalonia rounds the line height up to whole pixels.
const TITLE_HEIGHT: f32 = 18.0;
/// `AnimatedImagePreview`: frame delays under 20 ms play at 100 ms, as browsers do.
const MIN_FRAME_MS: u32 = 20;
const DEFAULT_FRAME_MS: u32 = 100;

/// `ShowPlayIcon`'s circle: 50 x 50, `#B8181818`, corner radius 25, with an 18px `#A9A9A9` play icon in it.
const PLAY_ICON_SIZE: f32 = 50.0;
const PLAY_ICON_BACKGROUND: u32 = 0xB8181818;
const PLAY_GLYPH_SIZE: f32 = 18.0;
const PLAY_GLYPH_COLOR: u32 = 0xFFA9A9A9;

/// The thumbnail size in layout pixels (`ThumbnailItemViewModel.Width` and `Height`).
pub(super) fn thumbnail_size(size: DSize) -> (u32, u32) {
    (size.width.max(MIN_WIDTH) as u32, size.height.max(MIN_HEIGHT) as u32)
}

/// How many cards fit in a row (`UpdateThumbnailColumns`): the card's width plus its margin, border and padding on
/// both sides, each rounded to device pixels as layout rounding does, so the last card of a row is never cut off.
pub(super) fn columns(available_width: f32, thumbnail_width: u32, scale: f32) -> usize {
    let scale = if scale > 0.0 { scale } else { 1.0 };
    let round = |v: f32| (v * scale).round() / scale;
    let card = round(thumbnail_width as f32) + 2.0 * (round(CARD_MARGIN) + round(CARD_BORDER) + round(CARD_PADDING));
    (((available_width + 0.001) / card).floor() as usize).max(1)
}

/// The card's title (`ThumbnailItemViewModel.Title`): the file name, else the name in the file path, else "Untitled
/// task".
pub(super) fn title(task: &TaskItem) -> String {
    if !task.file_name.is_empty() {
        return task.file_name.clone();
    }
    match &task.file_path {
        Some(path) => path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
        None => tr(m::ThumbnailItemViewModel_UntitledTask).to_string(),
    }
}

/// `UploadResult.ToString`: the shortened URL, else the URL.
fn result_url(task: &TaskItem) -> Option<&str> {
    [&task.shortened_url, &task.url].into_iter().flatten().map(String::as_str).find(|u| !u.is_empty())
}

/// The title's tooltip (`ThumbnailItemViewModel.Details`, `TaskInfo.ToString`): the result URL, else the file path.
pub(super) fn details(task: &TaskItem) -> String {
    match result_url(task) {
        Some(url) => url.to_string(),
        None => task.file_path.as_ref().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default(),
    }
}

/// The icon shown while a task has no thumbnail (`GetPlaceholderIcon`), from the file path or, without one, the
/// file name.
pub(super) fn placeholder_icon(task: &TaskItem) -> &'static str {
    let name = task.file_path.clone().unwrap_or_else(|| PathBuf::from(&task.file_name));
    if name.as_os_str().is_empty() {
        i::FILE
    } else if is_video_file(&name) {
        i::FILE_VIDEO
    } else if is_text_file(&name) {
        i::FILE_TEXT
    } else if is_image_file(&name) {
        i::FILE_IMAGE
    } else {
        i::FILE
    }
}

/// `ShowPlayIcon`: a video task's thumbnail has a play icon over it, by the file path or, without one, the file name
/// (`IsVideo`).
pub(super) fn show_play_icon(task: &TaskItem, has_thumbnail: bool) -> bool {
    has_thumbnail && is_video_file(task.file_path.as_deref().unwrap_or(Path::new(&task.file_name)))
}

/// Where the play icon's circle goes in a `tw` x `th` thumbnail: centred on whole device pixels.
pub(super) fn play_icon_origin(tw: u32, th: u32, scale: f32) -> (f32, f32) {
    (centered_offset(tw as f32, PLAY_ICON_SIZE, scale), centered_offset(th as f32, PLAY_ICON_SIZE, scale))
}

/// `WorkerTask.IsWorking`.
fn is_working(status: TaskStatus) -> bool {
    matches!(status, TaskStatus::Preparing | TaskStatus::Working | TaskStatus::Stopping)
}

/// The upload progress from 0 to 1 while it is shown (`IsProgressVisible`: working, with progress reported).
pub(super) fn progress(task: &TaskItem) -> Option<f32> {
    let p = task.progress.as_ref().filter(|_| is_working(task.status))?;
    Some((p.percentage() / 100.0).clamp(0.0, 1.0) as f32)
}

/// What a click on a card does (`ExecuteThumbnailClick`).
#[derive(Clone, Debug, PartialEq)]
pub(super) enum ClickCommand {
    /// `ShowImagesInViewer`. The image viewer (TL-28) is not ported, so the image opens in its application.
    ShowImage(PathBuf),
    OpenFile(PathBuf),
    OpenFolder(PathBuf),
    OpenUrl(String),
    EditImage(PathBuf),
}

impl ClickCommand {
    pub(super) fn run(self, cx: &mut App) {
        match self {
            ClickCommand::ShowImage(path) | ClickCommand::OpenFile(path) => sharex_core::shell::open_path(&path),
            ClickCommand::OpenFolder(path) => sharex_core::shell::show_in_explorer(&path),
            ClickCommand::OpenUrl(url) => sharex_core::shell::open_url(&url),
            ClickCommand::EditImage(path) => crate::jobs::annotate_image_from_file(&path, cx),
        }
    }
}

/// The task's file path, when it has a non-empty one.
fn file_path(task: &TaskItem) -> Option<&Path> {
    task.file_path.as_deref().filter(|p| !p.as_os_str().is_empty())
}

/// The command a click on the card runs for `action` (`ExecuteThumbnailClick`). `exists` checks a file on disk.
pub(super) fn click_command(action: ThumbnailViewClickAction, task: &TaskItem, exists: impl Fn(&Path) -> bool) -> Option<ClickCommand> {
    let path = file_path(task);
    let existing = path.filter(|p| exists(p));
    let existing_image = existing.filter(|p| is_image_file(p));
    match action {
        ThumbnailViewClickAction::Default => existing.map(|p| if is_image_file(p) { ClickCommand::ShowImage(p.into()) } else { ClickCommand::OpenFile(p.into()) }),
        ThumbnailViewClickAction::OpenImageViewer => existing_image.map(|p| ClickCommand::ShowImage(p.into())),
        ThumbnailViewClickAction::OpenFile => path.map(|p| ClickCommand::OpenFile(p.into())),
        ThumbnailViewClickAction::OpenFolder => path.map(|p| ClickCommand::OpenFolder(p.into())),
        ThumbnailViewClickAction::OpenURL => result_url(task).map(|u| ClickCommand::OpenUrl(u.to_string())),
        ThumbnailViewClickAction::EditImage => existing_image.map(|p| ClickCommand::EditImage(p.into())),
        ThumbnailViewClickAction::Select => None,
    }
}

/// Whether the thumbnail shows the hand cursor (`ThumbnailItemViewModel.IsClickable`).
pub(super) fn is_clickable(action: ThumbnailViewClickAction, task: &TaskItem, exists: impl Fn(&Path) -> bool) -> bool {
    let path = file_path(task);
    let existing = path.filter(|p| exists(p));
    match action {
        ThumbnailViewClickAction::Default | ThumbnailViewClickAction::OpenFile => existing.is_some(),
        ThumbnailViewClickAction::OpenImageViewer | ThumbnailViewClickAction::EditImage => existing.is_some_and(is_image_file),
        ThumbnailViewClickAction::OpenFolder => path.is_some(),
        ThumbnailViewClickAction::OpenURL => result_url(task).is_some_and(|u| !u.trim().is_empty()),
        ThumbnailViewClickAction::Select => false,
    }
}

/// What a click on the title opens (`OnThumbnailTitlePointerReleased`): the URL, else the file.
pub(super) fn title_command(task: &TaskItem) -> Option<ClickCommand> {
    match result_url(task) {
        Some(url) => Some(ClickCommand::OpenUrl(url.to_string())),
        None => file_path(task).map(|p| ClickCommand::OpenFile(p.into())),
    }
}

/// The keys that move the selection in the thumbnail view (`TryMoveListSelection`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum NavKey {
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
}

impl NavKey {
    fn from_key(key: &str) -> Option<NavKey> {
        Some(match key {
            "left" => NavKey::Left,
            "right" => NavKey::Right,
            "up" => NavKey::Up,
            "down" => NavKey::Down,
            "home" => NavKey::Home,
            "end" => NavKey::End,
            _ => return None,
        })
    }
}

/// The selected tasks, in the order they were selected (`_selectionOrder`), and the anchor of Shift ranges
/// (`_selectionAnchor`). The last selected task is the focused one.
#[derive(Default, Debug)]
struct Selection {
    order: Vec<u64>,
    anchor: Option<u64>,
}

impl Selection {
    pub(super) fn is_selected(&self, id: u64) -> bool {
        self.order.contains(&id)
    }

    /// The selected tasks, in selection order (`GetSelectedItems`).
    #[cfg_attr(not(test), allow(dead_code))]
    pub(super) fn selected(&self) -> &[u64] {
        &self.order
    }

    /// Forgets the tasks that are no longer listed (`OnTaskRemoved`).
    pub(super) fn retain(&mut self, ids: &HashSet<u64>) {
        self.order.retain(|id| ids.contains(id));
        if self.anchor.is_some_and(|a| !ids.contains(&a)) {
            self.anchor = None;
        }
    }

    fn set(&mut self, id: u64, selected: bool) {
        self.order.retain(|&x| x != id);
        if selected {
            self.order.push(id);
        }
    }

    /// `ClearSelection`: the anchor stays.
    fn clear(&mut self) {
        self.order.clear();
    }

    fn select_only(&mut self, id: u64) {
        self.clear();
        self.set(id, true);
        self.anchor = Some(id);
    }

    /// Selects `from` to `to` in display order, keeping what is already selected in its place.
    fn select_range(&mut self, items: &[u64], from: usize, to: usize) {
        let step: isize = if to >= from { 1 } else { -1 };
        let mut i = from as isize;
        loop {
            let id = items[i as usize];
            if !self.is_selected(id) {
                self.order.push(id);
            }
            if i == to as isize {
                break;
            }
            i += step;
        }
    }

    /// A left press on the card at `index` (`OnThumbnailPointerPressed`): Shift selects from the anchor (adding to
    /// the selection with Ctrl), Ctrl toggles the card, and a plain press selects only it.
    pub(super) fn press(&mut self, items: &[u64], index: usize, ctrl: bool, shift: bool) {
        let Some(&id) = items.get(index) else { return };
        let anchor = self.anchor.and_then(|a| items.iter().position(|&x| x == a));
        match anchor {
            Some(anchor) if shift => {
                if !ctrl {
                    self.clear();
                }
                self.select_range(items, anchor, index);
            }
            _ if ctrl => {
                let selected = self.is_selected(id);
                self.set(id, !selected);
                self.anchor = Some(id);
            }
            _ => self.select_only(id),
        }
    }

    /// A right press on a card keeps the selection when the card is in it, else selects only the card.
    pub(super) fn right_press(&mut self, id: u64) {
        if !self.is_selected(id) {
            self.select_only(id);
        }
    }

    /// A press on the empty area clears the selection and the anchor (`OnMainContentPointerPressed`).
    pub(super) fn press_empty(&mut self) {
        self.clear();
        self.anchor = None;
    }

    /// Moves the selection with a key (`TryMoveListSelection` in the thumbnail view, where Up and Down move by one
    /// like Left and Right); Shift extends it from the anchor. Returns the index of the newly focused card.
    pub(super) fn move_key(&mut self, items: &[u64], key: NavKey, extend: bool) -> Option<usize> {
        let count = items.len() as isize;
        if count == 0 {
            return None;
        }
        let current = self.order.last().and_then(|f| items.iter().position(|x| x == f)).map_or(-1, |i| i as isize);
        let target = match key {
            NavKey::Up | NavKey::Left => {
                if current < 0 {
                    count - 1
                } else {
                    current - 1
                }
            }
            NavKey::Down | NavKey::Right => current + 1,
            NavKey::Home => 0,
            NavKey::End => count - 1,
        }
        .clamp(0, count - 1) as usize;
        let anchor = self.anchor.and_then(|a| items.iter().position(|&x| x == a));
        match anchor {
            Some(anchor) if extend => {
                self.clear();
                self.select_range(items, anchor, target);
                // Keep the moving end last so the next key press continues from it.
                self.set(items[target], true);
            }
            _ => self.select_only(items[target]),
        }
        Some(target)
    }
}

/// The size `BitmapConversionHelpers.CreatePreview` makes of an image in memory: within `max_w` x `max_h` with the
/// image's aspect ratio, never larger than the image, rounded half to even as .NET's `Math.Round`.
pub(super) fn preview_size(width: u32, height: u32, max_w: u32, max_h: u32) -> (u32, u32) {
    if width == 0 || height == 0 {
        return (1, 1);
    }
    let scale = (max_w as f64 / width as f64).min(max_h as f64 / height as f64).min(1.0);
    (((width as f64 * scale).round_ties_even() as u32).max(1), ((height as f64 * scale).round_ties_even() as u32).max(1))
}

/// The size `DecodeToFit` decodes an image file to: the side that fills the box (never larger than the image), and
/// the other side from the aspect ratio, truncated as Avalonia's `Bitmap.DecodeToWidth` and `DecodeToHeight` do.
pub(super) fn decode_size(width: u32, height: u32, max_w: u32, max_h: u32) -> (u32, u32) {
    if width == 0 || height == 0 {
        return (max_w.min(width).max(1), 1);
    }
    if width as u64 * max_h as u64 > height as u64 * max_w as u64 {
        let w = max_w.min(width);
        (w.max(1), ((height as f64 / width as f64 * w as f64) as u32).max(1))
    } else {
        let h = max_h.min(height);
        (((width as f64 / height as f64 * h as f64) as u32).max(1), h.max(1))
    }
}

/// Resizes an image to `w` x `h` when it isn't that size already.
fn resized(image: &image::RgbaImage, w: u32, h: u32) -> image::RgbaImage {
    if (w, h) == image.dimensions() {
        image.clone()
    } else {
        image::imageops::thumbnail(image, w, h)
    }
}

/// The size an image is shown at in a `width` x `height` box with `Stretch="Uniform"`: as large as fits, scaled up
/// too.
pub(super) fn uniform_size(image_w: u32, image_h: u32, width: f32, height: f32) -> (f32, f32) {
    if image_w == 0 || image_h == 0 {
        return (width, height);
    }
    let scale = (width / image_w as f32).min(height / image_h as f32);
    (image_w as f32 * scale, image_h as f32 * scale)
}

/// An RGBA image as a GPUI image (GPUI takes BGRA).
fn to_render_image(mut rgba: image::RgbaImage) -> Arc<RenderImage> {
    for px in rgba.pixels_mut() {
        px.0.swap(0, 2);
    }
    Arc::new(RenderImage::new([image::Frame::new(rgba)]))
}

/// What a thumbnail is made from: the task's image in memory, its image file, or the shell's thumbnail of its video
/// file.
#[derive(Clone, PartialEq)]
enum Source {
    Image(usize),
    File(PathBuf),
    Shell(PathBuf),
}

enum Thumb {
    Loading,
    Ready(Arc<RenderImage>, u32, u32),
    Failed,
}

struct Entry {
    source: Source,
    size: (u32, u32),
    thumb: Thumb,
}

/// The decoded thumbnails, by task, and the GPU images to release.
#[derive(Default)]
struct Thumbnails {
    entries: HashMap<u64, Entry>,
    stale: Vec<Arc<RenderImage>>,
}

/// The state of the thumbnail view.
#[derive(Default)]
pub(super) struct ThumbnailView {
    images: Thumbnails,
    selection: Selection,
    hover: Option<Hover>,
    /// Ctrl or Shift was held when the card was pressed, so releasing it runs no click action
    /// (`_suppressThumbnailClickAction`).
    suppress_click: bool,
    /// The previous click ran no action because Ctrl or Shift was held, so a plain click right after it is not the
    /// second click of a double-click that already ran.
    last_click_suppressed: bool,
    /// The card the arrow keys moved the focus to, which shows the focus adorner until a pointer press.
    keyboard_focus: Option<u64>,
    scroll: gpui::UniformListScrollHandle,
    /// The view's width, measured on the last frame.
    width: Option<f32>,
    columns: usize,
}

impl Thumbnails {
    fn release(&mut self, entry: Entry) {
        if let Thumb::Ready(image, _, _) = entry.thumb {
            self.stale.push(image);
        }
    }

    /// Drops the thumbnails of tasks that are no longer listed.
    fn retain(&mut self, ids: &HashSet<u64>) {
        let gone: Vec<u64> = self.entries.keys().filter(|id| !ids.contains(id)).copied().collect();
        for id in gone {
            if let Some(entry) = self.entries.remove(&id) {
                self.release(entry);
            }
        }
    }
}

/// An animated image playing over its thumbnail while the pointer is on it (`StartHoverAnimation`).
struct Hover {
    id: u64,
    frame: Option<Arc<RenderImage>>,
    /// Set when the card is painted. A card scrolled out of the list is dropped without a hover exit, so a frame
    /// that doesn't paint it stops the animation (`OnThumbnailPreviewDetached`).
    painted: std::rc::Rc<std::cell::Cell<bool>>,
    _task: gpui::Task<()>,
}

/// Whether the file is in a format that can be animated, by extension (`AnimatedImagePreview.CanBeAnimated`).
fn can_be_animated(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("gif") || e.eq_ignore_ascii_case("webp"))
}

type FrameIter = Box<dyn Iterator<Item = image::ImageResult<image::Frame>>>;

/// The frames of an animated GIF or WebP, by the file's content: the extension only says it may be animated.
fn open_frames(path: &Path) -> anyhow::Result<FrameIter> {
    use image::AnimationDecoder;
    use std::io::{Read, Seek};
    let mut reader = std::io::BufReader::new(std::fs::File::open(path)?);
    let mut head = [0u8; 16];
    let n = reader.read(&mut head)?;
    reader.rewind()?;
    let format = image::guess_format(&head[..n])?;
    Ok(if format == image::ImageFormat::Gif {
        Box::new(image::codecs::gif::GifDecoder::new(reader)?.into_frames())
    } else {
        anyhow::ensure!(format == image::ImageFormat::WebP, "not a GIF or WebP");
        let decoder = image::codecs::webp::WebPDecoder::new(reader)?;
        if !decoder.has_animation() {
            anyhow::bail!("not animated");
        }
        Box::new(decoder.into_frames())
    })
}

/// How long a frame shows, in milliseconds.
fn frame_duration(frame: &image::Frame) -> u32 {
    let (numer, denom) = frame.delay().numer_denom_ms();
    let ms = numer.checked_div(denom).unwrap_or(0);
    if ms < MIN_FRAME_MS {
        DEFAULT_FRAME_MS
    } else {
        ms
    }
}

/// Decodes the frames of an animated image one at a time, scaled to fit `max_size`, and sends each with how long it
/// shows, looping, until the receiver is dropped. The channel queues one frame and a blocked send holds the next, so
/// this decodes at most two frames ahead, and a send that finds the channel closed ends it as soon as the hover does. A file with a single frame sends nothing (`AnimatedImagePreview.PlayAsync`).
fn play_animation(path: PathBuf, max_size: u32, tx: async_channel::Sender<(Arc<RenderImage>, u32)>) {
    let send = |image: image::RgbaImage, ms: u32| {
        let (w, h) = preview_size(image.width(), image.height(), max_size, max_size);
        let image = if (w, h) == image.dimensions() { image } else { image::imageops::resize(&image, w, h, image::imageops::FilterType::Triangle) };
        tx.send_blocking((to_render_image(image), ms)).is_ok()
    };
    loop {
        let Ok(frames) = open_frames(&path) else { return };
        let mut count = 0;
        let mut first = None;
        for frame in frames {
            let Ok(frame) = frame else { return };
            count += 1;
            let ms = frame_duration(&frame);
            let image = frame.into_buffer();
            if count == 1 {
                first = Some((image, ms));
                continue;
            }
            if let Some((image, ms)) = first.take()
                && !send(image, ms)
            {
                return;
            }
            if !send(image, ms) {
                return;
            }
        }
        if count < 2 {
            return;
        }
    }
}

impl MainWindow {
    /// The task ids in display order: the most recent first, as `AddTask` inserts each new task at the top.
    fn ordered_ids(cx: &App) -> Vec<u64> {
        AppState::get(cx).tasks.iter().rev().map(|t| t.id).collect()
    }

    /// The thumbnail of a task, at `pixels` device pixels, starting to decode it when there is none yet.
    fn task_thumbnail(&mut self, task: &TaskItem, pixels: (u32, u32), cx: &mut Context<Self>) -> Option<(Arc<RenderImage>, u32, u32)> {
        let source = match (&task.file_path, &task.image) {
            // `Refresh`: the image file on disk, once there is one, or the shell's thumbnail of a video file.
            (Some(path), _) if is_image_file(path) && path.is_file() => Source::File(path.clone()),
            (Some(path), _) if is_video_file(path) && path.is_file() => Source::Shell(path.clone()),
            // `RefreshFromOwnedImage`: the image in memory until then.
            (_, Some(image)) => Source::Image(Arc::as_ptr(image) as usize),
            _ => {
                if let Some(entry) = self.thumbnails.images.entries.remove(&task.id) {
                    self.thumbnails.images.release(entry);
                }
                return None;
            }
        };
        if let Some(entry) = self.thumbnails.images.entries.get(&task.id)
            && entry.source == source
            && entry.size == pixels
        {
            return match &entry.thumb {
                Thumb::Ready(image, w, h) => Some((image.clone(), *w, *h)),
                Thumb::Loading | Thumb::Failed => None,
            };
        }
        // A new source or size: the old thumbnail shows until the new one is ready, as `Thumbnail` is only replaced
        // when the decode finishes.
        let previous = self.thumbnails.images.entries.remove(&task.id).and_then(|e| match e.thumb {
            Thumb::Ready(image, w, h) => Some((image, w, h)),
            _ => None,
        });
        let thumb = match &previous {
            Some((image, w, h)) => Thumb::Ready(image.clone(), *w, *h),
            None => Thumb::Loading,
        };
        self.thumbnails.images.entries.insert(task.id, Entry { source: source.clone(), size: pixels, thumb });
        let (id, image, (max_w, max_h)) = (task.id, task.image.clone(), pixels);
        let decode = cx.background_executor().spawn(async move {
            let rgba = match (&source, image) {
                (Source::File(path), _) => {
                    // By its content: a file saved with another extension keeps the encoder's format.
                    let decoded = sharex_imaging::load_image(path)?;
                    let (w, h) = decode_size(decoded.width(), decoded.height(), max_w, max_h);
                    resized(&decoded, w, h)
                }
                // `GetFileThumbnail` at the box's pixel size, then `CreatePreview` (the shell may return a larger one).
                (Source::Shell(path), _) => {
                    let thumbnail = sharex_ui::file_thumbnail(path, max_w, max_h).ok_or_else(|| anyhow::anyhow!("no shell thumbnail"))?;
                    let (w, h) = preview_size(thumbnail.width(), thumbnail.height(), max_w, max_h);
                    resized(&thumbnail, w, h)
                }
                (Source::Image(_), Some(image)) => {
                    let (w, h) = preview_size(image.width(), image.height(), max_w, max_h);
                    resized(&image, w, h)
                }
                (Source::Image(_), None) => anyhow::bail!("no image"),
            };
            let (w, h) = rgba.dimensions();
            anyhow::Ok((source, to_render_image(rgba), w, h))
        });
        cx.spawn(async move |this, cx| {
            let result = decode.await;
            let _ = this.update(cx, |this, cx| {
                let Some(entry) = this.thumbnails.images.entries.get_mut(&id) else {
                    if let Ok((_, image, _, _)) = result {
                        this.thumbnails.images.stale.push(image);
                    }
                    return;
                };
                match result {
                    // Only when the task still wants this thumbnail.
                    Ok((source, image, w, h)) if entry.source == source && entry.size == (max_w, max_h) => {
                        if let Thumb::Ready(old, _, _) = std::mem::replace(&mut entry.thumb, Thumb::Ready(image, w, h)) {
                            this.thumbnails.images.stale.push(old);
                        }
                    }
                    Ok((_, image, _, _)) => this.thumbnails.images.stale.push(image),
                    Err(e) => {
                        log::debug!("task thumbnail: {e:#}");
                        if matches!(entry.thumb, Thumb::Loading) {
                            entry.thumb = Thumb::Failed;
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
        previous
    }

    /// Plays an animated GIF or WebP over the thumbnail of task `id` (`OnThumbnailPreviewPointerEntered`).
    fn start_hover(&mut self, id: u64, path: PathBuf, max_size: u32, cx: &mut Context<Self>) {
        self.stop_hover();
        let (tx, rx) = async_channel::bounded(1);
        std::thread::spawn(move || play_animation(path, max_size, tx));
        let task = cx.spawn(async move |this, cx| {
            while let Ok((frame, ms)) = rx.recv().await {
                let alive = this.update(cx, |this, cx| match this.thumbnails.hover.as_mut() {
                    Some(hover) if hover.id == id => {
                        if let Some(old) = hover.frame.replace(frame) {
                            this.thumbnails.images.stale.push(old);
                        }
                        cx.notify();
                    }
                    _ => this.thumbnails.images.stale.push(frame),
                });
                if alive.is_err() {
                    break;
                }
                // The frame shows for its delay; dropping this task (the hover ended) ends the wait and the decoder.
                cx.background_executor().timer(std::time::Duration::from_millis(ms as u64)).await;
            }
        });
        // The card was just painted: the pointer is on it.
        let painted = std::rc::Rc::new(std::cell::Cell::new(true));
        self.thumbnails.hover = Some(Hover { id, frame: None, painted, _task: task });
    }

    /// `StopHoverAnimation`: the still thumbnail shows again.
    fn stop_hover(&mut self) {
        if let Some(frame) = self.thumbnails.hover.take().and_then(|h| h.frame) {
            self.thumbnails.images.stale.push(frame);
        }
    }

    /// Drops what belonged to tasks that are no longer listed, and releases the GPU images no longer shown.
    pub(super) fn sync_tasks(&mut self, window: &mut Window, cx: &App) {
        let ids: HashSet<u64> = AppState::get(cx).tasks.iter().map(|t| t.id).collect();
        self.thumbnails.selection.retain(&ids);
        self.thumbnails.images.retain(&ids);
        // Gone from the list, or not painted in the last frame (scrolled away).
        if self.thumbnails.hover.as_ref().is_some_and(|h| !ids.contains(&h.id) || !h.painted.replace(false)) {
            self.stop_hover();
        }
        sharex_editor::surface::drop_images(window, self.thumbnails.images.stale.drain(..));
    }

    /// Arrow keys, Home and End while the thumbnail view has focus (`OnThumbnailPanelKeyDown`).
    fn thumbnail_key_down(&mut self, e: &KeyDownEvent, cx: &mut Context<Self>) {
        let k = &e.keystroke;
        // Cmd on macOS, as Ctrl elsewhere.
        if k.modifiers.control || k.modifiers.alt || k.modifiers.platform {
            return;
        }
        let Some(key) = NavKey::from_key(&k.key) else { return };
        let ids = Self::ordered_ids(cx);
        if let Some(index) = self.thumbnails.selection.move_key(&ids, key, k.modifiers.shift) {
            // `FocusTaskItem`: the card takes the keyboard focus, which shows its focus adorner.
            self.thumbnails.keyboard_focus = Some(ids[index]);
            self.thumbnails.scroll.scroll_to_item(index / self.thumbnails.columns.max(1), ScrollStrategy::Nearest);
            cx.stop_propagation();
            cx.notify();
        }
    }

    /// The thumbnail view: rows of cards with the title above or below the thumbnail.
    pub(super) fn thumbnail_view(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let config = &AppState::get(cx).config;
        let (tw, _) = thumbnail_size(config.thumbnail_size);
        let scale = window.scale_factor();
        // Until the view has been measured, the window less the navigation panel's minimum width.
        let width = self.thumbnails.width.unwrap_or_else(|| f32::from(window.viewport_size().width) - super::NAV_MIN_WIDTH - 3.0);
        self.thumbnails.columns = columns(width - 2.0 * LIST_MARGIN, tw, scale);
        let count = AppState::get(cx).tasks.len();
        let rows = count.div_ceil(self.thumbnails.columns);
        let entity = cx.entity();
        let list = uniform_list("thumbnail-rows", rows, cx.processor(|this, range, window, cx| this.thumbnail_rows(range, window, cx)))
            .track_scroll(&self.thumbnails.scroll)
            .p(px(LIST_MARGIN))
            .size_full();
        div()
            .id("thumbnail-panel")
            .size_full()
            .relative()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, _, cx| this.thumbnail_key_down(e, cx)))
            // `OnMainContentPointerPressed`: a press beside the cards clears the selection.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    window.focus(&this.focus, cx);
                    this.thumbnails.selection.press_empty();
                    this.thumbnails.keyboard_focus = None;
                    cx.notify();
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, _, window, cx| {
                    window.focus(&this.focus, cx);
                    this.thumbnails.keyboard_focus = None;
                    cx.notify();
                }),
            )
            .child(list)
            .child(Scrollbar::vertical(&self.thumbnails.scroll))
            // Measures the view, for the number of cards in a row (`OnThumbnailListSizeChanged`).
            .child(
                canvas(
                    move |bounds, _, cx| {
                        let width = f32::from(bounds.size.width);
                        entity.update(cx, |this, cx| {
                            if this.thumbnails.width.is_none_or(|w| (w - width).abs() > 0.01) {
                                this.thumbnails.width = Some(width);
                                cx.notify();
                            }
                        });
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            )
    }

    /// The rows in `range`, each with as many cards as fit (`UpdateThumbnailRows`).
    fn thumbnail_rows(&mut self, range: std::ops::Range<usize>, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let columns = self.thumbnails.columns.max(1);
        range
            .map(|row| {
                // Only the tasks of the rows on screen, newest first.
                let tasks = &AppState::get(cx).tasks;
                let cards: Vec<TaskItem> = (row * columns..((row + 1) * columns).min(tasks.len())).map(|index| tasks[tasks.len() - 1 - index].clone()).collect();
                let mut line = div().flex();
                for task in cards {
                    line = line.child(self.thumbnail_card(task, window, cx));
                }
                line.into_any_element()
            })
            .collect()
    }

    fn thumbnail_card(&mut self, task: TaskItem, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let p = Theme::get(cx).palette.clone();
        let config = &AppState::get(cx).config;
        let (tw, th) = thumbnail_size(config.thumbnail_size);
        let show_title = config.show_thumbnail_title;
        let title_location = config.thumbnail_title_location;
        let action = config.thumbnail_click_action;
        let id = task.id;
        let scale = window.scale_factor().max(1.0);
        let pixels = ((tw as f32 * scale).ceil() as u32, (th as f32 * scale).ceil() as u32);
        let still = self.task_thumbnail(&task, pixels, cx);
        let play_icon = show_play_icon(&task, still.is_some());
        let hover = self.thumbnails.hover.as_ref().filter(|h| h.id == id);
        let hover_frame = hover.and_then(|h| h.frame.clone());
        let hover_painted = hover.map(|h| h.painted.clone());
        let selected = self.thumbnails.selection.is_selected(id);
        let keyboard_focused = self.thumbnails.keyboard_focus == Some(id) && self.focus.is_focused(window);
        let clickable = is_clickable(action, &task, Path::is_file);
        let details = details(&task);
        let title_text = title(&task);

        let title_row = |id_suffix: &'static str| {
            let details = details.clone();
            let task = task.clone();
            div()
                .id((id_suffix, id as usize))
                .w(px(tw as f32))
                .h(px(TITLE_HEIGHT))
                .cursor_pointer()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .text_center()
                .font_weight(gpui::FontWeight::NORMAL)
                .text_color(hsla(p.text))
                .child(title_text.clone())
                .when(!details.is_empty(), |d| d.tooltip(move |window, cx| sharex_ui::tooltip::Tooltip::view(details.clone().into(), window, cx)))
                // `OnThumbnailTitlePointerPressed`: the press is the title's, so it neither selects nor drags the card.
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(move |e, _, cx| {
                    cx.stop_propagation();
                    // Once per click, as the card's click action.
                    if e.click_count() > 1 {
                        return;
                    }
                    if let Some(command) = title_command(&task) {
                        command.run(cx);
                    }
                })
        };

        let mut preview = div()
            .id(("thumbnail-preview", id as usize))
            .relative()
            .w(px(tw as f32))
            .h(px(th as f32))
            .bg(hsla(p.background_panel))
            .rounded(px(4.0))
            .overflow_hidden()
            .flex()
            .items_center()
            .justify_center()
            .when(clickable, |d| d.cursor_pointer());
        // Marks the hovered card as painted; the list's measuring pass lays a row out without painting it.
        if let Some(painted) = hover_painted {
            preview = preview.child(canvas(move |_, _, _| painted.set(true), |_, _, _, _| {}).absolute().size_0());
        }
        let hover_frame = hover_frame.map(|f| {
            let s = f.size(0);
            (f, s.width.0 as u32, s.height.0 as u32)
        });
        // The GIF's frame hides the still thumbnail (`ShowStillThumbnail`), so it doesn't show through.
        preview = match hover_frame.or(still) {
            Some((image, w, h)) => preview.child(shown_image(image, w, h, tw, th, window.scale_factor())),
            // `PlaceholderIcon` while there is no thumbnail.
            None => preview.child(icon(placeholder_icon(&task), 42.0, p.text).opacity(0.45)),
        };
        let (play_x, play_y) = play_icon_origin(tw, th, window.scale_factor());
        preview = preview.when(play_icon, |d| {
            d.child(
                div()
                    .absolute()
                    .left(px(play_x))
                    .top(px(play_y))
                    .size(px(PLAY_ICON_SIZE))
                    .rounded(px(PLAY_ICON_SIZE / 2.0))
                    .bg(hsla(Rgba8::argb(PLAY_ICON_BACKGROUND)))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icon(i::PLAY, PLAY_GLYPH_SIZE, Rgba8::argb(PLAY_GLYPH_COLOR))),
            )
        });
        preview = preview
            // `IsFailed`: a warning badge in the top-right corner. Its icon has the window's inherited `FontSize`, 14
            // (only text blocks get the theme's 13).
            .when(task.status == TaskStatus::Failed, |d| {
                d.child(
                    div()
                        .absolute()
                        .top(px(5.0))
                        .right(px(5.0))
                        .px(px(6.0))
                        .py(px(3.0))
                        .rounded(px(4.0))
                        .bg(hsla(Rgba8::argb(0xC8B91C1C)))
                        .child(icon(i::WARNING, 14.0, Rgba8::WHITE)),
                )
            })
            // `IsProgressVisible`: a 5px Fluent `ProgressBar` along the bottom: the track in
            // `SystemControlBackgroundBaseLowBrush`, the bar in the accent colour (`SystemControlHighlightAccentBrush`),
            // both with the 3px `ControlCornerRadius`.
            .when_some(progress(&task), |d, fraction| {
                let track = if p.is_dark() { Rgba8::argb(0x33FFFFFF) } else { Rgba8::argb(0x33000000) };
                d.child(
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .bottom_0()
                        .h(px(5.0))
                        .rounded(px(3.0))
                        .bg(hsla(track))
                        .overflow_hidden()
                        .child(div().h_full().w(gpui::relative(fraction)).rounded(px(3.0)).bg(hsla(p.accent_start))),
                )
            });
        if let Some(path) = task.file_path.clone().filter(|p| can_be_animated(p)) {
            let max_size = tw.max(th) * 2;
            preview = preview.on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                if *hovered {
                    if path.is_file() {
                        this.start_hover(id, path.clone(), max_size, cx);
                    }
                } else if this.thumbnails.hover.as_ref().is_some_and(|h| h.id == id) {
                    this.stop_hover();
                    cx.notify();
                }
            }));
        }

        let hover_bg = hsla(p.control_background_hover);
        let focus_border = hsla(focus_brushes(&p).0);
        let hover_border = if keyboard_focused { focus_border } else { hsla(p.accent_border) };
        let task_for_click = task.clone();
        div()
            .id(("task", id as usize))
            .relative()
            .m(px(CARD_MARGIN))
            .p(px(CARD_PADDING))
            .border_1()
            .rounded(px(6.0))
            // `Border.thumbnail-card.selected` and `:pointerover`.
            .bg(hsla(if selected { p.control_background_hover } else { p.control_background }))
            .border_color(hsla(if selected { p.accent_border } else { p.border }))
            .hover(move |s| s.bg(hover_bg).border_color(hover_border))
            .when(keyboard_focused, |d| d.rounded(px(0.0)).border_color(focus_border))
            .flex()
            .flex_col()
            .gap(px(TITLE_SPACING))
            .when(show_title && title_location == ThumbnailTitleLocation::Top, |d| d.child(title_row("title-top")))
            .child(preview)
            .when(show_title && title_location == ThumbnailTitleLocation::Bottom, |d| d.child(title_row("title-bottom")))
            .when(keyboard_focused, |d| d.child(focus_adorner(&p)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                    window.focus(&this.focus, cx);
                    // Cmd on macOS, as Ctrl elsewhere.
                    let ctrl = e.modifiers.control || e.modifiers.platform;
                    this.thumbnails.suppress_click = ctrl || e.modifiers.shift;
                    this.thumbnails.keyboard_focus = None;
                    // The card's place now: a task may have been added since the last frame.
                    let ids = Self::ordered_ids(cx);
                    if let Some(index) = ids.iter().position(|&x| x == id) {
                        this.thumbnails.selection.press(&ids, index, ctrl, e.modifiers.shift);
                    }
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                    window.focus(&this.focus, cx);
                    this.thumbnails.keyboard_focus = None;
                    this.thumbnails.selection.right_press(id);
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .on_click(cx.listener(move |this, e: &gpui::ClickEvent, _, cx| {
                let suppressed = this.thumbnails.suppress_click;
                let after_suppressed = std::mem::replace(&mut this.thumbnails.last_click_suppressed, suppressed);
                if suppressed {
                    return;
                }
                let action = AppState::get(cx).config.thumbnail_click_action;
                // The click action runs once per click, not again for the second click of a double-click.
                let command = match (action, e.click_count()) {
                    (ThumbnailViewClickAction::Select, 2) => click_command(ThumbnailViewClickAction::OpenFile, &task_for_click, Path::is_file),
                    (ThumbnailViewClickAction::Select, _) => None,
                    (action, 1) => click_command(action, &task_for_click, Path::is_file),
                    (action, _) if after_suppressed => click_command(action, &task_for_click, Path::is_file),
                    _ => None,
                };
                if let Some(command) = command {
                    command.run(cx);
                }
            }))
            .into_any_element()
    }
}

/// `SystemControlFocusVisualPrimaryBrush` and `SystemControlFocusVisualSecondaryBrush`, measured on the C# app in the
/// dark theme; the light ones are Fluent's light resources.
fn focus_brushes(p: &sharex_theme::Palette) -> (Rgba8, Rgba8) {
    if p.is_dark() {
        (Rgba8::rgb(0xFFFFFF), Rgba8::argb(0x99000000))
    } else {
        (Rgba8::rgb(0x000000), Rgba8::argb(0x99FFFFFF))
    }
}

/// The inside of Fluent's focus adorner on a card focused from the keyboard. The adorner is a square 2px primary
/// border over the card's edge with a 1px secondary border inside it: the card's own 1px border takes the primary
/// brush and square corners (GPUI paints a border over the children), and this ring, inside it, draws the rest.
fn focus_adorner(p: &sharex_theme::Palette) -> impl IntoElement {
    let (primary, secondary) = focus_brushes(p);
    div().absolute().inset_0().border_1().border_color(hsla(primary)).child(div().size_full().border_1().border_color(hsla(secondary)))
}

/// Where a `size` image goes in a `space` box: centred, and placed on whole device pixels as Avalonia's layout
/// rounding places it (`Math.Round`, half to even).
pub(super) fn centered_offset(space: f32, size: f32, scale: f32) -> f32 {
    let scale = if scale > 0.0 { scale } else { 1.0 };
    ((space - size) / 2.0 * scale).round_ties_even() / scale
}

/// A thumbnail at `Stretch="Uniform"` in the `tw` x `th` box.
fn shown_image(image: Arc<RenderImage>, w: u32, h: u32, tw: u32, th: u32, scale: f32) -> impl IntoElement {
    let (sw, sh) = uniform_size(w, h, tw as f32, th as f32);
    img(ImageSource::Render(image))
        .absolute()
        .left(px(centered_offset(tw as f32, sw, scale)))
        .top(px(centered_offset(th as f32, sh, scale)))
        .w(px(sw))
        .h(px(sh))
        .object_fit(ObjectFit::Fill)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sharex_uploaders::Progress;

    fn task(id: u64) -> TaskItem {
        TaskItem {
            id,
            file_name: String::new(),
            file_path: None,
            url: None,
            status: TaskStatus::Completed,
            error: None,
            image: None,
            thumbnail_file: None,
            started: chrono::Local::now(),
            data_kind: sharex_uploaders::DataKind::Image,
            host: String::new(),
            thumbnail_url: None,
            deletion_url: None,
            shortened_url: None,
            progress: None,
            upload_cancel: None,
            upload_result: None,
        }
    }

    #[test]
    fn thumbnail_size_has_a_minimum() {
        assert_eq!(thumbnail_size(DSize { width: 200, height: 150 }), (200, 150));
        assert_eq!(thumbnail_size(DSize { width: 50, height: 10 }), (96, 72));
        assert_eq!(thumbnail_size(DSize { width: -5, height: 400 }), (96, 400));
    }

    #[test]
    fn columns_fit_whole_cards() {
        // A 200px thumbnail takes 218px with its card.
        assert_eq!(columns(218.0 * 3.0, 200, 1.0), 3);
        assert_eq!(columns(218.0 * 3.0 - 1.0, 200, 1.0), 2);
        assert_eq!(columns(10.0, 200, 1.0), 1);
        assert_eq!(columns(0.0, 200, 1.0), 1);
        // At 150% each part is rounded to device pixels: 200 + 2 * (4 + 1.333 + 4) = 218.667.
        assert_eq!(columns(656.0, 200, 1.5), 3);
        assert_eq!(columns(655.0, 200, 1.5), 2);
    }

    #[test]
    fn title_falls_back_to_the_path_then_untitled() {
        let mut t = task(1);
        assert_eq!(title(&t), tr(m::ThumbnailItemViewModel_UntitledTask));
        t.file_path = Some(PathBuf::from("dir").join("shot.png"));
        assert_eq!(title(&t), "shot.png");
        t.file_name = "named.png".into();
        assert_eq!(title(&t), "named.png");
    }

    #[test]
    fn details_prefer_the_shortened_url() {
        let mut t = task(1);
        assert_eq!(details(&t), "");
        t.file_path = Some(PathBuf::from("a.png"));
        assert_eq!(details(&t), "a.png");
        t.url = Some(String::new());
        assert_eq!(details(&t), "a.png");
        t.url = Some("https://x/a".into());
        assert_eq!(details(&t), "https://x/a");
        t.shortened_url = Some("https://s/1".into());
        assert_eq!(details(&t), "https://s/1");
    }

    #[test]
    fn placeholder_icons_follow_the_file_type() {
        let mut t = task(1);
        assert_eq!(placeholder_icon(&t), i::FILE);
        t.file_name = "clip.mp4".into();
        assert_eq!(placeholder_icon(&t), i::FILE_VIDEO);
        t.file_path = Some(PathBuf::from("notes.txt"));
        assert_eq!(placeholder_icon(&t), i::FILE_TEXT);
        t.file_path = Some(PathBuf::from("a.PNG"));
        assert_eq!(placeholder_icon(&t), i::FILE_IMAGE);
        t.file_path = Some(PathBuf::from("a.zip"));
        assert_eq!(placeholder_icon(&t), i::FILE);
    }

    #[test]
    fn play_icon_shows_over_a_video_thumbnail() {
        let mut t = task(1);
        t.file_name = "clip.mp4".into();
        assert!(show_play_icon(&t, true));
        // Only once there is a thumbnail: the placeholder shows without it.
        assert!(!show_play_icon(&t, false));
        // The path wins over the file name.
        t.file_path = Some(PathBuf::from("C:/a/shot.png"));
        assert!(!show_play_icon(&t, true));
        t.file_path = Some(PathBuf::from("C:/a/clip.MKV"));
        assert!(show_play_icon(&t, true));
        t.file_path = None;
        t.file_name = "notes.txt".into();
        assert!(!show_play_icon(&t, true));
    }

    #[test]
    fn play_icon_is_centred_on_whole_pixels() {
        // The default 200 x 150 thumbnail.
        assert_eq!(play_icon_origin(200, 150, 1.0), (75.0, 50.0));
        // The minimum size at 150%: 23.5 layout pixels is 35.25 device pixels, placed on 35, and 11 is 16.5, placed on
        // 16 (half to even).
        assert_eq!(play_icon_origin(97, 72, 1.5), (35.0 / 1.5, 16.0 / 1.5));
    }

    #[test]
    fn progress_shows_while_working_with_progress() {
        let mut t = task(1);
        t.status = TaskStatus::Working;
        assert_eq!(progress(&t), None);
        t.progress = Some(Progress { position: 25, length: 100, speed: 0.0, elapsed: Default::default() });
        assert_eq!(progress(&t), Some(0.25));
        t.status = TaskStatus::Stopping;
        assert_eq!(progress(&t), Some(0.25));
        t.status = TaskStatus::Completed;
        assert_eq!(progress(&t), None);
    }

    #[test]
    fn click_actions() {
        use ThumbnailViewClickAction as A;
        let yes = |_: &Path| true;
        let no = |_: &Path| false;
        let mut t = task(1);
        t.file_path = Some(PathBuf::from("a.png"));
        assert_eq!(click_command(A::Default, &t, yes), Some(ClickCommand::ShowImage("a.png".into())));
        assert_eq!(click_command(A::Default, &t, no), None);
        assert_eq!(click_command(A::OpenImageViewer, &t, yes), Some(ClickCommand::ShowImage("a.png".into())));
        // Open file and Open folder don't check that the file exists.
        assert_eq!(click_command(A::OpenFile, &t, no), Some(ClickCommand::OpenFile("a.png".into())));
        assert_eq!(click_command(A::OpenFolder, &t, no), Some(ClickCommand::OpenFolder("a.png".into())));
        assert_eq!(click_command(A::EditImage, &t, yes), Some(ClickCommand::EditImage("a.png".into())));
        assert_eq!(click_command(A::OpenURL, &t, yes), None);
        assert_eq!(click_command(A::Select, &t, yes), None);
        t.url = Some("https://x/a".into());
        assert_eq!(click_command(A::OpenURL, &t, no), Some(ClickCommand::OpenUrl("https://x/a".into())));

        t.file_path = Some(PathBuf::from("a.txt"));
        assert_eq!(click_command(A::Default, &t, yes), Some(ClickCommand::OpenFile("a.txt".into())));
        assert_eq!(click_command(A::OpenImageViewer, &t, yes), None);
        assert_eq!(click_command(A::EditImage, &t, yes), None);
    }

    #[test]
    fn clickable_matches_the_actions() {
        use ThumbnailViewClickAction as A;
        let yes = |_: &Path| true;
        let no = |_: &Path| false;
        let mut t = task(1);
        assert!(!is_clickable(A::OpenFolder, &t, yes));
        t.file_path = Some(PathBuf::from("a.png"));
        assert!(is_clickable(A::Default, &t, yes));
        assert!(!is_clickable(A::Default, &t, no));
        assert!(!is_clickable(A::OpenFile, &t, no));
        assert!(is_clickable(A::OpenFolder, &t, no));
        assert!(!is_clickable(A::Select, &t, yes));
        assert!(!is_clickable(A::OpenURL, &t, yes));
        t.url = Some("https://x".into());
        assert!(is_clickable(A::OpenURL, &t, no));
    }

    #[test]
    fn title_opens_the_url_else_the_file() {
        let mut t = task(1);
        assert_eq!(title_command(&t), None);
        t.file_path = Some(PathBuf::from("a.png"));
        assert_eq!(title_command(&t), Some(ClickCommand::OpenFile("a.png".into())));
        t.url = Some("https://x".into());
        assert_eq!(title_command(&t), Some(ClickCommand::OpenUrl("https://x".into())));
    }

    #[test]
    fn plain_ctrl_and_shift_presses() {
        let items = [10, 11, 12, 13, 14];
        let mut s = Selection::default();
        s.press(&items, 1, false, false);
        assert_eq!(s.selected(), &[11]);
        // Shift selects from the anchor.
        s.press(&items, 3, false, true);
        assert_eq!(s.selected(), &[11, 12, 13]);
        // Shift backwards from the same anchor replaces the range.
        s.press(&items, 0, false, true);
        assert_eq!(s.selected(), &[11, 10]);
        // Ctrl toggles and moves the anchor.
        s.press(&items, 4, true, false);
        assert_eq!(s.selected(), &[11, 10, 14]);
        s.press(&items, 10, true, false);
        s.press(&items, 0, true, false);
        assert_eq!(s.selected(), &[11, 14]);
        // Ctrl+Shift adds the range from the anchor (now 10) to the existing selection.
        s.press(&items, 2, true, true);
        assert_eq!(s.selected(), &[11, 14, 10, 12]);
        // Shift without an anchor selects only the card.
        s.press_empty();
        assert!(s.selected().is_empty());
        s.press(&items, 2, false, true);
        assert_eq!(s.selected(), &[12]);
    }

    #[test]
    fn right_press_keeps_a_selection_that_has_the_card() {
        let items = [1, 2, 3];
        let mut s = Selection::default();
        s.press(&items, 0, false, false);
        s.press(&items, 2, false, true);
        s.right_press(2);
        assert_eq!(s.selected(), &[1, 2, 3]);
        s.right_press(9);
        assert_eq!(s.selected(), &[9]);
    }

    #[test]
    fn keys_move_and_extend_the_selection() {
        let items = [1, 2, 3, 4];
        let mut s = Selection::default();
        // With nothing selected, Left and Up start from the last card, Right and Down from the first.
        assert_eq!(s.move_key(&items, NavKey::Up, false), Some(3));
        assert_eq!(s.selected(), &[4]);
        s.press_empty();
        assert_eq!(s.move_key(&items, NavKey::Right, false), Some(0));
        assert_eq!(s.move_key(&items, NavKey::Down, false), Some(1));
        assert_eq!(s.move_key(&items, NavKey::Left, false), Some(0));
        assert_eq!(s.move_key(&items, NavKey::Left, false), Some(0));
        assert_eq!(s.move_key(&items, NavKey::End, false), Some(3));
        assert_eq!(s.move_key(&items, NavKey::Down, false), Some(3));
        // Shift extends from the anchor and keeps the moving end last.
        assert_eq!(s.move_key(&items, NavKey::Home, false), Some(0));
        assert_eq!(s.move_key(&items, NavKey::Right, true), Some(1));
        assert_eq!(s.selected(), &[1, 2]);
        assert_eq!(s.move_key(&items, NavKey::Right, true), Some(2));
        assert_eq!(s.selected(), &[1, 2, 3]);
        assert_eq!(s.move_key(&items, NavKey::Left, true), Some(1));
        assert_eq!(s.selected(), &[1, 2]);
        assert_eq!(s.move_key(&[], NavKey::Left, false), None);
    }

    #[test]
    fn retain_drops_removed_tasks_and_the_anchor() {
        let items = [1, 2, 3];
        let mut s = Selection::default();
        s.press(&items, 1, false, false);
        s.press(&items, 2, true, false);
        s.retain(&HashSet::from([1, 2]));
        assert_eq!(s.selected(), &[2]);
        assert_eq!(s.anchor, None);
    }

    #[test]
    fn fitting() {
        assert_eq!(preview_size(400, 300, 200, 150), (200, 150));
        assert_eq!(preview_size(640, 240, 200, 150), (200, 75));
        // 62.5 rounds half to even.
        assert_eq!(preview_size(200, 480, 200, 150), (62, 150));
        assert_eq!(preview_size(200, 440, 200, 150), (68, 150));
        // Never enlarged.
        assert_eq!(preview_size(48, 48, 200, 150), (48, 48));
        assert_eq!(preview_size(0, 10, 200, 150), (1, 1));
        // Files: the filling side, and the other truncated.
        assert_eq!(decode_size(640, 240, 200, 150), (200, 75));
        assert_eq!(decode_size(200, 480, 200, 150), (62, 150));
        assert_eq!(decode_size(300, 199, 200, 150), (200, 132));
        assert_eq!(decode_size(48, 48, 200, 150), (48, 48));
        assert_eq!(decode_size(4000, 30, 200, 150), (200, 1));
        // `Stretch="Uniform"` fills the box either way.
        assert_eq!(uniform_size(48, 48, 200.0, 150.0), (150.0, 150.0));
        assert_eq!(uniform_size(200, 75, 200.0, 150.0), (200.0, 75.0));
        assert_eq!(uniform_size(400, 150, 200.0, 150.0), (200.0, 75.0));
    }

    #[test]
    fn images_are_centred_on_whole_pixels() {
        assert_eq!(centered_offset(150.0, 75.0, 1.0), 38.0);
        assert_eq!(centered_offset(150.0, 73.0, 1.0), 38.0);
        assert_eq!(centered_offset(200.0, 62.0, 1.0), 69.0);
        assert_eq!(centered_offset(200.0, 200.0, 1.0), 0.0);
        // At 150% on device pixels: 37.5 * 1.5 = 56.25 -> 56 -> 37.333.
        assert!((centered_offset(150.0, 75.0, 1.5) - 56.0 / 1.5).abs() < 1e-4);
    }

    #[test]
    fn animated_formats_by_extension() {
        assert!(can_be_animated(Path::new("a.GIF")));
        assert!(can_be_animated(Path::new("a.webp")));
        assert!(!can_be_animated(Path::new("a.png")));
        assert!(!can_be_animated(Path::new("gif")));
    }
}
