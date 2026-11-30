//! The Tiles panel (`TilesPanel`): the tiles of the active tilemap layer as 34px boxes (a press picks it for the Tile
//! Stamp tool), the shared-edits check, and the bar below; without a tilemap layer, how to make one.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use gpui::{AnyElement, Context, InteractiveElement, IntoElement, MouseButton, ParentElement, RenderImage, StatefulInteractiveElement, Styled, Window, canvas, div, prelude::FluentBuilder, px};
use sharex_icons::pixel_editor as icons;
use sharex_l10n::{pixel_editor as s, tr};
use sharex_photo_editor_ui::{chrome, controls};
use sharex_pixel_editor::PixelBuffer;
use sharex_pixel_editor::tools::ToolId;
use sharex_theme::Rgba8;
use sharex_theme::photo_editor::colors as c;
use sharex_theme::pixel_editor::colors as pc;
use sharex_ui::hsla;

use crate::window::PixelEditorWindow;

/// `TileBox`.
const TILE_BOX: f32 = 34.0;

/// A tile's picture: its buffer and the device size it is drawn at.
type Key = (usize, i32, i32);

/// The tiles' pictures, made once and dropped from the GPU when a frame no longer draws them.
#[derive(Default)]
pub(crate) struct TileImages {
    images: HashMap<Key, Arc<RenderImage>>,
    used: HashSet<Key>,
}

/// The size a tile is drawn at (`scale`): whole steps up to the box less 6, or down to fit it.
pub(crate) fn tile_scale(width: i32, height: i32) -> f32 {
    let side = width.max(height).max(1) as f32;
    if side > TILE_BOX - 6.0 { (TILE_BOX - 6.0) / side } else { ((TILE_BOX - 6.0) / side).floor().max(1.0) }
}

impl TileImages {
    fn get(&mut self, tile: &Arc<PixelBuffer>, scale: f32) -> Option<(Arc<RenderImage>, f32, f32)> {
        let k = tile_scale(tile.width(), tile.height());
        let (lw, lh) = (tile.width() as f32 * k, tile.height() as f32 * k);
        let (dw, dh) = (((lw * scale).round() as i32).max(1), ((lh * scale).round() as i32).max(1));
        let key = (Arc::as_ptr(tile) as usize, dw, dh);
        self.used.insert(key);
        if let Some(image) = self.images.get(&key) {
            return Some((image.clone(), lw, lh));
        }
        let scaled = tile.scale_nearest(dw, dh);
        let mut bgra = Vec::with_capacity((dw * dh * 4) as usize);
        for &p in scaled.pixels() {
            bgra.extend_from_slice(&[p as u8, (p >> 8) as u8, (p >> 16) as u8, (p >> 24) as u8]);
        }
        let image = Arc::new(RenderImage::new([image::Frame::new(image::RgbaImage::from_raw(dw as u32, dh as u32, bgra)?)]));
        self.images.insert(key, image.clone());
        Some((image, lw, lh))
    }

    /// Drops the pictures this frame didn't use.
    pub(crate) fn end_frame(&mut self, window: &mut Window) {
        let used = std::mem::take(&mut self.used);
        self.images.retain(|key, image| {
            let keep = used.contains(key);
            if !keep {
                let _ = window.drop_image(image.clone());
            }
            keep
        });
    }
}

impl PixelEditorWindow {
    /// The Tiles panel's body.
    pub(crate) fn tiles_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let scale = window.scale_factor();
        let set = self.editor.sprite().and_then(|s| s.active_layer().and_then(|l| s.pixel_layer(l))).and_then(|p| p.tileset.clone());
        let accent = sharex_theme::photo_editor::palette(&sharex_ui::Theme::get(cx).palette).accent_border;
        let selected = self.editor.selected_tile();
        let info = set.as_ref().map(|t| {
            tr(s::Tiles_Info).replace("{0}", &(t.tiles.len() as i32 - 1).to_string()).replace("{1}", &t.tile_width.to_string()).replace("{2}", &t.tile_height.to_string())
        });
        let button = |id: &'static str, key: &'static str, tip: String| controls::icon_button(id, tip.clone(), key, 12.0, (24.0, 22.0), false).tooltip(chrome::tooltip(tip));
        let bar = div()
            .flex_none()
            .h(px(26.0))
            .bg(hsla(c::DEEP))
            .flex()
            .items_center()
            .child(div().flex_1().min_w_0().mx(px(6.0)).text_size(px(11.0)).text_color(hsla(pc::DIM_BRUSH)).whitespace_nowrap().overflow_hidden().text_ellipsis().children(info))
            .child(
                div()
                    .flex_none()
                    .flex()
                    .gap(px(1.0))
                    .child(button("px-tiles-new", icons::NEW_LAYER, tr(s::Command_NewTilemapLayer).replace("...", "")).on_click(cx.listener(|v, _, window, cx| v.execute("layer.newTilemap", window, cx))))
                    .child(button("px-tiles-unused", icons::TRASH, tr(s::Command_RemoveUnusedTiles).to_owned()).on_click(cx.listener(|v, _, window, cx| v.execute("tiles.removeUnused", window, cx)))),
            );
        let body: AnyElement = match &set {
            None => div()
                .m(px(10.0))
                .flex()
                .flex_col()
                .items_start()
                .gap(px(8.0))
                .child(div().text_color(hsla(c::TEXT_DIM)).child(tr(s::Tiles_Empty)))
                .child(controls::button("px-tiles-create", tr(s::Command_NewTilemapLayer).replace("...", ""), None).on_click(cx.listener(|v, _, window, cx| v.execute("layer.newTilemap", window, cx))))
                .child(controls::button("px-tiles-convert", tr(s::Command_ConvertToTilemap).replace("...", ""), None).on_click(cx.listener(|v, _, window, cx| v.execute("layer.convertToTilemap", window, cx))))
                .into_any_element(),
            Some(set) => {
                let boxes: Vec<AnyElement> = set
                    .tiles
                    .iter()
                    .enumerate()
                    .map(|(i, tile)| {
                        // The empty tile erases cells: a cross.
                        let content: AnyElement = if i == 0 {
                            canvas(
                                |_, _, _| (),
                                |b, _, window, _| {
                                    for (from, to) in [((0.0, 0.0), (18.0, 18.0)), ((18.0, 0.0), (0.0, 18.0))] {
                                        let mut path = gpui::PathBuilder::stroke(px(1.0));
                                        path.move_to(gpui::point(b.origin.x + px(from.0), b.origin.y + px(from.1)));
                                        path.line_to(gpui::point(b.origin.x + px(to.0), b.origin.y + px(to.1)));
                                        if let Ok(path) = path.build() {
                                            window.paint_path(path, hsla(pc::DIM_BRUSH));
                                        }
                                    }
                                },
                            )
                            .size(px(18.0))
                            .into_any_element()
                        } else {
                            match self.tile_images.get(tile, scale) {
                                Some((image, w, h)) => gpui::img(gpui::ImageSource::Render(image)).w(px(w)).h(px(h)).into_any_element(),
                                None => div().into_any_element(),
                            }
                        };
                        let tip = if i == 0 { tr(s::Tiles_EmptyTile).to_owned() } else { tr(s::Tiles_Tile).replace("{0}", &i.to_string()) };
                        div()
                            .id(("px-tile", i))
                            .relative()
                            .size(px(TILE_BOX))
                            .mr(px(2.0))
                            .mb(px(2.0))
                            .border_2()
                            .border_color(if i as i32 == selected { hsla(accent) } else { gpui::transparent_black() })
                            .cursor_pointer()
                            .when(i == 0, |d| d.bg(hsla(c::DEEP)))
                            .when(i > 0, |d| {
                                d.child(canvas(|_, _, _| (), |b, _, window, _| paint_checker_dark(window, b)).absolute().inset_0())
                            })
                            .flex()
                            .items_center()
                            .justify_center()
                            .tooltip(chrome::tooltip(tip))
                            .on_mouse_down(MouseButton::Left, cx.listener(move |v, _, _, cx| {
                                v.editor.set_selected_tile(i as i32);
                                if v.tools.active_id() != ToolId::TileStamp {
                                    v.tools.select(&mut v.editor, ToolId::TileStamp);
                                    v.after_tool(cx);
                                }
                                cx.stop_propagation();
                                cx.notify();
                            }))
                            .child(content)
                            .into_any_element()
                    })
                    .collect();
                div().id("px-tiles").flex_1().min_h_0().overflow_y_scroll().child(div().m(px(6.0)).flex().flex_wrap().children(boxes)).into_any_element()
            }
        };
        let shared = set.is_some().then(|| {
            controls::check_box("px-tiles-shared", tr(s::Tiles_EditsShared), self.editor.settings.tile_edits_shared, {
                let view = cx.entity().downgrade();
                move |checked, _, cx| {
                    let _ = view.update(cx, |v, cx| {
                        v.editor.settings.tile_edits_shared = checked;
                        cx.notify();
                    });
                }
            })
            .mx(px(6.0))
            .my(px(2.0))
            .text_size(px(11.0))
            .tooltip(chrome::tooltip(tr(s::Tiles_EditsShared_Tip)))
        });
        div().size_full().flex().flex_col().child(div().flex_1().min_h_0().flex().flex_col().child(body)).children(shared).child(bar).into_any_element()
    }
}

/// `Ui.Checker(0xFF8C8C8C, 0xFFA6A6A6, 4)` behind a tile.
fn paint_checker_dark(window: &mut Window, b: gpui::Bounds<gpui::Pixels>) {
    let (w, h) = (f32::from(b.size.width), f32::from(b.size.height));
    for y in 0..(h / 4.0).ceil() as i32 {
        for x in 0..(w / 4.0).ceil() as i32 {
            let color = if (x + y) % 2 == 0 { Rgba8::rgb(0x8C8C8C) } else { Rgba8::rgb(0xA6A6A6) };
            let tile = gpui::Bounds::new(gpui::point(b.origin.x + px(x as f32 * 4.0), b.origin.y + px(y as f32 * 4.0)), gpui::size(px(4.0), px(4.0)));
            window.paint_quad(gpui::fill(tile.intersect(&b), hsla(color)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiles_grow_by_whole_steps_and_shrink_to_fit_the_box() {
        assert_eq!(tile_scale(8, 8), 3.0);
        assert_eq!(tile_scale(16, 8), 1.0);
        assert_eq!(tile_scale(28, 28), 1.0);
        assert_eq!(tile_scale(56, 14), 0.5);
    }
}
