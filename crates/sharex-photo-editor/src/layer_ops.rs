//! Pixel operations on raster layers shared by tools and menu commands (`Core/LayerOps.cs`).

use sharex_l10n::photo_editor as s;

use crate::blend::{LayerBlendMode, composite_pixel};
use crate::color::{self, scale_pixel};
use crate::document::PhotoDocument;
use crate::geometry::{Point, RectI};
use crate::layer::{Layer, LayerId};
use crate::resources::{GradientDefinition, GradientType};
use tiny_skia::Pixmap;
use crate::surface::Mask;

/// Composites a per-pixel source onto a raster layer, weighted by an optional coverage mask and the selection; masks
/// are in document coordinates. Returns the changed document rectangle (`LayerOps.CompositeMasked`). The source
/// gives a premultiplied `0xAARRGGBB` pixel for a document position.
pub fn composite_masked(
    doc: &mut PhotoDocument,
    layer: LayerId,
    source: impl Fn(i32, i32) -> u32,
    coverage: Option<&Mask>,
    opacity: f32,
    mode: LayerBlendMode,
    limit: Option<RectI>,
) -> RectI {
    let bounds = doc.bounds();
    let selection = doc.selection().cloned();
    let Some(lock_alpha) = doc.find_layer(layer).filter(|l| l.is_raster()).map(|l| l.lock_transparency) else {
        return RectI::EMPTY;
    };
    let raster = doc.raster_mut(layer).expect("raster layer");
    raster.ensure_covers(bounds);
    let mut area = limit.unwrap_or_else(|| coverage.map_or(bounds, |c| c.bounds()));
    if let Some(sel) = &selection {
        area.intersect(sel.bounds());
    }
    area.intersect(bounds);
    if area.is_empty() {
        return area;
    }
    let offset = raster.offset;
    let pixmap = raster.surface.make_mut();
    let stride = pixmap.width() as usize;
    let pixels = pixmap.data_mut();
    for y in area.top..area.bottom {
        for x in area.left..area.right {
            let mut weight = opacity;
            if let Some(c) = coverage {
                weight *= c.get(x, y) as f32 / 255.0;
            }
            if let Some(sel) = &selection {
                weight *= sel.get(x, y) as f32 / 255.0;
            }
            if weight <= 0.0 {
                continue;
            }
            let (r, g, b, a) = color::unpack(source(x, y));
            let i = ((y - offset.y) as usize * stride + (x - offset.x) as usize) * 4;
            let p = color::load(&pixels[i..i + 4]);
            color::store(&mut pixels[i..i + 4], composite_pixel(p, r, g, b, a * weight, mode, lock_alpha));
        }
    }
    area
}

/// `LayerOps.StrokeSelection` (Edit > Stroke): a ring `width` wide along the selection's outline (inside it, centred
/// on it or outside it), feathered by 0.75, composited in `color`. Returns the changed rectangle; nothing without a
/// selection.
pub fn stroke_selection(
    doc: &mut PhotoDocument,
    layer: LayerId,
    width: f32,
    color: crate::color::Color,
    position: crate::shape::StrokePosition,
    opacity: f32,
    mode: LayerBlendMode,
) -> RectI {
    use crate::imaging::mask_ops::{self, SelectionMode};
    use crate::shape::StrokePosition;
    let Some(selection) = doc.selection().cloned() else { return RectI::EMPTY };
    let distance = if position == StrokePosition::Center { width / 2.0 } else { width };
    let outer = if position == StrokePosition::Inside { selection.clone() } else { mask_ops::morph(&selection, distance) };
    let inner = if position == StrokePosition::Outside { selection.clone() } else { mask_ops::morph(&selection, -distance) };
    let Some(mut ring) = mask_ops::combine(Some(&outer), &inner, SelectionMode::Subtract) else { return RectI::EMPTY };
    mask_ops::blur(ring.make_mut(), 0.75);
    let c = color::from_color(color);
    doc.set_selection_live(None);
    let changed = composite_masked(doc, layer, |_, _| c, Some(&ring), opacity, mode, None);
    doc.set_selection_live(Some(selection));
    changed
}

/// Erases layer pixels by coverage and the selection (`LayerOps.EraseMasked`). Returns the changed rectangle.
pub fn erase_masked(doc: &mut PhotoDocument, layer: LayerId, coverage: Option<&Mask>, opacity: f32) -> RectI {
    let bounds = doc.bounds();
    let selection = doc.selection().cloned();
    let mut area = coverage.map_or_else(|| doc.selection_bounds(), |c| c.bounds());
    area.intersect(bounds);
    let Some(raster) = doc.raster_mut(layer) else { return RectI::EMPTY };
    raster.ensure_covers(bounds);
    let offset = raster.offset;
    let pixmap = raster.surface.make_mut();
    let stride = pixmap.width() as usize;
    let pixels = pixmap.data_mut();
    for y in area.top..area.bottom {
        for x in area.left..area.right {
            let cov = coverage.map_or(1.0, |c| c.get(x, y) as f32 / 255.0);
            let sel = selection.as_ref().map_or(1.0, |m| m.get(x, y) as f32 / 255.0);
            let weight = opacity * cov * sel;
            if weight <= 0.0 {
                continue;
            }
            let i = ((y - offset.y) as usize * stride + (x - offset.x) as usize) * 4;
            let p = color::load(&pixels[i..i + 4]);
            color::store(&mut pixels[i..i + 4], scale_pixel(p, ((1.0 - weight) * 255.0) as i32));
        }
    }
    area
}

/// A gradient drawn into a document-sized image (`RenderGradient`). Diamond comes from the gradient's 256 entry
/// table; the other types are Skia's shaders. C# dithers those when `dither` is set, which this does not: the
/// difference is at most a level here and there.
pub fn render_gradient(gradient: &GradientDefinition, start: Point, end: Point, width: i32, height: i32, dither: bool) -> Pixmap {
    let _ = dither;
    let mut result = crate::surface::new_pixmap(width, height);
    if gradient.gradient_type == GradientType::Diamond {
        let lut = gradient.build_lut();
        let (ax, ay) = (end.x - start.x, end.y - start.y);
        let length = crate::imaging::color_math::max_nan(0.5, (ax * ax + ay * ay).sqrt());
        let (ux, uy) = (ax / length, ay / length);
        let (vx, vy) = (-uy, ux);
        crate::imaging::par_chunks_mut(result.data_mut(), width as usize * 4, |start_byte, row| {
            let y = (start_byte / (width as usize * 4)) as i32;
            for x in 0..width {
                let (dx, dy) = (x as f32 + 0.5 - start.x, y as f32 + 0.5 - start.y);
                let t = ((dx * ux + dy * uy).abs() + (dx * vx + dy * vy).abs()) / length;
                let i = x as usize * 4;
                color::store(&mut row[i..i + 4], lut[((t * 255.0) as i32).clamp(0, 255) as usize]);
            }
        });
        return result;
    }
    let area = crate::geometry::Rect::new(0.0, 0.0, width as f32, height as f32);
    gradient.fill(&mut result, area, start, end, tiny_skia::Transform::identity());
    result
}

/// Turns a locked Background layer into a normal layer, renaming "Background" to "Layer 0" (`UnlockBackground`).
pub fn unlock_background(layer: &mut Layer) {
    if !layer.is_raster() || !layer.is_background {
        return;
    }
    layer.is_background = false;
    layer.lock_transparency = false;
    layer.lock_position = false;
    if layer.name == sharex_l10n::tr(s::LayerNames_Background) {
        layer.name = sharex_l10n::tr(s::LayerNames_Layer0).to_string();
    }
}
