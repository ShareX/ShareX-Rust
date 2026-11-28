//! The Tile stamp tool (`Tools/TileTools.cs`): places the tile chosen in the Tiles panel into the cells of a tilemap
//! layer.

use std::sync::Arc;

use sharex_l10n::{pixel_editor as text, tr};

use crate::editor::Editor;
use crate::geometry::RectI;
use crate::layers::{LayerId, Tileset};
use crate::tilemap;

use super::{Overlay, Tool, ToolId, ToolPointer};

pub struct TileStampTool {
    down: bool,
    changed: bool,
    last_column: i32,
    last_row: i32,
    hover: Option<RectI>,
}

impl Default for TileStampTool {
    fn default() -> Self {
        Self { down: false, changed: false, last_column: i32::MIN, last_row: i32::MIN, hover: None }
    }
}

/// The active layer when it is a tilemap layer, and its tileset.
fn tiles(editor: &Editor) -> Option<(LayerId, &Tileset)> {
    let sprite = editor.sprite()?;
    let layer = sprite.active_layer()?;
    Some((layer, sprite.pixel_layer(layer)?.tileset.as_ref()?))
}

fn cell(p: ToolPointer, set: &Tileset) -> (i32, i32) {
    ((p.x as f64 / set.tile_width as f64).floor() as i32, (p.y as f64 / set.tile_height as f64).floor() as i32)
}

impl TileStampTool {
    /// The tile a press places: the empty tile for the right button.
    fn tile(editor: &Editor, p: ToolPointer, set: &Tileset) -> i32 {
        if p.right { 0 } else { editor.selected_tile().clamp(0, set.tiles.len() as i32 - 1) }
    }

    fn place(&mut self, editor: &mut Editor, p: ToolPointer) {
        let Some((layer, set)) = tiles(editor) else { return };
        let (column, row) = cell(p, set);
        if column == self.last_column && row == self.last_row {
            return;
        }
        self.last_column = column;
        self.last_row = row;
        let sprite = editor.sprite().expect("tiles has a sprite");
        if column < 0 || row < 0 || column >= set.columns(sprite.width()) || row >= set.rows(sprite.height()) {
            return;
        }
        let tile = Self::tile(editor, p, set);
        let frame = sprite.active_frame();
        let cel = sprite.get_cel(layer, frame);
        let has_map = cel.and_then(|c| sprite.image(c.image)).is_some_and(|i| i.map.is_some());
        if tilemap::tile_at(sprite, layer, cel.map(|c| c.image), column, row) == tile && has_map {
            return;
        }
        let sprite = editor.sprite_mut().expect("checked");
        let image = match cel {
            Some(cel) => cel.image,
            None => {
                if tile == 0 {
                    return;
                }
                sprite.get_writable(layer, frame);
                sprite.get_cel(layer, frame).expect("made").image
            }
        };
        tilemap::set_tile(sprite, layer, image, column, row, tile);
        self.changed = true;
        editor.invalidate_canvas(None);
    }

    /// Puts the tile into every connected cell that holds the same tile as the clicked one.
    fn fill(&mut self, editor: &mut Editor, p: ToolPointer) {
        let Some((layer, set)) = tiles(editor) else { return };
        let sprite = editor.sprite().expect("tiles has a sprite");
        let (sw, sh) = (sprite.width(), sprite.height());
        let (columns, rows) = (set.columns(sw), set.rows(sh));
        let (column, row) = cell(p, set);
        if column < 0 || row < 0 || column >= columns || row >= rows {
            return;
        }
        let tile = Self::tile(editor, p, set);
        let frame = sprite.active_frame();
        let sprite = editor.sprite_mut().expect("checked");
        let image = match sprite.get_cel(layer, frame) {
            Some(cel) => cel.image,
            None => {
                if tile == 0 {
                    return;
                }
                sprite.get_writable(layer, frame);
                sprite.get_cel(layer, frame).expect("made").image
            }
        };
        let mut set = sprite.pixel_layer_mut(layer).and_then(|l| l.tileset.take()).expect("a tilemap layer");
        let existing = sprite.image(image).expect("cel image").clone();
        let mut map = match existing.map {
            Some(map) if map.len() == (columns * rows) as usize => map,
            _ => tilemap::build_map(&mut set, &existing.buffer),
        };
        let target = map[(row * columns + column) as usize];
        if target != tile {
            let mut pending = vec![(row * columns + column) as usize];
            while let Some(index) = pending.pop() {
                if map[index] != target {
                    continue;
                }
                map[index] = tile;
                let (x, y) = (index as i32 % columns, index as i32 / columns);
                if x > 0 {
                    pending.push(index - 1);
                }
                if x < columns - 1 {
                    pending.push(index + 1);
                }
                if y > 0 {
                    pending.push(index - columns as usize);
                }
                if y < rows - 1 {
                    pending.push(index + columns as usize);
                }
            }
            let buffer = Arc::new(tilemap::render(&set, &map, sw, sh));
            let target = sprite.image_mut(image).expect("cel image");
            target.map = Some(map);
            target.rendered = Some(buffer.clone());
            target.replace_buffer(buffer);
        }
        // The tileset goes back either way: the C# `BuildMap` adds the cel's new tiles to it even when the fill
        // changes nothing.
        sprite.pixel_layer_mut(layer).expect("layer").tileset = Some(set);
        if target != tile {
            editor.commit(tr(ToolId::TileStamp.title()));
        }
    }

    fn update_hover(&mut self, editor: &mut Editor, p: ToolPointer) {
        let mut hover = None;
        if let (Some(sprite), Some((_, set))) = (editor.sprite(), tiles(editor)) {
            let (column, row) = cell(p, set);
            if column >= 0 && row >= 0 && column < set.columns(sprite.width()) && row < set.rows(sprite.height()) {
                hover = Some(RectI::from_xywh(column * set.tile_width, row * set.tile_height, set.tile_width, set.tile_height));
            }
        }
        if hover == self.hover {
            return;
        }
        self.hover = hover;
        editor.invalidate_overlay();
    }
}

impl Tool for TileStampTool {
    fn id(&self) -> ToolId {
        ToolId::TileStamp
    }

    fn has_pending_edit(&self) -> bool {
        self.down && self.changed
    }

    fn down(&mut self, editor: &mut Editor, p: ToolPointer) {
        if editor.sprite().is_none() {
            return;
        }
        let Some((layer, set)) = tiles(editor) else {
            editor.set_status(Some(tr(text::Status_SelectTilemapLayer).to_owned()));
            return;
        };
        if p.alt() {
            // Alt+click picks the tile under the pointer.
            let (column, row) = cell(p, set);
            let sprite = editor.sprite().expect("checked");
            let image = sprite.get_cel(layer, sprite.active_frame()).map(|c| c.image);
            let tile = tilemap::tile_at(sprite, layer, image, column, row);
            editor.set_selected_tile(tile);
            return;
        }
        if editor.editable_layer(false).is_none() {
            return;
        }
        editor.stop_playback();
        editor.commit_floating();
        if p.shift() {
            self.fill(editor, p);
            return;
        }
        self.down = true;
        self.changed = false;
        self.last_column = i32::MIN;
        self.last_row = i32::MIN;
        self.place(editor, p);
    }

    fn drag(&mut self, editor: &mut Editor, p: ToolPointer) {
        self.update_hover(editor, p);
        if self.down {
            self.place(editor, p);
        }
    }

    fn hover(&mut self, editor: &mut Editor, p: ToolPointer) {
        self.update_hover(editor, p);
    }

    fn up(&mut self, editor: &mut Editor, _p: ToolPointer) {
        if !self.down {
            return;
        }
        self.down = false;
        if self.changed {
            editor.commit(tr(ToolId::TileStamp.title()));
        }
    }

    fn cancel(&mut self, editor: &mut Editor) {
        if self.down && self.changed {
            editor.revert_edit();
        }
        self.down = false;
        self.changed = false;
    }

    fn deactivate(&mut self, editor: &mut Editor) {
        self.cancel(editor);
        self.hover = None;
    }

    fn overlay(&self, _editor: &Editor, out: &mut Vec<Overlay>) {
        if let Some(rect) = self.hover {
            out.push(Overlay::RectOutline(rect));
        }
    }
}
