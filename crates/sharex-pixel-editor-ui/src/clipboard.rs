//! The clipboard commands of `EditorCommands` (`Copy`, `Paste`, `NewFromClipboard`, `file.copyImage`) and the ones
//! that hand the flattened sprite on (`file.duplicate`, `file.upload`). The editor keeps its own copy of what it put on
//! the clipboard (exact pixels and where they came from) and uses it while the system clipboard still holds that
//! image (`_clipboardHash`).

use gpui::{ClipboardEntry, Context, Window};
use sharex_core::clipboard_read::{is_current, own_copy_matches};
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
    /// Which copy's signature is still being read off the UI thread (`0`: none); a paste waits for it.
    reading: u64,
}

thread_local! {
    /// The number of the last copy, so a signature read for an earlier one is dropped.
    static COPIES: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// The longest a paste waits for the signature of the copy before it: the read is of our own clipboard contents, so
/// it takes milliseconds, and a stuck one must not hold the paste for good.
const SIGNATURE_WAIT: std::time::Duration = std::time::Duration::from_secs(2);

/// A clipboard image's signature: its size and its middle pixel.
fn signature(image: &PixelBuffer) -> (i32, i32, u32) {
    (image.width(), image.height(), image.get(image.width() / 2, image.height() / 2))
}

/// What GPUI's clipboard read held that an image can come from: the bytes of each image entry and the paths of its file
/// list. GPUI reads the clipboard on the UI thread only, so this is taken there and decoded off it.
struct GpuiClipboard {
    images: Vec<Vec<u8>>,
    files: Vec<std::path::PathBuf>,
}

fn read_gpui_clipboard(cx: &gpui::App) -> GpuiClipboard {
    let item = cx.read_from_clipboard();
    let entries = item.as_ref().map_or(&[][..], |i| i.entries());
    GpuiClipboard {
        images: entries.iter().filter_map(|e| if let ClipboardEntry::Image(image) = e { Some(image.bytes.clone()) } else { None }).collect(),
        files: entries.iter().find_map(|e| if let ClipboardEntry::ExternalPaths(paths) = e { Some(paths.paths().to_vec()) } else { None }).unwrap_or_default(),
    }
}

/// The image on arboard's clipboard, as straight ARGB: its bitmap, read through the backend `sharex_core::clipboard`
/// writes with, so a copy's signature and the paste see the same thing. A bitmap of no or an absurd size is no image.
/// It blocks while the clipboard's owner transfers the data, so it runs only on a reader thread.
fn arboard_image() -> Option<PixelBuffer> {
    let i = arboard::Clipboard::new().ok()?.get_image().ok()?;
    sharex_core::clipboard_read::rgba_from_raw(i.width, i.height, i.bytes.into_owned()).map(|i| from_rgba(&i))
}

/// The rest of the system clipboard's image once arboard's bitmap was none, on a reader thread (it opens and decodes
/// files), every decode within the size limits:
/// - a bitmap in a format arboard can't read (it takes only PNG on Linux), as GPUI decodes it;
/// - else the first image file of its file list (arboard's, which X11 and Wayland have; then GPUI's), if it is a local
///   regular file of a sane size (`clipboard_read::clipboard_file_is_readable`);
/// - else on Wayland an image offered by MIME type that neither reads (a JPEG or WebP beside text, #883).
fn other_system_image(gpui: GpuiClipboard) -> Option<PixelBuffer> {
    use sharex_core::clipboard_read::{decode_clipboard_file, decode_limited};
    if let Some(image) = gpui.images.iter().find_map(|bytes| decode_limited(bytes)) {
        return Some(from_rgba(&image));
    }
    let files = arboard::Clipboard::new().ok().and_then(|mut c| c.get().file_list().ok()).filter(|f| !f.is_empty()).or_else(|| Some(gpui.files).filter(|f| !f.is_empty()));
    let from_file = files.and_then(|files| files.into_iter().find(|p| sharex_core::files::is_image_file(p))).and_then(|file| decode_clipboard_file(&file)).map(|i| from_rgba(&i));
    from_file.or_else(|| sharex_core::clipboard::read_image_by_mime().map(|i| from_rgba(&i)))
}

/// The image on the system clipboard, as straight ARGB (`ClipboardHelpers.TryGetImage`), or `None` without one. The
/// transfers, the file open and the decoding run on dedicated, time-bound reader threads
/// (`sharex_core::clipboard_read`); only GPUI's own read, which it allows on the UI thread alone (as the C# reads the
/// clipboard on its UI thread), is taken there through `read_gpui`, and only when arboard's bitmap was none.
async fn read_system_image(read_gpui: impl FnOnce() -> Option<GpuiClipboard>) -> Option<PixelBuffer> {
    use sharex_core::clipboard_read::read_bounded;
    if let Some(image) = read_bounded(arboard_image).await {
        return Some(image);
    }
    let gpui = read_gpui()?;
    read_bounded(move || other_system_image(gpui)).await
}

/// Whether a clipboard image is larger than a sprite can be (`Sprite::MAX_SIZE` a side).
fn too_large(image: &PixelBuffer) -> bool {
    image.width() > Sprite::MAX_SIZE || image.height() > Sprite::MAX_SIZE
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
        // The signature is read off the UI thread; a paste waits for it.
        let copied = sharex_core::clipboard::copy_image(&to_rgba(&copy));
        if let Err(e) = &copied {
            log::warn!("Pixel editor: copying to the clipboard failed: {e:#}");
        }
        let number = COPIES.get() + 1;
        COPIES.set(number);
        let reading = if copied.is_ok() { number } else { 0 };
        self.clipboard = Some(Copied { image: copy, origin: PointI::new(area.left, area.top), signature: None, reading });
        if reading != 0 {
            cx.spawn(async move |this, cx| {
                let image = read_system_image(|| Some(cx.update(|cx| read_gpui_clipboard(cx)))).await;
                let signature = image.as_ref().map(signature);
                let _ = this.update(cx, |this, _| {
                    if let Some(copied) = this.clipboard.as_mut().filter(|c| c.reading == reading) {
                        copied.signature = signature;
                        copied.reading = 0;
                    }
                });
            })
            .detach();
        }
        if cut {
            sharex_pixel_editor::commands::clear(&mut self.editor, tr(s::Command_Cut));
        } else {
            self.editor.set_status(Some(tr(s::Status_Copied).to_owned()));
        }
    }

    /// `Paste`: the editor's own copy while the system clipboard still holds it (exact pixels, back where they came
    /// from when they fit), else the system clipboard's image centred; as moved pixels on the active layer, or on a new
    /// layer (`new_layer`, or when the active layer isn't a pixel layer). Without a sprite it opens as a new one.
    ///
    /// The clipboard is read on background threads; the paste then applies on the UI thread, unless the window is gone.
    pub(crate) fn paste(&mut self, new_layer: bool, window: &mut Window, cx: &mut Context<Self>) {
        // What the paste was for: it lands only if no copy, newer paste or tab change came meanwhile.
        let copy = COPIES.get();
        self.clipboard_request += 1;
        let request = self.clipboard_request;
        let target = self.editor.view().map(|v| v.id());
        cx.spawn_in(window, async move |this, cx| {
            // After the signature of the copy before it is read (the paste then makes its own, single, read).
            let started = std::time::Instant::now();
            while this.read_with(cx, |this, _| this.clipboard.as_ref().is_some_and(|c| c.reading != 0)).unwrap_or(false) && COPIES.get() == copy && started.elapsed() < SIGNATURE_WAIT {
                cx.background_executor().timer(std::time::Duration::from_millis(10)).await;
            }
            if COPIES.get() != copy {
                return;
            }
            let system = read_system_image(|| cx.update(|_, cx| read_gpui_clipboard(cx)).ok()).await;
            let _ = this.update_in(cx, |this, window, cx| {
                let now = this.editor.view().map(|v| v.id());
                if COPIES.get() == copy && is_current(request, this.clipboard_request, &target, &now) {
                    this.paste_image(system, new_layer, window, cx);
                }
            });
        })
        .detach();
    }

    /// [`paste`](Self::paste) once the system clipboard's image (if any) is read.
    fn paste_image(&mut self, system: Option<PixelBuffer>, new_layer: bool, window: &mut Window, cx: &mut Context<Self>) {
        // Ours while the clipboard holds it: by the signature read after the copy, or (when that timed out or failed) by
        // the signature of the copy's own pixels.
        let own = self.clipboard.as_ref().filter(|c| system.as_ref().is_none_or(|s| own_copy_matches(c.signature, || signature(&c.image), &signature(s))));
        let (image, origin) = match (own, system) {
            (Some(own), _) => (own.image.clone(), Some(own.origin)),
            (None, Some(system)) => {
                if self.editor.sprite().is_none() {
                    self.open_clipboard_image(system, window, cx);
                    return;
                }
                if too_large(&system) {
                    self.show_message(tr(s::Message_TooLarge).replace("{0}", &Sprite::MAX_SIZE.to_string()), window, cx);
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
            self.open_sprite(sprite, None);
            return;
        }
        sharex_pixel_editor::commands::paste_floating(&mut self.editor, &mut self.tools, image, origin, new_layer);
        self.after_tool(cx);
    }

    /// `NewFromClipboard`: the system clipboard's image as a new sprite, or a message when it has none. The clipboard
    /// is read on background threads; the sprite opens on the UI thread, unless the window is gone.
    pub(crate) fn new_from_clipboard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // It lands only if no newer paste or New from Clipboard began meanwhile.
        self.clipboard_request += 1;
        let request = self.clipboard_request;
        cx.spawn_in(window, async move |this, cx| {
            let image = read_system_image(|| cx.update(|_, cx| read_gpui_clipboard(cx)).ok()).await;
            let _ = this.update_in(cx, |this, window, cx| {
                if !is_current(request, this.clipboard_request, &(), &()) {
                    return;
                }
                match image {
                    Some(image) => this.open_clipboard_image(image, window, cx),
                    None => this.show_message(tr(s::Message_ClipboardEmpty).to_owned(), window, cx),
                }
            });
        })
        .detach();
    }

    /// `OpenBitmap`: an image as a new sprite titled "Clipboard", changed; too large an image is refused.
    fn open_clipboard_image(&mut self, image: PixelBuffer, window: &mut Window, cx: &mut Context<Self>) {
        if too_large(&image) {
            self.show_message(tr(s::Message_TooLarge).replace("{0}", &Sprite::MAX_SIZE.to_string()), window, cx);
            return;
        }
        let sprite = Sprite::from_buffer(image, tr(s::Sprite_Clipboard), tr(s::Layer_DefaultName));
        self.open_sprite(sprite, None);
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
            Ok(()) => {
                // The system clipboard now holds the flattened image, not the editor's own copy: a paste must not paste
                // that, and the signature still being read for it must not be stamped on anything.
                self.clipboard = None;
                COPIES.set(COPIES.get() + 1);
                self.editor.set_status(Some(tr(s::Status_Copied).to_owned()))
            }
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
        self.open_sprite(copy, None);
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

    #[test]
    fn a_clipboard_image_larger_than_a_sprite_is_too_large() {
        let max = Sprite::MAX_SIZE;
        assert!(!too_large(&PixelBuffer::new(max, 1)));
        assert!(!too_large(&PixelBuffer::new(1, max)));
        assert!(too_large(&PixelBuffer::new(max + 1, 1)));
        assert!(too_large(&PixelBuffer::new(1, max + 1)));
    }
}
