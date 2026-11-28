//! The view state of an open sprite (`UI/SpriteView.cs`): zoom, scroll position, symmetry axes, guides and the
//! composited image the canvas shows. The window turns [`SpriteView::display`] into a texture; everything else here is
//! plain arithmetic, so it is tested without a window.

use std::collections::HashSet;
use std::sync::Arc;

use crate::argb;
use crate::buffer::PixelBuffer;
use crate::compositor;
use crate::geometry::RectI;
use crate::settings::EditorSettings;
use crate::sprite::Sprite;

/// A horizontal or vertical guide line at a pixel edge, dragged out of a ruler.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Guide {
    pub vertical: bool,
    pub position: i32,
}

/// What the onion skin was built from, so it is rebuilt only when one of these changes.
#[derive(Clone, Debug, PartialEq)]
struct OnionKey {
    frame: i32,
    version: u64,
    state: Option<usize>,
    previous: i32,
    next: i32,
    opacity: i32,
    tint: bool,
    tag_only: bool,
    looped: bool,
}

/// Hands out [`SpriteView::id`]s.
static NEXT_VIEW: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// An open sprite and how it is shown.
#[derive(Debug)]
pub struct SpriteView {
    id: u64,
    pub sprite: Sprite,
    zoom: f64,
    pan_x: f64,
    pan_y: f64,
    /// The size of the canvas the sprite is shown in, in screen pixels.
    pub viewport: (f64, f64),
    pub needs_fit: bool,
    /// Twice the positions of the symmetry axes.
    pub axis_x2: i32,
    pub axis_y2: i32,
    pub ants_phase: i32,
    /// Guide lines dragged out of the rulers, at pixel edges of the sprite.
    pub guides: Vec<Guide>,
    /// The frame shown while the animation plays; `None` shows the active frame.
    pub play_frame: Option<i32>,
    composite: PixelBuffer,
    display: PixelBuffer,
    onion: Option<PixelBuffer>,
    onion_key: Option<OnionKey>,
    dirty: RectI,
    dirty_all: bool,
    shown_frame: i32,
    shown_onion: bool,
}

impl SpriteView {
    pub const ZOOM_LEVELS: [f64; 18] = [0.125, 0.25, 0.5, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 8.0, 10.0, 12.0, 16.0, 20.0, 24.0, 32.0, 48.0, 64.0];

    pub fn new(sprite: Sprite) -> Self {
        let (w, h) = (sprite.width(), sprite.height());
        Self {
            id: NEXT_VIEW.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            sprite,
            zoom: 1.0,
            pan_x: 0.0,
            pan_y: 0.0,
            viewport: (0.0, 0.0),
            needs_fit: true,
            axis_x2: w,
            axis_y2: h,
            ants_phase: 0,
            guides: Vec::new(),
            play_frame: None,
            composite: PixelBuffer::new(w, h),
            display: PixelBuffer::new(w, h),
            onion: None,
            onion_key: None,
            dirty: RectI::EMPTY,
            dirty_all: true,
            shown_frame: -1,
            shown_onion: false,
        }
    }

    /// Tells this view apart from every other one, for edits that must stay with the document they began on.
    pub fn id(&self) -> u64 {
        self.id
    }

    pub fn zoom(&self) -> f64 {
        self.zoom
    }

    /// Canvas position of the sprite's top-left corner.
    pub fn pan(&self) -> (f64, f64) {
        (self.pan_x, self.pan_y)
    }

    pub fn shown_frame(&self) -> i32 {
        (self.play_frame.unwrap_or(self.sprite.active_frame())).clamp(0, self.sprite.frame_count() - 1)
    }

    /// The composited frame as of the last [`SpriteView::update`], without the onion skin.
    pub fn composite(&self) -> &PixelBuffer {
        &self.composite
    }

    /// What the canvas draws: the composite over the onion skin, unpremultiplied ARGB.
    pub fn display(&self) -> &PixelBuffer {
        &self.display
    }

    pub fn to_screen(&self, x: f64, y: f64) -> (f64, f64) {
        (x * self.zoom + self.pan_x, y * self.zoom + self.pan_y)
    }

    pub fn to_document(&self, x: f64, y: f64) -> (f64, f64) {
        ((x - self.pan_x) / self.zoom, (y - self.pan_y) / self.zoom)
    }

    /// Marks an area of the sprite (or all of it) to be composited again.
    pub fn mark_dirty(&mut self, area: Option<RectI>) {
        match area {
            Some(r) => self.dirty = if self.dirty.is_empty() { r } else { RectI::union(self.dirty, r) },
            None => self.dirty_all = true,
        }
    }

    /// Composites what changed. Returns the area of [`SpriteView::display`] that changed, if any.
    pub fn update(&mut self, settings: &EditorSettings) -> Option<RectI> {
        let (w, h) = (self.sprite.width(), self.sprite.height());
        if self.composite.width() != w || self.composite.height() != h {
            self.composite = PixelBuffer::new(w, h);
            self.display = PixelBuffer::new(w, h);
            self.dirty_all = true;
            // Axes follow the centre unless the sprite keeps its size.
            self.axis_x2 = w;
            self.axis_y2 = h;
        }
        let frame = self.shown_frame();
        let onion = settings.onion_skin
            && self.play_frame.is_none()
            && self.sprite.frame_count() > 1
            && (settings.onion_previous > 0 || settings.onion_next > 0);
        if frame != self.shown_frame || onion != self.shown_onion {
            self.dirty_all = true;
        }
        if onion {
            let key = OnionKey {
                frame,
                version: self.sprite.version(),
                state: self.sprite.history().current_state().map(|s| Arc::as_ptr(s) as usize),
                previous: settings.onion_previous,
                next: settings.onion_next,
                opacity: settings.onion_opacity,
                tint: settings.onion_tint,
                tag_only: settings.onion_tag_only,
                looped: settings.onion_loop,
            };
            if self.onion.is_none() || self.onion_key.as_ref() != Some(&key) {
                self.onion = Some(build_onion(&self.sprite, frame, settings));
                self.onion_key = Some(key);
                self.dirty_all = true;
            }
        } else {
            self.onion = None;
        }
        if !self.dirty_all && self.dirty.is_empty() {
            return None;
        }
        let area = if self.dirty_all { self.sprite.bounds() } else { self.composite.clip(self.dirty) };
        self.dirty_all = false;
        self.dirty = RectI::EMPTY;
        self.shown_frame = frame;
        self.shown_onion = onion;
        if area.is_empty() {
            return None;
        }
        compositor::compose(&self.sprite, frame, &mut self.composite, area, true, None);
        let width = self.composite.width();
        for y in area.top..area.bottom {
            for x in area.left..area.right {
                let i = (y * width + x) as usize;
                let mut c = self.composite.pixels()[i];
                if let Some(onion) = &self.onion {
                    let under = onion.pixels()[i];
                    if under >> 24 != 0 {
                        c = argb::over(under, c, 255);
                    }
                }
                self.display.pixels_mut()[i] = c;
            }
        }
        Some(area)
    }

    // ------------------------------------------------------------------ navigation

    pub fn pan_by(&mut self, dx: f64, dy: f64) {
        self.pan_x += dx;
        self.pan_y += dy;
        self.clamp_pan();
    }

    /// Keeps at least a corner of the sprite inside the viewport.
    fn clamp_pan(&mut self) {
        let (vw, vh) = self.viewport;
        if vw <= 0.0 || vh <= 0.0 {
            return;
        }
        let w = self.sprite.width() as f64 * self.zoom;
        let h = self.sprite.height() as f64 * self.zoom;
        let margin = 40.0;
        self.pan_x = net_clamp(self.pan_x, margin - w, vw - margin);
        self.pan_y = net_clamp(self.pan_y, margin - h, vh - margin);
    }

    /// Zooms so the sprite point under `anchor` (a canvas position) stays there.
    pub fn zoom_to(&mut self, zoom: f64, anchor: (f64, f64)) {
        let zoom = net_clamp(zoom, Self::ZOOM_LEVELS[0], Self::ZOOM_LEVELS[Self::ZOOM_LEVELS.len() - 1]);
        let (x, y) = self.to_document(anchor.0, anchor.1);
        self.zoom = zoom;
        self.pan_x = (anchor.0 - x * zoom).round_ties_even();
        self.pan_y = (anchor.1 - y * zoom).round_ties_even();
        self.clamp_pan();
    }

    pub fn zoom_step(&mut self, zoom_in: bool, anchor: (f64, f64)) {
        let levels = &Self::ZOOM_LEVELS;
        let next = if zoom_in {
            levels.iter().copied().find(|&z| z > self.zoom * 1.001).unwrap_or(levels[levels.len() - 1])
        } else {
            levels.iter().copied().rev().find(|&z| z < self.zoom * 0.999).unwrap_or(levels[0])
        };
        self.zoom_to(next, anchor);
    }

    pub fn zoom_at_document(&mut self, x: f64, y: f64, zoom_in: bool) {
        let anchor = self.to_screen(x, y);
        self.zoom_step(zoom_in, anchor);
    }

    pub fn viewport_center(&self) -> (f64, f64) {
        (self.viewport.0 / 2.0, self.viewport.1 / 2.0)
    }

    /// The largest zoom level that shows the entire sprite.
    pub fn fit(&mut self) {
        let (vw, vh) = self.viewport;
        if vw <= 0.0 || vh <= 0.0 {
            return;
        }
        let available = ((vw - 48.0) / self.sprite.width() as f64).min((vh - 48.0) / self.sprite.height() as f64);
        self.zoom = last_level_at_most(available);
        self.center();
        self.needs_fit = false;
    }

    /// Zooms so an area of the sprite fills the view and centres it.
    pub fn fit_area(&mut self, area: RectI) {
        let (vw, vh) = self.viewport;
        if vw <= 0.0 || vh <= 0.0 || area.width() <= 0 || area.height() <= 0 {
            return;
        }
        let available = ((vw - 48.0) / area.width() as f64).min((vh - 48.0) / area.height() as f64);
        self.zoom = last_level_at_most(available);
        self.pan_x = (vw / 2.0 - (area.left as f64 + area.width() as f64 / 2.0) * self.zoom).round_ties_even();
        self.pan_y = (vh / 2.0 - (area.top as f64 + area.height() as f64 / 2.0) * self.zoom).round_ties_even();
        self.clamp_pan();
        self.needs_fit = false;
    }

    pub fn center(&mut self) {
        let (vw, vh) = self.viewport;
        self.pan_x = ((vw - self.sprite.width() as f64 * self.zoom) / 2.0).round_ties_even();
        self.pan_y = ((vh - self.sprite.height() as f64 * self.zoom) / 2.0).round_ties_even();
    }
}

fn last_level_at_most(available: f64) -> f64 {
    SpriteView::ZOOM_LEVELS.iter().copied().rev().find(|&z| z <= available).unwrap_or(SpriteView::ZOOM_LEVELS[0])
}

/// `Math.Clamp(double)`: C# throws when `min > max` (a viewport narrower than the margins); this gives `max`, as
/// [`crate::dotnet`]'s integer clamp does, rather than taking the app down.
fn net_clamp(value: f64, min: f64, max: f64) -> f64 {
    if min > max {
        return max;
    }
    value.max(min).min(max)
}

/// The neighbouring frames, faded and tinted (red before, blue after), drawn under the current frame.
fn build_onion(sprite: &Sprite, frame: i32, settings: &EditorSettings) -> PixelBuffer {
    let mut result = PixelBuffer::new(sprite.width(), sprite.height());
    let tag = if settings.onion_tag_only { sprite.tag_at(frame) } else { None };
    let from = tag.map_or(0, |t| t.from);
    let to = tag.map_or(sprite.frame_count() - 1, |t| t.to).min(sprite.frame_count() - 1);
    let span = to - from + 1;
    let mut used: HashSet<i32> = HashSet::from([frame]);
    let mut add = |result: &mut PixelBuffer, mut f: i32, distance: i32, tint: u32| {
        if settings.onion_loop && span > 1 {
            f = from + ((f - from) % span + span) % span;
        }
        if f < from || f > to || !used.insert(f) {
            return;
        }
        let flat = compositor::flatten(sprite, f, false, None);
        let opacity = settings.onion_opacity * 255 / 100 / distance;
        for (i, &c) in flat.pixels().iter().enumerate() {
            if c >> 24 == 0 {
                continue;
            }
            let c = if settings.onion_tint {
                argb::with_alpha(argb::lerp(argb::opaque(c), tint, 0.55), argb::a(c))
            } else {
                c
            };
            let pixels = result.pixels_mut();
            pixels[i] = argb::over(pixels[i], c, opacity);
        }
    };
    for d in (1..=settings.onion_previous).rev() {
        add(&mut result, frame - d, d, 0xFFFF_3B30);
    }
    for d in (1..=settings.onion_next).rev() {
        add(&mut result, frame + d, d, 0xFF2F_80FF);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(w: i32, h: i32) -> SpriteView {
        let mut v = SpriteView::new(Sprite::new(w, h));
        v.viewport = (800.0, 600.0);
        v
    }

    #[test]
    fn zoom_steps_through_the_levels_around_the_anchor() {
        let mut v = view(32, 32);
        v.zoom_to(4.0, (0.0, 0.0));
        v.zoom_step(true, (100.0, 100.0));
        assert_eq!(v.zoom(), 5.0);
        // The document point under the anchor stays under it (rounded to whole pixels).
        v.zoom_step(false, (100.0, 100.0));
        assert_eq!(v.zoom(), 4.0);
        assert_eq!(v.pan(), (0.0, 0.0));
        v.zoom_to(64.0, (0.0, 0.0));
        v.zoom_step(true, (0.0, 0.0));
        assert_eq!(v.zoom(), 64.0);
        v.zoom_to(0.01, (0.0, 0.0));
        assert_eq!(v.zoom(), 0.125);
    }

    #[test]
    fn fit_picks_the_largest_level_that_shows_everything() {
        let mut v = view(64, 64);
        v.fit();
        // (600 - 48) / 64 = 8.6
        assert_eq!(v.zoom(), 8.0);
        assert_eq!(v.pan(), (144.0, 44.0));
        assert!(!v.needs_fit);
    }

    #[test]
    fn panning_keeps_a_corner_in_view() {
        let mut v = view(10, 10);
        v.zoom_to(1.0, (0.0, 0.0));
        v.pan_by(-1000.0, 5000.0);
        assert_eq!(v.pan(), (30.0, 560.0));
    }

    #[test]
    fn rounding_follows_dotnet() {
        let mut v = view(1, 1);
        v.viewport = (3.0, 3.0);
        // (3 - 1 * 1) / 2 = 1; (5 - 2) / 2 = 1.5 rounds to 2 (even), not away from zero.
        v.center();
        assert_eq!(v.pan(), (1.0, 1.0));
        v.viewport = (5.0, 5.0);
        v.zoom_to(2.0, (0.0, 0.0));
        v.center();
        assert_eq!(v.pan(), (2.0, 2.0));
        v.viewport = (7.0, 7.0);
        // (7 - 2) / 2 = 2.5 rounds to 2.
        v.center();
        assert_eq!(v.pan(), (2.0, 2.0));
    }
}
