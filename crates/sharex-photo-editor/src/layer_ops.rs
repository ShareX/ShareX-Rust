//! Pixel operations on raster layers shared by tools and menu commands (`Core/LayerOps.cs`).
//!
//! `RenderGradient` and `StrokeSelection` come with the gradient and selection tools (PE-03).

use sharex_l10n::photo_editor as s;

use crate::blend::{LayerBlendMode, composite_pixel};
use crate::color::{self, scale_pixel};
use crate::document::PhotoDocument;
use crate::geometry::RectI;
use crate::layer::{Layer, LayerId};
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
