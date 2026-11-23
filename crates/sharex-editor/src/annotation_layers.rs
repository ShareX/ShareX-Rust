//! The annotation layers of the Image Editor and Region Capture canvases.
//!
//! When nothing is dragged, all annotations are one CPU-rendered layer. While an annotation is drawn, moved or
//! resized, the annotations below and above it stay as they were (two cached layers), and only the dragged one is
//! drawn each frame:
//!
//! - A rectangular blur, pixelate or highlight, and rectangular spotlights, are painted by the GPU from a texture of
//!   the whole image with the effect applied, cut to the shape (`CreateInteractionCacheBitmap`). The texture is made
//!   once per effect setting, so moving and resizing cost no CPU work.
//! - Anything else is drawn by the CPU into a layer of its own size; effects fill it from the same whole-image copy.
//!
//! On release the effect is drawn exactly again, as ShareX does.

use crate::annotation_canvas::render_annotations;
use crate::surface::{self, Layer, PixelRect, TILE};
use gpui::{point, px, size, Bounds, Corners, Pixels, Point, RenderImage, Window};
use sharex_annotate::{Annotation, Editor, Kind, Rect};
use sharex_render::{EffectKey, Renderer, View};
use std::sync::Arc;
use uuid::Uuid;

/// Where a canvas draws its layers: a `width` x `height` device pixel target, `view` mapping image pixels to target
/// pixels, and target pixel (0, 0) at window point `origin`, `scale` device pixels per window pixel.
pub struct LayerTarget {
    pub width: u32,
    pub height: u32,
    pub view: View,
    pub origin: Point<Pixels>,
    pub scale: f32,
}

impl LayerTarget {
    fn bounds(&self, r: PixelRect) -> Bounds<Pixels> {
        Bounds::new(
            point(self.origin.x + px(r.x as f32 / self.scale), self.origin.y + px(r.y as f32 / self.scale)),
            size(px(r.width as f32 / self.scale), px(r.height as f32 / self.scale)),
        )
    }
}

/// A whole-image effect texture, in GPU tiles with their image pixel rectangles.
type EffectTiles = Arc<Vec<(Rect, Arc<RenderImage>)>>;

/// The whole-image effect textures, shared by all windows of a canvas. A few are kept, so dragging the same effect
/// again starts at once.
#[derive(Default)]
pub struct EffectTextures {
    entries: Vec<((usize, EffectKey), EffectTiles)>,
    evicted: Vec<Arc<RenderImage>>,
}

impl EffectTextures {
    fn get(&mut self, renderer: &mut Renderer, editor: &Editor, key: EffectKey) -> EffectTiles {
        let k = (Arc::as_ptr(&editor.document.image) as usize, key);
        if let Some(i) = self.entries.iter().position(|(e, _)| *e == k) {
            let entry = self.entries.remove(i);
            let tiles = entry.1.clone();
            self.entries.push(entry);
            return tiles;
        }
        let copy = renderer.effect_copy(&editor.document, key);
        let mut tiles = Vec::new();
        let (w, h) = (copy.width(), copy.height());
        for y in (0..h).step_by(TILE as usize) {
            for x in (0..w).step_by(TILE as usize) {
                let r = PixelRect { x, y, width: TILE.min(w - x), height: TILE.min(h - y) };
                let rect = Rect::from_xywh(x as f32, y as f32, r.width as f32, r.height as f32);
                tiles.push((rect, surface::pixmap_region_image(&copy, r)));
            }
        }
        let tiles = Arc::new(tiles);
        // Each texture is as large as the image.
        if self.entries.len() >= 3 {
            let (_, old) = self.entries.remove(0);
            self.evicted.extend(old.iter().map(|(_, i)| i.clone()));
        }
        self.entries.push((k, tiles.clone()));
        tiles
    }

    /// Textures that are no longer used, for every window that painted them to drop.
    pub fn take_evicted(&mut self) -> Vec<Arc<RenderImage>> {
        std::mem::take(&mut self.evicted)
    }
}

/// What the GPU paints for the annotation being dragged.
#[derive(Clone)]
enum GpuPaint {
    /// The effect texture inside `clip` (image pixels).
    Effect { tiles: EffectTiles, clip: Rect },
    /// The darkened texture over the whole image, with the image itself in the lit rectangles.
    Spotlight { tiles: EffectTiles, holes: Vec<Rect> },
}

#[derive(Clone, Copy, PartialEq)]
struct StaticKey {
    id: Uuid,
    edits: u64,
    image: usize,
    editing: Option<Uuid>,
    transform: [u32; 6],
    size: (u32, u32),
}

/// A canvas's annotation layers in one window.
#[derive(Default)]
pub struct AnnotationLayers {
    below: Option<Layer>,
    active: Option<Layer>,
    above: Option<Layer>,
    gpu: Option<GpuPaint>,
    static_key: Option<StaticKey>,
}

/// Which annotations a layer holds. Spotlights are drawn under all other annotations.
#[derive(Clone, Copy)]
enum Part {
    All,
    Below(Uuid),
    Only(Uuid),
    Above(Uuid),
}

fn is_spotlight(a: &Annotation) -> bool {
    matches!(a.kind, Kind::Spotlight { .. })
}

fn part_of(editor: &Editor, part: Part) -> Vec<&Annotation> {
    let all = &editor.document.annotations;
    let (Part::Below(id) | Part::Only(id) | Part::Above(id)) = part else { return all.iter().collect() };
    let Some(index) = all.iter().position(|a| a.id == id) else { return Vec::new() };
    let spotlight = is_spotlight(&all[index]);
    all.iter()
        .enumerate()
        .filter(|(i, a)| match (part, spotlight) {
            // Dragging a spotlight redraws all spotlights (they darken together), under everything else.
            (Part::Below(_), true) => false,
            (Part::Only(_), true) => is_spotlight(a),
            (Part::Above(_), true) => !is_spotlight(a),
            (Part::Below(_), false) => is_spotlight(a) || *i < index,
            (Part::Only(_), false) => *i == index,
            (Part::Above(_), false) => !is_spotlight(a) && *i > index,
            (Part::All, _) => true,
        })
        .map(|(_, a)| a)
        .collect()
}

/// How the GPU can paint the dragged annotation: a rectangle of an effect with a whole-image copy, or all
/// spotlights when they are rectangles. Ellipses and rotated shapes are drawn by the CPU.
fn gpu_plan(editor: &Editor, id: Uuid) -> Option<(EffectKey, Option<Vec<Rect>>, Rect)> {
    let a = editor.document.find(id)?;
    if is_spotlight(a) {
        let spots: Vec<&Annotation> = editor.document.annotations.iter().filter(|a| is_spotlight(a)).collect();
        let (mut blur, mut darken) = (0.0f32, 0u8);
        for s in &spots {
            let Kind::Spotlight { darken_opacity, blur: b, ellipse } = s.kind else { continue };
            if ellipse || s.rotation != 0.0 {
                return None;
            }
            blur = blur.max(b);
            darken = darken.max(darken_opacity);
        }
        let key = EffectKey::SpotlightOutside { blur: (blur.max(0.0) * 100.0) as u32, darken };
        return Some((key, Some(spots.iter().map(|s| s.rect()).collect()), a.rect()));
    }
    let ellipse = matches!(a.kind, Kind::Blur { ellipse: true, .. } | Kind::Pixelate { ellipse: true, .. });
    if ellipse || a.rotation != 0.0 {
        return None;
    }
    Some((EffectKey::of(a)?, None, a.rect()))
}

impl AnnotationLayers {
    /// Redraws the layers for the editor's current state. Images that are no longer painted go to `stale`.
    pub fn update(&mut self, renderer: &mut Renderer, editor: &Editor, textures: &mut EffectTextures, target: &LayerTarget, stale: &mut Vec<Arc<RenderImage>>) {
        let drop = |l: &mut Option<Layer>, stale: &mut Vec<Arc<RenderImage>>| stale.extend(l.take().map(|l| l.image));
        drop(&mut self.active, stale);
        self.gpu = None;
        let render = |renderer: &mut Renderer, part: Part| {
            let annotations = part_of(editor, part);
            let (image, r) = render_annotations(renderer, editor, &annotations, target.width, target.height, target.view)?;
            Some(Layer { image, bounds: target.bounds(r) })
        };

        let Some(id) = editor.interacting_id().filter(|id| editor.document.find(*id).is_some()) else {
            self.static_key = None;
            drop(&mut self.above, stale);
            drop(&mut self.below, stale);
            self.below = render(renderer, Part::All);
            return;
        };

        let t = target.view.transform;
        let key = StaticKey {
            id,
            edits: editor.edit_count(),
            image: Arc::as_ptr(&editor.document.image) as usize,
            editing: editor.editing_text(),
            transform: [t.sx, t.kx, t.ky, t.sy, t.tx, t.ty].map(f32::to_bits),
            size: (target.width, target.height),
        };
        if self.static_key != Some(key) {
            drop(&mut self.below, stale);
            drop(&mut self.above, stale);
            self.below = render(renderer, Part::Below(id));
            self.above = render(renderer, Part::Above(id));
            self.static_key = Some(key);
        }

        match gpu_plan(editor, id) {
            Some((effect, holes, clip)) => {
                let tiles = textures.get(renderer, editor, effect);
                self.gpu = Some(match holes {
                    Some(holes) => GpuPaint::Spotlight { tiles, holes },
                    None => GpuPaint::Effect { tiles, clip },
                });
            }
            None => {
                renderer.set_interacting(Some(id));
                self.active = render(renderer, Part::Only(id));
                renderer.set_interacting(None);
            }
        }
    }

    /// Drops all layers into `stale`.
    pub fn clear(&mut self, stale: &mut Vec<Arc<RenderImage>>) {
        for l in [&mut self.below, &mut self.active, &mut self.above] {
            stale.extend(l.take().map(|l| l.image));
        }
        self.gpu = None;
        self.static_key = None;
    }

    /// What to paint this frame.
    pub fn frame(&self) -> LayersFrame {
        LayersFrame { below: self.below.clone(), active: self.active.clone(), above: self.above.clone(), gpu: self.gpu.clone() }
    }
}

/// The layers of one frame, captured so painting does not borrow the canvas.
#[derive(Clone, Default)]
pub struct LayersFrame {
    below: Option<Layer>,
    active: Option<Layer>,
    above: Option<Layer>,
    gpu: Option<GpuPaint>,
}

impl LayersFrame {
    /// Paints the layers in order. `to_window` maps image pixels to window pixels; `source_tiles` are the canvas
    /// image's tiles in window pixels, painted in the lit areas of spotlights.
    pub fn paint(&self, window: &mut Window, to_window: impl Fn(sharex_annotate::Point) -> Point<Pixels>, source_tiles: &[(Bounds<Pixels>, Arc<RenderImage>)]) {
        let paint_layer = |l: &Option<Layer>, window: &mut Window| {
            if let Some(l) = l {
                let _ = window.paint_image(l.bounds, l.bounds, Corners::default(), l.image.clone(), 0, false);
            }
        };
        let rect = |r: Rect| Bounds::from_corners(to_window(r.top_left()), to_window(r.bottom_right()));
        // Only the visible part of an image is drawn (`paint_image` paints `bounds` within `image_bounds`), and only
        // tiles under it are uploaded.
        let visible = window.content_mask().bounds;
        let paint_clipped = |window: &mut Window, clip: Bounds<Pixels>, tiles: &mut dyn Iterator<Item = (Bounds<Pixels>, &Arc<RenderImage>)>| {
            let clip = clip.intersect(&visible);
            for (b, image) in tiles {
                if b.intersects(&clip) {
                    let _ = window.paint_image(clip, b, Corners::default(), image.clone(), 0, false);
                }
            }
        };

        paint_layer(&self.below, window);
        match &self.gpu {
            Some(GpuPaint::Effect { tiles, clip }) => {
                paint_clipped(window, rect(*clip), &mut tiles.iter().map(|(r, i)| (rect(*r), i)));
            }
            Some(GpuPaint::Spotlight { tiles, holes }) => {
                for (r, image) in tiles.iter() {
                    let b = rect(*r);
                    if b.intersects(&visible) {
                        let _ = window.paint_image(b, b, Corners::default(), image.clone(), 0, false);
                    }
                }
                for hole in holes {
                    paint_clipped(window, rect(*hole), &mut source_tiles.iter().map(|(b, i)| (*b, i)));
                }
            }
            None => {}
        }
        paint_layer(&self.active, window);
        paint_layer(&self.above, window);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sharex_annotate::{EditorOptions, EditorTool, Modifiers, Point as P};

    fn draw(e: &mut Editor, tool: EditorTool, a: P, b: P) -> Uuid {
        e.set_tool(tool);
        e.press(a, Modifiers::default());
        e.drag(b, Modifiers::default());
        e.release(b, Modifiers::default());
        e.document.annotations.last().unwrap().id
    }

    #[test]
    fn parts_split_around_the_dragged_annotation() {
        let mut e = Editor::new(image::RgbaImage::new(400, 300), EditorOptions::default());
        let r1 = draw(&mut e, EditorTool::Rectangle, P::new(10.0, 10.0), P::new(50.0, 50.0));
        let spot = draw(&mut e, EditorTool::Spotlight, P::new(200.0, 10.0), P::new(250.0, 50.0));
        let blur = draw(&mut e, EditorTool::Blur, P::new(10.0, 100.0), P::new(80.0, 150.0));
        let r2 = draw(&mut e, EditorTool::Rectangle, P::new(300.0, 200.0), P::new(350.0, 250.0));
        let ids = |part| part_of(&e, part).iter().map(|a| a.id).collect::<Vec<_>>();
        assert_eq!(ids(Part::Below(blur)), vec![r1, spot]);
        assert_eq!(ids(Part::Only(blur)), vec![blur]);
        assert_eq!(ids(Part::Above(blur)), vec![r2]);
        // A spotlight is redrawn with the others under everything.
        assert_eq!(ids(Part::Below(spot)), Vec::<Uuid>::new());
        assert_eq!(ids(Part::Only(spot)), vec![spot]);
        assert_eq!(ids(Part::Above(spot)), vec![r1, blur, r2]);
    }

    #[test]
    fn rectangles_of_effects_are_painted_by_the_gpu() {
        let mut e = Editor::new(image::RgbaImage::new(400, 300), EditorOptions::default());
        let blur = draw(&mut e, EditorTool::Blur, P::new(10.0, 100.0), P::new(80.0, 150.0));
        let rect = draw(&mut e, EditorTool::Rectangle, P::new(300.0, 200.0), P::new(350.0, 250.0));
        assert!(matches!(gpu_plan(&e, blur), Some((EffectKey::Blur(_), None, _))));
        assert!(gpu_plan(&e, rect).is_none());
        e.document.annotations[0].rotation = 30.0;
        assert!(gpu_plan(&e, blur).is_none());
    }
}
