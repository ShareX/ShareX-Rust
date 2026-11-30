//! Tilemap layers (`Core/Tilemap.cs`): tilesets, building cels from tiles, and keeping tiles and maps in step with
//! pixels painted on the cels. The [`Tileset`] type itself is in `layers.rs`; tiles are shared with the history, so
//! they are replaced, never changed in place.

use std::sync::Arc;

use crate::buffer::PixelBuffer;
use crate::layers::{CelImageId, LayerId, Tileset};
use crate::sprite::Sprite;

/// True when every pixel of a tile is fully transparent.
pub fn is_empty(tile: &PixelBuffer) -> bool {
    tile.is_empty()
}

impl Tileset {
    /// The index of a tile with exactly these pixels, 0 for an empty tile, or `None` when there is none.
    pub fn find(&self, tile: &PixelBuffer) -> Option<usize> {
        if is_empty(tile) {
            return Some(0);
        }
        (1..self.tiles.len()).find(|&i| self.tiles[i].pixels() == tile.pixels())
    }

    /// The index of a tile with these pixels, adding it when the tileset does not have one yet.
    pub fn add_or_find(&mut self, tile: PixelBuffer) -> usize {
        if let Some(index) = self.find(&tile) {
            return index;
        }
        self.tiles.push(Arc::new(tile));
        self.tiles.len() - 1
    }
}

/// Draws a map with the tiles of a tileset; indexes outside the tileset draw nothing.
pub fn render(set: &Tileset, map: &[i32], width: i32, height: i32) -> PixelBuffer {
    let mut result = PixelBuffer::new(width, height);
    let (columns, rows) = (set.columns(width), set.rows(height));
    for row in 0..rows {
        for column in 0..columns {
            let index = (row * columns + column) as usize;
            let tile = map.get(index).copied().unwrap_or(0);
            if tile <= 0 || tile as usize >= set.tiles.len() {
                continue;
            }
            result.blit(&set.tiles[tile as usize], column * set.tile_width, row * set.tile_height, false, 255);
        }
    }
    result
}

/// Cuts the pixels of one map cell out of an image; parts past the image edge are transparent. (A cell wholly past
/// the edge throws in C#; no caller asks for one, and here it is an empty tile.)
pub fn read_tile(image: &PixelBuffer, set: &Tileset, column: i32, row: i32) -> PixelBuffer {
    let mut tile = PixelBuffer::new(set.tile_width, set.tile_height);
    let (x0, y0) = (column * set.tile_width, row * set.tile_height);
    let width = set.tile_width.min(image.width() - x0);
    let height = set.tile_height.min(image.height() - y0);
    if width > 0 {
        for y in 0..height {
            let src = ((y0 + y) * image.width() + x0) as usize;
            let dst = (y * set.tile_width) as usize;
            tile.pixels_mut()[dst..dst + width as usize].copy_from_slice(&image.pixels()[src..src + width as usize]);
        }
    }
    tile
}

/// Splits an image into tiles, reusing tiles the set already has, and returns the map.
pub fn build_map(set: &mut Tileset, image: &PixelBuffer) -> Vec<i32> {
    let (columns, rows) = (set.columns(image.width()), set.rows(image.height()));
    let mut map = vec![0; (columns * rows) as usize];
    for row in 0..rows {
        for column in 0..columns {
            map[(row * columns + column) as usize] = set.add_or_find(read_tile(image, set, column, row)) as i32;
        }
    }
    map
}

/// Whether two tiles look the same in the part of a cell that lies inside the sprite.
fn same_visible(a: &PixelBuffer, b: &PixelBuffer, width: i32, height: i32) -> bool {
    (0..height).all(|y| {
        let (ra, rb) = ((y * a.width()) as usize, (y * b.width()) as usize);
        a.pixels()[ra..ra + width as usize] == b.pixels()[rb..rb + width as usize]
    })
}

/// The distinct images of a layer's cels, in order of first use.
fn layer_images(sprite: &Sprite, layer: LayerId, only_mapped: bool) -> Vec<CelImageId> {
    let mut images = Vec::new();
    for cel in sprite.pixel_layer(layer).map(|p| p.cels.as_slice()).unwrap_or(&[]).iter().flatten() {
        if only_mapped && sprite.image(cel.image).is_none_or(|i| i.map.is_none()) {
            continue;
        }
        if !images.contains(&cel.image) {
            images.push(cel.image);
        }
    }
    images
}

/// Brings the tiles and maps of every tilemap layer up to date with pixels changed since the cels were last drawn from
/// their tiles, then redraws the cels. With `share_edits` a change to a used tile changes that tile everywhere it is
/// used; otherwise the changed cell gets a tile of its own.
pub fn sync(sprite: &mut Sprite, share_edits: bool) {
    let (sw, sh) = (sprite.width(), sprite.height());
    for layer in sprite.pixel_layer_ids() {
        let Some(mut set) = sprite.pixel_layer_mut(layer).and_then(|p| p.tileset.take()) else { continue };
        let (columns, rows) = (set.columns(sw), set.rows(sh));
        let cells = (columns * rows) as usize;
        let images = layer_images(sprite, layer, false);
        let mut tiles_changed = false;
        let mut changed = Vec::new();
        for &id in &images {
            let Some(image) = sprite.image(id).cloned() else { continue };
            let sized = image.buffer.width() == sw && image.buffer.height() == sh;
            let is_rendered = image.rendered.as_ref().is_some_and(|r| Arc::ptr_eq(r, &image.buffer));
            if is_rendered && image.map.as_ref().is_some_and(|m| m.len() == cells) && sized {
                continue;
            }
            changed.push(id);
            let (Some(old_map), Some(rendered)) = (image.map.as_ref().filter(|m| m.len() == cells && sized), image.rendered.as_ref()) else {
                let map = build_map(&mut set, &image.buffer);
                sprite.image_mut(id).expect("image").map = Some(map);
                continue;
            };
            let mut map = old_map.clone();
            for row in 0..rows {
                for column in 0..columns {
                    let cell = (row * columns + column) as usize;
                    let visible_w = set.tile_width.min(sw - column * set.tile_width);
                    let visible_h = set.tile_height.min(sh - row * set.tile_height);
                    // Only cells painted since the last drawing count; other cells using the same tile must not undo the edit.
                    let tile = read_tile(&image.buffer, &set, column, row);
                    if same_visible(&tile, &read_tile(rendered, &set, column, row), visible_w, visible_h) {
                        continue;
                    }
                    let old = if map[cell] > 0 && (map[cell] as usize) < set.tiles.len() { map[cell] as usize } else { 0 };
                    if share_edits && old > 0 && !is_empty(&tile) {
                        // Keep the part of the shared tile that lies past the sprite edge for this cell.
                        let mut merged = (*set.tiles[old]).clone();
                        for y in 0..visible_h {
                            let at = (y * set.tile_width) as usize;
                            merged.pixels_mut()[at..at + visible_w as usize].copy_from_slice(&tile.pixels()[at..at + visible_w as usize]);
                        }
                        set.tiles[old] = Arc::new(merged);
                        tiles_changed = true;
                    } else {
                        map[cell] = set.add_or_find(tile) as i32;
                    }
                }
            }
            sprite.image_mut(id).expect("image").map = Some(map);
        }
        for id in if tiles_changed { &images } else { &changed } {
            let image = sprite.image_mut(*id).expect("image");
            let buffer = Arc::new(render(&set, image.map.as_deref().unwrap_or(&[]), sw, sh));
            image.rendered = Some(buffer.clone());
            image.replace_buffer(buffer);
        }
        if let Some(pixels) = sprite.pixel_layer_mut(layer) {
            pixels.tileset = Some(set);
        }
    }
}

/// Places a tile in one cell of a cel image's map (clamped to the tileset) and redraws the image.
pub fn set_tile(sprite: &mut Sprite, layer: LayerId, image: CelImageId, column: i32, row: i32, tile: i32) {
    let (sw, sh) = (sprite.width(), sprite.height());
    let Some(mut set) = sprite.pixel_layer_mut(layer).and_then(|p| p.tileset.take()) else { return };
    let (columns, rows) = (set.columns(sw), set.rows(sh));
    if (column as u32) < columns as u32
        && (row as u32) < rows as u32
        && let Some(existing) = sprite.image(image).cloned()
    {
        let mut map = match existing.map.filter(|m| m.len() == (columns * rows) as usize) {
            Some(map) => map,
            None => build_map(&mut set, &existing.buffer),
        };
        map[(row * columns + column) as usize] = tile.clamp(0, set.tiles.len() as i32 - 1);
        let buffer = Arc::new(render(&set, &map, sw, sh));
        let target = sprite.image_mut(image).expect("image");
        target.map = Some(map);
        target.rendered = Some(buffer.clone());
        target.replace_buffer(buffer);
    }
    if let Some(pixels) = sprite.pixel_layer_mut(layer) {
        pixels.tileset = Some(set);
    }
}

/// The tile in a cell of a cel image, or 0.
pub fn tile_at(sprite: &Sprite, layer: LayerId, image: Option<CelImageId>, column: i32, row: i32) -> i32 {
    let Some(set) = sprite.pixel_layer(layer).and_then(|p| p.tileset.as_ref()) else { return 0 };
    let Some(map) = image.and_then(|id| sprite.image(id)).and_then(|i| i.map.as_ref()) else { return 0 };
    let columns = set.columns(sprite.width());
    let index = row * columns + column;
    if column >= 0 && column < columns && index >= 0 && (index as usize) < map.len() { map[index as usize] } else { 0 }
}

/// Removes tiles no map of the layer uses and renumbers the rest. Returns how many were removed.
pub fn remove_unused(sprite: &mut Sprite, layer: LayerId) -> usize {
    let images = layer_images(sprite, layer, true);
    let Some(set) = sprite.pixel_layer(layer).and_then(|p| p.tileset.as_ref()) else { return 0 };
    let mut used = vec![false; set.tiles.len()];
    if let Some(first) = used.first_mut() {
        *first = true;
    }
    for &id in &images {
        for &tile in sprite.image(id).and_then(|i| i.map.as_ref()).map(Vec::as_slice).unwrap_or(&[]) {
            if tile >= 0 && (tile as usize) < used.len() {
                used[tile as usize] = true;
            }
        }
    }
    let mut remap = vec![0i32; set.tiles.len()];
    let mut kept = Vec::new();
    for (i, tile) in set.tiles.iter().enumerate() {
        if !used[i] {
            continue;
        }
        remap[i] = kept.len() as i32;
        kept.push(tile.clone());
    }
    let removed = set.tiles.len() - kept.len();
    if removed == 0 {
        return 0;
    }
    if let Some(set) = sprite.pixel_layer_mut(layer).and_then(|p| p.tileset.as_mut()) {
        set.tiles = kept;
    }
    for id in images {
        if let Some(image) = sprite.image_mut(id)
            && let Some(map) = image.map.as_mut()
        {
            for t in map.iter_mut() {
                *t = if *t >= 0 && (*t as usize) < remap.len() { remap[*t as usize] } else { 0 };
            }
        }
    }
    removed
}

/// The columns `TilemapDialogs.ExportAsync` lays a tileset out in: as square a grid as holds the tiles (without the
/// empty tile 0).
pub fn export_columns(set: &Tileset) -> i32 {
    let count = 1.max(set.tiles.len() as i32 - 1);
    1.max((count as f64).sqrt().ceil() as i32)
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct JsonMap {
    image: String,
    tile_width: i32,
    tile_height: i32,
    tile_count: i32,
    columns: i32,
    map_width: i32,
    map_height: i32,
    frames: Vec<JsonMapFrame>,
}

#[derive(serde::Serialize)]
struct JsonMapFrame {
    frame: usize,
    duration: i32,
    data: Vec<i32>,
}

/// The JSON `TilemapDialogs.ExportAsync` writes beside the tileset image `image_name` of tilemap layer `layer`: the
/// tile size and count, the map's size in tiles and each frame's map. 0 is an empty cell; tile n is the n-th tile of
/// the image, counting from 1, row by row. `None` when `layer` is not a tilemap layer.
pub fn tilemap_json(sprite: &Sprite, layer: LayerId, image_name: &str) -> Option<String> {
    let pixel = sprite.pixel_layer(layer)?;
    let set = pixel.tileset.as_ref()?;
    let (map_width, map_height) = (set.columns(sprite.width()), set.rows(sprite.height()));
    let frames = sprite
        .frames
        .iter()
        .enumerate()
        .map(|(index, frame)| {
            let map = pixel.cels.get(index).and_then(Option::as_ref).and_then(|c| sprite.image(c.image)).and_then(|i| i.map.clone());
            JsonMapFrame { frame: index, duration: frame.duration, data: map.unwrap_or_else(|| vec![0; (map_width * map_height).max(0) as usize]) }
        })
        .collect();
    let metadata = JsonMap {
        image: image_name.to_owned(),
        tile_width: set.tile_width,
        tile_height: set.tile_height,
        tile_count: set.tiles.len() as i32 - 1,
        columns: export_columns(set),
        map_width,
        map_height,
        frames,
    };
    serde_json::to_string_pretty(&metadata).ok()
}

/// `TilemapDialogs.ExportAsync`'s files: the tileset of tilemap layer `layer` as a PNG at `path`, and its maps as JSON
/// beside it (the same name, `.json`).
pub fn export_tilemap(sprite: &Sprite, layer: LayerId, path: &std::path::Path) -> anyhow::Result<()> {
    use anyhow::Context as _;
    let set = sprite.pixel_layer(layer).and_then(|p| p.tileset.as_ref()).context("not a tilemap layer")?;
    let image = render_tileset(set, export_columns(set));
    std::fs::write(path, crate::export::encode_image(&image, ".png", 100)?).with_context(|| format!("writing {}", path.display()))?;
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let json = tilemap_json(sprite, layer, &name).context("not a tilemap layer")?;
    let json_path = crate::export::sheet_json_path(path);
    std::fs::write(&json_path, json).with_context(|| format!("writing {}", json_path.display()))
}

/// Lays the tiles (without the empty tile 0) out in rows on one image, for exporting a tileset.
pub fn render_tileset(set: &Tileset, columns: i32) -> PixelBuffer {
    let count = 1.max(set.tiles.len() as i32 - 1);
    let columns = columns.clamp(1, count);
    let rows = (count + columns - 1) / columns;
    let mut sheet = PixelBuffer::new(columns * set.tile_width, rows * set.tile_height);
    for i in 1..set.tiles.len() {
        let n = i as i32 - 1;
        sheet.blit(&set.tiles[i], n % columns * set.tile_width, n / columns * set.tile_height, false, 255);
    }
    sheet
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layers::Tileset;

    #[test]
    fn the_tilemap_json_names_its_fields_as_csharp_and_fills_frames_without_a_map() {
        let mut sprite = Sprite::new(5, 3);
        let mut layer = sprite.create_pixel_layer("T");
        let id = layer.id;
        let mut set = Tileset::new(2, 2);
        set.tiles.push(Arc::new(PixelBuffer::new(2, 2)));
        layer.as_pixel_mut().unwrap().tileset = Some(set);
        sprite.add_layer(layer, None);
        let json = tilemap_json(&sprite, id, "t-tiles.png").unwrap();
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(value["image"], "t-tiles.png");
        assert_eq!((value["tileWidth"].as_i64(), value["tileHeight"].as_i64(), value["tileCount"].as_i64()), (Some(2), Some(2), Some(1)));
        assert_eq!((value["columns"].as_i64(), value["mapWidth"].as_i64(), value["mapHeight"].as_i64()), (Some(1), Some(3), Some(2)));
        assert_eq!(value["frames"][0]["frame"], 0);
        assert_eq!(value["frames"][0]["duration"], 100);
        assert_eq!(value["frames"][0]["data"].as_array().unwrap().len(), 6);
        let keys: Vec<&String> = value.as_object().unwrap().keys().collect();
        assert_eq!(keys.len(), 8);
        // Not a tilemap layer: nothing.
        let plain = sprite.create_pixel_layer("P");
        let plain_id = plain.id;
        sprite.add_layer(plain, None);
        assert!(tilemap_json(&sprite, plain_id, "x.png").is_none());
    }

    #[test]
    fn a_tileset_exports_in_as_square_a_grid_as_holds_it() {
        let mut set = Tileset::new(1, 1);
        assert_eq!(export_columns(&set), 1);
        for _ in 0..5 {
            set.tiles.push(Arc::new(PixelBuffer::new(1, 1)));
        }
        assert_eq!(export_columns(&set), 3);
        set.tiles.truncate(5);
        assert_eq!(export_columns(&set), 2);
    }
}
