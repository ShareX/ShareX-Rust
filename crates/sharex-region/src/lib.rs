//! Region Capture (`ShareX.ScreenCaptureLib/Presentation/RegionCapture`): a frozen screenshot of every monitor,
//! shown full screen, where the user selects a region (or a window) and can annotate it with the Image Editor's
//! tools before it is captured.
//!
//! One borderless, topmost window covers each monitor. All windows render the same [`RegionCapture`] entity,
//! which works in image pixels of the composed virtual screen; each window maps its own monitor's slice.

mod magnifier;

use gpui::{
    canvas, div, fill, point, px, size, AnyWindowHandle, App, AppContext, Bounds, BoxShadow, Context,
    Corners, CursorStyle, DispatchPhase, Edges, Entity, FocusHandle, Hitbox, HitboxBehavior, InteractiveElement,
    IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Point,
    Render, RenderImage, ScrollDelta, ScrollEvent, Styled, TitlebarOptions, Window, WindowBounds, WindowHandle, WindowId,
    WindowKind, WindowOptions,
};
use image::RgbaImage;
use sharex_annotate::{Changes, Editor, EditorOptions, EditorTool, Modifiers, PressResult, Rect, Rgba8, ToolbarItemOptions};
use sharex_capture::{MonitorInfo, PixelRect, Screenshot};
use sharex_editor::surface::{self, ImageTile, Layer};
use sharex_editor::toolbar::{self, Popup, ToolbarHost};
use sharex_editor::toolbar_items::{HostItem, ItemKind, ToolbarLayout};
use sharex_editor::tools::ToolbarItem;
use sharex_l10n::screen_capture as sc;
use sharex_render::{EngineMeasure, Renderer, View};
use sharex_ui::{hsla, Theme};
use std::collections::HashMap;
use std::sync::Arc;

/// `RegionCaptureOptions`, the settings Region Capture reads.
#[derive(Clone, Debug)]
pub struct RegionOptions {
    pub quick_capture: bool,
    pub detect_windows: bool,
    /// `BackgroundDimStrength`, percent.
    pub background_dim_strength: u8,
    pub show_info: bool,
    pub show_magnifier: bool,
    pub use_square_magnifier: bool,
    pub magnifier_size: u32,
    pub magnifier_pixel_count: u32,
    pub show_center_crosshair: bool,
    pub show_screen_crosshair: bool,
    /// `ToolbarItems`: Region Capture's own toolbar layout. Empty means the default layout.
    pub toolbar_items: Vec<ToolbarItemOptions>,
}

/// `RegionCaptureToolbar.RectangleRegionItemId` and the other region shape items.
pub const RECTANGLE_REGION_ITEM_ID: &str = "RegionRectangle";
pub const ELLIPSE_REGION_ITEM_ID: &str = "RegionEllipse";
pub const FREEHAND_REGION_ITEM_ID: &str = "RegionFreehand";

/// `RegionCaptureToolbar.CreateRegionItems`: the rectangle region tool has Tab and the ShareX 21 NumPad0 key, which
/// keep working when it is hidden. The ellipse and freehand region tools are hidden until turned on in the toolbar
/// customization.
pub fn region_host_items() -> [HostItem; 3] {
    [
        HostItem { id: RECTANGLE_REGION_ITEM_ID, name: sc::RegionCaptureWindow_RectangleRegion, icon: sharex_icons::image_editor::REGION, hotkey: "Tab", secondary_hotkey: "NumPad0", visible_by_default: true, begin_group_by_default: false },
        HostItem { id: ELLIPSE_REGION_ITEM_ID, name: sc::RegionCaptureWindow_EllipseRegion, icon: sharex_icons::image_editor::REGION_ELLIPSE, hotkey: "", secondary_hotkey: "", visible_by_default: false, begin_group_by_default: false },
        HostItem { id: FREEHAND_REGION_ITEM_ID, name: sc::RegionCaptureWindow_FreehandRegion, icon: sharex_icons::image_editor::REGION_FREEHAND, hotkey: "", secondary_hotkey: "", visible_by_default: false, begin_group_by_default: false },
    ]
}

/// `RegionCaptureToolbar.CreateItems`: the region items and the annotation tools, without Crop and Cut out.
pub fn region_toolbar_layout(options: &[ToolbarItemOptions]) -> ToolbarLayout {
    ToolbarLayout::from_options(options, &region_host_items())
        .retain(|i| i.is_host_item() || i.kind.tool().is_some_and(|t| !matches!(t, EditorTool::Crop | EditorTool::CutOut)))
        .with_emoji_easter_egg()
}

impl Default for RegionOptions {
    fn default() -> Self {
        Self {
            quick_capture: true,
            detect_windows: true,
            background_dim_strength: 20,
            show_info: true,
            show_magnifier: true,
            use_square_magnifier: false,
            magnifier_size: 150,
            magnifier_pixel_count: 15,
            show_center_crosshair: true,
            show_screen_crosshair: false,
            toolbar_items: Vec::new(),
        }
    }
}

/// `RegionCaptureOptions.MinimumSize`.
const MINIMUM_SIZE: i32 = 5;

/// The outcome of a region capture.
pub enum RegionResult {
    /// The captured image and its rectangle in desktop coordinates.
    Captured { image: RgbaImage, rect: PixelRect },
    /// The color under the pointer, from [`pick_color`].
    Color(Rgba8),
    Cancelled,
}

/// What a click picks a color for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ColorPick {
    /// The whole capture is a screen color picker ([`pick_color`]).
    Finish,
    /// The toolbar color picker's screen color picker button, for this color popup.
    Popup(Popup),
}

type Completion = Box<dyn FnOnce(RegionResult, &mut App)>;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Interaction {
    None,
    /// Pressed, not moved far enough to start a rectangle: a release selects the hovered window.
    PendingHover { press: (i32, i32) },
    Creating { press: (i32, i32) },
    Moving { last: (i32, i32) },
}

struct Slot {
    monitor: usize,
    handle: AnyWindowHandle,
    layer: Option<Layer>,
    layer_dirty: bool,
    stale: Vec<Arc<RenderImage>>,
}

/// The state shared by all Region Capture windows.
pub struct RegionCapture {
    origin: (i32, i32),
    monitors: Vec<MonitorInfo>,
    windows: Vec<sharex_capture::WindowInfo>,
    pub editor: Editor,
    options: RegionOptions,
    renderer: Renderer,
    tiles: Vec<ImageTile>,
    region_tool: bool,
    selection: Option<PixelRect>,
    hover: Option<PixelRect>,
    interaction: Interaction,
    cursor: Option<(f32, f32)>,
    /// The monitor the toolbar is on: the one under the pointer when capture started.
    toolbar_monitor: usize,
    slots: HashMap<WindowId, Slot>,
    focus: FocusHandle,
    popup: Option<Popup>,
    completion: Option<Completion>,
    magnifier: magnifier::Magnifier,
    toolbar_layout: ToolbarLayout,
    color_picker: Option<toolbar::OpenColorPicker>,
    color_pick: Option<ColorPick>,
}

impl RegionCapture {
    fn image_size(&self) -> (i32, i32) {
        (self.editor.document.width() as i32, self.editor.document.height() as i32)
    }

    /// The monitor's rectangle in image pixels.
    fn monitor_rect(&self, index: usize) -> PixelRect {
        self.monitors[index].bounds.offset(-self.origin.0, -self.origin.1)
    }

    fn slot(&self, window: &Window) -> Option<&Slot> {
        self.slots.get(&window.window_handle().window_id())
    }

    /// Window logical point -> image pixel (floating).
    fn to_image(&self, window: &Window, p: Point<Pixels>) -> Option<(f32, f32)> {
        let slot = self.slot(window)?;
        let m = self.monitor_rect(slot.monitor);
        let s = window.scale_factor();
        Some((m.x as f32 + f32::from(p.x) * s, m.y as f32 + f32::from(p.y) * s))
    }

    fn pixel(&self, p: (f32, f32)) -> (i32, i32) {
        let (w, h) = self.image_size();
        ((p.0.round() as i32).clamp(0, w - 1), (p.1.round() as i32).clamp(0, h - 1))
    }

    /// `CreatePixelRectangle`: inclusive of both corner pixels.
    fn pixel_rect(a: (i32, i32), b: (i32, i32)) -> PixelRect {
        PixelRect { x: a.0.min(b.0), y: a.1.min(b.1), width: ((a.0 - b.0).abs() + 1) as u32, height: ((a.1 - b.1).abs() + 1) as u32 }
    }

    fn update_hover(&mut self, p: (i32, i32)) {
        if !self.options.detect_windows || self.selection.is_some() {
            self.hover = None;
            return;
        }
        let desktop = (p.0 + self.origin.0, p.1 + self.origin.1);
        let screen = PixelRect { x: self.origin.0, y: self.origin.1, width: self.editor.document.width(), height: self.editor.document.height() };
        self.hover = self
            .windows
            .iter()
            .find(|w| w.bounds.contains(desktop.0, desktop.1))
            .and_then(|w| w.bounds.intersect(&screen))
            .map(|r| r.offset(-self.origin.0, -self.origin.1))
            .or_else(|| {
                // Over the desktop: the monitor itself.
                let m = self.monitors.iter().position(|m| m.bounds.contains(desktop.0, desktop.1))?;
                Some(self.monitor_rect(m))
            });
    }

    /// The rectangle the overlay highlights: the selection, else the hovered window.
    fn active_rect(&self) -> Option<PixelRect> {
        self.selection.or(if self.interaction == Interaction::None || matches!(self.interaction, Interaction::PendingHover { .. }) {
            self.hover
        } else {
            None
        })
    }

    fn invalidate_layers(&mut self) {
        for slot in self.slots.values_mut() {
            slot.layer_dirty = true;
        }
    }

    fn notify_all(&mut self, cx: &mut Context<Self>) {
        cx.notify();
    }

    fn finish(&mut self, result: RegionResult, cx: &mut Context<Self>) {
        let handles: Vec<AnyWindowHandle> = self.slots.values().map(|s| s.handle).collect();
        if let Some(done) = self.completion.take() {
            cx.defer(move |cx| {
                for h in handles {
                    let _ = h.update(cx, |_, window, _| window.remove_window());
                }
                done(result, cx);
            });
        }
    }

    fn complete(&mut self, rect: PixelRect, cx: &mut Context<Self>) {
        let editor = &self.editor;
        let image = if editor.document.annotations.is_empty() {
            (*editor.document.image).clone()
        } else {
            self.renderer.flatten(&editor.document, &|a| editor.step_radius(a))
        };
        let (w, h) = self.image_size();
        let r = rect.intersect(&PixelRect { x: 0, y: 0, width: w as u32, height: h as u32 });
        match r {
            Some(r) => {
                let cropped = image::imageops::crop_imm(&image, r.x as u32, r.y as u32, r.width, r.height).to_image();
                self.finish(RegionResult::Captured { image: cropped, rect: r.offset(self.origin.0, self.origin.1) }, cx);
            }
            None => self.finish(RegionResult::Cancelled, cx),
        }
    }

    fn cancel(&mut self, cx: &mut Context<Self>) {
        self.finish(RegionResult::Cancelled, cx);
    }

    /// The screenshot's color at an image pixel.
    fn pixel_color(&self, (x, y): (i32, i32)) -> Rgba8 {
        let image = &self.editor.document.image;
        let x = x.clamp(0, image.width() as i32 - 1) as u32;
        let y = y.clamp(0, image.height() as i32 - 1) as u32;
        let [r, g, b, a] = image.get_pixel(x, y).0;
        Rgba8 { r, g, b, a }
    }

    /// Ends picking a color: `None` cancels.
    fn end_color_pick(&mut self, pick: ColorPick, color: Option<Rgba8>, window: &mut Window, cx: &mut Context<Self>) {
        self.color_pick = None;
        match (pick, color) {
            (ColorPick::Finish, Some(c)) => self.finish(RegionResult::Color(c), cx),
            (ColorPick::Finish, None) => self.cancel(cx),
            (ColorPick::Popup(which), Some(c)) => {
                sharex_ui::color_picker::add_recent_color(c, cx);
                let changes = toolbar::apply_color(self, which, c, None);
                self.apply(changes, window, cx);
            }
            (ColorPick::Popup(_), None) => {}
        }
        cx.notify();
    }

    /// The pointer label: `X: 10 Y: 20`, or the color under the pointer while picking a color.
    fn pointer_info_text(&self, (x, y): (i32, i32)) -> String {
        let (sx, sy) = (x + self.origin.0, y + self.origin.1);
        if self.color_pick.is_some() {
            let c = self.pixel_color((x, y));
            format!("RGB: {}, {}, {}\nHex: {:02X}{:02X}{:02X}\nX: {sx} Y: {sy}", c.r, c.g, c.b, c.r, c.g, c.b)
        } else {
            format!("X: {sx} Y: {sy}")
        }
    }

    // ----- input -----

    fn on_mouse_down(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        if self.popup.take().is_some() {
            cx.notify();
        }
        let Some(fp) = self.to_image(window, e.position) else { return };
        let p = self.pixel(fp);

        if let Some(pick) = self.color_pick {
            match e.button {
                MouseButton::Left => {
                    let color = self.pixel_color(p);
                    self.end_color_pick(pick, Some(color), window, cx);
                }
                _ => self.end_color_pick(pick, None, window, cx),
            }
            return;
        }

        if !self.region_tool {
            match e.button {
                MouseButton::Left => {
                    let ip = sharex_annotate::Point::new(fp.0, fp.1);
                    if self.editor.press(ip, modifiers(&e.modifiers)) == PressResult::None {
                        self.apply(Changes::SELECTION, window, cx);
                    }
                    self.invalidate_layers();
                    cx.notify();
                }
                MouseButton::Right => {
                    // Right click cancels drawing, removes the shape under the pointer, or cancels the capture
                    // (`RemoveShapeCancelCapture`).
                    if self.editor.is_interacting() {
                        let c = self.editor.cancel_interaction();
                        self.apply(c, window, cx);
                    } else if let Some(id) = self.editor.hit_test(sharex_annotate::Point::new(fp.0, fp.1), None) {
                        self.editor.select(Some(id));
                        let c = self.editor.delete_selected();
                        self.apply(c, window, cx);
                    } else {
                        self.cancel(cx);
                    }
                }
                _ => {}
            }
            return;
        }

        match e.button {
            MouseButton::Left => {
                if e.click_count >= 2 {
                    if let Some(s) = self.selection {
                        if s.contains(p.0, p.1) {
                            self.complete(s, cx);
                            return;
                        }
                    }
                }
                self.interaction = match self.selection {
                    Some(s) if s.contains(p.0, p.1) => Interaction::Moving { last: p },
                    _ => Interaction::PendingHover { press: p },
                };
                cx.notify();
            }
            MouseButton::Right => {
                if matches!(self.interaction, Interaction::Creating { .. } | Interaction::PendingHover { .. }) {
                    self.interaction = Interaction::None;
                    self.selection = None;
                } else if self.selection.is_some() {
                    self.selection = None;
                } else {
                    self.cancel(cx);
                }
                cx.notify();
            }
            MouseButton::Middle => {
                // `SwapToolType`.
                self.region_tool = false;
                cx.notify();
            }
            _ => {}
        }
    }

    fn on_mouse_move(&mut self, e: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(fp) = self.to_image(window, e.position) else { return };
        self.cursor = Some(fp);
        let p = self.pixel(fp);

        if !self.region_tool {
            if e.pressed_button == Some(MouseButton::Left) {
                let changes = self.editor.drag(sharex_annotate::Point::new(fp.0, fp.1), modifiers(&e.modifiers));
                self.apply(changes, window, cx);
            }
            cx.notify();
            return;
        }

        match self.interaction {
            Interaction::PendingHover { press } if e.pressed_button == Some(MouseButton::Left) => {
                if (p.0 - press.0).abs() >= 1 || (p.1 - press.1).abs() >= 1 {
                    self.interaction = Interaction::Creating { press };
                    self.selection = Some(Self::constrain(press, p, e.modifiers.shift, self.image_size()));
                    self.hover = None;
                }
            }
            Interaction::Creating { press } => {
                self.selection = Some(Self::constrain(press, p, e.modifiers.shift, self.image_size()));
            }
            Interaction::Moving { last } => {
                if let Some(s) = self.selection {
                    let (w, h) = self.image_size();
                    let nx = (s.x + p.0 - last.0).clamp(0, w - s.width as i32);
                    let ny = (s.y + p.1 - last.1).clamp(0, h - s.height as i32);
                    self.selection = Some(PixelRect { x: nx, y: ny, ..s });
                }
                self.interaction = Interaction::Moving { last: p };
            }
            _ => self.update_hover(p),
        }
        cx.notify();
    }

    /// `CreateSelectionRectangle` with Shift: a square that stays on the screen.
    fn constrain(first: (i32, i32), second: (i32, i32), square: bool, (w, h): (i32, i32)) -> PixelRect {
        if !square {
            return Self::pixel_rect(first, second);
        }
        let dx = second.0 - first.0;
        let dy = second.1 - first.1;
        let mut side = dx.abs().max(dy.abs());
        let available_w = if dx < 0 { first.0 } else { w - 1 - first.0 };
        let available_h = if dy < 0 { first.1 } else { h - 1 - first.1 };
        side = side.min(available_w.min(available_h)).max(0);
        let second = (first.0 + if dx < 0 { -side } else { side }, first.1 + if dy < 0 { -side } else { side });
        Self::pixel_rect(first, second)
    }

    fn on_mouse_up(&mut self, e: &MouseUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        if e.button != MouseButton::Left {
            return;
        }
        if !self.region_tool {
            if let Some(fp) = self.to_image(window, e.position) {
                let changes = self.editor.release(sharex_annotate::Point::new(fp.0, fp.1), modifiers(&e.modifiers));
                self.apply(changes | Changes::SELECTION, window, cx);
            }
            return;
        }
        let interaction = std::mem::replace(&mut self.interaction, Interaction::None);
        match interaction {
            Interaction::PendingHover { .. } => {
                self.selection = self.hover;
            }
            Interaction::Creating { .. } => {
                if let Some(s) = self.selection {
                    if (s.width as i32) < MINIMUM_SIZE || (s.height as i32) < MINIMUM_SIZE {
                        self.selection = None;
                    }
                }
            }
            _ => {}
        }
        if let (Some(s), true) = (self.selection, self.options.quick_capture) {
            if !matches!(interaction, Interaction::Moving { .. }) {
                self.complete(s, cx);
                return;
            }
        }
        cx.notify();
    }

    fn on_scroll(&mut self, e: &ScrollEvent, _window: &mut Window, cx: &mut Context<Self>) {
        // The wheel resizes the magnifier (`MagnifierScrollAction.Resize`); with Ctrl it changes the pixel count.
        let dy = match e.delta {
            ScrollDelta::Pixels(p) => f32::from(p.y),
            ScrollDelta::Lines(l) => l.y,
        };
        if dy == 0.0 {
            return;
        }
        let up = dy > 0.0;
        if e.modifiers.control {
            let count = self.options.magnifier_pixel_count as i32 + if up { 2 } else { -2 };
            self.options.magnifier_pixel_count = count.clamp(3, 35) as u32;
        } else {
            let size = self.options.magnifier_size as i32 + if up { 15 } else { -15 };
            self.options.magnifier_size = size.clamp(50, 500) as u32;
        }
        cx.notify();
    }

    fn on_key_down(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &e.keystroke;
        if let Some(pick) = self.color_pick {
            if k.key == "escape" {
                self.end_color_pick(pick, None, window, cx);
            } else if k.key == "enter" {
                if let Some(c) = self.cursor {
                    let color = self.pixel_color(self.pixel(c));
                    self.end_color_pick(pick, Some(color), window, cx);
                }
            }
            return;
        }
        if toolbar::is_typing_color(self, window, cx) && k.key != "escape" {
            return;
        }
        let ctrl = k.modifiers.control || k.modifiers.platform;
        match (ctrl, k.key.as_str()) {
            (false, "escape") => {
                if self.popup.take().is_some() {
                    cx.notify();
                } else if !self.region_tool && self.editor.is_interacting() {
                    let c = self.editor.cancel_interaction();
                    self.apply(c, window, cx);
                } else {
                    self.cancel(cx);
                }
            }
            (false, "enter") => {
                if let Some(s) = self.selection {
                    self.complete(s, cx);
                } else if let Some(i) = self.cursor_monitor() {
                    let r = self.monitor_rect(i);
                    self.complete(r, cx);
                }
            }
            (true, "z") => {
                let c = self.editor.undo();
                self.apply(c, window, cx);
            }
            (true, "y") => {
                let c = self.editor.redo();
                self.apply(c, window, cx);
            }
            (false, "delete") => {
                let c = self.editor.delete_selected();
                self.apply(c, window, cx);
            }
            _ => {
                self.try_toolbar_hotkey(k, window, cx);
            }
        }
    }

    fn cursor_monitor(&self) -> Option<usize> {
        let (x, y) = self.cursor?;
        let desktop = (x as i32 + self.origin.0, y as i32 + self.origin.1);
        self.monitors.iter().position(|m| m.bounds.contains(desktop.0, desktop.1))
    }

    // ----- rendering -----

    fn ensure_layer(&mut self, window: &Window) {
        let id = window.window_handle().window_id();
        let Some(slot) = self.slots.get(&id) else { return };
        if !slot.layer_dirty && slot.layer.is_some() {
            return;
        }
        let monitor = self.monitor_rect(slot.monitor);
        let mut stale = Vec::new();
        let mut new_layer = None;
        if !self.editor.document.annotations.is_empty() {
            let editor = &self.editor;
            // Only the area the annotations cover on this monitor.
            let bounds = editor
                .document
                .annotations
                .iter()
                .map(|a| {
                    let b = editor.bounds_of(a);
                    let pad = a.stroke_width * 3.0 + a.shadow.map_or(0.0, |s| s.blur_radius * 3.0 + s.offset_x.abs().max(s.offset_y.abs())) + 4.0;
                    let r = b.inflate(pad, pad);
                    if a.rotation != 0.0 {
                        let d = (r.width().powi(2) + r.height().powi(2)).sqrt() / 2.0;
                        let c = r.center();
                        Rect::new(c.x - d, c.y - d, c.x + d, c.y + d)
                    } else {
                        r
                    }
                })
                .reduce(|a, b| a.union(&b));
            let monitor_rect = Rect::from_xywh(monitor.x as f32, monitor.y as f32, monitor.width as f32, monitor.height as f32);
            if let Some(area) = bounds.and_then(|b| b.intersect(&monitor_rect)) {
                let r = area.round_out();
                if let Some(mut pixmap) = tiny_skia::Pixmap::new(r.width.max(1), r.height.max(1)) {
                    let view = View::new(1.0, r.x as f32, r.y as f32);
                    self.renderer.draw(&mut pixmap, &editor.document, &editor.document.annotations, view, &|a| editor.step_radius(a));
                    let s = window.scale_factor();
                    new_layer = Some(Layer {
                        image: surface::pixmap_image(&pixmap),
                        bounds: Bounds::new(
                            point(px((r.x - monitor.x) as f32 / s), px((r.y - monitor.y) as f32 / s)),
                            size(px(r.width as f32 / s), px(r.height as f32 / s)),
                        ),
                    });
                }
            }
        }
        let slot = self.slots.get_mut(&id).unwrap();
        if let Some(old) = slot.layer.take() {
            stale.push(old.image);
        }
        slot.layer = new_layer;
        slot.layer_dirty = false;
        slot.stale.extend(stale);
    }

    fn frame(&mut self, window: &mut Window, palette: &sharex_theme::Palette) -> Option<Frame> {
        self.ensure_layer(window);
        let id = window.window_handle().window_id();
        let slot = self.slots.get_mut(&id)?;
        let stale: Vec<_> = slot.stale.drain(..).collect();
        surface::drop_images(window, stale);
        let slot = self.slots.get(&id)?;
        let monitor = self.monitor_rect(slot.monitor);
        let s = window.scale_factor();
        let to_window = |x: i32, y: i32| point(px((x - monitor.x) as f32 / s), px((y - monitor.y) as f32 / s));

        let tiles = self
            .tiles
            .iter()
            .filter_map(|t| {
                let tr = PixelRect { x: t.x as i32, y: t.y as i32, width: t.width, height: t.height };
                tr.intersect(&monitor)?;
                Some((Bounds::new(to_window(tr.x, tr.y), size(px(tr.width as f32 / s), px(tr.height as f32 / s))), t.image.clone()))
            })
            .collect();

        let to_bounds = |r: PixelRect| Bounds::new(to_window(r.x, r.y), size(px(r.width as f32 / s), px(r.height as f32 / s)));

        Some(Frame {
            tiles,
            layer: slot.layer.clone(),
            monitor_size: size(px(monitor.width as f32 / s), px(monitor.height as f32 / s)),
            active: self.active_rect().map(to_bounds),
            selection: self.selection.map(to_bounds),
            dim_alpha: ((self.options.background_dim_strength as f32 / 100.0) * 255.0).round() as u8,
            accent: palette.accent_start,
            show_center_crosshair: self.options.show_center_crosshair && self.selection.is_some(),
            handles: self.editor.handles().into_iter().map(|(_, p)| to_window(p.x.round() as i32, p.y.round() as i32)).collect(),
            scale: s,
            region_tool: self.region_tool,
        })
    }
}

fn modifiers(m: &gpui::Modifiers) -> Modifiers {
    Modifiers { shift: m.shift, control: m.control || m.platform, alt: m.alt }
}

/// What a window paints, captured so painting does not borrow the state.
struct Frame {
    tiles: Vec<(Bounds<Pixels>, Arc<RenderImage>)>,
    layer: Option<Layer>,
    monitor_size: gpui::Size<Pixels>,
    active: Option<Bounds<Pixels>>,
    selection: Option<Bounds<Pixels>>,
    dim_alpha: u8,
    accent: Rgba8,
    show_center_crosshair: bool,
    handles: Vec<Point<Pixels>>,
    scale: f32,
    region_tool: bool,
}

impl Frame {
    fn paint(&self, hitbox: &Hitbox, window: &mut Window) {
        let full = Bounds::new(point(px(0.0), px(0.0)), self.monitor_size);
        for (b, image) in &self.tiles {
            let _ = window.paint_image(*b, *b, Corners::default(), image.clone(), 0, false);
        }
        if let Some(layer) = &self.layer {
            let _ = window.paint_image(layer.bounds, layer.bounds, Corners::default(), layer.image.clone(), 0, false);
        }

        // Dim everything outside the active rectangle.
        let dim = hsla(Rgba8::BLACK.with_alpha(self.dim_alpha));
        if self.dim_alpha > 0 {
            match self.active.map(|a| a.intersect(&full)) {
                Some(a) if a.size.width > px(0.0) && a.size.height > px(0.0) => {
                    let (l, t, r, b) = (a.origin.x, a.origin.y, a.origin.x + a.size.width, a.origin.y + a.size.height);
                    let (fw, fh) = (full.size.width, full.size.height);
                    window.paint_quad(fill(Bounds::new(point(px(0.0), px(0.0)), size(fw, t)), dim));
                    window.paint_quad(fill(Bounds::new(point(px(0.0), t), size(l, b - t)), dim));
                    window.paint_quad(fill(Bounds::new(point(r, t), size(fw - r, b - t)), dim));
                    window.paint_quad(fill(Bounds::new(point(px(0.0), b), size(fw, fh - b)), dim));
                }
                _ => window.paint_quad(fill(full, dim)),
            }
        }

        if let Some(a) = self.active {
            self.paint_ant_rect(a, window);
            if self.show_center_crosshair {
                if let Some(sel) = self.selection {
                    self.paint_center_crosshair(sel, window);
                }
            }
        }

        // Selection handles of annotations.
        for c in &self.handles {
            let hs = 15.0;
            let b = Bounds::new(point(c.x - px(hs / 2.0), c.y - px(hs / 2.0)), size(px(hs), px(hs)));
            let radius = Corners::all(px(hs / 2.0));
            window.paint_drop_shadows(b, radius, &[BoxShadow { color: hsla(Rgba8::argb(0x64000000)), offset: point(px(0.0), px(0.0)), blur_radius: px(8.0), spread_radius: px(0.0), inset: false }]);
            window.paint_quad(gpui::quad(b, radius, hsla(Rgba8::WHITE), Edges::default(), gpui::transparent_black(), gpui::BorderStyle::Solid));
        }

        window.set_cursor_style(if self.region_tool { CursorStyle::Crosshair } else { CursorStyle::Crosshair }, hitbox);
    }

    /// `DrawAntRectangle`: a 1px accent outline on pixel centers with 5/5 dashes of the halo color over it.
    fn paint_ant_rect(&self, a: Bounds<Pixels>, window: &mut Window) {
        let one = px(1.0 / self.scale);
        let accent = hsla(self.accent);
        let halo = hsla(halo_color(self.accent).with_alpha(230));
        let (l, t) = (a.origin.x, a.origin.y);
        let (r, b) = (a.origin.x + a.size.width - one, a.origin.y + a.size.height - one);
        let w = a.size.width;
        let h = a.size.height;
        // Accent outline.
        window.paint_quad(fill(Bounds::new(point(l, t), size(w, one)), accent));
        window.paint_quad(fill(Bounds::new(point(l, b), size(w, one)), accent));
        window.paint_quad(fill(Bounds::new(point(l, t), size(one, h)), accent));
        window.paint_quad(fill(Bounds::new(point(r, t), size(one, h)), accent));
        // Dashes, each line starting its own pattern at its start point.
        let dash: f32 = 5.0;
        let mut paint_dashes = |horizontal: bool, start: Point<Pixels>, length: f32| {
            let mut d = 0.0;
            while d < length {
                let len = dash.min(length - d);
                let b = if horizontal {
                    Bounds::new(point(start.x + px(d / self.scale), start.y), size(px(len / self.scale), one))
                } else {
                    Bounds::new(point(start.x, start.y + px(d / self.scale)), size(one, px(len / self.scale)))
                };
                window.paint_quad(fill(b, halo));
                d += dash * 2.0;
            }
        };
        let wd = f32::from(w) * self.scale - 1.0;
        let hd = f32::from(h) * self.scale - 1.0;
        paint_dashes(true, point(l, t), wd + 1.0);
        paint_dashes(false, point(l, t), hd + 1.0);
        paint_dashes(false, point(r, t), hd + 1.0);
        paint_dashes(true, point(l, b), wd + 1.0);
    }

    /// `DrawCenterCrosshair`: a 21px cross in the halo color, then one in the accent offset by one pixel.
    fn paint_center_crosshair(&self, sel: Bounds<Pixels>, window: &mut Window) {
        let s = self.scale;
        let cx = ((f32::from(sel.origin.x) + f32::from(sel.size.width) / 2.0) * s).floor();
        let cy = ((f32::from(sel.origin.y) + f32::from(sel.size.height) / 2.0) * s).floor();
        let mut cross = |x: f32, y: f32, c: Rgba8| {
            window.paint_quad(fill(Bounds::new(point(px((x - 10.0) / s), px(y / s)), size(px(21.0 / s), px(1.0 / s))), hsla(c)));
            window.paint_quad(fill(Bounds::new(point(px(x / s), px((y - 10.0) / s)), size(px(1.0 / s), px(21.0 / s))), hsla(c)));
        };
        cross(cx - 1.0, cy - 1.0, halo_color(self.accent));
        cross(cx, cy, self.accent);
    }
}

/// `AccentPalette.GetHaloColor`: black for light accents, white for dark ones.
fn halo_color(accent: Rgba8) -> Rgba8 {
    if accent.luminance() > 0.5 { Rgba8::BLACK } else { Rgba8::WHITE }
}

impl ToolbarHost for RegionCapture {
    fn editor(&self) -> &Editor {
        &self.editor
    }

    fn editor_mut(&mut self) -> &mut Editor {
        &mut self.editor
    }

    fn apply(&mut self, changes: Changes, _window: &mut Window, cx: &mut Context<Self>) {
        if changes.any() {
            self.invalidate_layers();
            self.notify_all(cx);
        }
    }

    fn popup(&self) -> Option<Popup> {
        self.popup
    }

    fn set_popup(&mut self, popup: Option<Popup>, cx: &mut Context<Self>) {
        self.popup = popup;
        cx.notify();
    }

    fn color_picker(&self) -> Option<&toolbar::OpenColorPicker> {
        self.color_picker.as_ref()
    }

    fn color_picker_mut(&mut self) -> &mut Option<toolbar::OpenColorPicker> {
        &mut self.color_picker
    }

    /// Picks from the frozen screenshot this capture already shows.
    fn pick_screen_color(&mut self, which: Popup, _window: &mut Window, cx: &mut Context<Self>) {
        self.color_pick = Some(ColorPick::Popup(which));
        cx.notify();
    }

    fn toolbar_layout(&self) -> &ToolbarLayout {
        &self.toolbar_layout
    }

    fn is_tool_active(&self, tool: EditorTool) -> bool {
        !self.region_tool && self.editor.tool == tool
    }

    fn is_item_active(&self, kind: ItemKind) -> bool {
        match kind {
            ItemKind::Host(id) => self.region_tool && id == RECTANGLE_REGION_ITEM_ID,
            ItemKind::Builtin(ToolbarItem::Tool(t)) => self.is_tool_active(t),
            ItemKind::Builtin(_) => false,
        }
    }

    fn activate_host_item(&mut self, _id: &'static str, _window: &mut Window, cx: &mut Context<Self>) {
        self.region_tool = true;
        self.popup = None;
        cx.notify();
    }

    fn activate_tool(&mut self, tool: EditorTool, window: &mut Window, cx: &mut Context<Self>) {
        self.region_tool = false;
        self.interaction = Interaction::None;
        self.hover = None;
        let changes = self.editor.set_tool(tool);
        self.popup = None;
        self.apply(changes | Changes::SELECTION, window, cx);
    }
}

impl Render for RegionCapture {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::get(cx).clone();
        let p = theme.palette.clone();
        toolbar::sync_color_picker(self, cx);
        let Some(frame) = self.frame(window, &p) else { return div().into_any_element() };
        let monitor_index = self.slot(window).map(|s| s.monitor).unwrap_or(0);
        let entity: Entity<Self> = cx.entity();

        let paint_entity = entity.clone();
        let surface = canvas(
            move |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |_, hitbox, window, cx| {
                frame.paint(&hitbox, window);
                let _ = cx;
                let v = paint_entity.clone();
                let hb = hitbox.clone();
                window.on_mouse_event(move |e: &MouseDownEvent, phase, window, cx| {
                    if phase == DispatchPhase::Bubble && hb.is_hovered(window) {
                        v.update(cx, |this, cx| this.on_mouse_down(e, window, cx));
                    }
                });
                let v = paint_entity.clone();
                window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
                    if phase == DispatchPhase::Bubble {
                        v.update(cx, |this, cx| this.on_mouse_move(e, window, cx));
                    }
                });
                let v = paint_entity.clone();
                window.on_mouse_event(move |e: &MouseUpEvent, phase, window, cx| {
                    if phase == DispatchPhase::Bubble {
                        v.update(cx, |this, cx| this.on_mouse_up(e, window, cx));
                    }
                });
                let v = paint_entity.clone();
                window.on_mouse_event(move |e: &ScrollEvent, phase, window, cx| {
                    if phase == DispatchPhase::Bubble {
                        v.update(cx, |this, cx| this.on_scroll(e, window, cx));
                    }
                });
            },
        )
        .absolute()
        .inset_0();

        // HUD: magnifier with the pointer position below it, near the pointer; the selection size label below
        // (or above) the selection.
        let s = window.scale_factor();
        let monitor_size = window.viewport_size();
        let mut hud = div().absolute().inset_0();
        if let (Some(c), true) = (frame_cursor(self, window), self.options.show_magnifier || self.options.show_info) {
            let magnifier = self.magnifier_view(window, &p);
            let (mw, mh) = magnifier.1;
            // `PositionPanelNearPointer` with offset 18, flipped when it would leave the monitor.
            let offset = 18.0;
            let (mut x, mut y) = (f32::from(c.x) + offset, f32::from(c.y) + offset);
            if x + mw > f32::from(monitor_size.width) {
                x = f32::from(c.x) - mw - offset;
            }
            if y + mh > f32::from(monitor_size.height) {
                y = f32::from(c.y) - mh - offset;
            }
            let x = (x.clamp(0.0, (f32::from(monitor_size.width) - mw).max(0.0)) * s).round() / s;
            let y = (y.clamp(0.0, (f32::from(monitor_size.height) - mh).max(0.0)) * s).round() / s;
            hud = hud.child(div().absolute().left(px(x)).top(px(y)).child(magnifier.0));
        }
        if let Some((text, below, above)) = self.selection_label(window) {
            let w_est = 7.0 * text.len() as f32 + 16.0;
            let h = 26.0;
            let mut y = f32::from(below.y) + 8.0;
            if y + h > f32::from(monitor_size.height) {
                y = f32::from(above.y) - h;
            }
            let x = f32::from(below.x).clamp(0.0, (f32::from(monitor_size.width) - w_est).max(0.0));
            let y = y.clamp(0.0, (f32::from(monitor_size.height) - h).max(0.0));
            hud = hud.child(div().absolute().left(px(x)).top(px(y)).child(info_panel(text, &p)));
        }

        let show_toolbar = monitor_index == self.toolbar_monitor && self.color_pick.is_none();
        let toolbar = show_toolbar.then(|| {
            let leading = self.toolbar_leading(&p, cx);
            let main = toolbar::main_toolbar(self, Some(leading), false, window, cx);
            let options = if self.region_tool { None } else { toolbar::options_toolbar(self, cx) };
            div()
                .absolute()
                .top_0()
                .left_0()
                .right(px(-1.0))
                .flex()
                .flex_col()
                .items_center()
                .child(main)
                .children(options)
        });

        div()
            .id("region-capture")
            .key_context("RegionCapture")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key_down))
            .size_full()
            .relative()
            .overflow_hidden()
            .font_family(theme.font_family)
            .line_height(gpui::relative(theme.line_height))
            .text_size(px(13.0))
            .text_color(hsla(p.text))
            .bg(gpui::black())
            .child(surface)
            .child(hud)
            .children(toolbar)
            .into_any_element()
    }
}

fn frame_cursor(this: &RegionCapture, window: &Window) -> Option<Point<Pixels>> {
    let slot = this.slot(window)?;
    let m = this.monitor_rect(slot.monitor);
    let (x, y) = this.cursor?;
    let (x, y) = (x as i32, y as i32);
    if !m.contains(x, y) {
        return None;
    }
    let s = window.scale_factor();
    Some(point(px((x - m.x) as f32 / s), px((y - m.y) as f32 / s)))
}

/// `Border` of the pointer and selection labels: Background.Main, 1px border, radius 5, padding 7,4, 12px SemiBold.
fn info_panel(text: String, p: &sharex_theme::Palette) -> impl IntoElement {
    div()
        .bg(hsla(p.background_main))
        .border_1()
        .border_color(hsla(p.border))
        .rounded(px(5.0))
        .px(px(7.0))
        .py(px(4.0))
        .text_size(px(12.0))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(hsla(p.text))
        .whitespace_nowrap()
        .child(text)
}

impl RegionCapture {
    fn selection_label(&self, window: &Window) -> Option<(String, Point<Pixels>, Point<Pixels>)> {
        if !self.options.show_info || self.color_pick.is_some() {
            return None;
        }
        let r = self.active_rect()?;
        let slot = self.slot(window)?;
        let m = self.monitor_rect(slot.monitor);
        // The label is on the monitor containing the rectangle's bottom-left corner.
        if !m.contains(r.x, (r.y + r.height as i32 - 1).max(r.y)) {
            return None;
        }
        let s = window.scale_factor();
        let to_window = |x: i32, y: i32| point(px((x - m.x) as f32 / s), px((y - m.y) as f32 / s));
        Some((
            format!("X: {} Y: {} W: {} H: {}", r.x + self.origin.0, r.y + self.origin.1, r.width, r.height),
            to_window(r.x, r.y + r.height as i32),
            to_window(r.x, r.y),
        ))
    }

    /// The magnifier and the pointer position label (`MagnifierPanel`: spacing 10).
    fn magnifier_view(&mut self, window: &Window, p: &sharex_theme::Palette) -> (gpui::AnyElement, (f32, f32)) {
        let s = window.scale_factor();
        let cursor = self.cursor.map(|(x, y)| (x as i32, y as i32));
        let mut col = div().flex().flex_col().items_center().gap(px(10.0));
        let mut w: f32 = 0.0;
        let mut h: f32 = 0.0;
        if self.options.show_magnifier {
            if let Some(c) = cursor {
                if let Some((image, sz)) = self.magnifier.render(&self.editor.document.image, c, &self.options, p.accent_start, s) {
                    w = f32::from(sz.width);
                    h += f32::from(sz.height);
                    col = col.child(
                        canvas(|_, _, _| (), move |bounds, _, window, _| {
                            let _ = window.paint_image(bounds, bounds, Corners::default(), image.clone(), 0, false);
                        })
                        .w(sz.width)
                        .h(sz.height),
                    );
                }
            }
        }
        if self.options.show_info {
            if let Some(c) = cursor {
                let text = self.pointer_info_text(c);
                let lines = text.lines().count().max(1) as f32;
                let longest = text.lines().map(str::len).max().unwrap_or(0) as f32;
                w = w.max(7.0 * longest + 16.0);
                h += 10.0 + 8.0 + 18.0 * lines;
                col = col.child(info_panel(text, p));
            }
        }
        (col.into_any_element(), (w, h))
    }

    /// The drag handle (6 dots wide, `toolbar-drag-handle`, 14px).
    fn toolbar_leading(&mut self, p: &sharex_theme::Palette, _cx: &mut Context<Self>) -> gpui::AnyElement {
        let dots = sharex_ui::vector::vector(
            format!(
                "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 6 14\" width=\"6\" height=\"14\"><path fill=\"{}\" d=\"M0,0h2v2h-2z M4,0h2v2h-2z M0,4h2v2h-2z M4,4h2v2h-2z M0,8h2v2h-2z M4,8h2v2h-2z M0,12h2v2h-2z M4,12h2v2h-2z\"/></svg>",
                sharex_ui::vector::svg_hex(p.text_secondary)
            ),
            6.0,
            14.0,
        );
        div()
            .flex()
            .flex_row()
            .gap(px(4.0))
            .child(div().w(px(14.0)).flex().items_center().justify_center().cursor(CursorStyle::ResizeUpDown).child(dots))
            .into_any_element()
    }
}

/// Starts Region Capture on every monitor. `done` receives the result after the windows close.
pub fn start(screenshot: Screenshot, options: RegionOptions, editor_options: EditorOptions, cx: &mut App, done: impl FnOnce(RegionResult, &mut App) + 'static) -> anyhow::Result<()> {
    start_with(screenshot, options, editor_options, None, cx, done)
}

/// A screen color picker over the frozen screen (`ScreenColorPickerWindow`): the magnifier and the color under the
/// pointer follow the mouse; a left click or Enter picks the color, right click or Escape cancels.
pub fn pick_color(screenshot: Screenshot, cx: &mut App, done: impl FnOnce(Option<Rgba8>, &mut App) + 'static) -> anyhow::Result<()> {
    let options = RegionOptions { detect_windows: false, background_dim_strength: 0, show_info: true, show_magnifier: true, show_center_crosshair: false, ..RegionOptions::default() };
    start_with(screenshot, options, EditorOptions::default(), Some(ColorPick::Finish), cx, move |result, cx| {
        done(if let RegionResult::Color(c) = result { Some(c) } else { None }, cx)
    })
}

fn start_with(
    screenshot: Screenshot,
    options: RegionOptions,
    editor_options: EditorOptions,
    color_pick: Option<ColorPick>,
    cx: &mut App,
    done: impl FnOnce(RegionResult, &mut App) + 'static,
) -> anyhow::Result<()> {
    let Screenshot { image, origin, monitors, windows } = screenshot;
    let tiles = surface::tiles(&image);
    let mut editor = Editor::new(image, editor_options);
    editor.set_text_measure(Box::new(EngineMeasure));
    editor.set_tool(EditorTool::Rectangle);

    let toolbar_layout = region_toolbar_layout(&options.toolbar_items);
    let cursor_monitor = cursor_monitor_index(&monitors).unwrap_or(0);
    let state = cx.new(|cx| RegionCapture {
        origin,
        monitors: monitors.clone(),
        windows,
        editor,
        options,
        renderer: Renderer::new(),
        tiles,
        region_tool: true,
        selection: None,
        hover: None,
        interaction: Interaction::None,
        cursor: None,
        toolbar_monitor: cursor_monitor,
        slots: HashMap::new(),
        focus: cx.focus_handle(),
        popup: None,
        completion: Some(Box::new(done)),
        magnifier: magnifier::Magnifier::default(),
        toolbar_layout,
        color_picker: None,
        color_pick,
    });

    let displays = cx.displays();
    for (index, monitor) in monitors.iter().enumerate() {
        let display = displays.iter().find(|d| {
            let b = d.bounds();
            let (x, y, w, h) = monitor.logical;
            (f32::from(b.origin.x) - x).abs() < 2.0 && (f32::from(b.origin.y) - y).abs() < 2.0 && (f32::from(b.size.width) - w).abs() < 2.0 && (f32::from(b.size.height) - h).abs() < 2.0
        });
        let bounds = display.map(|d| d.bounds()).unwrap_or_else(|| {
            let (x, y, w, h) = monitor.logical;
            Bounds::new(point(px(x), px(y)), size(px(w), px(h)))
        });
        let options = WindowOptions {
            // Windows: fullscreen windows are frameless popups covering the monitor exactly. Other platforms get
            // a borderless window over the display (a macOS fullscreen window would open a new Space).
            window_bounds: Some(if cfg!(target_os = "windows") { WindowBounds::Fullscreen(bounds) } else { WindowBounds::Windowed(bounds) }),
            titlebar: None::<TitlebarOptions>,
            focus: index == cursor_monitor,
            show: true,
            kind: WindowKind::PopUp,
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            display_id: display.map(|d| d.id()),
            app_id: Some("ShareX".into()),
            ..Default::default()
        };
        let state_for_window = state.clone();
        let handle: WindowHandle<RegionCapture> = cx.open_window(options, move |window, cx| {
            if index == cursor_monitor {
                let focus = state_for_window.read(cx).focus.clone();
                window.focus(&focus, cx);
            }
            state_for_window.clone()
        })?;
        let any: AnyWindowHandle = handle.into();
        state.update(cx, |s, _| {
            s.slots.insert(any.window_id(), Slot { monitor: index, handle: any, layer: None, layer_dirty: true, stale: Vec::new() });
        });
    }
    Ok(())
}

/// The monitor under the mouse pointer.
fn cursor_monitor_index(monitors: &[MonitorInfo]) -> Option<usize> {
    let (x, y) = platform_cursor_position()?;
    monitors.iter().position(|m| m.bounds.contains(x, y))
}

#[cfg(target_os = "windows")]
fn platform_cursor_position() -> Option<(i32, i32)> {
    #[repr(C)]
    struct PointL {
        x: i32,
        y: i32,
    }
    unsafe extern "system" {
        fn GetCursorPos(point: *mut PointL) -> i32;
    }
    let mut p = PointL { x: 0, y: 0 };
    (unsafe { GetCursorPos(&mut p) } != 0).then_some((p.x, p.y))
}

#[cfg(not(target_os = "windows"))]
fn platform_cursor_position() -> Option<(i32, i32)> {
    // Without a portable query the toolbar starts on the first monitor; the pointer position is known after the
    // first mouse move.
    None
}
