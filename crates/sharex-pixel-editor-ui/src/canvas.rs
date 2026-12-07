//! `CanvasView`: the canvas element and the window's part of it. It draws the pasteboard, the sprite's shadow, the
//! sprite over its transparency checker (from [`crate::picture`], uploaded in tiles) and the pixel grid, and pans
//! (middle button, or Space with the left button) and zooms (the wheel). The rulers, guides, grids, tiling, symmetry
//! axes, slices, the selection and the tools' overlays and input come in the next parts of #125.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    Bounds, ContentMask, Context, Corners, CursorStyle, DispatchPhase, Entity, HitboxBehavior, IntoElement, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, Point, RenderImage, ScrollEvent, Styled, Window, canvas, fill, point, px, size,
};
use sharex_l10n::{pixel_editor as s, tr};
use sharex_pixel_editor::argb;
use sharex_pixel_editor::painter::SymmetryMode;
use sharex_pixel_editor::settings::{EditorSettings, TiledMode};
use sharex_pixel_editor::view::SpriteView;
use sharex_theme::Rgba8;
use sharex_theme::pixel_editor::{colors as pc, metrics as pm};
use sharex_ui::hairline::line;
use sharex_ui::hsla;

use crate::overlays::{self, Overlays};
use crate::tool_overlays;
use crate::picture::{self, Checker, Picture, Placement, Updated};
use crate::window::PixelEditorWindow;

/// The canvas's place in the window and size the last time it was painted (logical pixels), which the view fits and
/// zooms against, and how many times it has been painted.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Geometry {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub painted: u64,
}

/// The sprite's picture and its tiles as GPUI images, kept between frames and brought up to date as the view or the
/// pixels change.
#[derive(Default)]
pub(crate) struct CanvasImages {
    /// What the picture was made for: the view, how it is placed and the checker.
    key: Option<(u64, Placement, Checker)>,
    picture: Option<Picture>,
    tiles: Vec<Arc<RenderImage>>,
    /// Tiles replaced since the last frame, for the canvas to drop from GPUI's atlas.
    stale: Vec<Arc<RenderImage>>,
}

fn tile_image(picture: &Picture, index: usize) -> Arc<RenderImage> {
    let (_, _, w, h) = picture.tile_rect(index);
    let image = image::RgbaImage::from_raw(w, h, picture.tile_pixels(index)).expect("a tile's pixels fill it");
    Arc::new(RenderImage::new([image::Frame::new(image)]))
}

impl CanvasImages {
    /// Brings the tiles up to date: the pixels in `changed` (document coordinates) changed since the last frame.
    fn sync(&mut self, view_id: u64, display: &sharex_pixel_editor::PixelBuffer, changed: Option<sharex_pixel_editor::RectI>, place: Placement, checker: Checker) {
        let key = (view_id, place, checker);
        if self.key == Some(key) && changed.is_none() {
            return;
        }
        if self.key == Some(key)
            && let (Some(p), Some(a)) = (&mut self.picture, changed)
            && let Updated::Changed(rects) = picture::update(p, display, place, checker, (a.left, a.top, a.right, a.bottom))
        {
            let touched: std::collections::BTreeSet<usize> = rects.into_iter().flat_map(|r| p.tiles_touching(r)).collect();
            for t in touched {
                let fresh = tile_image(p, t);
                self.stale.push(std::mem::replace(&mut self.tiles[t], fresh));
            }
            return;
        }
        // Another placement, or nothing was on the canvas last time (the sprite may have grown onto it): a new picture.
        self.key = Some(key);
        self.stale.append(&mut self.tiles);
        self.picture = picture::visible(display, place, checker);
        if let Some(p) = &self.picture {
            self.tiles = (0..p.tile_count()).map(|t| tile_image(p, t)).collect();
        }
    }

    fn clear(&mut self) {
        self.key = None;
        self.picture = None;
        self.stale.append(&mut self.tiles);
    }

    /// The tiles and where each goes (logical pixels from the canvas's top left).
    fn placed_tiles(&self) -> Vec<PlacedTile> {
        let Some(p) = &self.picture else { return Vec::new() };
        let scale = p.device_width as f32 / p.width.max(f32::MIN_POSITIVE);
        self.tiles
            .iter()
            .enumerate()
            .map(|(i, image)| {
                let (x, y, w, h) = p.tile_rect(i);
                ((p.x + x as f32 / scale, p.y + y as f32 / scale, w as f32 / scale, h as f32 / scale), image.clone())
            })
            .collect()
    }
}

/// A tile and where it goes: x, y, width and height in logical pixels from the canvas's top left.
type PlacedTile = ((f32, f32, f32, f32), Arc<RenderImage>);

/// The canvas's state in the window: its size, the picture, the pan in progress, Space held and the pointer.
#[derive(Default)]
pub(crate) struct CanvasState {
    pub geometry: Rc<Cell<Geometry>>,
    images: CanvasImages,
    /// Where a pan with the middle button (or Space and the left button) last was (`_panLast`).
    pan_last: Option<(f64, f64)>,
    /// `SpaceHeld`: Space is down, so the left button pans.
    pub space_held: bool,
    /// The pointer is over the canvas (`_hovering`).
    hovering: bool,
    /// The status bar's pointer readout (`_cursorInfo`), set as the pointer moves (`UpdateCursorStatus`).
    pub cursor_info: String,
    /// The last fit of a sprite just opened: the view, the paint count and the canvas size it used.
    fit: Option<(u64, u64, (f64, f64))>,
    /// Where the rulers mark the pointer, in sprite pixels (`_rulerTop.SetMarker(px + 0.5)`).
    pub marker: Option<(f64, f64)>,
    /// The pointer on the canvas, for the Move tool's guide cursor.
    pub pointer: Option<(f64, f64)>,
    /// A stroke of the active tool is in progress (`_toolDown`), with the right button (`_toolRight`).
    pub tool_down: bool,
    pub tool_right: bool,
    /// The pixel under the pointer (`_hoverPixel`), where the brush preview shows.
    pub hover_pixel: (i32, i32),
    /// The Spray tool's timer while its button is held.
    pub tool_timer: Option<gpui::Task<()>>,
}

/// Lines of a grid (`DrawGrid`): the x of each vertical line and the y of each horizontal one (canvas coordinates, on
/// pixel centres), and how far they reach.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct GridLines {
    pub xs: Vec<f64>,
    pub ys: Vec<f64>,
    pub x_span: (f64, f64),
    pub y_span: (f64, f64),
}

/// `DrawGrid`: a line every `cell` sprite pixels on the visible part of the sprite. `Math.Round` rounds halves to
/// even.
pub(crate) fn grid_lines(zoom: f64, pan: (f64, f64), sprite: (i32, i32), viewport: (f64, f64), cell: (i32, i32)) -> GridLines {
    let (cw, ch) = (cell.0.max(1), cell.1.max(1));
    let to_doc = |x: f64, y: f64| ((x - pan.0) / zoom, (y - pan.1) / zoom);
    let to_screen = |x: f64, y: f64| (x * zoom + pan.0, y * zoom + pan.1);
    let (left, top) = to_doc(0.0, 0.0);
    let (right, bottom) = to_doc(viewport.0, viewport.1);
    let x0 = (((left / cw as f64).floor() as i64) * cw as i64).max(0);
    let x1 = (right.ceil() as i64).min(sprite.0 as i64);
    let y0 = (((top / ch as f64).floor() as i64) * ch as i64).max(0);
    let y1 = (bottom.ceil() as i64).min(sprite.1 as i64);
    let (sy0, sy1) = (to_screen(0.0, top.max(0.0)).1, to_screen(0.0, bottom.min(sprite.1 as f64)).1);
    let (sx0, sx1) = (to_screen(left.max(0.0), 0.0).0, to_screen(right.min(sprite.0 as f64), 0.0).0);
    let mut lines = GridLines { x_span: (sx0, sx1), y_span: (sy0, sy1), ..Default::default() };
    let mut x = x0;
    while x <= x1 {
        lines.xs.push(to_screen(x as f64, 0.0).0.round_ties_even() + 0.5);
        x += cw as i64;
    }
    let mut y = y0;
    while y <= y1 {
        lines.ys.push(to_screen(0.0, y as f64).1.round_ties_even() + 0.5);
        y += ch as i64;
    }
    lines
}

/// What one frame of the canvas draws, taken from the window's state in `render`.
pub(crate) struct Frame {
    /// The sprite's rectangle with its repeats in tiled mode (logical pixels from the canvas's top left).
    area: (f32, f32, f32, f32),
    tiles: Vec<PlacedTile>,
    pixel_grid: Option<GridLines>,
    overlays: Overlays,
    /// The active tool's overlays and the brush preview, with the view's zoom and pan for the preview.
    tool: Vec<tool_overlays::Placed>,
    preview: Option<tool_overlays::Preview>,
    view: (f64, (f64, f64)),
}

/// What `Render` draws over the sprite for `view`: the grid, the active tilemap layer's cells, the frame round the
/// real sprite in tiled mode, the symmetry axes, the guides, the slices and the selection.
fn overlays_of(view: &SpriteView, settings: &EditorSettings, viewport: (f64, f64), accent: Rgba8) -> Overlays {
    let (zoom, pan) = (view.zoom(), view.pan());
    let sprite = &view.sprite;
    let size = (sprite.width(), sprite.height());
    let to_screen = |x: f64, y: f64| view.to_screen(x, y);
    let mut ov = Overlays::default();
    if settings.show_grid && settings.grid_width as f64 * zoom >= 4.0 && settings.grid_height as f64 * zoom >= 4.0 {
        let color = overlays::rgba(EditorSettings::parse_color(&settings.grid_color, 0xFF00_A0FF));
        ov.grid = Some((grid_lines(zoom, pan, size, viewport, (settings.grid_width, settings.grid_height)), overlays::with_opacity(color, 0.55)));
    }
    if let Some(tiles) = sprite.active_layer().and_then(|l| sprite.pixel_layer(l)).and_then(|l| l.tileset.as_ref())
        && tiles.tile_width as f64 * zoom >= 4.0
        && tiles.tile_height as f64 * zoom >= 4.0
    {
        ov.tile_grid = Some(grid_lines(zoom, pan, size, viewport, (tiles.tile_width, tiles.tile_height)));
    }
    if settings.tiled != TiledMode::None {
        // `new Rect(Math.Round(a.X) - 0.5, Math.Round(a.Y) - 0.5, Math.Round(b.X - a.X) + 1, Math.Round(b.Y - a.Y) + 1)`.
        let (a, b) = (to_screen(0.0, 0.0), to_screen(size.0 as f64, size.1 as f64));
        let (l, t) = (a.0.round_ties_even() - 0.5, a.1.round_ties_even() - 0.5);
        ov.tiled_frame = Some((l, t, l + (b.0 - a.0).round_ties_even() + 1.0, t + (b.1 - a.1).round_ties_even() + 1.0));
    }
    let axis = |v: f64| v.round_ties_even() + 0.5;
    if matches!(settings.symmetry, SymmetryMode::Horizontal | SymmetryMode::Both) {
        ov.symmetry.0 = Some(axis(to_screen(view.axis_x2 as f64 / 2.0, 0.0).0));
    }
    if matches!(settings.symmetry, SymmetryMode::Vertical | SymmetryMode::Both) {
        ov.symmetry.1 = Some(axis(to_screen(0.0, view.axis_y2 as f64 / 2.0).1));
    }
    ov.symmetry_color = overlays::with_opacity(accent, 0.9);
    ov.guides = view
        .guides
        .iter()
        .map(|g| {
            let at = to_screen(g.position as f64, g.position as f64);
            (g.vertical, axis(if g.vertical { at.0 } else { at.1 }))
        })
        .collect();
    if settings.show_slices {
        ov.slices = sprite.slices.iter().map(|s| overlays::slice_overlay(s, false, zoom, pan)).collect();
    }
    if let Some(selection) = &sprite.selection {
        ov.selection = Some((overlays::selection_edges(selection.outline(), zoom, pan), view.ants_phase));
    }
    ov
}

/// The checker the settings ask for (`EditorSettings.ParseColor(CheckerColor1, 0xFF8C8C8C)` and the second colour).
fn checker(settings: &EditorSettings) -> Checker {
    Checker {
        color1: EditorSettings::parse_color(&settings.checker_color1, 0xFF8C_8C8C),
        color2: EditorSettings::parse_color(&settings.checker_color2, 0xFFA6_A6A6),
        size: settings.checker_size,
    }
}

impl PixelEditorWindow {
    /// `Render`'s first half: the view gets the canvas's size (`UpdateViewport`, fitting a sprite just opened), is
    /// composited (`View.Update`), and the picture follows. `None` while no sprite is open or before the canvas has a
    /// size.
    pub(crate) fn canvas_frame(&mut self, scale: f32, accent: Rgba8) -> (Option<Frame>, Vec<Arc<RenderImage>>) {
        let geometry = self.canvas.geometry.get();
        let Some((view, settings)) = self.editor.view_with_settings() else {
            self.canvas.images.clear();
            return (None, std::mem::take(&mut self.canvas.images.stale));
        };
        let viewport = (geometry.width as f64, geometry.height as f64);
        if viewport.0 <= 0.0 || viewport.1 <= 0.0 {
            return (None, std::mem::take(&mut self.canvas.images.stale));
        }
        view.viewport = viewport;
        if view.needs_fit {
            view.fit();
            self.canvas.fit = Some((view.id(), geometry.painted, viewport));
        } else if let Some((id, painted, fitted)) = self.canvas.fit
            && geometry.painted > painted
        {
            // C# arranges the canvas before it fits (`ArrangeOverride`). Here the size is the last frame's, which can
            // be stale for the frame that fits: a window opening maximized paints its first frame at its normal size.
            // When the frame that showed the fit was painted at another size, the fit is redone once, before anything
            // could have moved the view.
            self.canvas.fit = None;
            if id == view.id() && fitted != viewport {
                view.fit();
            }
        }
        let changed = view.update(settings);
        let repeat = (settings.tiled.horizontal(), settings.tiled.vertical());
        let place = Placement { zoom: view.zoom(), pan: view.pan(), viewport, scale: scale as f64, repeat };
        let checker = checker(settings);
        let (id, zoom, pan) = (view.id(), view.zoom(), view.pan());
        let sprite = (view.sprite.width(), view.sprite.height());
        self.canvas.images.sync(id, view.display(), changed, place, checker);
        let pixel_grid = (settings.show_pixel_grid && zoom >= settings.pixel_grid_zoom as f64).then(|| grid_lines(zoom, pan, sprite, viewport, (1, 1)));
        let (w, h) = (sprite.0 as f64 * zoom, sprite.1 as f64 * zoom);
        let area = (
            (pan.0 - if repeat.0 { w } else { 0.0 }) as f32,
            (pan.1 - if repeat.1 { h } else { 0.0 }) as f32,
            (w * if repeat.0 { 3.0 } else { 1.0 }) as f32,
            (h * if repeat.1 { 3.0 } else { 1.0 }) as f32,
        );
        let overlays = overlays_of(view, settings, viewport, accent);
        let (tool, preview) = self.tool_frame(zoom, pan);
        let frame = Frame { area, tiles: self.canvas.images.placed_tiles(), pixel_grid, overlays, tool, preview, view: (zoom, pan) };
        (Some(frame), std::mem::take(&mut self.canvas.images.stale))
    }

    /// The active tool's overlays (`Tools.Active.DrawOverlay`) and the brush preview: shown while the pointer is over
    /// the canvas, not panning, and the tool has a tip (`DrawBrushPreview`).
    fn tool_frame(&self, zoom: f64, pan: (f64, f64)) -> (Vec<tool_overlays::Placed>, Option<tool_overlays::Preview>) {
        let Some(view) = self.editor.view() else { return (Vec::new(), None) };
        let mut items = Vec::new();
        self.tools.active().overlay(&self.editor, &mut items);
        let placed = tool_overlays::place(&items, &view.sprite.slices, zoom, pan);
        let settings = &self.editor.settings;
        let preview = if self.canvas.hovering && !self.canvas.space_held && !self.is_panning() && settings.show_brush_preview {
            self.tools.active().preview_tip(&self.editor).map(|tip| {
                let mirror = (
                    matches!(settings.symmetry, SymmetryMode::Horizontal | SymmetryMode::Both),
                    matches!(settings.symmetry, SymmetryMode::Vertical | SymmetryMode::Both),
                );
                let paint = self.tools.active_id().is_paint() && settings.symmetry != SymmetryMode::None;
                tool_overlays::Preview {
                    edges: tool_overlays::tip_edges(&tip),
                    at: tool_overlays::preview_places(self.canvas.hover_pixel, paint, mirror, (view.axis_x2, view.axis_y2)),
                }
            })
        } else {
            None
        };
        (placed, preview)
    }

    /// A point in the window as canvas coordinates (`e.GetPosition(_editor.Canvas)`).
    pub(crate) fn canvas_point(&self, at: Point<Pixels>) -> (f64, f64) {
        let g = self.canvas.geometry.get();
        ((f32::from(at.x) - g.x) as f64, (f32::from(at.y) - g.y) as f64)
    }

    pub(crate) fn is_panning(&self) -> bool {
        self.canvas.pan_last.is_some()
    }

    /// The cursor over the whole window while the pointer is captured (`e.Pointer.Capture`): the canvas's during a
    /// pan or a stroke, a guide's resize cursor while one is dragged.
    pub(crate) fn captured_cursor(&self) -> Option<CursorStyle> {
        if self.is_panning() || self.canvas.tool_down {
            return Some(self.canvas_cursor());
        }
        self.ruler_drag.map(|d| if d.vertical { CursorStyle::ResizeLeftRight } else { CursorStyle::ResizeUpDown })
    }

    /// `SpaceHeld`'s setter.
    pub(crate) fn set_space_held(&mut self, held: bool, cx: &mut Context<Self>) {
        if self.canvas.space_held != held {
            self.canvas.space_held = held;
            cx.notify();
        }
    }

    /// `OnPointerPressed`: the middle button, or the left one with Space held, starts a pan; the left and right
    /// buttons go to the tool.
    fn canvas_press(&mut self, e: &MouseDownEvent, at: (f64, f64), window: &mut Window, cx: &mut Context<Self>) -> bool {
        window.focus(&self.focus, cx);
        if self.editor.view().is_none() {
            return false;
        }
        if e.button == MouseButton::Middle || (self.canvas.space_held && e.button == MouseButton::Left) {
            self.canvas.pan_last = Some(at);
            cx.notify();
            return true;
        }
        self.tool_press(e.button, at, e.click_count, e.modifiers, cx)
    }

    /// `OnPointerMoved`: moves a pan in progress, or updates the pointer's readout (`UpdateCursorStatus`).
    fn canvas_move(&mut self, at: (f64, f64), over: bool, m: gpui::Modifiers, cx: &mut Context<Self>) {
        // A ruler holds the pointer while a guide is dragged out of it; the canvas hears nothing (`Pointer.Capture`).
        if self.ruler_drag.is_some() {
            return;
        }
        self.canvas.pointer = over.then_some(at);
        let Some(view) = self.editor.view_mut() else { return };
        if let Some(last) = self.canvas.pan_last {
            view.pan_by(at.0 - last.0, at.1 - last.1);
            self.canvas.pan_last = Some(at);
            cx.notify();
            return;
        }
        // A stroke keeps the pointer outside the canvas (`Pointer.Capture`).
        if !over && !self.canvas.tool_down {
            self.canvas_pointer_left(cx);
            return;
        }
        let (x, y) = view.to_document(at.0, at.1);
        self.canvas.hovering = true;
        let (px, py) = (x.floor() as i32, y.floor() as i32);
        let info = self.cursor_status(px, py);
        let marker = Some((px as f64 + 0.5, py as f64 + 0.5));
        if info != self.canvas.cursor_info || marker != self.canvas.marker {
            self.canvas.cursor_info = info;
            self.canvas.marker = marker;
        }
        self.tool_move(at, m, cx);
    }

    /// A move that arrives with no button held: GPUI lets go of the pointer on any release, so the stroke's own
    /// release can be missed outside the window; the stroke ends where the pointer is now. GPUI reports one pressed
    /// button only (Windows and X11 the first of left, middle, right), so any button reported means the stroke may
    /// still be held. Wayland's backend forgets the pressed button on any release, so there another button's click
    /// during a stroke ends it.
    pub(crate) fn missed_release(&mut self, at: (f64, f64), pressed: Option<MouseButton>, m: gpui::Modifiers, cx: &mut Context<Self>) {
        let button = if self.canvas.tool_right { MouseButton::Right } else { MouseButton::Left };
        // During a pan the middle button is the one held; the pan's end cancels the stroke instead.
        if self.canvas.tool_down && !self.is_panning() && pressed.is_none() {
            self.tool_release(button, at, m, cx);
        }
    }

    /// `OnPointerExited`.
    pub(crate) fn canvas_pointer_left(&mut self, cx: &mut Context<Self>) {
        if self.canvas.hovering {
            self.canvas.hovering = false;
            self.canvas.cursor_info.clear();
            self.canvas.marker = None;
            cx.notify();
        }
    }

    /// `OnPointerReleased`: ends a pan, or the tool's stroke.
    fn canvas_release(&mut self, e: &MouseUpEvent, at: (f64, f64), cx: &mut Context<Self>) {
        if self.canvas.pan_last.take().is_some() {
            // Any release ends the pan and lets go of the pointer, and C# cancels a stroke that loses the pointer
            // (`OnPointerCaptureLost`).
            self.abort_tool(cx);
            cx.notify();
            return;
        }
        self.tool_release(e.button, at, e.modifiers, cx);
    }

    /// `OnPointerWheelChanged`: Alt changes the brush size, Shift pans sideways 48 per notch, the wheel zooms a level
    /// per step around the pointer, and a sideways wheel pans.
    fn canvas_wheel(&mut self, e: &ScrollEvent, at: (f64, f64), window: &mut Window, cx: &mut Context<Self>) {
        let (dx, dy) = sharex_ui::wheel::notches(e.delta, e.modifiers.shift);
        // A ruler holds the pointer while a guide is dragged out of it, and takes the wheel (`Pointer.Capture`).
        if self.editor.view().is_none() || self.ruler_drag.is_some() {
            return;
        }
        if e.modifiers.alt && dy != 0.0 {
            self.execute(if dy > 0.0 { "tool.brushLarger" } else { "tool.brushSmaller" }, window, cx);
            return;
        }
        let Some(view) = self.editor.view_mut() else { return };
        if e.modifiers.shift {
            view.pan_by(dy * 48.0, 0.0);
        } else if dy != 0.0 {
            view.zoom_step(dy > 0.0, at);
        } else {
            view.pan_by(dx * 48.0, 0.0);
        }
        cx.notify();
    }

    /// A trackpad pinch (#1522, macOS's magnify gesture): zooms a level around its centre each time its magnification
    /// adds up to a step's worth, as the wheel zooms a level per notch.
    fn canvas_pinch(&mut self, e: &gpui::PinchEvent, at: (f64, f64), cx: &mut Context<Self>) {
        if self.ruler_drag.is_some() {
            return;
        }
        let steps = self.pinch.add(e.delta, e.phase);
        let Some(view) = self.editor.view_mut() else { return };
        for _ in 0..steps.unsigned_abs() {
            view.zoom_step(steps > 0, at);
        }
        if steps != 0 {
            cx.notify();
        }
    }

    /// `UpdateCursorStatus`: the pixel under the pointer, its colour when it isn't clear, and the selection's size.
    fn cursor_status(&self, x: i32, y: i32) -> String {
        let mut text = match self.editor.sample_color(x, y, true) {
            Some(c) if c >> 24 != 0 => format!("X: {x}  Y: {y}   #{}", argb::to_hex(c)),
            _ => format!("X: {x}  Y: {y}"),
        };
        if let Some(selection) = self.editor.sprite().and_then(|s| s.selection.as_ref())
            && !selection.is_empty()
        {
            let b = selection.bounds();
            text.push_str("   ");
            text.push_str(&tr(s::Status_Selection).replace("{0}", &b.width().to_string()).replace("{1}", &b.height().to_string()));
        }
        text
    }
}

fn paint_grid(window: &mut Window, origin: Point<Pixels>, lines: &GridLines, color: Rgba8) {
    let (ox, oy) = (f32::from(origin.x), f32::from(origin.y));
    let (sy0, sy1) = (lines.y_span.0 as f32, lines.y_span.1 as f32);
    for &x in &lines.xs {
        line(window, true, ox + x as f32, oy + sy0, sy1 - sy0, color);
    }
    let (sx0, sx1) = (lines.x_span.0 as f32, lines.x_span.1 as f32);
    for &y in &lines.ys {
        line(window, false, oy + y as f32, ox + sx0, sx1 - sx0, color);
    }
}

fn rect(origin: Point<Pixels>, (x, y, w, h): (f32, f32, f32, f32)) -> Bounds<Pixels> {
    Bounds::new(point(origin.x + px(x), origin.y + px(y)), size(px(w), px(h)))
}

/// The canvas. `stale` are tiles replaced since the last frame, dropped from GPUI's atlas as it paints. A
/// `captured` cursor is set for the whole window, as C#'s captured pointer keeps it.
pub(crate) fn element(
    owner: Entity<PixelEditorWindow>,
    frame: Option<Frame>,
    geometry: Rc<Cell<Geometry>>,
    stale: Vec<Arc<RenderImage>>,
    cursor: CursorStyle,
    captured: Option<CursorStyle>,
) -> impl IntoElement {
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |bounds, hitbox, window, _| {
            for image in stale {
                let _ = window.drop_image(image);
            }
            let was = geometry.get();
            let now = Geometry {
                x: f32::from(bounds.origin.x),
                y: f32::from(bounds.origin.y),
                width: f32::from(bounds.size.width),
                height: f32::from(bounds.size.height),
                painted: was.painted + 1,
            };
            geometry.set(now);
            if (was.width, was.height) != (now.width, now.height) {
                // The view fits and zooms against this size; it takes it on the next render.
                window.on_next_frame(|window, _| window.refresh());
            }
            let origin = bounds.origin;
            window.with_content_mask(Some(ContentMask { bounds }), |window| {
                window.paint_quad(fill(bounds, hsla(pc::PASTEBOARD)));
                if let Some(f) = &frame {
                    let (x, y, w, h) = f.area;
                    let shadow = pm::SHADOW_SIZE;
                    window.paint_quad(fill(rect(origin, (x - shadow, y - shadow, w + shadow * 2.0, h + shadow * 2.0)), hsla(pc::SHADOW)));
                    for (place, image) in &f.tiles {
                        let b = rect(origin, *place);
                        let _ = window.paint_image(b, b, Corners::default(), image.clone(), 0, false);
                    }
                    if let Some(grid) = &f.pixel_grid {
                        paint_grid(window, origin, grid, pc::PIXEL_GRID);
                    }
                    let size = (f32::from(bounds.size.width) as f64, f32::from(bounds.size.height) as f64);
                    overlays::paint(window, origin, size, &f.overlays);
                    tool_overlays::paint(window, origin, &f.tool);
                    if let Some(preview) = &f.preview {
                        tool_overlays::paint_preview(window, origin, preview, f.view.0, f.view.1, size);
                    }
                }
            });
            if let Some(captured) = captured {
                window.set_window_cursor_style(captured);
            } else {
                window.set_cursor_style(cursor, &hitbox);
            }

            let at = move |p: Point<Pixels>| (f32::from(p.x - origin.x) as f64, f32::from(p.y - origin.y) as f64);
            let (o, h) = (owner.clone(), hitbox.clone());
            window.on_mouse_event(move |e: &MouseDownEvent, phase, window, cx| {
                // A pan goes on outside the canvas: the move and release listeners are the window's.
                if phase == DispatchPhase::Bubble && h.is_hovered(window) && o.update(cx, |v, cx| v.canvas_press(e, at(e.position), window, cx)) {
                    cx.stop_propagation();
                }
            });
            let (o, h) = (owner.clone(), hitbox.clone());
            window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
                if phase == DispatchPhase::Bubble {
                    let over = h.is_hovered(window);
                    o.update(cx, |v, cx| {
                        v.missed_release(at(e.position), e.pressed_button, e.modifiers, cx);
                        v.canvas_move(at(e.position), over, e.modifiers, cx);
                    });
                }
            });
            let o = owner.clone();
            window.on_mouse_event(move |e: &MouseUpEvent, phase, _, cx| {
                if phase == DispatchPhase::Bubble {
                    o.update(cx, |v, cx| v.canvas_release(e, at(e.position), cx));
                }
            });
            let (o, h) = (owner.clone(), hitbox.clone());
            window.on_mouse_event(move |e: &gpui::PinchEvent, phase, window, cx| {
                if phase == DispatchPhase::Bubble && h.should_handle_scroll(window) {
                    o.update(cx, |v, cx| v.canvas_pinch(e, at(e.position), cx));
                    cx.stop_propagation();
                }
            });
            let (o, h) = (owner, hitbox);
            window.on_mouse_event(move |e: &ScrollEvent, phase, window, cx| {
                // `is_hovered` is false after a key press until the mouse moves; a wheel step doesn't move it.
                if phase == DispatchPhase::Bubble && h.should_handle_scroll(window) {
                    o.update(cx, |v, cx| v.canvas_wheel(e, at(e.position), window, cx));
                    cx.stop_propagation();
                }
            });
        },
    )
    .size_full()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_lines_sit_on_pixel_centres_over_the_visible_sprite() {
        // A 4x2 sprite at 10x, 5 in from the canvas's corner.
        let g = grid_lines(10.0, (5.0, 5.0), (4, 2), (100.0, 100.0), (1, 1));
        assert_eq!(g.xs, vec![5.5, 15.5, 25.5, 35.5, 45.5]);
        assert_eq!(g.ys, vec![5.5, 15.5, 25.5]);
        assert_eq!((g.x_span, g.y_span), ((5.0, 45.0), (5.0, 25.0)));
        // Scrolled: only the lines on the canvas, from the cell before it; `Math.Round` halves to even.
        let g = grid_lines(2.5, (-11.0, 0.0), (100, 4), (20.0, 20.0), (1, 2));
        assert_eq!(g.xs, vec![-0.5, 2.5, 4.5, 6.5, 9.5, 12.5, 14.5, 16.5, 19.5, 22.5]);
        assert_eq!(g.x_span, (0.0, 20.0));
        assert_eq!((g.ys.clone(), g.y_span), (vec![0.5, 5.5, 10.5], (0.0, 10.0)));
    }
}
