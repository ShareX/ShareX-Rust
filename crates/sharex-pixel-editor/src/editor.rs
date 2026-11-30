//! The window-free half of the Pixel editor window (`UI/PixelEditorWindow.cs` and `PixelEditorWindow.Editing.cs`):
//! the open sprites, the colours, the edit the tools make on the active cel (painters, commit and revert), the
//! selection, and floating pixels that are being moved. The window owns an [`Editor`] and draws from it; the tools
//! ([`crate::tools`]) act on it.
//!
//! Where the C# code refreshes a control (`RefreshPanels`, `RefreshOptions`, `Canvas.InvalidateVisual`) this bumps a
//! revision the window watches, and where it opens a dialog it queues an [`EditorRequest`] the window answers.

use std::sync::Arc;

use sharex_l10n::{pixel_editor as text, tr};

use crate::argb;
use crate::buffer::PixelBuffer;
use crate::effects;
use crate::geometry::{PointI, RectI};
use crate::layers::{CelImageId, LayerId};
use crate::painter::Painter;
use crate::palettes;
use crate::selection::SelectionMask;
use crate::settings::EditorSettings;
use crate::sprite::Sprite;
use crate::tilemap;
use crate::view::SpriteView;

/// Pixels lifted off a cel that can be moved, scaled, rotated and flipped before they are dropped again (`Floating`).
/// The cel always shows the base image with the transformed pixels drawn on top.
#[derive(Clone, Debug)]
pub struct Floating {
    pub source: PixelBuffer,
    /// Which pixels of the source belong to the selection; `None` when the whole source does.
    pub source_mask: Option<Vec<bool>>,
    /// The cel without the lifted pixels.
    pub base: PixelBuffer,
    pub layer: LayerId,
    pub frame: i32,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub angle: f64,
    pub flip_x: bool,
    pub flip_y: bool,
    /// Whether the dropped pixels stay selected.
    pub selects: bool,
    pub history_name: String,
    /// An enlarged copy of the source used for smooth rotation, made when first needed.
    pub smooth: Option<(PixelBuffer, Option<Vec<bool>>)>,
}

impl Floating {
    pub fn center_x(&self) -> f64 {
        self.x + self.width / 2.0
    }

    pub fn center_y(&self) -> f64 {
        self.y + self.height / 2.0
    }
}

/// Something a tool asks the window to do that needs a dialog or a command.
#[derive(Clone, Debug, PartialEq)]
pub enum EditorRequest {
    /// The Text tool was clicked: ask for the text (`TextDialog`) and paste it at this pixel.
    TextDialog { x: i32, y: i32 },
    /// The Slice tool wants the properties of a slice edited (`SliceDialog`). `list` is the sprite's
    /// [`Sprite::slice_list_id`] at the time: apply the result only while it still matches (C#'s `Slices.Contains`).
    SliceProperties { slice: usize, list: u64 },
}

/// An edit of one cel in progress: the painter and the buffer it paints on. Like the C# painter, which holds its
/// target buffer object, the stroke keeps painting that buffer of that cel image, whatever happens to the frame or
/// layer it began on (a timeline drag can move the frame while a curve waits for its bend).
pub struct Stroke {
    pub painter: Painter,
    view: u64,
    image: CelImageId,
    /// The buffer being painted ([`crate::layers::CelImage::buffer_id`]). A copy made because the history saved the
    /// buffer, or a recolour of it, is the same C# object, so the stroke follows it; a buffer put in its place (a
    /// tilemap layer redrawn from its tiles when a step is recorded) is not, and the C# painter goes on drawing on the
    /// old one, which nothing shows.
    buffer: u64,
}

impl Stroke {
    /// Runs a painter call on the buffer. Does nothing when the document was closed, the image is gone (dropped by the
    /// history) or its buffer was replaced: the C# painter would be drawing on a buffer nothing shows.
    pub fn paint<R>(&mut self, editor: &mut Editor, f: impl FnOnce(&mut Painter, &mut PixelBuffer) -> R) -> Option<R> {
        let view = editor.views.iter_mut().find(|v| v.id() == self.view)?;
        let image = view.sprite.image_mut(self.image)?;
        if image.buffer_id() != self.buffer {
            return None;
        }
        // Copies the pixels only when the history shares them, which doesn't count as a change of the sprite.
        Some(f(&mut self.painter, Arc::make_mut(&mut image.buffer)))
    }
}

/// The open sprites and everything the tools need around them.
pub struct Editor {
    pub settings: EditorSettings,
    views: Vec<SpriteView>,
    active: Option<usize>,
    foreground: u32,
    background: u32,
    /// A brush tip made from a selection; it replaces the round and square tips until it is cleared.
    pub custom_tip: Option<Vec<PointI>>,
    /// The frames `frame.copy` took, for `frame.paste` in this or another sprite (`_frameClipboard`).
    pub copied_frames: Option<crate::commands::CopiedFrames>,
    selected_tile: i32,
    floating: Option<Floating>,
    playing: bool,
    /// The frames playback steps through (`_playSequence`) and the step shown (`_playIndex`).
    play_sequence: Vec<i32>,
    play_index: usize,
    status: Option<String>,
    requests: Vec<EditorRequest>,
    canvas_revision: u64,
    panels_revision: u64,
    /// Counts `GoToFrame`s, each of which brings its frame into the timeline's view.
    frame_goes: u64,
}

impl Editor {
    pub fn new(settings: EditorSettings) -> Self {
        let foreground = argb::try_parse_hex(&settings.foreground).unwrap_or(argb::BLACK);
        let background = argb::try_parse_hex(&settings.background).unwrap_or(argb::WHITE);
        Self {
            settings,
            views: Vec::new(),
            active: None,
            foreground,
            background,
            custom_tip: None,
            copied_frames: None,
            selected_tile: 1,
            floating: None,
            playing: false,
            play_sequence: Vec::new(),
            play_index: 0,
            status: None,
            requests: Vec::new(),
            canvas_revision: 0,
            panels_revision: 0,
            frame_goes: 0,
        }
    }

    // ------------------------------------------------------------------ views

    pub fn views(&self) -> &[SpriteView] {
        &self.views
    }

    /// The view with this [`SpriteView::id`], to change, active or not (a save marks the sprite it saved).
    pub fn view_by_id_mut(&mut self, id: u64) -> Option<&mut SpriteView> {
        self.views.iter_mut().find(|v| v.id() == id)
    }

    pub fn active_index(&self) -> Option<usize> {
        self.active
    }

    pub fn view(&self) -> Option<&SpriteView> {
        self.active.and_then(|i| self.views.get(i))
    }

    pub fn view_mut(&mut self) -> Option<&mut SpriteView> {
        self.active.and_then(|i| self.views.get_mut(i))
    }

    /// The active view with the settings, borrowed together: the canvas composites the view with them
    /// (`View.Update(Settings)`).
    pub fn view_with_settings(&mut self) -> Option<(&mut SpriteView, &EditorSettings)> {
        let view = self.active.and_then(|i| self.views.get_mut(i))?;
        Some((view, &self.settings))
    }

    pub fn sprite(&self) -> Option<&Sprite> {
        self.view().map(|v| &v.sprite)
    }

    pub fn sprite_mut(&mut self) -> Option<&mut Sprite> {
        self.view_mut().map(|v| &mut v.sprite)
    }

    /// Adds a sprite as a new view (the first half of `OpenSprite`) and returns its index. The caller activates it,
    /// which also tells the active tool ([`crate::tools::ToolManager::activate_view`]).
    pub fn add_sprite(&mut self, mut sprite: Sprite, history_name: Option<&str>) -> usize {
        sprite.history_mut().set_max_states(self.settings.history_states);
        if sprite.palette.is_empty() {
            sprite.palette = palettes::default_palette().to_vec();
        }
        sprite.init_history(history_name.unwrap_or(tr(text::History_Open)));
        self.views.push(SpriteView::new(sprite));
        self.views.len() - 1
    }

    /// Makes a view the active one, or none. The window-side part of `ActivateView` (tool deactivation) is in
    /// [`crate::tools::ToolManager::activate_view`].
    pub(crate) fn set_active_view(&mut self, index: Option<usize>) {
        self.active = index.filter(|&i| i < self.views.len());
        self.status = None;
        self.panels_changed();
        self.invalidate_canvas(None);
    }

    /// Removes a view (`CloseViewAsync` after the save question) and returns the one to activate next, if the closed
    /// view was the active one.
    pub(crate) fn remove_view(&mut self, index: usize) -> Option<Option<usize>> {
        if index >= self.views.len() {
            return None;
        }
        let was_active = self.active == Some(index);
        self.views.remove(index);
        match self.active {
            Some(a) if a > index => self.active = Some(a - 1),
            Some(a) if a == index => self.active = None,
            _ => {}
        }
        self.invalidate_canvas(None);
        if was_active {
            Some(if self.views.is_empty() { None } else { Some(index.min(self.views.len() - 1)) })
        } else {
            None
        }
    }

    // ------------------------------------------------------------------ colours and state

    pub fn foreground(&self) -> u32 {
        self.foreground
    }

    pub fn set_foreground(&mut self, color: u32) {
        self.foreground = color;
        self.settings.foreground = format!("#{}", argb::to_hex(color));
        self.panels_changed();
    }

    pub fn background(&self) -> u32 {
        self.background
    }

    pub fn set_background(&mut self, color: u32) {
        self.background = color;
        self.settings.background = format!("#{}", argb::to_hex(color));
        self.panels_changed();
    }

    pub fn swap_colors(&mut self) {
        let (f, b) = (self.background, self.foreground);
        self.set_foreground(f);
        self.set_background(b);
    }

    /// The tile the Tile Stamp tool places; 0 is the empty tile.
    pub fn selected_tile(&self) -> i32 {
        self.selected_tile
    }

    pub fn set_selected_tile(&mut self, tile: i32) {
        self.selected_tile = tile.max(0);
        self.panels_changed();
    }

    /// Remembers a colour that was painted with, for the recent colours of the Color panel.
    pub fn add_recent_color(&mut self, color: u32) {
        if color >> 24 == 0 {
            return;
        }
        let recent = &mut self.settings.recent_colors;
        if recent.first() == Some(&color) {
            return;
        }
        if let Some(i) = recent.iter().position(|&c| c == color) {
            recent.remove(i);
        }
        recent.insert(0, color);
        recent.truncate(EditorSettings::MAX_RECENT_COLORS);
        self.panels_changed();
    }

    /// The tool message shown in the status bar instead of the hint, if any.
    pub fn status(&self) -> Option<&str> {
        self.status.as_deref()
    }

    pub fn set_status(&mut self, status: Option<String>) {
        self.status = status;
    }

    pub fn is_playing(&self) -> bool {
        self.playing
    }

    /// Starts or stops the playing state. The frame timer is the window's.
    pub fn set_playing(&mut self, playing: bool) {
        self.playing = playing;
    }

    /// `StartPlayback`: from the active frame's place in the playback sequence (the start when it isn't in it), for a
    /// sprite of two frames or more. Returns how long the first frame shows, in milliseconds (at least 10), or `None`
    /// when it doesn't start.
    pub fn start_playback(&mut self) -> Option<u64> {
        let sprite = self.sprite()?;
        if sprite.frame_count() < 2 {
            return None;
        }
        self.commit_floating();
        let sprite = self.sprite()?;
        let sequence = crate::sprite_ops::playback_sequence(sprite, self.settings.play_tag_only);
        if sequence.is_empty() {
            return None;
        }
        let index = sequence.iter().position(|&f| f == sprite.active_frame()).unwrap_or(0);
        let frame = sequence[index].clamp(0, sprite.frame_count() - 1);
        let duration = Self::frame_interval(sprite, frame);
        self.play_sequence = sequence;
        self.play_index = index;
        self.playing = true;
        if let Some(view) = self.view_mut() {
            view.play_frame = Some(frame);
        }
        self.invalidate_canvas(None);
        Some(duration)
    }

    /// `AdvancePlayback`: the next step of the sequence, back to its start when playback loops, else playback stops
    /// at its end. Returns how long that frame shows, or `None` when playback stopped (or wasn't running).
    pub fn advance_playback(&mut self) -> Option<u64> {
        if !self.playing {
            return None;
        }
        if self.sprite().is_none() || self.play_sequence.is_empty() {
            self.stop_playback();
            return None;
        }
        self.play_index += 1;
        if self.play_index >= self.play_sequence.len() {
            if !self.settings.loop_playback {
                self.stop_playback();
                return None;
            }
            self.play_index = 0;
        }
        let sprite = self.sprite()?;
        let frame = self.play_sequence[self.play_index].clamp(0, sprite.frame_count() - 1);
        let duration = Self::frame_interval(sprite, frame);
        if let Some(view) = self.view_mut() {
            view.play_frame = Some(frame);
        }
        self.invalidate_canvas(None);
        Some(duration)
    }

    /// `Math.Max(10, Duration)`: a frame's time on screen while playing.
    fn frame_interval(sprite: &Sprite, frame: i32) -> u64 {
        sprite.frames[frame as usize].duration.max(10) as u64
    }

    pub fn stop_playback(&mut self) {
        if !self.playing {
            return;
        }
        self.playing = false;
        if let Some(view) = self.view_mut() {
            view.play_frame = None;
        }
        self.invalidate_canvas(None);
    }

    /// Dialogs and commands the tools asked for since the last call.
    pub fn take_requests(&mut self) -> Vec<EditorRequest> {
        std::mem::take(&mut self.requests)
    }

    pub(crate) fn request(&mut self, request: EditorRequest) {
        self.requests.push(request);
    }

    // ------------------------------------------------------------------ refreshing

    /// Grows whenever the canvas (pixels, overlays or view) must be drawn again.
    pub fn canvas_revision(&self) -> u64 {
        self.canvas_revision
    }

    /// Grows whenever panels, the options bar or the colours must be refreshed.
    /// How many times [`Self::go_to_frame`] went to a frame: the timeline scrolls it into view after each.
    pub fn frame_goes(&self) -> u64 {
        self.frame_goes
    }

    pub fn panels_revision(&self) -> u64 {
        self.panels_revision
    }

    /// Redraws the canvas after pixels changed, in an area or everywhere.
    pub fn invalidate_canvas(&mut self, area: Option<RectI>) {
        if let Some(view) = self.view_mut() {
            view.mark_dirty(area);
        }
        self.canvas_revision += 1;
    }

    /// Redraws overlays (selection, tool preview) without compositing again.
    pub fn invalidate_overlay(&mut self) {
        self.canvas_revision += 1;
    }

    pub(crate) fn panels_changed(&mut self) {
        self.panels_revision += 1;
    }

    // ------------------------------------------------------------------ painting

    /// The layer tools paint on, or `None` (with a status message unless `quiet`) when the active layer cannot be
    /// edited.
    pub fn editable_layer(&mut self, quiet: bool) -> Option<LayerId> {
        let sprite = self.sprite()?;
        let active = sprite.active_layer();
        let problem = match active {
            Some(id) if sprite.pixel_layer(id).is_some() => {
                if sprite.is_effectively_locked(id) {
                    Some(text::Status_LayerLocked)
                } else if !sprite.is_effectively_visible(id) {
                    Some(text::Status_LayerHidden)
                } else {
                    None
                }
            }
            _ => Some(text::Status_SelectPixelLayer),
        };
        if let Some(problem) = problem {
            if !quiet {
                self.set_status(Some(tr(problem).to_owned()));
            }
            return None;
        }
        active
    }

    /// Starts an edit of the active cel. The painter uses the foreground colour, or the background colour for the
    /// right button.
    pub fn create_painter(&mut self, secondary: bool) -> Option<Stroke> {
        let layer = self.editable_layer(false)?;
        self.view()?;
        self.stop_playback();
        self.commit_floating();
        self.set_status(None);
        let color = if secondary { self.background } else { self.foreground };
        let (symmetry, tiled, lock) = (self.settings.symmetry, self.settings.tiled, self.settings.lock_to_palette);
        let view = self.view_mut()?;
        let (axis_x2, axis_y2, view_id) = (view.axis_x2, view.axis_y2, view.id());
        let sprite = &mut view.sprite;
        let frame = sprite.active_frame();
        let original = match sprite.get_buffer(layer, frame) {
            Some(buffer) => buffer.clone(),
            None => Arc::new(PixelBuffer::new(sprite.width(), sprite.height())),
        };
        sprite.get_writable(layer, frame);
        let image = sprite.get_cel(layer, frame).expect("get_writable makes the cel").image;
        let buffer = sprite.image(image).expect("cel image").buffer_id();
        let mut painter = Painter::new(original);
        painter.color = color;
        painter.clip = sprite.selection.clone();
        painter.symmetry = symmetry;
        painter.axis_x2 = axis_x2;
        painter.axis_y2 = axis_y2;
        painter.tiled_x = tiled.horizontal();
        painter.tiled_y = tiled.vertical();
        painter.palette = Some(sprite.palette.clone());
        painter.snap_palette = lock.then(|| sprite.palette.iter().copied().filter(|c| c >> 24 != 0).collect());
        Some(Stroke { painter, view: view_id, image, buffer })
    }

    /// Records a history state after a change and refreshes the interface.
    pub fn commit(&mut self, history_name: &str) {
        let share = self.settings.tile_edits_shared;
        let Some(sprite) = self.sprite_mut() else { return };
        // Pixels painted on tilemap layers go back into their tiles before the state is recorded.
        tilemap::sync(sprite, share);
        sprite.push_history(history_name);
        self.invalidate_canvas(None);
        self.panels_changed();
    }

    /// [`Editor::commit`] on view `view`'s sprite, active or not (a dialog that outlived a switch of sprite).
    pub fn commit_in(&mut self, view: u64, history_name: &str) {
        if self.view().is_some_and(|v| v.id() == view) {
            self.commit(history_name);
            return;
        }
        let share = self.settings.tile_edits_shared;
        let Some(v) = self.view_by_id_mut(view) else { return };
        tilemap::sync(&mut v.sprite, share);
        v.sprite.push_history(history_name);
        v.mark_dirty(None);
        self.panels_changed();
    }

    /// [`Editor::revert_edit`] on view `view`'s sprite, active or not.
    pub fn revert_in(&mut self, view: u64) {
        let Some(v) = self.view_by_id_mut(view) else { return };
        v.sprite.revert();
        v.mark_dirty(None);
        self.invalidate_canvas(None);
    }

    /// Drops changes made since the last history state.
    pub fn revert_edit(&mut self) {
        let Some(sprite) = self.sprite_mut() else { return };
        sprite.revert();
        self.invalidate_canvas(None);
    }

    pub fn set_selection(&mut self, mask: Option<Arc<SelectionMask>>) {
        let Some(sprite) = self.sprite_mut() else { return };
        let same = match (&sprite.selection, &mask) {
            (None, None) => true,
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            _ => false,
        };
        if same {
            return;
        }
        let had = sprite.selection.is_some();
        let name = match (&mask, had) {
            (None, _) => text::History_Deselect,
            (Some(_), true) => text::History_ModifySelection,
            (Some(_), false) => text::History_Select,
        };
        sprite.selection = mask;
        sprite.push_history(tr(name));
        self.panels_changed();
        self.invalidate_overlay();
    }

    /// The colour at a pixel, of the whole image (as last composited) or of the active layer only.
    pub fn sample_color(&self, mut x: i32, mut y: i32, all_layers: bool) -> Option<u32> {
        let view = self.view()?;
        let sprite = &view.sprite;
        let (w, h) = (sprite.width(), sprite.height());
        if self.settings.tiled.horizontal() {
            x = (x % w + w) % w;
        }
        if self.settings.tiled.vertical() {
            y = (y % h + h) % h;
        }
        if !(0..w).contains(&x) || !(0..h).contains(&y) {
            return None;
        }
        match sprite.active_layer().filter(|&l| sprite.pixel_layer(l).is_some()) {
            Some(layer) if !all_layers => Some(sprite.get_buffer(layer, sprite.active_frame()).map_or(0, |b| b.get(x, y))),
            _ => Some(view.composite().get(x, y)),
        }
    }

    /// Shows another frame (`GoToFrame`), dropping floating pixels first.
    pub fn go_to_frame(&mut self, frame: i32, extend_range: bool) {
        if self.sprite().is_none() {
            return;
        }
        self.commit_floating();
        let sprite = self.sprite_mut().expect("checked");
        let frame = frame.clamp(0, sprite.frame_count() - 1);
        sprite.set_active_frame(frame, extend_range);
        self.invalidate_canvas(None);
        self.panels_changed();
        self.frame_goes += 1;
    }

    /// Makes a layer the active one (`SetActiveLayer`), dropping floating pixels first.
    pub fn set_active_layer(&mut self, layer: LayerId) {
        if self.sprite().is_none_or(|s| s.active_layer() == Some(layer)) {
            return;
        }
        self.commit_floating();
        if let Some(sprite) = self.sprite_mut() {
            sprite.set_active_layer(Some(layer));
        }
        self.panels_changed();
        self.invalidate_overlay();
    }

    // ------------------------------------------------------------------ floating selection

    /// Pixels being moved or transformed; they are part of the cel but not yet of the history.
    pub fn floating(&self) -> Option<&Floating> {
        self.floating.as_ref()
    }

    pub fn floating_mut(&mut self) -> Option<&mut Floating> {
        self.floating.as_mut()
    }

    /// Lifts the selected pixels (or the whole cel) so they can be moved. Returns false when there is nothing to lift.
    pub fn begin_floating(&mut self, copy: bool) -> bool {
        let Some(layer) = self.editable_layer(false) else { return false };
        self.stop_playback();
        let sprite = self.sprite().expect("an editable layer has a sprite");
        let frame = sprite.active_frame();
        let Some(buffer) = sprite.get_buffer(layer, frame).cloned() else {
            self.set_status(Some(tr(text::Status_NothingToMove).to_owned()));
            return false;
        };
        let mut base = (*buffer).clone();
        let (bounds, source, source_mask) = match sprite.selection.clone() {
            Some(selection) => {
                let bounds = selection.bounds();
                let mut source = PixelBuffer::new(bounds.width(), bounds.height());
                let mut mask = vec![false; (bounds.width() * bounds.height()) as usize];
                let width = sprite.width();
                for y in bounds.top..bounds.bottom {
                    for x in bounds.left..bounds.right {
                        let i = (y * width + x) as usize;
                        if !selection.data()[i] {
                            continue;
                        }
                        let s = ((y - bounds.top) * bounds.width() + (x - bounds.left)) as usize;
                        mask[s] = true;
                        source.pixels_mut()[s] = buffer.pixels()[i];
                        if !copy {
                            base.pixels_mut()[i] = 0;
                        }
                    }
                }
                (bounds, source, Some(mask))
            }
            None => {
                let Some(content) = buffer.content_bounds() else {
                    self.set_status(Some(tr(text::Status_NothingToMove).to_owned()));
                    return false;
                };
                if !copy {
                    base.clear();
                }
                (content, buffer.crop(content), None)
            }
        };
        let selects = source_mask.is_some();
        self.floating = Some(Floating {
            source,
            source_mask,
            base,
            layer,
            frame,
            x: bounds.left as f64,
            y: bounds.top as f64,
            width: bounds.width() as f64,
            height: bounds.height() as f64,
            angle: 0.0,
            flip_x: false,
            flip_y: false,
            selects,
            history_name: tr(text::History_Move).to_owned(),
            smooth: None,
        });
        self.render_floating();
        self.panels_changed();
        true
    }

    /// Places an image on the active cel as a movable selection (`PasteFloating` without the switch to the Move tool,
    /// which [`crate::tools::ToolManager::paste_floating`] adds). Returns false when the active layer can't be edited.
    pub fn paste_floating_image(&mut self, image: PixelBuffer, x: i32, y: i32, history_name: &str) -> bool {
        let Some(layer) = self.editable_layer(false) else { return false };
        self.commit_floating();
        self.stop_playback();
        let sprite = self.sprite().expect("an editable layer has a sprite");
        let frame = sprite.active_frame();
        let base = match sprite.get_buffer(layer, frame) {
            Some(buffer) => (**buffer).clone(),
            None => PixelBuffer::new(sprite.width(), sprite.height()),
        };
        let (width, height) = (image.width() as f64, image.height() as f64);
        self.floating = Some(Floating {
            source: image,
            source_mask: None,
            base,
            layer,
            frame,
            x: x as f64,
            y: y as f64,
            width,
            height,
            angle: 0.0,
            flip_x: false,
            flip_y: false,
            selects: true,
            history_name: history_name.to_owned(),
            smooth: None,
        });
        self.render_floating();
        true
    }

    /// Draws the floating pixels over their base on the cel, and selects them when they select.
    pub fn render_floating(&mut self) {
        let smooth_setting = self.settings.smooth_rotation;
        let (Some(index), Some(f)) = (self.active, self.floating.as_mut()) else { return };
        let Some(view) = self.views.get_mut(index) else { return };
        let sprite = &mut view.sprite;
        if sprite.pixel_layer(f.layer).is_none() || f.frame >= sprite.frame_count() {
            return;
        }
        let (sw, sh) = (sprite.width(), sprite.height());
        let target = sprite.get_writable(f.layer, f.frame);
        let n = target.pixels().len().min(f.base.pixels().len());
        target.pixels_mut()[..n].copy_from_slice(&f.base.pixels()[..n]);
        let mut covered = f.selects.then(|| vec![false; (sw * sh) as usize]);
        // Rotations off the right angles read from an enlarged, edge-smoothed copy so lines stay clean.
        let smooth = smooth_setting && (f.angle % 90.0).abs() > 0.01;
        if smooth && f.smooth.is_none() {
            f.smooth = Some(effects::upscale_for_rotation(&f.source, f.source_mask.as_deref()));
        }
        let sample = if smooth { f.smooth.as_ref().map(|(image, mask)| (image, mask.as_deref())) } else { None };
        effects::draw_transformed(
            target,
            &f.source,
            f.source_mask.as_deref(),
            f.x,
            f.y,
            f.width,
            f.height,
            f.angle,
            f.flip_x,
            f.flip_y,
            covered.as_deref_mut(),
            sample,
        );
        if let Some(covered) = covered {
            let mask = SelectionMask::new(sw, sh, covered);
            sprite.selection = if mask.is_empty() { None } else { Some(Arc::new(mask)) };
        }
        self.invalidate_canvas(None);
    }

    /// Drops the floating pixels where they are and records the change.
    pub fn commit_floating(&mut self) {
        let Some(f) = self.floating.take() else { return };
        self.commit(&f.history_name);
        self.panels_changed();
    }

    pub fn cancel_floating(&mut self) {
        if self.floating.take().is_none() {
            return;
        }
        self.revert_edit();
        self.panels_changed();
    }

    /// Forgets the floating pixels without touching the sprite, after the history moved under them
    /// (`AfterHistoryChange`).
    pub(crate) fn drop_floating(&mut self) {
        self.floating = None;
    }
}

/// `string.Format` for the localized patterns: `{0}`, `{1}`... replaced by the values.
pub(crate) fn format(pattern: &str, values: &[&dyn std::fmt::Display]) -> String {
    let mut out = pattern.to_owned();
    for (i, v) in values.iter().enumerate() {
        out = out.replace(&format!("{{{i}}}"), &v.to_string());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn editor_with(sprite: Sprite) -> Editor {
        let mut e = Editor::new(EditorSettings::default());
        let i = e.add_sprite(sprite, None);
        e.set_active_view(Some(i));
        e
    }

    #[test]
    fn playback_steps_through_the_frames_with_their_durations() {
        let mut sprite = Sprite::new(4, 4);
        sprite.insert_frame(1, None, false);
        sprite.insert_frame(2, None, false);
        sprite.frames[0].duration = 100;
        sprite.frames[1].duration = 5;
        sprite.frames[2].duration = 250;
        sprite.set_active_frame(1, false);
        let mut e = editor_with(sprite);
        e.settings.loop_playback = true;
        // From the active frame; a duration under 10 counts as 10.
        assert_eq!(e.start_playback(), Some(10));
        assert!(e.is_playing());
        assert_eq!(e.view().unwrap().shown_frame(), 1);
        assert_eq!(e.advance_playback(), Some(250));
        assert_eq!(e.advance_playback(), Some(100));
        assert_eq!(e.view().unwrap().shown_frame(), 0);
        // The active frame stays where it was.
        assert_eq!(e.sprite().unwrap().active_frame(), 1);
        // Without looping it stops at the end and shows the active frame again.
        e.settings.loop_playback = false;
        assert_eq!(e.advance_playback(), Some(10));
        assert_eq!(e.advance_playback(), Some(250));
        assert_eq!(e.advance_playback(), None);
        assert!(!e.is_playing());
        assert_eq!(e.view().unwrap().shown_frame(), 1);
        assert_eq!(e.advance_playback(), None);
    }

    #[test]
    fn an_edit_is_kept_or_dropped_on_its_own_sprite_while_another_is_active() {
        let mut e = Editor::new(EditorSettings::default());
        let a = e.add_sprite(Sprite::create(4, 4, "a", "L", 0), None);
        let b = e.add_sprite(Sprite::create(4, 4, "b", "L", 0), None);
        e.set_active_view(Some(a));
        let id_a = e.view().unwrap().id();
        let before = e.sprite().unwrap().history().revision();
        e.sprite_mut().unwrap().palette.push(0xFF00_00FF);
        e.set_active_view(Some(b));
        // Cancel: A's change goes, B is untouched.
        e.revert_in(id_a);
        e.set_active_view(Some(a));
        assert!(!e.sprite().unwrap().palette.contains(&0xFF00_00FF));
        // OK: recorded on A while B is active.
        e.sprite_mut().unwrap().palette.push(0xFF00_00FF);
        e.set_active_view(Some(b));
        e.commit_in(id_a, "edit");
        e.set_active_view(Some(a));
        assert_ne!(e.sprite().unwrap().history().revision(), before);
        assert!(e.sprite().unwrap().palette.contains(&0xFF00_00FF));
    }

    #[test]
    fn one_frame_doesnt_play() {
        let mut e = editor_with(Sprite::new(4, 4));
        assert_eq!(e.start_playback(), None);
        assert!(!e.is_playing());
    }

    #[test]
    fn recent_colors_move_to_the_front_and_keep_sixteen() {
        let mut e = Editor::new(EditorSettings::default());
        for c in 0..20u32 {
            e.add_recent_color(0xFF00_0000 | c);
        }
        e.add_recent_color(0xFF00_0010);
        e.add_recent_color(0x0012_3456);
        let recent = &e.settings.recent_colors;
        assert_eq!(recent.len(), 16);
        assert_eq!(recent[0], 0xFF00_0010);
        assert_eq!(recent[1], 0xFF00_0013);
    }

    #[test]
    fn colors_write_the_settings_hex() {
        let mut e = Editor::new(EditorSettings::default());
        assert_eq!((e.foreground(), e.background()), (argb::BLACK, argb::WHITE));
        e.set_foreground(0x80FF_0000);
        assert_eq!(e.settings.foreground, "#FF000080");
        e.swap_colors();
        assert_eq!((e.foreground(), e.background()), (argb::WHITE, 0x80FF_0000));
    }

    #[test]
    fn a_locked_layer_cannot_be_painted() {
        let mut e = editor_with(Sprite::create(4, 4, "t", "Layer 1", 0));
        let layer = e.sprite().unwrap().active_layer().unwrap();
        e.sprite_mut().unwrap().find_layer_mut(layer).unwrap().locked = true;
        assert!(e.create_painter(false).is_none());
        assert_eq!(e.status(), Some(tr(text::Status_LayerLocked)));
    }

    #[test]
    fn set_selection_names_the_history_step() {
        let mut e = editor_with(Sprite::create(4, 4, "t", "Layer 1", 0));
        let mask = Arc::new(SelectionMask::from_rect(4, 4, RectI::new(0, 0, 2, 2)));
        e.set_selection(Some(mask.clone()));
        // The same mask again records nothing.
        e.set_selection(Some(mask));
        e.set_selection(Some(Arc::new(SelectionMask::from_rect(4, 4, RectI::new(1, 1, 3, 3)))));
        e.set_selection(None);
        e.set_selection(None);
        let names: Vec<&str> = e.sprite().unwrap().history().names().collect();
        assert_eq!(names, [tr(text::History_Open), tr(text::History_Select), tr(text::History_ModifySelection), tr(text::History_Deselect)]);
    }

    #[test]
    fn a_waiting_curve_keeps_painting_its_cel_when_the_frame_moves() {
        use crate::tools::{Modifiers, ToolId, ToolManager, ToolPointer};
        let mut e = Editor::new(EditorSettings::default());
        let mut tools = ToolManager::new();
        let mut sprite = Sprite::create(8, 8, "t", "Layer 1", 0);
        sprite.insert_frame(1, None, false);
        let layer = sprite.active_layer().unwrap();
        sprite.get_writable(layer, 1).fill(0xFF44_5566);
        tools.open_sprite(&mut e, sprite, None);
        tools.select(&mut e, ToolId::Curve);
        let p = |x: f64, y: f64| ToolPointer::at(x, y, false, Modifiers::NONE);
        tools.active_mut().down(&mut e, p(0.5, 0.5));
        tools.active_mut().drag(&mut e, p(6.5, 0.5));
        tools.active_mut().up(&mut e, p(6.5, 0.5));
        // The timeline drags frame 0 behind frame 1 while the curve waits for its bend, and records it.
        e.sprite_mut().unwrap().move_frames(0, 0, 2);
        e.commit("Move Frames");
        let version = e.sprite().unwrap().version();
        tools.active_mut().hover(&mut e, p(3.5, 5.5));
        let sprite = e.sprite().unwrap();
        // The frame now in slot 0 is untouched; the curve's cel (now frame 1) shows the bent curve.
        assert!(sprite.get_buffer(layer, 0).unwrap().pixels().iter().all(|&c| c == 0xFF44_5566));
        assert_eq!(sprite.get_buffer(layer, 1).unwrap().get(3, 5), argb::BLACK);
        // Painting doesn't count as a change of the sprite: onion skins aren't rebuilt for every move.
        assert_eq!(sprite.version(), version);
        // The recorded move kept the straight curve: the history's copy wasn't painted on.
        e.sprite_mut().unwrap().revert();
        let sprite = e.sprite().unwrap();
        assert_eq!(sprite.get_buffer(layer, 1).unwrap().get(3, 0), argb::BLACK);
        assert_eq!(sprite.get_buffer(layer, 1).unwrap().get(3, 5), 0);
    }

    #[test]
    fn a_waiting_curve_stops_painting_a_tilemap_cel_redrawn_from_its_tiles() {
        use crate::tools::{Modifiers, ToolId, ToolManager, ToolPointer};
        let mut e = Editor::new(EditorSettings::default());
        let mut tools = ToolManager::new();
        let mut sprite = Sprite::create(8, 8, "t", "Layer 1", 0);
        let layer = sprite.active_layer().unwrap();
        sprite.pixel_layer_mut(layer).unwrap().tileset = Some(crate::layers::Tileset::new(4, 4));
        tools.open_sprite(&mut e, sprite, None);
        tools.select(&mut e, ToolId::Curve);
        let p = |x: f64, y: f64| ToolPointer::at(x, y, false, Modifiers::NONE);
        tools.active_mut().down(&mut e, p(0.5, 0.5));
        tools.active_mut().drag(&mut e, p(6.5, 0.5));
        tools.active_mut().up(&mut e, p(6.5, 0.5));
        // Recording a step redraws the tilemap cel from its tiles into a new buffer, as `Tilemaps.Sync` does in C#.
        e.commit("Move Frames");
        assert_eq!(e.sprite().unwrap().get_buffer(layer, 0).unwrap().get(3, 0), argb::BLACK);
        // More redraws put more new buffers in its place; none of them may be taken for the curve's buffer, even one
        // given the freed address of another.
        let image = e.sprite().unwrap().get_cel(layer, 0).unwrap().image;
        for tile in [0, 1, 0, 1, 0] {
            crate::tilemap::set_tile(e.sprite_mut().unwrap(), layer, image, 1, 1, tile);
        }
        let before = (**e.sprite().unwrap().get_buffer(layer, 0).unwrap()).clone();
        tools.active_mut().hover(&mut e, p(3.5, 5.5));
        assert_eq!(**e.sprite().unwrap().get_buffer(layer, 0).unwrap(), before);
    }

    #[test]
    fn a_waiting_curve_keeps_bending_after_its_cel_is_recoloured() {
        use crate::tools::{Modifiers, ToolId, ToolManager, ToolPointer};
        let mut e = Editor::new(EditorSettings::default());
        let mut tools = ToolManager::new();
        tools.open_sprite(&mut e, Sprite::create(8, 8, "t", "Layer 1", 0), None);
        let layer = e.sprite().unwrap().active_layer().unwrap();
        tools.select(&mut e, ToolId::Curve);
        let p = |x: f64, y: f64| ToolPointer::at(x, y, false, Modifiers::NONE);
        tools.active_mut().down(&mut e, p(0.5, 0.5));
        tools.active_mut().drag(&mut e, p(6.5, 0.5));
        tools.active_mut().up(&mut e, p(6.5, 0.5));
        // The Palette panel replacing a colour edits the cel's pixels in place, curve and all.
        e.sprite_mut().unwrap().get_writable(layer, 0).set(7, 7, 0xFF12_3456);
        tools.active_mut().hover(&mut e, p(3.5, 5.5));
        let buffer = e.sprite().unwrap().get_buffer(layer, 0).unwrap().clone();
        assert_eq!(buffer.get(3, 5), argb::BLACK);
        assert_eq!(buffer.get(3, 0), 0);
    }

    #[test]
    fn a_waiting_curve_draws_out_of_sight_once_a_recorded_cel_is_written_again() {
        use crate::tools::{Modifiers, ToolId, ToolManager, ToolPointer};
        let mut e = Editor::new(EditorSettings::default());
        let mut tools = ToolManager::new();
        tools.open_sprite(&mut e, Sprite::create(8, 8, "t", "Layer 1", 0), None);
        let layer = e.sprite().unwrap().active_layer().unwrap();
        tools.select(&mut e, ToolId::Curve);
        let p = |x: f64, y: f64| ToolPointer::at(x, y, false, Modifiers::NONE);
        tools.active_mut().down(&mut e, p(0.5, 0.5));
        tools.active_mut().drag(&mut e, p(6.5, 0.5));
        tools.active_mut().up(&mut e, p(6.5, 0.5));
        // A step is recorded (the cel's buffer is frozen in C#), the curve bends on, then the Palette panel writes the
        // cel: C# gives it a copy of the frozen buffer, and the painter goes on drawing on the frozen one.
        e.commit("Move Frames");
        tools.active_mut().hover(&mut e, p(3.5, 5.5));
        assert_eq!(e.sprite().unwrap().get_buffer(layer, 0).unwrap().get(3, 5), argb::BLACK);
        e.sprite_mut().unwrap().get_writable(layer, 0).set(7, 7, 0xFF12_3456);
        let before = (**e.sprite().unwrap().get_buffer(layer, 0).unwrap()).clone();
        tools.active_mut().hover(&mut e, p(3.5, 2.5));
        assert_eq!(**e.sprite().unwrap().get_buffer(layer, 0).unwrap(), before);
    }

    #[test]
    fn format_fills_the_placeholders() {
        assert_eq!(format("X {0}  Y {1} {0}", &[&3, &-0.0f64]), "X 3  Y -0 3");
    }
}
