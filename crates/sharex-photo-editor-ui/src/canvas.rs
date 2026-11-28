//! `CanvasView.Render` and `RulerControl.Render` as GPUI elements: the pasteboard, the document's shadow, the
//! transparency checker, the display tiles, the pixel grid, the grid and the guides; and the rulers with their ticks,
//! numbers and the pointer marker. Overlays that need tools (selection edges, frames, slices, notes, counts,
//! samplers, paths, tool overlays) come with the tools.

use crate::ruler;
use crate::view::ViewState;
use gpui::{canvas, fill, point, px, size, Bounds, ContentMask, Corners, Hsla, IntoElement, Pixels, RenderImage, Styled, Window};
use sharex_photo_editor::geometry::RectI;
use sharex_photo_editor::items::Guide;
use sharex_theme::Rgba8;
use sharex_ui::hairline::line;
use sharex_ui::hsla;
use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{Arc, Mutex, OnceLock};

/// The canvas's background (`Color.FromRgb(0x28, 0x28, 0x28)`).
pub const PASTEBOARD: Rgba8 = Rgba8::rgb(0x282828);
/// The document's shadow: black at 90/255, 3px around it.
const SHADOW: Rgba8 = Rgba8 { r: 0, g: 0, b: 0, a: 90 };
const CHECKER_LIGHT: Rgba8 = Rgba8::rgb(0xFFFFFF);
const CHECKER_DARK: Rgba8 = Rgba8::rgb(0xCCCCCC);
/// The rulers' background, ticks and numbers.
const RULER_BACKGROUND: Rgba8 = Rgba8::rgb(0x303030);
const RULER_TICK: Rgba8 = Rgba8::rgb(0x909090);
const RULER_TEXT: Rgba8 = Rgba8::rgb(0xD3D3D3);

/// Where the canvas was last laid out, in window coordinates, and the window's scale: the view zooms and pans
/// against it, and pointer positions are taken relative to it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CanvasGeometry {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub scale: f32,
}

/// What one frame of the canvas draws, taken from the window's state in `render`.
#[derive(Clone)]
pub struct CanvasFrame {
    pub view: ViewState,
    pub tiles: Vec<(RectI, Arc<RenderImage>)>,
    pub checker_size: i32,
    pub show_pixel_grid: bool,
    pub show_grid: bool,
    pub grid_spacing: f32,
    pub grid_subdivisions: i32,
    pub show_guides: bool,
    pub guides: Vec<Guide>,
    pub guide_color: Rgba8,
    pub pending_guide: Option<Guide>,
    /// From 200%: the nearest-neighbour picture of the visible document and where it goes (x, y, width, height in
    /// logical pixels from the canvas's top left), drawn instead of the tiles.
    pub zoomed: Option<((f32, f32, f32, f32), Arc<RenderImage>)>,
    /// The selection's edges to draw (`DrawSelection`), in document pixel corners, when Show Selection Edges is on, a
    /// selection is made and Quick Mask is off.
    pub selection: Option<SelectionEdges>,
}

/// The marching ants: the traced outline, and the dash phase (`AntsPhase`), which stays still past
/// [`MAX_ANIMATED_SEGMENTS`].
#[derive(Clone)]
pub struct SelectionEdges {
    pub segments: Arc<Vec<(sharex_photo_editor::geometry::Point, sharex_photo_editor::geometry::Point)>>,
    /// The edges' bounds in document pixels (left, top, right, bottom).
    pub bounds: (f32, f32, f32, f32),
    pub phase: u8,
}

impl SelectionEdges {
    /// The traced edges and their bounds.
    pub fn new(segments: Vec<(sharex_photo_editor::geometry::Point, sharex_photo_editor::geometry::Point)>) -> Self {
        let bounds = segments.iter().flat_map(|(a, b)| [*a, *b]).fold((f32::MAX, f32::MAX, f32::MIN, f32::MIN), |(l, t, r, b), p| (l.min(p.x), t.min(p.y), r.max(p.x), b.max(p.y)));
        SelectionEdges { segments: Arc::new(segments), bounds, phase: 0 }
    }
}

/// `MaxAnimatedSegments`: a selection with more edges than this is drawn without dashes and doesn't animate.
pub const MAX_ANIMATED_SEGMENTS: usize = 5000;

/// `DrawSelection`: each edge as its own figure, a 1px black line under a 1px white one dashed 4 on 4 off from the
/// edge's start, shifted by the phase; past [`MAX_ANIMATED_SEGMENTS`] the white line is half a pixel and solid
/// (drawn at half strength here).
fn paint_selection(f: &CanvasFrame, edges: &SelectionEdges, clip: Bounds<Pixels>, window: &mut Window) {
    let m = f.view.doc_to_screen();
    let (ox, oy) = (f32::from(clip.origin.x), f32::from(clip.origin.y));
    let (right, bottom) = (ox + f32::from(clip.size.width), oy + f32::from(clip.size.height));
    // Each edge on screen: across which line, and from where to where along it, cut to the canvas (one pixel more
    // each way for the antialiased ends).
    let visible: Vec<(bool, f32, f32, f32, f32)> = edges
        .segments
        .iter()
        .filter_map(|(a, b)| {
            let (ax, ay) = m.transform((a.x as f64, a.y as f64));
            let (bx, by) = m.transform((b.x as f64, b.y as f64));
            let (ax, ay, bx, by) = (ox + ax as f32, oy + ay as f32, ox + bx as f32, oy + by as f32);
            let vertical = ax == bx;
            let (center, start, end) = if vertical { (ax, ay.min(by), ay.max(by)) } else { (ay, ax.min(bx), ax.max(bx)) };
            let (low, high) = if vertical { (oy - 1.0, bottom + 1.0) } else { (ox - 1.0, right + 1.0) };
            let (across_low, across_high) = if vertical { (ox, right) } else { (oy, bottom) };
            if end < low || start > high || center < across_low - 1.0 || center > across_high + 1.0 {
                return None;
            }
            Some((vertical, center, start, start.max(low), end.min(high)))
        })
        .collect();
    // The whole outline in black first, then the white over it, as the reference draws the two pens.
    let black = Rgba8::rgb(0x000000);
    for &(vertical, center, _, from, to) in &visible {
        line(window, vertical, center, from, to - from, black);
    }
    let animated = edges.segments.len() <= MAX_ANIMATED_SEGMENTS;
    if !animated {
        // A solid white pen half as wide.
        let white = Rgba8::rgb(0xFFFFFF);
        for &(vertical, center, _, from, to) in &visible {
            sharex_ui::hairline::line_width(window, vertical, center, from, to - from, 0.5, white);
        }
        return;
    }
    let white = Rgba8::rgb(0xFFFFFF);
    for &(vertical, center, start, from, to) in &visible {
        // The dashes count from the edge's start: the first one reaching the visible part, then on.
        let phase = edges.phase as f32;
        let skipped = ((from - start + phase) / 8.0).floor().max(0.0);
        let mut on = start - phase + skipped * 8.0;
        while on < to {
            let (a, b) = (on.max(from), (on + 4.0).min(to));
            if b > a {
                line(window, vertical, center, a, b - a, white);
            }
            on += 8.0;
        }
    }
}

fn rgba(c: Rgba8) -> Hsla {
    hsla(c)
}

/// A screen rectangle from document coordinates through the view (axis-aligned; the view is not rotated).
fn screen_rect(view: &ViewState, origin: gpui::Point<Pixels>, (x, y, w, h): (f64, f64, f64, f64)) -> Bounds<Pixels> {
    let (l, t, rw, rh) = view.doc_to_screen().transform_rect((x, y, w, h));
    Bounds::new(point(origin.x + px(l as f32), origin.y + px(t as f32)), size(px(rw as f32), px(rh as f32)))
}

/// The canvas. `geometry` gets the canvas's place each frame, for the window to fit, zoom and pan against.
pub fn element(frame: Option<CanvasFrame>, geometry: Rc<Cell<CanvasGeometry>>) -> impl IntoElement {
    canvas(
        move |_, _, _| (),
        move |bounds, _, window, _| {
            let scale = window.scale_factor();
            let now = CanvasGeometry {
                x: f32::from(bounds.origin.x),
                y: f32::from(bounds.origin.y),
                width: f32::from(bounds.size.width),
                height: f32::from(bounds.size.height),
                scale,
            };
            if geometry.replace(now) != now {
                // The window's view fits and zooms against this size; it reads it on the next render.
                window.on_next_frame(|window, _| window.refresh());
            }
            window.with_content_mask(Some(ContentMask { bounds }), |window| {
                window.paint_quad(fill(bounds, rgba(PASTEBOARD)));
                if let Some(mut frame) = frame.clone() {
                    frame.view.set_viewport(f32::from(bounds.size.width) as f64, f32::from(bounds.size.height) as f64, scale as f64);
                    paint_document(&frame, bounds, window);
                }
            });
        },
    )
    .size_full()
}

fn paint_document(f: &CanvasFrame, bounds: Bounds<Pixels>, window: &mut Window) {
    let v = &f.view;
    let origin = bounds.origin;
    let doc = screen_rect(v, origin, (0.0, 0.0, v.doc_width, v.doc_height));
    // `DrawRectangle(shadow, docRect.Inflate(3 / zoom))`.
    window.paint_quad(fill(Bounds::new(point(doc.origin.x - px(3.0), doc.origin.y - px(3.0)), size(doc.size.width + px(6.0), doc.size.height + px(6.0))), rgba(SHADOW)));
    paint_checker(f.checker_size.max(2) as f32, doc, bounds, window);
    if let Some(((x, y, w, h), image)) = &f.zoomed {
        let b = Bounds::new(point(origin.x + px(*x), origin.y + px(*y)), size(px(*w), px(*h)));
        let _ = window.paint_image(b, b, Corners::default(), image.clone(), 0, false);
    } else {
        for (rect, image) in &f.tiles {
            let b = screen_rect(v, origin, (rect.left as f64, rect.top as f64, rect.width() as f64, rect.height() as f64));
            if b.intersects(&bounds) {
                let _ = window.paint_image(b, b, Corners::default(), image.clone(), 0, false);
            }
        }
    }
    if f.show_pixel_grid && v.zoom >= 8.0 {
        paint_pixel_grid(v, doc, bounds, window);
    }
    if f.show_grid {
        paint_grid(f, origin, window);
    }
    if f.show_guides {
        for g in &f.guides {
            paint_guide(f, g, false, bounds, window);
        }
    }
    if let Some(g) = &f.pending_guide {
        paint_guide(f, g, true, bounds, window);
    }
    if let Some(edges) = &f.selection {
        paint_selection(f, edges, bounds, window);
    }
}

/// The transparency checker: squares of `CheckerSize` screen pixels, anchored on the document's top left, white and
/// #CCCCCC, only where the document is.
fn paint_checker(cell: f32, doc: Bounds<Pixels>, clip: Bounds<Pixels>, window: &mut Window) {
    let visible = doc.intersect(&clip);
    if visible.size.width <= px(0.0) || visible.size.height <= px(0.0) {
        return;
    }
    window.paint_quad(fill(visible, rgba(CHECKER_LIGHT)));
    let (dx, dy) = (f32::from(doc.origin.x), f32::from(doc.origin.y));
    let (vl, vt, vr, vb) = (f32::from(visible.origin.x), f32::from(visible.origin.y), f32::from(visible.right()), f32::from(visible.bottom()));
    let first_col = ((vl - dx) / cell).floor() as i64;
    let last_col = ((vr - dx) / cell).ceil() as i64;
    let first_row = ((vt - dy) / cell).floor() as i64;
    let last_row = ((vb - dy) / cell).ceil() as i64;
    for row in first_row..last_row {
        for col in first_col..last_col {
            if (row + col).rem_euclid(2) == 0 {
                continue;
            }
            let x0 = (dx + col as f32 * cell).max(vl);
            let y0 = (dy + row as f32 * cell).max(vt);
            let x1 = (dx + (col + 1) as f32 * cell).min(vr);
            let y1 = (dy + (row + 1) as f32 * cell).min(vb);
            if x1 > x0 && y1 > y0 {
                window.paint_quad(fill(Bounds::new(point(px(x0), px(y0)), size(px(x1 - x0), px(y1 - y0))), rgba(CHECKER_DARK)));
            }
        }
    }
}

/// `DrawPixelGrid`: a 1px line at every document pixel edge from 800%, grey at 40/255.
fn paint_pixel_grid(v: &ViewState, doc: Bounds<Pixels>, clip: Bounds<Pixels>, window: &mut Window) {
    let visible = doc.intersect(&clip);
    let color = Rgba8 { r: 128, g: 128, b: 128, a: 40 };
    let zoom = v.zoom as f32;
    let (dx, dy) = (f32::from(doc.origin.x), f32::from(doc.origin.y));
    let first = ((f32::from(visible.origin.x) - dx) / zoom).floor().max(0.0) as i64;
    let last = ((f32::from(visible.right()) - dx) / zoom).ceil() as i64;
    for x in first..=last {
        let sx = dx + x as f32 * zoom;
        line(window, true, sx, f32::from(visible.origin.y), f32::from(visible.size.height), color);
    }
    let first = ((f32::from(visible.origin.y) - dy) / zoom).floor().max(0.0) as i64;
    let last = ((f32::from(visible.bottom()) - dy) / zoom).ceil() as i64;
    for y in first..=last {
        let sy = dy + y as f32 * zoom;
        line(window, false, sy, f32::from(visible.origin.x), f32::from(visible.size.width), color);
    }
}

/// `DrawGrid`: major lines every `GridSpacing`, minor ones between them unless they would be under 4px apart.
fn paint_grid(f: &CanvasFrame, origin: gpui::Point<Pixels>, window: &mut Window) {
    let v = &f.view;
    let spacing = f.grid_spacing.max(1.0) as f64;
    let subdivisions = f.grid_subdivisions.max(1) as i64;
    let major = Rgba8 { r: 128, g: 128, b: 128, a: 150 };
    let minor = Rgba8 { r: 128, g: 128, b: 128, a: 60 };
    let mut step = spacing / subdivisions as f64;
    if step * v.zoom < 4.0 {
        step = spacing;
    }
    let m = v.doc_to_screen();
    let (mut x, mut index) = (0.0, 0i64);
    while x <= v.doc_width {
        let (sx, sy) = m.transform((x, 0.0));
        let (_, ey) = m.transform((x, v.doc_height));
        let c = if index % subdivisions == 0 { major } else { minor };
        line(window, true, f32::from(origin.x) + sx as f32, f32::from(origin.y) + sy as f32, (ey - sy) as f32, c);
        x += step;
        index += 1;
    }
    let (mut y, mut index) = (0.0, 0i64);
    while y <= v.doc_height {
        let (sx, sy) = m.transform((0.0, y));
        let (ex, _) = m.transform((v.doc_width, y));
        let c = if index % subdivisions == 0 { major } else { minor };
        line(window, false, f32::from(origin.y) + sy as f32, f32::from(origin.x) + sx as f32, (ex - sx) as f32, c);
        y += step;
        index += 1;
    }
}

/// `DrawGuide`: a 1px line across the canvas in the guide color, at 160/255 while it is dragged out of a ruler.
fn paint_guide(f: &CanvasFrame, g: &Guide, pending: bool, clip: Bounds<Pixels>, window: &mut Window) {
    let c = Rgba8 { a: if pending { 160 } else { 255 }, ..f.guide_color };
    let m = f.view.doc_to_screen();
    if g.horizontal {
        let (_, y) = m.transform((0.0, g.position as f64));
        line(window, false, f32::from(clip.origin.y) + y as f32, f32::from(clip.origin.x), f32::from(clip.size.width), c);
    } else {
        let (x, _) = m.transform((g.position as f64, 0.0));
        line(window, true, f32::from(clip.origin.x) + x as f32, f32::from(clip.origin.y), f32::from(clip.size.height), c);
    }
}

/// What a ruler draws: the view, where the canvas starts along the ruler, the pointer's document position and the
/// marker's color (`PhotoEditorTheme.AccentBorderBrush`).
#[derive(Clone)]
pub struct RulerFrame {
    pub view: ViewState,
    pub horizontal: bool,
    /// The canvas's offset from the ruler's start (`CanvasOffsetInRuler`).
    pub canvas_offset: f32,
    pub pointer: (f64, f64),
    pub marker: Rgba8,
}

/// A ruler: ticks every minor step, numbers at the major ones, and the pointer's position.
pub fn ruler_element(frame: Option<RulerFrame>, geometry: Rc<Cell<CanvasGeometry>>) -> impl IntoElement {
    canvas(
        move |_, _, _| (),
        move |bounds, _, window, _| {
            window.with_content_mask(Some(ContentMask { bounds }), |window| {
                window.paint_quad(fill(bounds, rgba(RULER_BACKGROUND)));
                let Some(mut f) = frame.clone() else { return };
                let g = geometry.get();
                f.view.set_viewport(g.width as f64, g.height as f64, g.scale as f64);
                paint_ruler(&f, bounds, window);
            });
        },
    )
    .size_full()
}

fn paint_ruler(f: &RulerFrame, bounds: Bounds<Pixels>, window: &mut Window) {
    let (ox, oy) = f.view.doc_to_screen_point((0.0, 0.0));
    let start = if f.horizontal { ox } else { oy } + f.canvas_offset as f64;
    let length = f32::from(if f.horizontal { bounds.size.width } else { bounds.size.height }) as f64;
    let (bx, by) = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
    let scale = window.scale_factor();
    for t in ruler::ticks(f.view.zoom, start, length) {
        let len = if t.major { ruler::SIZE } else { ruler::MINOR_TICK };
        let p = t.position as f32;
        if f.horizontal {
            line(window, true, bx + p, by + ruler::SIZE - len, len, RULER_TICK);
        } else {
            line(window, false, by + p, bx + ruler::SIZE - len, len, RULER_TICK);
        }
        if t.major
            && let Some((image, w, h)) = label_image(&ruler::label(t.value), !f.horizontal, scale)
        {
            let (w, h) = (w as f32 / scale, h as f32 / scale);
            // Horizontal: right of the tick at the top. Vertical: turned a quarter left, ending 2px before the tick.
            // Measured against the reference, Avalonia's text box puts the digits 1px lower than ours.
            let at = if f.horizontal { point(bounds.origin.x + px(p + 2.0), bounds.origin.y + px(1.0)) } else { point(bounds.origin.x + px(1.0), bounds.origin.y + px(p - 2.0 - h + 1.0)) };
            let b = Bounds::new(at, size(px(w), px(h)));
            let _ = window.paint_image(b, b, Corners::default(), image, 0, false);
        }
    }
    let marker = start + if f.horizontal { f.pointer.0 } else { f.pointer.1 } * f.view.zoom;
    let m = marker as f32;
    if f.horizontal {
        line(window, true, bx + m, by, ruler::SIZE, f.marker);
    } else {
        line(window, false, by + m, bx, ruler::SIZE, f.marker);
    }
}

type LabelCache = HashMap<(String, bool, u32), Option<(Arc<RenderImage>, u32, u32)>>;

/// A ruler number drawn in 9px Segoe UI, turned a quarter left for the vertical ruler (GPUI can't rotate text), cached
/// per text, direction and scale.
fn label_image(text: &str, rotated: bool, scale: f32) -> Option<(Arc<RenderImage>, u32, u32)> {
    static CACHE: OnceLock<Mutex<LabelCache>> = OnceLock::new();
    let key = (text.to_string(), rotated, (scale * 100.0).round() as u32);
    let mut cache = CACHE.get_or_init(Default::default).lock().ok()?;
    if let Some(hit) = cache.get(&key) {
        return hit.clone();
    }
    let made = draw_label(text, rotated, scale);
    cache.insert(key, made.clone());
    made
}

fn draw_label(text: &str, rotated: bool, scale: f32) -> Option<(Arc<RenderImage>, u32, u32)> {
    let spec = sharex_render::text::TextSpec { text, family: "Segoe UI", size: 9.0, bold: false, italic: false };
    let mut engine = sharex_render::text::engine().lock().ok()?;
    let (w, h) = engine.measure(&spec);
    let (pw, ph) = (((w * scale).ceil() as u32).max(1), ((h * scale).ceil() as u32).max(1));
    let mut pixmap = tiny_skia::Pixmap::new(pw, ph)?;
    engine.draw(&mut pixmap, &spec, RULER_TEXT, 0.0, 0.0, scale);
    drop(engine);
    // Straight BGRA for GPUI, turned a quarter to the left when rotated.
    let (ow, oh) = if rotated { (ph, pw) } else { (pw, ph) };
    let mut out = vec![0u8; (ow * oh * 4) as usize];
    for y in 0..ph {
        for x in 0..pw {
            let c = pixmap.pixel(x, y)?.demultiply();
            let (tx, ty) = if rotated { (y, pw - 1 - x) } else { (x, y) };
            let i = ((ty * ow + tx) * 4) as usize;
            out[i..i + 4].copy_from_slice(&[c.blue(), c.green(), c.red(), c.alpha()]);
        }
    }
    let buffer = image::RgbaImage::from_raw(ow, oh, out)?;
    Some((Arc::new(RenderImage::new([image::Frame::new(buffer)])), ow, oh))
}
