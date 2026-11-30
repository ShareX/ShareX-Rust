//! The clipboard commands of `EditorCommands` (`Copy`, `Paste`, `NewFromClipboard`, `file.copyImage`) and the ones
//! that hand the flattened sprite on (`file.duplicate`, `file.upload`). The editor keeps its own copy of what it put on
//! the clipboard (exact pixels and where they came from) and uses it while the system clipboard still holds that
//! image (`_clipboardHash`).

use gpui::{ClipboardEntry, Context, Window};
use sharex_l10n::{pixel_editor as s, tr};
use sharex_pixel_editor::sprite::Sprite;
use sharex_pixel_editor::{PixelBuffer, PointI, compositor};

use crate::window::PixelEditorWindow;

/// What the editor put on the clipboard: the pixels, their top left in the sprite, and the system clipboard image's
/// signature right after (`HashCode.Combine(width, height, middle pixel)`).
pub(crate) struct Copied {
    image: PixelBuffer,
    origin: PointI,
    signature: Option<(i32, i32, u32)>,
}

/// A clipboard image's signature: its size and its middle pixel.
fn signature(image: &PixelBuffer) -> (i32, i32, u32) {
    (image.width(), image.height(), image.get(image.width() / 2, image.height() / 2))
}

/// The image on the system clipboard, as straight ARGB (`ClipboardHelpers.TryGetImage`), or `None` without one:
/// - its bitmap, read through the backend `sharex_core::clipboard` writes with (arboard), so a copy's signature and the
///   paste see the same thing;
/// - else a bitmap in a format arboard can't read (it takes only PNG on Linux), as GPUI decodes it;
/// - else the first image file of its file list (arboard's, which X11 and Wayland have; then GPUI's).
fn system_image(cx: &gpui::App) -> Option<PixelBuffer> {
    let mut clipboard = arboard::Clipboard::new().ok();
    if let Some(i) = clipboard.as_mut().and_then(|c| c.get_image().ok()) {
        return image::RgbaImage::from_raw(i.width as u32, i.height as u32, i.bytes.into_owned()).map(|i| from_rgba(&i));
    }
    let item = cx.read_from_clipboard();
    let entries = item.as_ref().map_or(&[][..], |i| i.entries());
    if let Some(image) = entries.iter().find_map(|e| match e {
        ClipboardEntry::Image(image) => image::load_from_memory(&image.bytes).ok(),
        _ => None,
    }) {
        return Some(from_rgba(&image.to_rgba8()));
    }
    let files = clipboard.as_mut().and_then(|c| c.get().file_list().ok()).filter(|f| !f.is_empty()).or_else(|| {
        entries.iter().find_map(|e| match e {
            ClipboardEntry::ExternalPaths(paths) => Some(paths.paths().to_vec()),
            _ => None,
        })
    })?;
    let file = files.into_iter().find(|p| sharex_core::files::is_image_file(p))?;
    image::open(&file).ok().map(|i| from_rgba(&i.to_rgba8()))
}

/// Straight ARGB from RGBA; a fully transparent pixel has no colour (it came through a premultiplied bitmap in C#).
fn from_rgba(image: &image::RgbaImage) -> PixelBuffer {
    let pixels = image.as_raw().chunks_exact(4).map(|p| if p[3] == 0 { 0 } else { u32::from_be_bytes([p[3], p[0], p[1], p[2]]) }).collect();
    PixelBuffer::from_pixels(image.width() as i32, image.height() as i32, pixels)
}

fn to_rgba(buffer: &PixelBuffer) -> image::RgbaImage {
    let mut bytes = Vec::with_capacity(buffer.pixels().len() * 4);
    for &p in buffer.pixels() {
        bytes.extend_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, p as u8, (p >> 24) as u8]);
    }
    image::RgbaImage::from_raw(buffer.width() as u32, buffer.height() as u32, bytes).expect("the buffer's size")
}

/// The flattened frame, scaled up by whole steps with crisp pixels (`FlattenBitmap`).
fn flattened(sprite: &Sprite, frame: i32, scale: i32) -> PixelBuffer {
    let flat = compositor::flatten(sprite, frame, false, None);
    if scale > 1 { flat.scale_nearest(flat.width() * scale, flat.height() * scale) } else { flat }
}

impl PixelEditorWindow {
    /// `Copy`: the selected pixels (or the cel's drawn ones) of the active cel, or of the whole image when `merged`;
    /// `cut` then clears them.
    pub(crate) fn copy_pixels(&mut self, merged: bool, cut: bool, cx: &mut Context<Self>) {
        let Some(sprite) = self.editor.sprite() else { return };
        let frame = sprite.active_frame();
        let source = if merged {
            Some(compositor::flatten(sprite, frame, true, None))
        } else {
            sprite.active_pixel_layer().and_then(|l| sprite.get_buffer(l, frame)).map(|b| (**b).clone())
        };
        let area = sprite.selection.as_ref().map(|s| s.bounds()).or_else(|| source.as_ref().and_then(|b| b.content_bounds()));
        let (Some(source), Some(area)) = (source, area.filter(|a| !a.is_empty())) else {
            self.editor.set_status(Some(tr(s::Status_NothingToCopy).to_owned()));
            return;
        };
        let mut copy = source.crop(area);
        if let Some(selection) = &sprite.selection {
            for y in 0..copy.height() {
                for x in 0..copy.width() {
                    if !selection.get(area.left + x, area.top + y) {
                        copy.set(x, y, 0);
                    }
                }
            }
        }
        let signature = match sharex_core::clipboard::copy_image(&to_rgba(&copy)) {
            Ok(()) => system_image(cx).as_ref().map(signature),
            Err(e) => {
                log::warn!("Pixel editor: copying to the clipboard failed: {e:#}");
                None
            }
        };
        self.clipboard = Some(Copied { image: copy, origin: PointI::new(area.left, area.top), signature });
        if cut {
            sharex_pixel_editor::commands::clear(&mut self.editor, tr(s::Command_Cut));
        } else {
            self.editor.set_status(Some(tr(s::Status_Copied).to_owned()));
        }
    }

    /// `Paste`: the editor's own copy while the system clipboard still holds it (exact pixels, back where they came
    /// from when they fit), else the system clipboard's image centred; as moved pixels on the active layer, or on a new
    /// layer (`new_layer`, or when the active layer isn't a pixel layer). Without a sprite it opens as a new one.
    pub(crate) fn paste(&mut self, new_layer: bool, window: &mut Window, cx: &mut Context<Self>) {
        let system = system_image(cx);
        let own = self.clipboard.as_ref().filter(|c| system.as_ref().is_none_or(|s| c.signature == Some(signature(s))));
        let (image, origin) = match (own, system) {
            (Some(own), _) => (own.image.clone(), Some(own.origin)),
            (None, Some(system)) => {
                if self.editor.sprite().is_none() {
                    self.open_clipboard_image(system, window, cx);
                    return;
                }
                (system, None)
            }
            (None, None) => {
                self.show_message(tr(s::Message_ClipboardEmpty).to_owned(), window, cx);
                return;
            }
        };
        if self.editor.sprite().is_none() {
            let sprite = Sprite::from_buffer(image, tr(s::Sprite_Clipboard), tr(s::Layer_DefaultName));
            self.tools.open_sprite(&mut self.editor, sprite, None);
            return;
        }
        sharex_pixel_editor::commands::paste_floating(&mut self.editor, &mut self.tools, image, origin, new_layer);
        self.after_tool(cx);
    }

    /// `NewFromClipboard`: the system clipboard's image as a new sprite, or a message when it has none.
    pub(crate) fn new_from_clipboard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match system_image(cx) {
            Some(image) => self.open_clipboard_image(image, window, cx),
            None => self.show_message(tr(s::Message_ClipboardEmpty).to_owned(), window, cx),
        }
    }

    /// `OpenBitmap`: an image as a new sprite titled "Clipboard", changed; too large an image is refused.
    fn open_clipboard_image(&mut self, image: PixelBuffer, window: &mut Window, cx: &mut Context<Self>) {
        if image.width() > Sprite::MAX_SIZE || image.height() > Sprite::MAX_SIZE {
            self.show_message(tr(s::Message_TooLarge).replace("{0}", &Sprite::MAX_SIZE.to_string()), window, cx);
            return;
        }
        let sprite = Sprite::from_buffer(image, tr(s::Sprite_Clipboard), tr(s::Layer_DefaultName));
        self.tools.open_sprite(&mut self.editor, sprite, None);
        if let Some(sprite) = self.editor.sprite_mut() {
            sprite.history_mut().mark_modified();
        }
        cx.notify();
    }

    /// `file.copyImage`: the flattened frame, at the export scale, on the clipboard.
    pub(crate) fn copy_image(&mut self) {
        let Some(sprite) = self.editor.sprite() else { return };
        let image = flattened(sprite, sprite.active_frame(), self.editor.settings.export_scale);
        match sharex_core::clipboard::copy_image(&to_rgba(&image)) {
            Ok(()) => self.editor.set_status(Some(tr(s::Status_Copied).to_owned())),
            Err(e) => log::warn!("Pixel editor: copying to the clipboard failed: {e:#}"),
        }
    }

    /// `file.upload`: the flattened frame, at the export scale, to the host's uploader.
    pub(crate) fn upload_image(&mut self, cx: &mut Context<Self>) {
        let (Some(sprite), Some(upload)) = (self.editor.sprite(), self.services.upload_image.clone()) else { return };
        let image = to_rgba(&flattened(sprite, sprite.active_frame(), self.editor.settings.export_scale));
        cx.defer(move |cx| upload(image, cx));
    }

    /// `file.duplicate`: a copy of the sprite (layers, frames, everything) as a new, changed sprite named "<name> copy".
    pub(crate) fn duplicate_sprite(&mut self, cx: &mut Context<Self>) {
        let Some(source) = self.editor.sprite() else { return };
        let stem = std::path::Path::new(&source.display_name()).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let mut copy = Sprite::new(source.width(), source.height());
        copy.title = tr(s::Layer_CopyName).replace("{0}", &stem);
        copy.restore(&source.capture());
        self.tools.open_sprite(&mut self.editor, copy, None);
        if let Some(sprite) = self.editor.sprite_mut() {
            sprite.history_mut().mark_modified();
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clipboard_images_keep_their_colours_and_signature() {
        let mut buffer = PixelBuffer::new(3, 2);
        buffer.set(0, 0, 0xFF10_2030);
        buffer.set(1, 1, 0x8040_5060);
        let mut rgba = to_rgba(&buffer);
        assert_eq!(&rgba.as_raw()[0..4], &[0x10, 0x20, 0x30, 0xFF]);
        let back = from_rgba(&rgba);
        assert_eq!(back.pixels(), buffer.pixels());
        // A transparent pixel that kept a colour loses it.
        rgba.put_pixel(2, 0, image::Rgba([9, 9, 9, 0]));
        assert_eq!(from_rgba(&rgba).get(2, 0), 0);
        // The middle pixel of a 3 by 2 image is (1, 1).
        assert_eq!(signature(&back), (3, 2, 0x8040_5060));
    }
}
