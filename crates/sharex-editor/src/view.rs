//! `EditorView`: the image canvas with zoom and scrolling, pointer input for the annotation tools, and the
//! built-in toolbars of the Image Editor window.

use crate::surface::{self, ImageTile, Layer};
use crate::toolbar::{self, Popup, ToolbarHost};
use crate::toolbar_items::ToolbarLayout;
use gpui::AppContext as _;
use gpui::component::Sizable as _;
use gpui::{
    canvas, div, fill, point, prelude::FluentBuilder, px, size, App, BorderStyle, Bounds, BoxShadow, Context, Corners,
    CursorStyle, DispatchPhase, Edges, Entity, FocusHandle, Focusable, Hitbox, HitboxBehavior, InteractiveElement,
    IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Point,
    Render, RenderImage, ScrollDelta, ScrollEvent, SharedString, StatefulInteractiveElement, Styled, Window,
};
use sharex_annotate::crop::CropHandle;
use sharex_annotate::{Changes, Editor, EditorOptions, EditorTool, Handle, Modifiers, PressResult, Rgba8, Kind};
use sharex_l10n::{image_editor as s, tr};
use sharex_render::{EngineMeasure, Renderer, View};
use sharex_ui::controls::{v_separator, DropdownButton, IconButton};
use sharex_ui::menu::MenuEntry;
use sharex_ui::{hsla, icon, Theme};
use std::path::PathBuf;
use std::sync::Arc;

/// `EditorView`'s canvas margin.
const CANVAS_MARGIN: f32 = 8.0;
/// Selection handle diameter (`SelectionResizeNode`).
const HANDLE_SIZE: f32 = 15.0;
const ZOOM_LEVELS: [f32; 9] = [0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 2.0, 3.0, 4.0];

/// How the editor is hosted.
#[derive(Clone)]
pub struct EditorConfig {
    pub show_file_menu: bool,
    pub show_bottom_toolbar: bool,
    /// Whether pin, print and upload are available (they need the main application).
    pub has_app_services: bool,
    /// Receives the options when the editor closes, so the host can keep what changed (recent files, background,
    /// tool settings). C# shares the options object with the task settings.
    pub on_options: Option<OptionsCallback>,
}

/// Called once when an editor opened for a task (`ShowTaskButtons`) finishes: the edited image, or `None` when
/// cancelled.
pub type TaskCallback = Box<dyn FnOnce(Option<image::RgbaImage>, &mut App)>;

/// Receives the editor options when the editor closes.
pub type OptionsCallback = std::rc::Rc<dyn Fn(&EditorOptions, &mut App)>;

impl std::fmt::Debug for EditorConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EditorConfig").field("show_file_menu", &self.show_file_menu).field("show_bottom_toolbar", &self.show_bottom_toolbar).field("has_app_services", &self.has_app_services).finish()
    }
}

impl Default for EditorConfig {
    fn default() -> Self {
        Self { show_file_menu: true, show_bottom_toolbar: true, has_app_services: false, on_options: None }
    }
}

pub struct EditorView {
    pub editor: Editor,
    toolbar_layout: ToolbarLayout,
    color_picker: Option<toolbar::OpenColorPicker>,
    font_picker: Option<toolbar::OpenFontPicker>,
    pub config: EditorConfig,
    pub file_path: Option<PathBuf>,
    /// Set when the editor runs as an after capture task.
    pub task: Option<TaskCallback>,
    renderer: Renderer,
    pub(crate) focus: FocusHandle,
    pub(crate) zoom: f32,
    /// Scroll offset into the zoomed content, in logical pixels.
    pub(crate) scroll: Point<f32>,
    tiles: Vec<ImageTile>,
    tiles_key: usize,
    layer: Option<Layer>,
    pub(crate) layer_dirty: bool,
    stale: Vec<Arc<RenderImage>>,
    pub(crate) popup: Option<Popup>,
    pointer_down: bool,
    /// The pointer over the canvas, in image pixels, for the hover outline; `None` once it leaves or while dragging.
    hover_point: Option<sharex_annotate::Point>,
    panning: Option<(Point<Pixels>, Point<f32>)>,
    pub(crate) toolbars_hidden: bool,
    pub(crate) notification: Option<Notification>,
    pub(crate) notification_hovered: bool,
    /// Where the context menu is open, in window coordinates.
    pub(crate) context_menu: Option<Point<Pixels>>,
    pub(crate) modal: Option<Modal>,
    /// Content placement from the last layout, used to map pointer positions.
    pub(crate) placement: Placement,
    /// The canvas size tool, while it is open.
    pub(crate) canvas_resize: Option<crate::canvas_size::CanvasResize>,
    /// Room around the image in window pixels per side, so the canvas size frame can be dragged past it.
    pub(crate) room: (f32, f32),
    /// The Background panel and its frame around the image.
    pub(crate) background: crate::background_panel::BackgroundState,
    /// The frame layout from the last layout, while the Background panel is open.
    bg_layout: Option<sharex_render::background::Layout>,
    /// The edit count when the image was opened or last saved, for the exit confirmation.
    saved_edits: u64,
    /// The window may close without asking again.
    close_confirmed: bool,
    /// The text box over a text annotation being edited.
    text_input: Option<TextInput>,
}

/// A toast above the bottom toolbar (`EditorNotificationHost`).
pub(crate) struct Notification {
    pub(crate) icon: Option<&'static str>,
    pub(crate) text: SharedString,
    pub(crate) version: u64,
}

/// A dialog shown over the editor.
pub(crate) enum Modal {
    /// Where to put an inserted image (`InsertImageDialogView`).
    InsertImage { image: image::RgbaImage, path: Option<String> },
    /// Unsaved changes: save before closing? (`ConfirmationDialogView`)
    ConfirmExit,
    /// File > New (`NewImageDialogView`).
    NewImage(crate::file_menu::NewImage),
    /// The emoji picker, inserting a new emoji or replacing the emoji of `replace` (`EmojiPickerDialogView`).
    Emoji { picker: Entity<crate::emoji_picker::EmojiPicker>, replace: Option<uuid::Uuid>, _subscription: gpui::Subscription },
}

/// Where an inserted image goes (`InsertImagePlacement`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum InsertPlacement {
    Center,
    CanvasExpandDown,
    CanvasExpandRight,
}

struct TextInput {
    id: uuid::Uuid,
    state: Entity<gpui::component::input::TextareaState>,
    /// A new text annotation (`CreateCreationTextEditor`: white border, grows with the text) rather than an edit of an
    /// existing one (`CreateTextEditor`: gray border, wraps at the annotation width).
    creating: bool,
    _subscription: gpui::Subscription,
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Placement {
    pub(crate) host: Bounds<Pixels>,
    pub(crate) origin: Point<Pixels>,
    zoom: f32,
}

impl Placement {
    pub(crate) fn to_image(&self, p: Point<Pixels>) -> sharex_annotate::Point {
        sharex_annotate::Point::new(
            f32::from(p.x - self.origin.x) / self.zoom,
            f32::from(p.y - self.origin.y) / self.zoom,
        )
    }

    pub(crate) fn to_window(&self, p: sharex_annotate::Point) -> Point<Pixels> {
        point(self.origin.x + px(p.x * self.zoom), self.origin.y + px(p.y * self.zoom))
    }
}

fn modifiers(m: &gpui::Modifiers) -> Modifiers {
    Modifiers { shift: m.shift, control: m.control || m.platform, alt: m.alt }
}

impl EditorView {
    pub fn new(image: image::RgbaImage, options: EditorOptions, config: EditorConfig, cx: &mut Context<Self>) -> Self {
        let toolbar_layout = ToolbarLayout::editor(&options.toolbar_items).with_emoji_easter_egg();
        let mut editor = Editor::new(image, options);
        editor.set_text_measure(Box::new(EngineMeasure));
        editor.set_cursor_images(Box::new(crate::cursors::cursor_image));
        Self {
            toolbar_layout,
            editor,
            config,
            file_path: None,
            task: None,
            renderer: Renderer::new(),
            focus: cx.focus_handle(),
            zoom: 1.0,
            scroll: Point::default(),
            tiles: Vec::new(),
            tiles_key: 0,
            layer: None,
            layer_dirty: true,
            stale: Vec::new(),
            popup: None,
            color_picker: None,
            font_picker: None,
            pointer_down: false,
            hover_point: None,
            panning: None,
            toolbars_hidden: false,
            notification: None,
            notification_hovered: false,
            context_menu: None,
            modal: None,
            placement: Placement::default(),
            text_input: None,
            canvas_resize: None,
            room: (0.0, 0.0),
            background: Default::default(),
            bg_layout: None,
            saved_edits: 0,
            close_confirmed: false,
        }
    }

    pub fn title(&self) -> String {
        let (w, h) = (self.editor.document.width(), self.editor.document.height());
        let name = self.file_path.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned());
        match name {
            Some(n) => format!("ShareX - Image Editor - {w}x{h} - {n}"),
            None => format!("ShareX - Image Editor - {w}x{h}"),
        }
    }

    /// The rendered image with annotations.
    pub fn flattened(&mut self) -> image::RgbaImage {
        let editor = &self.editor;
        self.renderer.flatten(&editor.document, &|a| editor.step_radius(a))
    }

    /// The image as copied, saved and handed back: in its background frame while the Background panel is open
    /// (`GetSnapshot`).
    pub fn exported(&mut self) -> image::RgbaImage {
        let flat = self.flattened();
        self.framed(flat)
    }

    fn content_size(&self) -> (f32, f32) {
        // With the Background panel open the content is the whole frame.
        let (w, h) = match &self.bg_layout {
            Some(l) => (l.width as f32, l.height as f32),
            None => (self.editor.document.width() as f32, self.editor.document.height() as f32),
        };
        (w * self.zoom + 2.0 * self.room.0, h * self.zoom + 2.0 * self.room.1)
    }

    fn layout(&mut self, window: &Window) -> Placement {
        let viewport = window.viewport_size();
        // The Background panel takes the left side.
        let left = if self.background.open { crate::background_panel::PANEL_WIDTH } else { 0.0 };
        let host = Bounds::new(
            point(px(CANVAS_MARGIN + left), px(CANVAS_MARGIN)),
            size(viewport.width - px(2.0 * CANVAS_MARGIN + left), viewport.height - px(2.0 * CANVAS_MARGIN)),
        );
        self.bg_layout = self.background_layout();
        let image_origin = self.bg_layout.map_or((0.0, 0.0), |l| (l.image_origin.0 * self.zoom, l.image_origin.1 * self.zoom));
        let (cw, ch) = self.content_size();
        let (hw, hh) = (f32::from(host.size.width), f32::from(host.size.height));
        let scale = window.scale_factor();
        let snap = |v: f32| (v * scale).round() / scale;
        let place = |content: f32, available: f32, scroll: &mut f32| -> f32 {
            if content <= available {
                *scroll = 0.0;
                snap((available - content) / 2.0)
            } else {
                *scroll = scroll.clamp(0.0, content - available);
                snap(-*scroll)
            }
        };
        let x = place(cw, hw, &mut self.scroll.x);
        let y = place(ch, hh, &mut self.scroll.y);
        let placement = Placement { host, origin: point(host.origin.x + px(x + self.room.0 + image_origin.0), host.origin.y + px(y + self.room.1 + image_origin.1)), zoom: self.zoom };
        self.placement = placement;
        placement
    }

    pub(crate) fn set_zoom(&mut self, zoom: f32, anchor: Option<Point<Pixels>>, cx: &mut Context<Self>) {
        let zoom = zoom.clamp(0.05, 32.0);
        if (zoom - self.zoom).abs() < f32::EPSILON {
            return;
        }
        let pl = self.placement;
        let anchor = anchor.unwrap_or_else(|| pl.host.center());
        let image_point = pl.to_image(anchor);
        self.zoom = zoom;
        // Keep the image point under the anchor.
        let ax = f32::from(anchor.x - pl.host.origin.x);
        let ay = f32::from(anchor.y - pl.host.origin.y);
        let io = self.bg_layout.map_or((0.0, 0.0), |l| l.image_origin);
        self.scroll = Point { x: (image_point.x + io.0) * zoom + self.room.0 - ax, y: (image_point.y + io.1) * zoom + self.room.1 - ay };
        self.layer_dirty = true;
        cx.notify();
    }

    pub fn zoom_to_fit(&mut self, window: &Window, cx: &mut Context<Self>) {
        let viewport = window.viewport_size();
        let w = f32::from(viewport.width) - 2.0 * CANVAS_MARGIN;
        let h = f32::from(viewport.height) - 2.0 * CANVAS_MARGIN;
        let (iw, ih) = (self.editor.document.width() as f32, self.editor.document.height() as f32);
        let zoom = (w / iw).min(h / ih).min(1.0);
        self.zoom = zoom;
        self.layer_dirty = true;
        cx.notify();
    }

    fn step_zoom(&mut self, up: bool, anchor: Option<Point<Pixels>>, cx: &mut Context<Self>) {
        let next = if up {
            ZOOM_LEVELS.iter().copied().find(|z| *z > self.zoom + 0.001).unwrap_or(self.zoom * 1.25)
        } else {
            ZOOM_LEVELS.iter().rev().copied().find(|z| *z < self.zoom - 0.001).unwrap_or(self.zoom / 1.25)
        };
        self.set_zoom(next, anchor, cx);
    }

    fn handle_at(&self, p: Point<Pixels>) -> Option<Handle> {
        let pl = self.placement;
        self.editor.handles().into_iter().rev().find_map(|(h, ip)| {
            let wp = pl.to_window(ip);
            let d = ((f32::from(wp.x - p.x)).powi(2) + (f32::from(wp.y - p.y)).powi(2)).sqrt();
            (d <= HANDLE_SIZE / 2.0 + 2.0).then_some(h)
        })
    }

    fn on_mouse_down(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        if self.popup.is_some() {
            self.popup = None;
            cx.notify();
        }
        // The canvas size tool takes the presses; the middle button still pans.
        if self.canvas_resize.is_some() && e.button != MouseButton::Middle {
            self.canvas_size_mouse_down(e, window, cx);
            return;
        }
        match e.button {
            MouseButton::Middle => {
                self.panning = Some((e.position, self.scroll));
            }
            MouseButton::Right => {
                let changes = if self.editor.is_interacting() {
                    self.editor.cancel_interaction()
                } else if self.editor.pending_crop.is_some() {
                    self.editor.pending_crop = None;
                    Changes::CONTENT
                } else if self.editor.options.right_click_deletes_shape {
                    // Shapes of other tools are ignored, like empty space.
                    let p = self.placement.to_image(e.position);
                    match self.editor.hit_test(p, Some(self.editor.tool)) {
                        Some(id) => {
                            self.editor.select(Some(id));
                            self.editor.delete_selected()
                        }
                        None => {
                            self.open_context_menu(e.position, cx);
                            Changes::NONE
                        }
                    }
                } else {
                    // Selects the shape under the pointer, then opens the context menu.
                    let p = self.placement.to_image(e.position);
                    let changes = match self.editor.hit_test(p, None) {
                        Some(id) => self.editor.select(Some(id)),
                        None => Changes::NONE,
                    };
                    self.open_context_menu(e.position, cx);
                    changes
                };
                self.apply(changes, window, cx);
            }
            MouseButton::Left => {
                let p = self.placement.to_image(e.position);
                if self.text_input.is_some() {
                    self.commit_text(window, cx);
                }
                // Double click on a text annotation or speech balloon edits its text; on an emoji it picks another
                // (`TryHandleDoubleClickEdit`).
                if e.click_count == 2 {
                    if let Some(id) = self.editor.hit_test(p, None) {
                        match self.editor.document.find(id).map(|a| &a.kind) {
                            Some(Kind::Text { .. } | Kind::SpeechBalloon { .. }) => {
                                let changes = self.editor.begin_text_edit(id);
                                self.apply(changes, window, cx);
                                return;
                            }
                            Some(Kind::Emoji { .. }) => {
                                self.editor.cancel_interaction();
                                let changes = self.editor.select(Some(id));
                                self.apply(changes, window, cx);
                                self.open_emoji_picker(Some(id), window, cx);
                                return;
                            }
                            Some(Kind::Image { .. }) if self.editor.document.find(id).is_some_and(|a| a.tool != EditorTool::Cursor) => {
                                self.editor.cancel_interaction();
                                let changes = self.editor.select(Some(id));
                                self.apply(changes, window, cx);
                                self.replace_image_from_file(id, window, cx);
                                return;
                            }
                            _ => {}
                        }
                    }
                }
                let p = self.placement.to_image(e.position);
                if self.editor.tool == EditorTool::Crop && e.click_count == 2 {
                    if let Some(r) = self.editor.pending_crop {
                        if r.contains(p) {
                            let changes = self.editor.confirm_crop();
                            self.apply(changes, window, cx);
                            return;
                        }
                    }
                }
                // A handle of the pending crop resizes it.
                if let Some(h) = crop_handle_at(&self.editor.crop_handles(), e.position, self.placement) {
                    self.pointer_down = true;
                    self.editor.press_crop_handle(h, p);
                    self.layer_dirty = true;
                    cx.notify();
                    return;
                }
                let handle = self.handle_at(e.position);
                // Presses outside the image only deselect: the annotation canvas covers the image (`AnnotationCanvas`).
                if handle.is_none() && !self.editor.document.image_rect().contains(p) {
                    let changes = self.editor.select(None);
                    self.apply(changes, window, cx);
                    return;
                }
                self.pointer_down = true;
                if let Some(h) = handle {
                    self.editor.press_handle(h, p);
                } else {
                    let result = self.editor.press(p, modifiers(&e.modifiers));
                    if result == PressResult::None {
                        self.apply(Changes::SELECTION, window, cx);
                    }
                }
                self.layer_dirty = true;
                cx.notify();
            }
            _ => {}
        }
    }

    fn on_mouse_move(&mut self, e: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.panning.is_none() && self.canvas_size_mouse_move(e, cx) {
            return;
        }
        if let Some((start, scroll)) = self.panning {
            self.scroll = Point { x: scroll.x - f32::from(e.position.x - start.x), y: scroll.y - f32::from(e.position.y - start.y) };
            self.layer_dirty = true;
            cx.notify();
            return;
        }
        if self.pointer_down && e.pressed_button == Some(MouseButton::Left) {
            let p = self.placement.to_image(e.position);
            let changes = self.editor.drag(p, modifiers(&e.modifiers));
            self.apply(changes, window, cx);
            return;
        }
        // `UpdateHoverState`: the shape under the pointer gets an outline.
        let hover = self.placement.host.contains(&e.position).then(|| self.placement.to_image(e.position));
        if hover != self.hover_point {
            let before = self.hovered_outline_id();
            let handles = self.editor.crop_handles();
            let crop_before = crop_handle_at(&handles, e.position, self.placement);
            let crop_was = self.hover_point.and_then(|ip| crop_handle_at(&handles, self.placement.to_window(ip), self.placement));
            self.hover_point = hover;
            // The cursor changes over the crop handles.
            if self.hovered_outline_id() != before || crop_before != crop_was {
                cx.notify();
            }
        }
    }

    /// The index of the annotation with the hover outline: the shape of the active tool under the pointer (any shape
    /// with the Select tool); none for Crop, Cut out and Freehand, or while drawing or dragging.
    fn hovered_outline_id(&self) -> Option<usize> {
        let p = self.hover_point?;
        let tool = self.editor.tool;
        if matches!(tool, EditorTool::Crop | EditorTool::CutOut | EditorTool::Freehand) || self.editor.is_interacting() || self.pointer_down || self.canvas_resize.is_some() {
            return None;
        }
        let id = self.editor.hit_test(p, (tool != EditorTool::Select).then_some(tool))?;
        self.editor.document.annotations.iter().position(|a| a.id == id)
    }

    /// The hover outline in window pixels (`UpdateHoverOutline`): along the path of lines, arrows and freehand shapes,
    /// an ellipse for ellipses, round effects and steps without a tail, else the (rotated) bounds, 2px out.
    fn hover_outline(&self) -> Option<HoverOutline> {
        let a = &self.editor.document.annotations[self.hovered_outline_id()?];
        let pl = self.placement;
        let to = |p: sharex_annotate::Point| pl.to_window(p);
        match &a.kind {
            Kind::Line { .. } | Kind::Arrow { .. } => return Some(HoverOutline::Polyline(a.segment_points().into_iter().map(to).collect())),
            Kind::Freehand { points, .. } => return Some(HoverOutline::Polyline(points.iter().copied().map(to).collect())),
            _ => {}
        }
        let b = self.editor.bounds_of(a);
        if b.width() <= 0.0 || b.height() <= 0.0 {
            return None;
        }
        let r = b.inflate(2.0 / pl.zoom, 2.0 / pl.zoom);
        let ellipse = match &a.kind {
            Kind::Ellipse { .. } => true,
            Kind::Magnify { ellipse, .. } | Kind::Spotlight { ellipse, .. } => *ellipse,
            Kind::Step { tail, tail_enabled, .. } => !(*tail_enabled && tail.is_some()),
            _ => false,
        };
        if ellipse {
            return Some(HoverOutline::Ellipse(Bounds::from_corners(to(r.top_left()), to(r.bottom_right()))));
        }
        let c = r.center();
        let (sin, cos) = a.rotation.to_radians().sin_cos();
        let rotate = |p: sharex_annotate::Point| {
            let (dx, dy) = (p.x - c.x, p.y - c.y);
            to(sharex_annotate::Point::new(c.x + dx * cos - dy * sin, c.y + dx * sin + dy * cos))
        };
        let corners = [r.top_left(), sharex_annotate::Point::new(r.right, r.top), r.bottom_right(), sharex_annotate::Point::new(r.left, r.bottom)];
        Some(HoverOutline::Polygon(corners.into_iter().map(rotate).collect()))
    }

    fn on_mouse_up(&mut self, e: &MouseUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        if e.button != MouseButton::Middle && self.canvas_size_mouse_up(cx) {
            return;
        }
        if e.button == MouseButton::Middle {
            self.panning = None;
            return;
        }
        if e.button == MouseButton::Left && self.pointer_down {
            self.pointer_down = false;
            let p = self.placement.to_image(e.position);
            let tool = self.editor.tool;
            let changes = self.editor.release(p, modifiers(&e.modifiers));
            self.apply(changes | Changes::SELECTION, window, cx);
            if changes.image {
                match tool {
                    EditorTool::Crop => self.notify_size(sharex_icons::image_editor::CROP, tr(s::MainViewModel_ImageCropped), cx),
                    EditorTool::CutOut => self.notify_size(sharex_icons::image_editor::CUT_OUT, tr(s::MainViewModel_ImageCutOut), cx),
                    _ => {}
                }
            }
            // A shape drawn, moved or resized past the image edge grows the canvas (`ScheduleAutoExpandCanvas`).
            if changes.content && !changes.image && self.editor.editing_text().is_none() {
                self.auto_expand_selected(window, cx);
            }
        }
    }

    fn on_scroll(&mut self, e: &ScrollEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let (dx, dy) = match e.delta {
            ScrollDelta::Pixels(p) => (f32::from(p.x), f32::from(p.y)),
            ScrollDelta::Lines(l) => (l.x * 48.0, l.y * 48.0),
        };
        if e.modifiers.control || e.modifiers.platform {
            if dy != 0.0 {
                self.step_zoom(dy > 0.0, Some(e.position), cx);
            }
            return;
        }
        let (dx, dy) = if e.modifiers.shift && dx == 0.0 { (dy, 0.0) } else { (dx, dy) };
        self.scroll.x -= dx;
        self.scroll.y -= dy;
        self.layer_dirty = true;
        cx.notify();
    }

    fn on_key_down(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // The canvas size tool: keys typed into its fill color field are not hotkeys; Enter applies, Escape cancels.
        if self.canvas_resize.is_some() {
            if self.canvas_fill_typing(window, cx) && e.keystroke.key != "escape" {
                return;
            }
            match e.keystroke.key.as_str() {
                "enter" => return self.confirm_canvas_size(window, cx),
                "escape" => return self.cancel_canvas_size(window, cx),
                _ => {}
            }
        }
        // Keys typed into the color picker's hex field are not hotkeys; Escape still closes the popup.
        if toolbar::is_typing_color(self, window, cx) && e.keystroke.key != "escape" {
            return;
        }
        // The New image dialog: keys go to its fields; Enter creates the image, Escape closes it.
        if matches!(self.modal, Some(Modal::NewImage(_))) {
            match e.keystroke.key.as_str() {
                "enter" => self.create_new_image(window, cx),
                "escape" => {
                    self.modal = None;
                    cx.notify();
                }
                _ => {}
            }
            return;
        }
        // The emoji picker takes the keys while it is open; Escape closes it.
        if matches!(self.modal, Some(Modal::Emoji { .. })) && e.keystroke.key != "escape" {
            return;
        }
        // Keys typed into a text box are not editor hotkeys; Escape ends the edit.
        if self.text_input.is_some() {
            if e.keystroke.key == "escape" {
                self.commit_text(window, cx);
            }
            return;
        }
        let k = &e.keystroke;
        let ctrl = k.modifiers.control || k.modifiers.platform;
        let shift = k.modifiers.shift;
        let key = k.key.as_str();
        let changes = match (ctrl, shift, key) {
            (true, false, "z") => self.editor.undo(),
            (true, false, "y") | (true, true, "z") => self.editor.redo(),
            (false, false, "delete") => self.editor.delete_selected(),
            (false, true, "delete") => self.editor.clear_annotations(),
            (true, false, "d") => self.editor.duplicate_selected(),
            (false, false, "home") => self.editor.reorder_selected(true, true),
            (false, false, "end") => self.editor.reorder_selected(false, true),
            (false, false, "pageup") => self.editor.reorder_selected(true, false),
            (false, false, "pagedown") => self.editor.reorder_selected(false, false),
            (true, false, "c") => {
                self.copy_to_clipboard(cx);
                Changes::NONE
            }
            (true, true, "c") => {
                self.copy_annotation();
                Changes::NONE
            }
            (true, false, "x") => self.editor.cut_selected(),
            (true, false, "v") => {
                self.paste(window, cx);
                Changes::NONE
            }
            (true, true, "f") => {
                self.flatten_image(window, cx);
                Changes::NONE
            }
            (true, false, "s") => {
                self.save(false, window, cx);
                Changes::NONE
            }
            (true, true, "s") => {
                self.save(true, window, cx);
                Changes::NONE
            }
            (true, false, "n") => {
                self.open_new_image_dialog(window, cx);
                Changes::NONE
            }
            (true, false, "o") => {
                self.open(window, cx);
                Changes::NONE
            }
            (true, false, "h") => {
                self.toolbars_hidden = !self.toolbars_hidden;
                cx.notify();
                Changes::NONE
            }
            (true, false, "0") => {
                self.zoom_to_fit(window, cx);
                Changes::NONE
            }
            (true, false, "+") | (true, false, "=") => {
                self.step_zoom(true, None, cx);
                Changes::NONE
            }
            (true, false, "-") => {
                self.step_zoom(false, None, cx);
                Changes::NONE
            }
            (false, false, "enter") if self.task.is_some() && self.editor.pending_crop.is_none() => {
                self.finish_task(true, window, cx);
                Changes::NONE
            }
            (false, false, "escape") if self.task.is_some() && !self.editor.is_interacting() && self.editor.pending_crop.is_none() && self.editor.selected().is_none() && self.popup.is_none() && self.modal.is_none() && self.context_menu.is_none() => {
                self.finish_task(false, window, cx);
                Changes::NONE
            }
            (false, false, "enter") => {
                let changes = self.editor.confirm_crop();
                if changes.image {
                    self.apply(changes, window, cx);
                    self.notify_size(sharex_icons::image_editor::CROP, tr(s::MainViewModel_ImageCropped), cx);
                }
                changes
            }
            (false, false, "escape") if self.modal.is_some() || self.context_menu.is_some() => {
                self.modal = None;
                self.context_menu = None;
                cx.notify();
                Changes::NONE
            }
            (false, false, "escape") => {
                let (handled, changes) = self.editor.escape();
                if !handled && self.popup.is_none() {
                    self.popup = None;
                    self.request_close(window, cx);
                    return;
                }
                self.popup = None;
                changes
            }
            (false, s, "up" | "down" | "left" | "right") => {
                let step = if s { 10.0 } else { 1.0 };
                let (dx, dy) = match key {
                    "up" => (0.0, -step),
                    "down" => (0.0, step),
                    "left" => (-step, 0.0),
                    _ => (step, 0.0),
                };
                let changes = self.editor.nudge_selected(dx, dy);
                self.apply(changes, window, cx);
                self.auto_expand_selected(window, cx);
                Changes::NONE
            }
            _ => {
                if self.modal.is_none() {
                    self.try_toolbar_hotkey(k, window, cx);
                }
                Changes::NONE
            }
        };
        self.apply(changes, window, cx);
    }

    // ----- commands -----

    pub fn copy_to_clipboard(&mut self, cx: &mut Context<Self>) {
        let image = self.exported();
        match arboard::Clipboard::new().and_then(|mut c| {
            c.set_image(arboard::ImageData { width: image.width() as usize, height: image.height() as usize, bytes: image.into_raw().into() })
        }) {
            Ok(()) => {
                if !self.editor.options.auto_close_editor_on_task {
                    self.notify(Some(sharex_icons::app::CLIPBOARD), tr(s::MainViewModel_ImageCopiedToClipboard), cx);
                }
            }
            Err(e) => log::error!("copy failed: {e}"),
        }
    }

    /// Shows a toast for 2.4 seconds, kept open while hovered (`MainViewModel.ShowNotification`).
    pub(crate) fn notify(&mut self, icon: Option<&'static str>, text: &str, cx: &mut Context<Self>) {
        if !self.editor.options.show_notifications || text.trim().is_empty() {
            return;
        }
        let version = self.notification.as_ref().map_or(0, |n| n.version) + 1;
        self.notification = Some(Notification { icon, text: SharedString::from(text.to_string()), version });
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(2400)).await;
            loop {
                let hovered = this.update(cx, |v, _| v.notification.as_ref().map(|n| (n.version, v.notification_hovered)));
                match hovered {
                    Ok(Some((v, true))) if v == version => cx.background_executor().timer(std::time::Duration::from_millis(50)).await,
                    _ => break,
                }
            }
            let _ = this.update(cx, |v, cx| {
                if v.notification.as_ref().is_some_and(|n| n.version == version) {
                    v.notification = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn notify_size(&mut self, icon: &'static str, headline: &str, cx: &mut Context<Self>) {
        let (w, h) = (self.editor.document.width(), self.editor.document.height());
        let size = tr(s::MainViewModel_SizeFormat).replace("{0}", &w.to_string()).replace("{1}", &h.to_string());
        self.notify(Some(icon), &format!("{headline}\n{size}"), cx);
    }

    pub(crate) fn apply_changes(&mut self, changes: Changes, window: &mut Window, cx: &mut Context<Self>) {
        ToolbarHost::apply(self, changes, window, cx);
    }

    /// Opens the context menu at `position` (`EditorView.OpenContextMenu`).
    fn open_context_menu(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        self.popup = None;
        self.context_menu = Some(position);
        cx.notify();
    }

    pub fn cut_annotation(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let changes = self.editor.cut_selected();
        self.apply(changes, window, cx);
    }

    pub fn copy_annotation(&mut self) {
        self.editor.copy_selected();
    }

    /// Ctrl+V: image files or an image on the system clipboard first, then a copied annotation
    /// (`OnPasteRequested`).
    pub fn paste(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Ok(mut clipboard) = arboard::Clipboard::new() {
            if let Ok(files) = clipboard.get().file_list() {
                for file in files {
                    let ext = file.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
                    if matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "bmp" | "gif" | "webp" | "ico") {
                        if let Ok(image) = sharex_imaging::load_image(&file) {
                            self.insert_external_image(image, Some(file.to_string_lossy().into_owned()), window, cx);
                            return;
                        }
                    }
                }
            }
            if let Ok(data) = clipboard.get_image() {
                if let Some(image) = image::RgbaImage::from_raw(data.width as u32, data.height as u32, data.bytes.into_owned()) {
                    self.insert_external_image(image, None, window, cx);
                    return;
                }
            }
        }
        let changes = self.editor.paste_annotation();
        self.apply(changes, window, cx);
    }

    pub fn flatten_image(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.editor.document.annotations.is_empty() {
            return;
        }
        let flat = self.flattened();
        let changes = self.editor.flatten(flat);
        self.apply(changes, window, cx);
    }

    /// The Image tool: picks an image file and inserts it (`OnImageInsertionRequested`).
    pub fn insert_image_from_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let receiver = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(SharedString::from(tr(s::EditorView_SelectImage).to_string())),
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = receiver.await {
                if let Some(path) = paths.into_iter().next() {
                    match sharex_imaging::load_image(&path) {
                        Ok(image) => {
                            let _ = this.update_in(cx, |v, window, cx| {
                                v.insert_external_image(image, Some(path.to_string_lossy().into_owned()), window, cx)
                            });
                        }
                        Err(e) => log::warn!("cannot open {}: {e:#}", path.display()),
                    }
                }
            }
        })
        .detach();
    }

    /// Picks an image file for the image annotation `id` and puts it in place of its image
    /// (`ShowImagePickerForReplacement`).
    fn replace_image_from_file(&mut self, id: uuid::Uuid, window: &mut Window, cx: &mut Context<Self>) {
        let receiver = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(SharedString::from(tr(s::EditorView_SelectImage).to_string())),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = receiver.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            match sharex_imaging::load_image(&path) {
                Ok(image) => {
                    let _ = this.update_in(cx, |v, window, cx| {
                        let changes = v.editor.replace_annotation_image(id, image, Some(path.to_string_lossy().into_owned()));
                        v.apply(changes, window, cx);
                    });
                }
                Err(e) => log::warn!("cannot open {}: {e:#}", path.display()),
            }
        })
        .detach();
    }

    /// Inserts an image from outside (file, clipboard, drop), asking where to put it when
    /// `ShowInsertImageDialog` is on (`InsertExternalImageAsync`).
    pub fn insert_external_image(&mut self, image: image::RgbaImage, path: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        if self.editor.options.show_insert_image_dialog && self.config.show_file_menu {
            self.modal = Some(Modal::InsertImage { image, path });
            cx.notify();
        } else {
            self.insert_image_with(image, path, InsertPlacement::Center, window, cx);
        }
    }

    pub(crate) fn insert_image_with(&mut self, image: image::RgbaImage, path: Option<String>, placement: InsertPlacement, window: &mut Window, cx: &mut Context<Self>) {
        let (cw, ch) = (self.editor.document.width() as i64, self.editor.document.height() as i64);
        let (w, h) = (image.width() as i64, image.height() as i64);
        let top_left = match placement {
            InsertPlacement::Center => {
                // Centered on the visible part of the canvas.
                let pl = self.placement;
                let host_center = point(pl.host.origin.x + pl.host.size.width / 2.0, pl.host.origin.y + pl.host.size.height / 2.0);
                let c = pl.to_image(host_center);
                let c = sharex_annotate::Point::new(c.x.clamp(0.0, cw as f32), c.y.clamp(0.0, ch as f32));
                sharex_annotate::Point::new(c.x - w as f32 / 2.0, c.y - h as f32 / 2.0)
            }
            InsertPlacement::CanvasExpandDown => {
                let changes = self.editor.resize_canvas(0, 0, (w - cw).max(0), h, Rgba8::TRANSPARENT);
                self.apply(changes, window, cx);
                sharex_annotate::Point::new(0.0, ch as f32)
            }
            InsertPlacement::CanvasExpandRight => {
                let changes = self.editor.resize_canvas(0, 0, w, (h - ch).max(0), Rgba8::TRANSPARENT);
                self.apply(changes, window, cx);
                sharex_annotate::Point::new(cw as f32, 0.0)
            }
        };
        let changes = self.editor.insert_image(image, top_left, EditorTool::Image, path);
        self.apply(changes, window, cx);
        self.notify(Some(sharex_icons::image_editor::IMAGE), tr(s::MainViewModel_ImageInserted), cx);
    }

    /// Opens the emoji picker (`ShowEmojiPickerDialog`): the chosen emoji replaces the emoji of `replace`, or is
    /// inserted. Nothing happens while another dialog is open.
    pub fn open_emoji_picker(&mut self, replace: Option<uuid::Uuid>, window: &mut Window, cx: &mut Context<Self>) {
        use crate::emoji_picker::{EmojiPicker, EmojiPickerEvent};
        if self.modal.is_some() {
            return;
        }
        self.popup = None;
        let picker = cx.new(|cx| EmojiPicker::new(window, cx));
        let subscription = cx.subscribe_in(&picker, window, |this: &mut Self, _, e: &EmojiPickerEvent, window, cx| {
            let Some(Modal::Emoji { replace, .. }) = this.modal.take() else { return };
            if let EmojiPickerEvent::Selected { unicode, name } = e {
                match replace {
                    Some(id) => {
                        let changes = this.editor.replace_emoji(id, unicode, name);
                        this.apply(changes, window, cx);
                    }
                    None => this.insert_emoji(unicode, name, window, cx),
                }
            }
            window.focus(&this.focus, cx);
            cx.notify();
        });
        self.modal = Some(Modal::Emoji { picker, replace, _subscription: subscription });
        cx.notify();
    }

    /// Inserts an emoji at the center of the visible canvas and selects it (`InsertEmojiAnnotation`).
    fn insert_emoji(&mut self, unicode: &str, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let pl = self.placement;
        let center = pl.to_image(point(pl.host.origin.x + pl.host.size.width / 2.0, pl.host.origin.y + pl.host.size.height / 2.0));
        let changes = self.editor.insert_emoji(unicode, name, center);
        self.apply(changes, window, cx);
    }

    /// Files dropped on the editor: the first image is inserted.
    fn on_drop_paths(&mut self, paths: &gpui::ExternalPaths, window: &mut Window, cx: &mut Context<Self>) {
        for path in paths.paths() {
            if let Ok(image) = sharex_imaging::load_image(path) {
                self.insert_external_image(image, Some(path.to_string_lossy().into_owned()), window, cx);
                return;
            }
        }
    }

    pub fn save(&mut self, save_as: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.save_then(save_as, false, window, cx);
    }

    /// Saves, asking where first when there is no file, and closes the editor after a successful save when `close`
    /// is set (the exit confirmation's Yes, `SaveAndCloseAfterConfirmationAsync`).
    pub(crate) fn save_then_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.save_then(false, true, window, cx);
    }

    fn save_then(&mut self, save_as: bool, close: bool, window: &mut Window, cx: &mut Context<Self>) {
        let target = if save_as { None } else { self.file_path.clone() };
        match target {
            Some(path) => {
                if self.write_to(path, cx) && close {
                    self.close_now(window, cx);
                }
            }
            None => {
                let dir = self.file_path.as_ref().and_then(|p| p.parent().map(|d| d.to_path_buf())).unwrap_or_else(|| std::env::temp_dir());
                let name = self.file_path.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "image.png".into());
                let receiver = cx.prompt_for_new_path(&dir, Some(&name));
                cx.spawn_in(window, async move |this, cx| {
                    if let Ok(Ok(Some(path))) = receiver.await {
                        let _ = this.update_in(cx, |v, window, cx| {
                            let saved = v.write_to(path.clone(), cx);
                            v.file_path = Some(path);
                            window.set_window_title(&v.title());
                            cx.notify();
                            if saved && close {
                                v.close_now(window, cx);
                            }
                        });
                    }
                })
                .detach();
            }
        }
    }

    fn write_to(&mut self, path: PathBuf, cx: &mut Context<Self>) -> bool {
        let image = self.exported();
        let result = sharex_imaging::save_image(&image, &path);
        match result {
            Ok(()) => {
                self.saved_edits = self.editor.edit_count();
                if !self.editor.options.auto_close_editor_on_task {
                    let line = tr(s::MainViewModel_FilePathFormat).replace("{0}", &path.display().to_string());
                    self.notify(Some(sharex_icons::app::SAVE), &format!("{}
{line}", tr(s::MainViewModel_ImageSavedToFile)), cx);
                }
                true
            }
            Err(e) => {
                log::error!("save failed: {e:#}");
                false
            }
        }
    }

    /// Whether there are changes since the image was opened or saved (`IsDirty`).
    pub fn is_dirty(&self) -> bool {
        self.editor.edit_count() != self.saved_edits
    }

    /// Closes the editor, asking first about unsaved changes when `ShowExitConfirmation` is on (`RequestClose`).
    pub fn request_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.modal.is_some() {
            return;
        }
        if self.editor.options.show_exit_confirmation && self.is_dirty() {
            self.popup = None;
            self.modal = Some(Modal::ConfirmExit);
            cx.notify();
        } else {
            self.close_now(window, cx);
        }
    }

    /// Whether the window may close now (its close button); otherwise the exit confirmation opens.
    pub fn should_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.close_confirmed || !self.editor.options.show_exit_confirmation || !self.is_dirty() {
            self.hand_back_options(cx);
            return true;
        }
        if self.modal.is_none() {
            self.popup = None;
            self.modal = Some(Modal::ConfirmExit);
            let _ = window;
            cx.notify();
        }
        false
    }

    /// Closes the window without asking; a task editor cancels its task.
    pub(crate) fn close_now(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_confirmed = true;
        self.hand_back_options(cx);
        self.modal = None;
        if self.task.is_some() {
            self.finish_task(false, window, cx);
        } else {
            window.remove_window();
        }
    }

    pub fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let receiver = cx.prompt_for_paths(gpui::PathPromptOptions { files: true, directories: false, multiple: false, prompt: None });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = receiver.await {
                if let Some(path) = paths.into_iter().next() {
                    if let Ok(image) = sharex_imaging::load_image(&path) {
                        let _ = this.update_in(cx, |v, window, cx| {
                            v.load(image, Some(path), window, cx);
                        });
                    }
                }
            }
        })
        .detach();
    }

    pub fn load(&mut self, image: image::RgbaImage, path: Option<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        let options = self.editor.options.clone();
        let tool = self.editor.tool;
        self.editor = Editor::new(image, options);
        self.saved_edits = self.editor.edit_count();
        if let Some(p) = &path {
            self.remember_recent(p);
        }
        self.editor.set_text_measure(Box::new(EngineMeasure));
        self.editor.set_cursor_images(Box::new(crate::cursors::cursor_image));
        self.editor.set_tool(tool);
        self.file_path = path;
        self.zoom = 1.0;
        self.scroll = Point::default();
        self.layer_dirty = true;
        window.set_window_title(&self.title());
        cx.notify();
    }

    // ----- rendering -----

    fn ensure_tiles(&mut self) {
        let key = Arc::as_ptr(&self.editor.document.image) as usize;
        if key != self.tiles_key {
            self.stale.extend(self.tiles.drain(..).map(|t| t.image));
            self.tiles = surface::tiles(&self.editor.document.image);
            self.tiles_key = key;
            self.layer_dirty = true;
        }
    }

    /// Renders the annotations of the visible image area at device resolution.
    fn ensure_layer(&mut self, pl: Placement, window: &Window) {
        if !self.layer_dirty && self.layer.is_some() {
            return;
        }
        self.layer_dirty = false;
        if let Some(old) = self.layer.take() {
            self.stale.push(old.image);
        }
        if self.editor.document.annotations.is_empty() && self.editor.crop_rect().is_none() {
            return;
        }
        let scale = window.scale_factor();
        let (iw, ih) = (self.editor.document.width() as f32, self.editor.document.height() as f32);
        let image_bounds = Bounds::new(pl.origin, size(px(iw * pl.zoom), px(ih * pl.zoom)));
        let visible = image_bounds.intersect(&pl.host);
        if visible.size.width <= px(0.0) || visible.size.height <= px(0.0) {
            return;
        }
        // Device-pixel aligned layer rectangle.
        let dx0 = (f32::from(visible.origin.x) * scale).floor();
        let dy0 = (f32::from(visible.origin.y) * scale).floor();
        let dx1 = (f32::from(visible.origin.x + visible.size.width) * scale).ceil();
        let dy1 = (f32::from(visible.origin.y + visible.size.height) * scale).ceil();
        let (w, h) = ((dx1 - dx0) as u32, (dy1 - dy0) as u32);
        let Some(mut pixmap) = tiny_skia::Pixmap::new(w.max(1), h.max(1)) else { return };

        // Image pixel -> layer device pixel.
        let s = pl.zoom * scale;
        let ox = f32::from(pl.origin.x) * scale - dx0;
        let oy = f32::from(pl.origin.y) * scale - dy0;
        let view = View { transform: tiny_skia::Transform::from_row(s, 0.0, 0.0, s, ox, oy), scale: s };
        let editor = &self.editor;
        // A text annotation being edited is the text box; a speech balloon keeps its body under the box.
        let editing = editor.editing_text();
        let blank_balloon = editing.and_then(|id| editor.document.find(id)).and_then(|a| match &a.kind {
            Kind::SpeechBalloon { .. } => {
                let mut a = a.clone();
                if let Kind::SpeechBalloon { text, .. } = &mut a.kind {
                    text.clear();
                }
                Some(a)
            }
            _ => None,
        });
        let annotations = editor.document.annotations.iter().filter_map(|a| if Some(a.id) == editing { blank_balloon.as_ref() } else { Some(a) });
        self.renderer.draw(&mut pixmap, &editor.document, annotations, view, &|a| editor.step_radius(a));

        self.layer = Some(Layer {
            image: surface::pixmap_image(&pixmap),
            bounds: Bounds::new(point(px(dx0 / scale), px(dy0 / scale)), size(px(w as f32 / scale), px(h as f32 / scale))),
        });
    }

    fn canvas_frame(&self, p: sharex_theme::Palette) -> CanvasFrame {
        let over_crop_handle = self
            .hover_point
            .and_then(|ip| crop_handle_at(&self.editor.crop_handles(), self.placement.to_window(ip), self.placement));
        let cursor = if self.panning.is_some() || (self.editor.is_interacting() && self.editor.drawing_id().is_none()) {
            CursorStyle::ClosedHand
        } else if let Some(c) = self.canvas_size_cursor() {
            c
        } else if let Some(h) = over_crop_handle {
            crop_cursor(h)
        } else if self.editor.tool == EditorTool::Select {
            CursorStyle::Arrow
        } else {
            CursorStyle::Crosshair
        };
        CanvasFrame {
            canvas_resize: self.canvas_size_paint(&p),
            background: self.background.layers.as_ref().map(|l| (l.under.clone(), l.over.clone(), l.layout)),
            palette: p,
            image_size: (self.editor.document.width() as f32, self.editor.document.height() as f32),
            tiles: self.tiles.iter().map(|t| (t.x, t.y, t.width, t.height, t.image.clone())).collect(),
            layer: self.layer.clone(),
            crop: self.editor.crop_rect(),
            crop_handles: self.editor.crop_handles(),
            region: self.editor.region_rect(),
            handles: self.editor.handles().into_iter().map(|(_, p)| p).collect(),
            hover: self.hover_outline(),
            cursor,
            content: self.content_size(),
            scroll: self.scroll,
        }
    }
}

/// What the canvas paints, captured from the view so painting does not borrow it.
struct CanvasFrame {
    palette: sharex_theme::Palette,
    image_size: (f32, f32),
    tiles: Vec<(u32, u32, u32, u32, Arc<RenderImage>)>,
    layer: Option<Layer>,
    crop: Option<sharex_annotate::Rect>,
    crop_handles: Vec<(CropHandle, sharex_annotate::Point)>,
    canvas_resize: Option<crate::canvas_size::CanvasResizePaint>,
    /// The Background panel's frame layers and layout.
    background: Option<(Arc<RenderImage>, Arc<RenderImage>, sharex_render::background::Layout)>,
    region: Option<(EditorTool, sharex_annotate::Rect)>,
    handles: Vec<sharex_annotate::Point>,
    hover: Option<HoverOutline>,
    cursor: CursorStyle,
    content: (f32, f32),
    scroll: Point<f32>,
}


/// The hover outline's shape, in window pixels.
enum HoverOutline {
    Polyline(Vec<Point<Pixels>>),
    Polygon(Vec<Point<Pixels>>),
    Ellipse(Bounds<Pixels>),
}

impl HoverOutline {
    /// A 1px line in 3px black and white dashes (a white line under black 3/3 dashes).
    fn paint(&self, window: &mut Window) {
        let build = |mut pb: gpui::PathBuilder| {
            match self {
                HoverOutline::Polyline(points) => pb.add_polygon(points, false),
                HoverOutline::Polygon(points) => pb.add_polygon(points, true),
                HoverOutline::Ellipse(b) => {
                    let (rx, ry) = (b.size.width / 2.0, b.size.height / 2.0);
                    let cy = b.origin.y + ry;
                    pb.move_to(point(b.origin.x, cy));
                    pb.arc_to(point(rx, ry), px(0.0), false, true, point(b.origin.x + b.size.width, cy));
                    pb.arc_to(point(rx, ry), px(0.0), false, true, point(b.origin.x, cy));
                    pb.close();
                }
            }
            pb.build().ok()
        };
        if let Some(path) = build(gpui::PathBuilder::stroke(px(1.0))) {
            window.paint_path(path, hsla(Rgba8::WHITE));
        }
        if let Some(path) = build(gpui::PathBuilder::stroke(px(1.0)).dash_array(&[px(3.0), px(3.0)])) {
            window.paint_path(path, hsla(Rgba8::BLACK));
        }
    }
}
impl CanvasFrame {
    fn paint(&self, pl: Placement, hitbox: &Hitbox, window: &mut Window) {
        let p = &self.palette;
        let (iw, ih) = self.image_size;
        let image_bounds = Bounds::new(pl.origin, size(px(iw * pl.zoom), px(ih * pl.zoom)));
        let clip = pl.host;

        // The Background panel's frame: under the image, the image clipped to its viewport, and the frame again on top.
        let frame = self.background.as_ref().map(|(under, over, l)| {
            let z = pl.zoom;
            let origin = point(pl.origin.x - px(l.image_origin.0 * z), pl.origin.y - px(l.image_origin.1 * z));
            let bounds = Bounds::new(origin, size(px(l.width as f32 * z), px(l.height as f32 * z)));
            let vp = Bounds::from_corners(
                point(origin.x + px(l.viewport.left * z), origin.y + px(l.viewport.top * z)),
                point(origin.x + px(l.viewport.right * z), origin.y + px(l.viewport.bottom * z)),
            );
            (under.clone(), over.clone(), bounds, vp)
        });
        window.with_content_mask(Some(gpui::ContentMask { bounds: clip }), |window| {
            if let Some((under, _, bounds, _)) = &frame {
                let _ = window.paint_image(*bounds, *bounds, Corners::default(), under.clone(), 0, false);
            }
        });
        let image_clip = frame.as_ref().map_or(clip, |(.., vp)| vp.intersect(&clip));
        window.with_content_mask(Some(gpui::ContentMask { bounds: image_clip }), |window| {
            if frame.is_none() {
            // Checkered background (30px tiles of 15px squares, scaled with the zoom) and its 1px border.
            let visible = image_bounds.intersect(&clip);
            window.paint_quad(fill(image_bounds, hsla(p.checker_base)));
            let cell = 15.0 * pl.zoom;
            if cell >= 1.0 {
                let x0 = ((f32::from(visible.origin.x - image_bounds.origin.x)) / cell).floor() as i32;
                let y0 = ((f32::from(visible.origin.y - image_bounds.origin.y)) / cell).floor() as i32;
                let x1 = ((f32::from(visible.origin.x + visible.size.width - image_bounds.origin.x)) / cell).ceil() as i32;
                let y1 = ((f32::from(visible.origin.y + visible.size.height - image_bounds.origin.y)) / cell).ceil() as i32;
                for y in y0.max(0)..y1 {
                    for x in x0.max(0)..x1 {
                        if (x + y) % 2 == 0 {
                            let b = Bounds::new(
                                point(image_bounds.origin.x + px(x as f32 * cell), image_bounds.origin.y + px(y as f32 * cell)),
                                size(px(cell), px(cell)),
                            )
                            .intersect(&image_bounds);
                            window.paint_quad(fill(b, hsla(p.checker_alt)));
                        }
                    }
                }
            }
            window.paint_quad(gpui::quad(image_bounds, Corners::default(), gpui::transparent_black(), Edges::all(px(1.0)), hsla(p.border), BorderStyle::Solid));
            }

            // The image.
            for (tx, ty, tw, th, image) in &self.tiles {
                let b = Bounds::new(
                    point(pl.origin.x + px(*tx as f32 * pl.zoom), pl.origin.y + px(*ty as f32 * pl.zoom)),
                    size(px(*tw as f32 * pl.zoom), px(*th as f32 * pl.zoom)),
                );
                if b.intersects(&clip) {
                    let _ = window.paint_image(b, b, Corners::default(), image.clone(), 0, false);
                }
            }

            // Annotations.
            if let Some(layer) = &self.layer {
                let _ = window.paint_image(layer.bounds, layer.bounds, Corners::default(), layer.image.clone(), 0, false);
            }
        });
        if let Some((_, over, bounds, _)) = &frame {
            window.with_content_mask(Some(gpui::ContentMask { bounds: clip }), |window| {
                let _ = window.paint_image(*bounds, *bounds, Corners::default(), over.clone(), 0, false);
            });
        }

        self.paint_scroll_bars(pl, window);

        if let Some(r) = self.crop {
            paint_crop(r, &self.crop_handles, (iw, ih), pl, window);
        }

        if let Some(c) = &self.canvas_resize {
            crate::canvas_size::paint(c, (iw, ih), |p| pl.to_window(p), pl.zoom, window);
        }

        // Clone overlay: #280078D7 with a 1px DodgerBlue dashed outline; Cut out overlay: #96000000 with a 1px
        // white dashed outline (`EditorInputController`).
        if let Some((tool, r)) = self.region {
            let (bg, border) = match tool {
                EditorTool::Clone => (Rgba8::argb(0x280078D7), Rgba8::rgb(0x1E90FF)),
                _ => (Rgba8::argb(0x96000000), Rgba8::WHITE),
            };
            let bounds = Bounds::from_corners(pl.to_window(r.top_left()), pl.to_window(r.bottom_right()));
            window.paint_quad(gpui::quad(bounds, Corners::default(), hsla(bg), Edges::all(px(pl.zoom.max(1.0))), hsla(border), BorderStyle::Dashed));
        }

        if let Some(h) = &self.hover {
            h.paint(window);
        }

        // Selection handles: white 15px circles with a soft shadow.
        for ip in &self.handles {
            let c = pl.to_window(*ip);
            let b = Bounds::new(point(c.x - px(HANDLE_SIZE / 2.0), c.y - px(HANDLE_SIZE / 2.0)), size(px(HANDLE_SIZE), px(HANDLE_SIZE)));
            let radius = Corners::all(px(HANDLE_SIZE / 2.0));
            window.paint_drop_shadows(b, radius, &[BoxShadow { color: hsla(Rgba8::argb(0x64000000)), offset: point(px(0.0), px(0.0)), blur_radius: px(8.0), spread_radius: px(0.0), inset: false }]);
            window.paint_quad(gpui::quad(b, radius, hsla(Rgba8::WHITE), Edges::default(), gpui::transparent_black(), BorderStyle::Solid));
        }

        window.set_cursor_style(self.cursor, hitbox);
    }

    /// Fluent's collapsed scroll bars: a 2px `#858585` thumb, 2px from the edge, on a track inset 17px at both ends.
    fn paint_scroll_bars(&self, pl: Placement, window: &mut Window) {
        let thumb = hsla(Rgba8::rgb(0x858585));
        let host = pl.host;
        let (hw, hh) = (f32::from(host.size.width), f32::from(host.size.height));
        let (cw, ch) = self.content;
        const INSET: f32 = 17.0;
        if ch > hh {
            let track = hh - 2.0 * INSET;
            let len = (track * hh / ch).max(16.0);
            let pos = (track - len) * (self.scroll.y / (ch - hh));
            let x = host.origin.x + host.size.width - px(4.0);
            window.paint_quad(fill(Bounds::new(point(x, host.origin.y + px(INSET + pos)), size(px(2.0), px(len))), thumb));
        }
        if cw > hw {
            let track = hw - 2.0 * INSET;
            let len = (track * hw / cw).max(16.0);
            let pos = (track - len) * (self.scroll.x / (cw - hw));
            let y = host.origin.y + host.size.height - px(4.0);
            window.paint_quad(fill(Bounds::new(point(host.origin.x + px(INSET + pos), y), size(px(len), px(2.0))), thumb));
        }
    }
}

impl EditorView {

    fn bottom_toolbar(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let p = Theme::get(cx).palette.clone();
        let zoom_text = format!("{} %", (self.zoom * 100.0).round() as i32);
        let services = self.config.has_app_services;
        let zoom_open = self.popup == Some(Popup::Zoom);
        let mut zoom = div().relative().child(
            DropdownButton::new(
                "zoom",
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .child(div().mr(px(6.0)).child(icon(sharex_icons::app::ZOOM_IN, 20.0, p.text_secondary)))
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .justify_center()
                            .text_size(px(12.0))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(hsla(p.text_secondary))
                            .child(zoom_text),
                    ),
            )
            .stretch()
            .chevron_margin(8.0, 4.0)
            .min_width(80.0)
            .open(zoom_open)
            .tooltip(tr(s::EditorView_ZoomCtrlWheel))
            .on_click(cx.listener(|v, _, _, cx| {
                v.popup = if v.popup == Some(Popup::Zoom) { None } else { Some(Popup::Zoom) };
                cx.notify();
            })),
        );
        if zoom_open {
            // `ZoomPickerDropdown`'s popup: transparent 32px buttons with centered 12px SemiBold text, a separator
            // (margin 4,4) and Zoom to Fit (margin bottom 6), above the button.
            let entity = cx.entity();
            let item = |id: gpui::ElementId, text: String| {
                div()
                    .id(id)
                    .h(px(32.0))
                    .min_w(px(60.0))
                    .px(px(10.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(12.0))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(hsla(p.text_secondary))
                    .child(text)
            };
            let mut list = div().flex().flex_col();
            for (i, z) in ZOOM_LEVELS.iter().copied().enumerate() {
                list = list.child(item(("zoom-level", i).into(), format!("{} %", (z * 100.0) as i32)).on_click(cx.listener(move |v, _, _, cx| {
                    v.popup = None;
                    v.set_zoom(z, None, cx);
                })));
            }
            list = list.child(div().mx(px(4.0)).my(px(4.0)).h(px(1.0)).bg(hsla(p.separator)));
            list = list.child(item("zoom-fit".into(), tr(s::ZoomPickerDropdown_ZoomtoFit).to_string()).mb(px(6.0)).on_click(cx.listener(|v, _, window, cx| {
                v.popup = None;
                v.zoom_to_fit(window, cx);
            })));
            zoom = zoom.child(gpui::deferred(
                div().absolute().bottom(px(44.0)).left_0().right_0().flex().justify_center().child(
                    div()
                        .id("zoom-popup")
                        .occlude()
                        .bg(hsla(p.control_background))
                        .border_1()
                        .border_color(hsla(p.border))
                        .rounded(px(4.0))
                        .p(px(8.0))
                        .shadow(vec![BoxShadow { color: hsla(Rgba8::argb(0x40000000)), offset: point(px(0.0), px(4.0)), blur_radius: px(16.0), spread_radius: px(0.0), inset: false }])
                        .on_mouse_down_out(move |_, _, cx| entity.update(cx, |v, cx| {
                            v.popup = None;
                            cx.notify();
                        }))
                        .child(list),
                ),
            ));
        }

        div()
            .id("bottom-toolbar")
            .occlude()
            .flex()
            .flex_row()
            .gap(px(4.0))
            .p(px(4.0))
            .bg(hsla(p.background_toolbar))
            .border_1()
            .border_color(hsla(p.border))
            .rounded_tl(px(4.0))
            .rounded_tr(px(4.0))
            .child(zoom)
            .child(div().mx(px(4.0)).h(px(38.0)).child(v_separator(&p).h(px(38.0))))
            .children(self.task.is_some().then(|| task_buttons(&p, cx)))
            .child(IconButton::new("copy", sharex_icons::app::CLIPBOARD).tooltip(tr(s::EditorView_CopyimagetoclipboardCtrlC)).on_click(cx.listener(|v, _, _, cx| v.copy_to_clipboard(cx))))
            .child(IconButton::new("save", sharex_icons::app::SAVE).tooltip(tr(s::EditorView_SaveimageCtrlS)).on_click(cx.listener(|v, _, window, cx| v.save(false, window, cx))))
            .child(IconButton::new("save-as", sharex_icons::app::SAVE_AS).tooltip(tr(s::EditorView_SaveimageasEllipsisCtrlShiftS)).on_click(cx.listener(|v, _, window, cx| v.save(true, window, cx))))
            .child(IconButton::new("pin", sharex_icons::app::PIN).disabled(!services).tooltip(tr(s::EditorView_PinimagetoscreenCtrlP)))
            .child(IconButton::new("print", sharex_icons::app::PRINTER).disabled(!services).tooltip(tr(s::EditorView_PrintimageEllipsisCtrlShiftP)))
            .child(IconButton::new("upload", sharex_icons::app::CLOUD_UPLOAD).disabled(!services).tooltip(tr(s::EditorView_UploadimageCtrlU)))
    }
}

impl ToolbarHost for EditorView {
    fn editor(&self) -> &Editor {
        &self.editor
    }

    fn editor_mut(&mut self) -> &mut Editor {
        &mut self.editor
    }

    fn apply(&mut self, changes: Changes, window: &mut Window, cx: &mut Context<Self>) {
        // The image changed from somewhere else (undo, a new image): the canvas size tool closes.
        if changes.image && self.canvas_resize.is_some() {
            self.cancel_canvas_size(window, cx);
        }
        if changes.any() {
            self.layer_dirty = true;
            if changes.image {
                self.renderer.retain(&self.editor.document);
                // The title shows the image size (`BuildWindowTitle` on `PreviewImage` changes).
                window.set_window_title(&self.title());
            }
            cx.notify();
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

    fn font_picker(&self) -> Option<&toolbar::OpenFontPicker> {
        self.font_picker.as_ref()
    }

    fn font_picker_mut(&mut self) -> &mut Option<toolbar::OpenFontPicker> {
        &mut self.font_picker
    }

    fn toolbar_layout(&self) -> &ToolbarLayout {
        &self.toolbar_layout
    }

    /// The Canvas size item opens or applies the canvas size tool (`OnCanvasSizeModeRequested`).
    fn toolbar_action(&mut self, item: crate::tools::ToolbarItem, window: &mut Window, cx: &mut Context<Self>) {
        match item {
            crate::tools::ToolbarItem::CanvasSize => {
                self.popup = None;
                self.toggle_canvas_size(window, cx);
            }
            crate::tools::ToolbarItem::Background => {
                self.popup = None;
                self.toggle_background_panel(cx);
            }
            _ => {}
        }
    }

    fn is_item_active(&self, kind: crate::toolbar_items::ItemKind) -> bool {
        match kind {
            crate::toolbar_items::ItemKind::Builtin(crate::tools::ToolbarItem::CanvasSize) => self.canvas_size_active(),
            crate::toolbar_items::ItemKind::Builtin(crate::tools::ToolbarItem::Background) => self.background.open,
            k => k.tool().is_some_and(|t| self.is_tool_active(t)),
        }
    }

    /// The Image tool inserts an image instead of becoming active (`MainViewModel.SelectTool`).
    fn activate_tool(&mut self, tool: EditorTool, window: &mut Window, cx: &mut Context<Self>) {
        self.popup = None;
        // Choosing a tool closes the canvas size tool (`CancelCanvasResize` on `ActiveTool`).
        self.cancel_canvas_size(window, cx);
        if tool == EditorTool::Image {
            let changes = self.editor.select(None);
            self.apply(changes, window, cx);
            if self.modal.is_none() {
                self.insert_image_from_file(window, cx);
            }
            return;
        }
        // The Emoji tool opens the emoji picker and inserts the chosen emoji.
        if tool == EditorTool::Emoji {
            let changes = self.editor.select(None);
            self.apply(changes, window, cx);
            self.open_emoji_picker(None, window, cx);
            return;
        }
        // Choosing the active crop or cut out tool again keeps the operation in progress.
        if self.editor.tool == tool && matches!(tool, EditorTool::Crop | EditorTool::CutOut) {
            return;
        }
        let changes = self.editor.set_tool(tool) | self.editor.select(None);
        self.apply(changes, window, cx);
    }

    fn file_menu(&self, cx: &mut Context<Self>) -> Vec<MenuEntry> {
        let view = cx.entity();
        let v1 = view.clone();
        let v2 = view.clone();
        let v3 = view.clone();
        let v4 = view.clone();
        let mut entries = vec![
            MenuEntry::item(Some(sharex_icons::app::FILE_ADD), tr(s::AnnotationToolbar_NewEllipsis), Some("Ctrl+N"), move |w, cx| {
                v4.update(cx, |v, cx| v.open_new_image_dialog(w, cx))
            }),
            MenuEntry::item(Some(sharex_icons::app::FOLDER_OPEN), tr(s::AnnotationToolbar_OpenEllipsis), Some("Ctrl+O"), move |w, cx| {
                v1.update(cx, |v, cx| v.open(w, cx))
            }),
        ];
        // Open recent, when there are recent files (`HasRecentImageFiles`).
        let recent: Vec<MenuEntry> = self
            .editor
            .options
            .recent_image_files
            .iter()
            .map(|p| {
                let (view, path) = (view.clone(), PathBuf::from(p));
                MenuEntry::item(None, p.clone(), None, move |w, cx| view.update(cx, |v, cx| v.open_recent(path.clone(), w, cx)))
            })
            .collect();
        if !recent.is_empty() {
            entries.push(MenuEntry::Submenu { icon: Some(sharex_icons::app::HISTORY), label: tr(s::AnnotationToolbar_Openrecent).into(), entries: recent });
        }
        entries.extend([
            MenuEntry::Separator,
            MenuEntry::item(Some(sharex_icons::app::SAVE), tr(s::AnnotationToolbar_Save), Some("Ctrl+S"), move |w, cx| {
                v2.update(cx, |v, cx| v.save(false, w, cx))
            }),
            MenuEntry::item(Some(sharex_icons::app::SAVE_AS), tr(s::AnnotationToolbar_SaveasEllipsis), Some("Ctrl+Shift+S"), move |w, cx| {
                v3.update(cx, |v, cx| v.save(true, w, cx))
            }),
            MenuEntry::Separator,
            MenuEntry::item(Some(sharex_icons::app::EXIT), tr(s::AnnotationToolbar_Exit), Some("Escape"), move |w, cx| view.update(cx, |v, cx| v.request_close(w, cx))),
        ]);
        entries
    }
}

impl Focusable for EditorView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for EditorView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::get(cx).clone();
        let p = theme.palette.clone();
        self.sync_text_input(window, cx);
        toolbar::sync_color_picker(self, cx);
        let pl = self.layout(window);
        self.ensure_tiles();
        self.ensure_layer(pl, window);
        surface::drop_images(window, self.stale.drain(..));

        let entity: Entity<Self> = cx.entity();
        let paint_entity = entity.clone();
        self.update_background_layers(&p);
        let frame = self.canvas_frame(p.clone());
        let canvas_el = canvas(
            move |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |_, hitbox, window, cx| {
                let view = paint_entity.clone();
                frame.paint(pl, &hitbox, window);
                let _ = cx;

                let v = view.clone();
                let hb = hitbox.clone();
                window.on_mouse_event(move |e: &MouseDownEvent, phase, window, cx| {
                    if phase == DispatchPhase::Bubble && hb.is_hovered(window) {
                        v.update(cx, |this, cx| this.on_mouse_down(e, window, cx));
                    }
                });
                let v = view.clone();
                window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
                    if phase == DispatchPhase::Bubble {
                        v.update(cx, |this, cx| this.on_mouse_move(e, window, cx));
                    }
                });
                let v = view.clone();
                window.on_mouse_event(move |e: &MouseUpEvent, phase, window, cx| {
                    if phase == DispatchPhase::Bubble {
                        v.update(cx, |this, cx| this.on_mouse_up(e, window, cx));
                    }
                });
                let v = view.clone();
                let hb = hitbox.clone();
                window.on_mouse_event(move |e: &ScrollEvent, phase, window, cx| {
                    if phase == DispatchPhase::Bubble && hb.is_hovered(window) {
                        v.update(cx, |this, cx| this.on_scroll(e, window, cx));
                    }
                });
            },
        )
        .absolute()
        .inset_0();

        let show_toolbars = !self.toolbars_hidden;
        let options = toolbar::options_toolbar(self, cx);
        let main = toolbar::main_toolbar(self, None, self.config.show_file_menu, window, cx);
        let bottom = self.config.show_bottom_toolbar.then(|| self.bottom_toolbar(cx));

        div()
            .id("editor-view")
            .key_context("ImageEditor")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key_down))
            .on_drop(cx.listener(|this, paths: &gpui::ExternalPaths, window, cx| this.on_drop_paths(paths, window, cx)))
            .size_full()
            .relative()
            .font_family(theme.font_family)
            .text_size(px(13.0))
            .line_height(gpui::relative(theme.line_height))
            .text_color(hsla(p.text))
            .bg(hsla(p.background_main))
            .child(canvas_el)
            .children(self.crop_chrome(&p, cx))
            .children(self.canvas_size_panel(&p, cx))
            .children(self.background_panel(&p, window, cx))
            .children(self.text_input_element())
            .when(show_toolbars, |d| {
                d.child(
                    // One pixel wider than the window: GPUI rounds a centered half-pixel position down where
                    // Avalonia rounds it up.
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .right(px(-1.0))
                        .flex()
                        .flex_col()
                        .items_center()
                        .child(main)
                        .children(options),
                )
                .children(bottom.map(|b| div().absolute().bottom_0().left_0().right(px(-1.0)).flex().justify_center().child(b)))
            })
            .children(self.notification_element(&p, cx))
            .children(self.context_menu_element(cx))
            .children(self.modal_element(cx))
    }
}

impl EditorView {
    /// Opens or closes the text box to match the editor's text editing state. Enter ends the edit; Shift+Enter and
    /// Ctrl+Enter start a new line (`AnnotationTextEditorHelper.AttachKeyHandlers`).
    fn sync_text_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use gpui::component::input::{InputEvent, TextareaState};
        let editing = self.editor.editing_text();
        if self.text_input.as_ref().map(|t| t.id) == editing {
            return;
        }
        self.text_input = None;
        let Some(id) = editing else { return };
        let (text, balloon) = match self.editor.document.find(id).map(|a| &a.kind) {
            Some(sharex_annotate::Kind::SpeechBalloon { text, .. }) => (text.clone(), true),
            Some(sharex_annotate::Kind::Text { text, .. }) => (text.clone(), false),
            _ => (String::new(), false),
        };
        // A new text annotation has no text yet: its box grows with the text instead of wrapping.
        let creating = !balloon && self.editor.creating_text() == Some(id);
        let state = cx.new(|cx| TextareaState::new(window, cx).soft_wrap(!creating).submit_on_enter(true).auto_grow(1, 1000).default_value(text));
        // The box fits its text, so it never shows scroll bars.
        state.update(cx, |s, _| s.set_scrollbar_renderer(Some(std::rc::Rc::new(|_, _, _| gpui::Empty.into_any_element()))));
        let subscription = cx.subscribe_in(&state, window, |this: &mut Self, state, event: &InputEvent, window, cx| match event {
            InputEvent::Change => {
                let value = state.read(cx).value().to_string();
                let changes = this.editor.set_editing_text(&value);
                this.apply(changes, window, cx);
            }
            // Ctrl+Enter submits in the text area; here it adds a line like Shift+Enter.
            InputEvent::PressEnter { secondary: true, .. } => {
                state.update(cx, |s, cx| s.replace("\n", window, cx));
                let value = state.read(cx).value().to_string();
                let changes = this.editor.set_editing_text(&value);
                this.apply(changes, window, cx);
            }
            InputEvent::PressEnter { shift: false, .. } | InputEvent::Blur => this.commit_text(window, cx),
            _ => {}
        });
        state.update(cx, |s, cx| s.focus(window, cx));
        self.text_input = Some(TextInput { id, state, creating, _subscription: subscription });
    }


    /// Grows the canvas around the selected annotation when it crosses the image edge and auto expand is on, keeping
    /// the view in place when the canvas grows left or up (`ExpandCanvasToFit`).
    fn auto_expand_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.editor.options.auto_expand_canvas {
            return;
        }
        let Some(id) = self.editor.selected().map(|a| a.id) else { return };
        let (changes, left, top) = self.editor.auto_expand_to_fit(&[id]);
        if changes.image {
            self.scroll.x += left as f32 * self.zoom;
            self.scroll.y += top as f32 * self.zoom;
            self.apply(changes, window, cx);
        }
    }
    /// Ends text editing with the text box's text (`TextAnnotation.SetCreatedText`).
    pub(crate) fn commit_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(input) = self.text_input.take() else { return };
        let value = input.state.read(cx).value().to_string();
        let changes = self.editor.finish_text_edit(&value, |a| match &a.kind {
            sharex_annotate::Kind::Text { text, style } => sharex_render::text_natural_size(text, style, a.stroke_width),
            _ => (0.0, 0.0),
        });
        self.apply(changes, window, cx);
        self.auto_expand_selected(window, cx);
        window.focus(&self.focus, cx);
    }

    /// The crop's size label (`CropAdorner.UpdateCropInfo`) and, for a pending crop, the Crop button
    /// (`ShowCropConfirmButton`). The label sits above the crop's top-left corner, or just inside it near the image
    /// top; the button is centered 10px below the crop, or above it (and the label) when it would leave the image.
    fn crop_chrome(&self, p: &sharex_theme::Palette, cx: &mut Context<Self>) -> Vec<gpui::AnyElement> {
        const LABEL_HEIGHT: f32 = 26.0;
        const MARGIN: f32 = 6.0;
        const BUTTON: (f32, f32) = (80.0, 40.0);
        let mut out = Vec::new();
        let Some(r) = self.editor.crop_rect() else { return out };
        let pl = self.placement;
        let z = pl.zoom;
        let (iw, ih) = (self.editor.document.width() as f32, self.editor.document.height() as f32);
        let (left, top) = (r.left.clamp(0.0, iw), r.top.clamp(0.0, ih));
        let (w, h) = ((r.right.clamp(0.0, iw) - left).round(), (r.bottom.clamp(0.0, ih) - top).round());
        let origin = pl.to_window(sharex_annotate::Point::new(left, top));
        let mut label_above = 0.0;
        if w > 0.0 && h > 0.0 {
            let above = top * z >= LABEL_HEIGHT + MARGIN;
            let (x, y) = if above { (origin.x, origin.y - px(LABEL_HEIGHT + MARGIN)) } else { (origin.x + px(MARGIN), origin.y + px(MARGIN)) };
            if above {
                label_above = LABEL_HEIGHT + MARGIN;
            }
            out.push(
                div()
                    .absolute()
                    .left(x)
                    .top(y)
                    .h(px(LABEL_HEIGHT))
                    .px(px(7.0))
                    .flex()
                    .items_center()
                    .rounded(px(5.0))
                    .border_1()
                    .border_color(hsla(p.border))
                    .bg(hsla(p.background_main))
                    .text_size(px(12.0))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .whitespace_nowrap()
                    .child(format!("X: {} Y: {} W: {} H: {}", left.round(), top.round(), w, h))
                    .into_any_element(),
            );
        }
        if self.editor.crop_handles().is_empty() {
            return out;
        }
        let center = pl.to_window(sharex_annotate::Point::new((r.left + r.right) / 2.0, r.bottom));
        let below = r.bottom * z + 10.0 * z + BUTTON.1 <= ih * z;
        let y = if below {
            center.y + px(10.0 * z)
        } else {
            pl.to_window(sharex_annotate::Point::new(0.0, r.top)).y - px(10.0 * z + BUTTON.1 + label_above)
        };
        let hover = hsla(p.control_background_hover);
        out.push(
            // `Button.crop-confirm-button`: the standard button on the popup background.
            div()
                .id("crop-confirm")
                .occlude()
                .rounded(px(4.0))
                .border_1()
                .border_color(hsla(p.border))
                .absolute()
                .left(center.x - px(BUTTON.0 / 2.0))
                .top(y)
                .w(px(BUTTON.0))
                .h(px(BUTTON.1))
                .bg(hsla(p.background_popup))
                .hover(move |s| s.bg(hover))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .child(tr(s::EditorView_Crop))
                .on_click(cx.listener(|this, _, window, cx| {
                    let changes = this.editor.confirm_crop();
                    if changes.image {
                        this.apply(changes, window, cx);
                        this.notify_size(sharex_icons::image_editor::CROP, tr(s::MainViewModel_ImageCropped), cx);
                    }
                }))
                .into_any_element(),
        );
        out
    }

    /// The text box over the annotation being edited, scaled with the zoom.
    fn text_input_element(&self) -> Option<gpui::AnyElement> {
        let input = self.text_input.as_ref()?;
        let a = self.editor.document.find(input.id)?;
        match &a.kind {
            sharex_annotate::Kind::Text { style, text } => Some(self.text_box(a, text, style, &input.state, input.creating)),
            sharex_annotate::Kind::SpeechBalloon { style, .. } => Some(self.balloon_text_box(a, style, &input.state)),
            _ => None,
        }
    }

    /// A text annotation's box: transparent, 1px border, padding 4, in the annotation's font and text color. A new
    /// text has a white border and grows with its text (`CreateCreationTextEditor`); an existing one has a gray border
    /// and wraps at the annotation's width (`CreateTextEditor`, at least 20 x 20).
    fn text_box(
        &self,
        a: &sharex_annotate::Annotation,
        text: &str,
        style: &sharex_annotate::TextStyle,
        state: &Entity<gpui::component::input::TextareaState>,
        creating: bool,
    ) -> gpui::AnyElement {
        let pl = self.placement;
        let bounds = sharex_render::text_bounds(a);
        let origin = pl.to_window(bounds.top_left());
        let zoom = pl.zoom;
        let font_size = style.font_size * zoom;
        let line = font_size * sharex_render::text::LINE_HEIGHT;
        let pad = 4.0 * zoom;
        // The text area pads its text 4px a side and keeps 10px for the caret on the right.
        let extra = 2.0 * TEXTAREA_PADDING + 10.0;
        let (inner, min_height) = if creating {
            let (w, _) = sharex_render::text_natural_size(text, style, 0.0);
            let w = (w - 2.0 * sharex_render::TEXT_PADDING).max(0.0) * zoom;
            // Room for the text system measuring the text a little wider than the drawn outlines.
            ((w + font_size * 0.25).max(line), line)
        } else {
            let w = bounds.width().max(20.0) * zoom - 2.0 * pad - 2.0;
            (w.max(1.0), bounds.height().max(20.0) * zoom - 2.0 * pad - 2.0)
        };
        let border = if creating { Rgba8::WHITE } else { Rgba8::argb(0xFF808080) };
        let text = div()
            .id("text-box")
            .occlude()
            .absolute()
            .left(origin.x)
            .top(origin.y)
            .border_1()
            .border_color(hsla(border))
            .p(px(pad))
            .min_h(px(min_height + 2.0 * pad + 2.0))
            .flex()
            .flex_col()
            .justify_center()
            .child(text_font(
                gpui::component::input::Textarea::new(state)
                    .appearance(false)
                    .with_size(gpui::component::Size::XSmall)
                    .ml(px(-TEXTAREA_PADDING))
                    .mr(px(-TEXTAREA_PADDING - 10.0))
                    .w(px(inner + extra))
                    .flex_none()
                    .line_height(px(line)),
                style,
                font_size,
                style.color,
            ));
        text_font(text, style, font_size, style.color).into_any_element()
    }

    /// A speech balloon's box: over the body, padding 12, the text centered vertically, on the fill color
    /// (`SpeechBalloonAnnotation.CreateTextEditor`, `ApplySpeechBalloonTextEditorLayout`).
    fn balloon_text_box(&self, a: &sharex_annotate::Annotation, style: &sharex_annotate::TextStyle, state: &Entity<gpui::component::input::TextareaState>) -> gpui::AnyElement {
        let pl = self.placement;
        let body = a.rect();
        let origin = pl.to_window(body.top_left());
        let zoom = pl.zoom;
        let (foreground, background) = balloon_editor_colors(style.color, a.fill_color);
        let font_size = style.font_size * zoom;
        let text = div()
            .id("balloon-text")
            .occlude()
            .absolute()
            .left(origin.x)
            .top(origin.y)
            .w(px(body.width() * zoom))
            .h(px(body.height() * zoom))
            .bg(hsla(background))
            .p(px(sharex_annotate::balloon::TEXT_PADDING * zoom))
            .flex()
            .flex_col()
            .justify_center()
            .overflow_hidden()
            // The text area pads its text (4px a side at the smallest size) and wraps 10px before its right edge
            // (room for the caret), so it reaches out by those amounts: text starts at the balloon's padding and
            // text that fits the balloon (auto size) stays on one line. Its own line height is a fixed 1.25rem, so it
            // is set to follow the font size like the drawn text.
            .child(text_font(
                gpui::component::input::Textarea::new(state)
                    .appearance(false)
                    .with_size(gpui::component::Size::XSmall)
                    .ml(px(-TEXTAREA_PADDING))
                    .w(px((body.width() - 2.0 * sharex_annotate::balloon::TEXT_PADDING).max(0.0) * zoom + 2.0 * TEXTAREA_PADDING + 10.0))
                    .flex_none()
                    .line_height(px(font_size * sharex_render::text::LINE_HEIGHT)),
                style,
                font_size,
                foreground,
            ));
        text_font(text, style, font_size, foreground).into_any_element()
    }
}


/// The font of a text box.
fn text_font<E: Styled>(e: E, style: &sharex_annotate::TextStyle, font_size: f32, color: Rgba8) -> E {
    let mut e = e.font_family(SharedString::from(style.font_family.clone())).text_size(px(font_size)).text_color(hsla(color));
    if style.bold {
        e = e.font_weight(gpui::FontWeight::BOLD);
    }
    if style.italic {
        e = e.italic();
    }
    e
}

/// The speech balloon text box's text and background colors (`GetTextEditorColors`): text too close in brightness to
/// the fill turns black or white, and a (nearly) transparent fill gets a translucent backdrop behind the text.
fn balloon_editor_colors(text: Rgba8, fill: Rgba8) -> (Rgba8, Rgba8) {
    let lum = |c: Rgba8| (0.299 * c.r as f32 + 0.587 * c.g as f32 + 0.114 * c.b as f32) / 255.0;
    let mut foreground = text;
    if fill.a as f32 / 255.0 > 0.1 && (lum(text) - lum(fill)).abs() < 0.3 {
        foreground = if lum(fill) > 0.5 { Rgba8::BLACK } else { Rgba8::WHITE };
    }
    let background = if fill.a < 20 {
        if foreground.r > 127 { Rgba8::argb(0xAA000000) } else { Rgba8::argb(0xAAFFFFFF) }
    } else {
        fill
    };
    (foreground, background)
}

impl EditorView {
    /// Ends a task-mode session: Continue runs the remaining tasks with the edited image, Cancel stops them.
    pub fn finish_task(&mut self, continue_task: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.hand_back_options(cx);
        if let Some(done) = self.task.take() {
            let image = continue_task.then(|| self.exported());
            window.remove_window();
            cx.defer(move |cx| done(image, cx));
        }
    }
}

/// The task mode buttons (`ShowTaskButtons`): Cancel (red, 55x40, radius 0,4,4,0, icon on its right part) under a
/// round 56px green Continue button that overlaps its left end and sticks out 8px above and below.
fn task_buttons(p: &sharex_theme::Palette, cx: &mut Context<EditorView>) -> impl IntoElement {
    let _ = p;
    let (cancel_bg, cancel_border) = (Rgba8::rgb(0xDC2626), Rgba8::rgb(0xEF4444));
    let (continue_bg, continue_border) = (Rgba8::rgb(0x10B981), Rgba8::rgb(0x13DD9A));
    let fg = Rgba8::WHITE;
    div()
        .relative()
        .w(px(90.0))
        .h(px(40.0))
        .ml(px(4.0))
        .mr(px(10.0))
        .child(
            div()
                .id("task-cancel")
                .absolute()
                .right_0()
                .top_0()
                .w(px(55.0))
                .h(px(40.0))
                .pl(px(27.0))
                .pr(px(10.0))
                .flex()
                .items_center()
                .justify_center()
                .bg(hsla(cancel_bg))
                .border_1()
                .border_color(hsla(cancel_border))
                .rounded_tr(px(4.0))
                .rounded_br(px(4.0))
                .hover(move |s| s.bg(hsla(cancel_border)))
                .tooltip(|window, cx| sharex_ui::tooltip::Tooltip::view(SharedString::from(tr(s::EditorView_CancelEsc)), window, cx))
                .child(icon(sharex_icons::app::CLOSE, 20.0, fg))
                .on_click(cx.listener(|v, _, window, cx| v.finish_task(false, window, cx))),
        )
        .child(
            div()
                .id("task-continue")
                .absolute()
                .left_0()
                .bottom(px(-8.0))
                .size(px(56.0))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(hsla(continue_bg))
                .border_1()
                .border_color(hsla(continue_border))
                .hover(move |s| s.bg(hsla(continue_border)))
                .tooltip(|window, cx| sharex_ui::tooltip::Tooltip::view(SharedString::from(tr(s::MainViewModel_RunAfterCaptureTasksEnter)), window, cx))
                .child(div().ml(px(4.0)).child(icon(sharex_icons::app::PLAY, 20.0, fg)))
                .on_click(cx.listener(|v, _, window, cx| v.finish_task(true, window, cx))),
        )
}

/// The horizontal padding of an extra small text area (`Size::XSmall.input_px()`).
const TEXTAREA_PADDING: f32 = 4.0;

/// The crop adorner (`CropAdorner`, `CropAnnotation.CreateResizeHandle`), in overlay units that scale with the zoom:
/// #8C000000 shade outside the crop, a white 2px dashed outline, rule-of-thirds guides (1px dashed #D2FFFFFF) once the
/// crop is at least 24 x 24, and for a pending crop white handles: 24px L brackets at the corners and 30 x 5 bars at
/// the edges, 5px thick.
fn paint_crop(r: sharex_annotate::Rect, handles: &[(CropHandle, sharex_annotate::Point)], image: (f32, f32), pl: Placement, window: &mut Window) {
    let (iw, ih) = image;
    let z = pl.zoom;
    let clamped = sharex_annotate::Rect::new(r.left.clamp(0.0, iw), r.top.clamp(0.0, ih), r.right.clamp(0.0, iw), r.bottom.clamp(0.0, ih));
    let to = |x: f32, y: f32| pl.to_window(sharex_annotate::Point::new(x, y));
    let shade = hsla(Rgba8::argb(0x8C000000));
    let c = clamped;
    for (l, t, rr, b) in [(0.0, 0.0, iw, c.top), (0.0, c.top, c.left, c.bottom), (c.right, c.top, iw, c.bottom), (0.0, c.bottom, iw, ih)] {
        if rr > l && b > t {
            window.paint_quad(fill(Bounds::from_corners(to(l, t), to(rr, b)), shade));
        }
    }
    let outline = Bounds::from_corners(to(c.left, c.top), to(c.right, c.bottom));
    window.paint_quad(gpui::quad(outline, Corners::default(), gpui::transparent_black(), Edges::all(px(2.0 * z)), hsla(Rgba8::WHITE), BorderStyle::Dashed));
    if c.width() >= 24.0 && c.height() >= 24.0 {
        let guide = hsla(Rgba8::argb(0xD2FFFFFF));
        let t = z.max(0.5);
        // Dashes of 3 on, 3 off, in overlay units.
        let dash = 3.0 * z;
        let dashed = |window: &mut Window, start: Point<Pixels>, len: f32, vertical: bool| {
            let mut d = 0.0;
            while d < len {
                let l = dash.min(len - d);
                let (x, y) = if vertical { (f32::from(start.x) - t / 2.0, f32::from(start.y) + d) } else { (f32::from(start.x) + d, f32::from(start.y) - t / 2.0) };
                let s = if vertical { size(px(t), px(l)) } else { size(px(l), px(t)) };
                window.paint_quad(fill(Bounds::new(point(px(x), px(y)), s), guide));
                d += dash * 2.0;
            }
        };
        for i in [1.0, 2.0] {
            let x = c.left + c.width() * i / 3.0;
            dashed(window, to(x, c.top), c.height() * z, true);
            let y = c.top + c.height() * i / 3.0;
            dashed(window, to(c.left, y), c.width() * z, false);
        }
    }
    let white = hsla(Rgba8::WHITE);
    let thick = CROP_HANDLE_THICKNESS * z;
    let bar = |window: &mut Window, x0: f32, y0: f32, x1: f32, y1: f32| {
        let b = Bounds::from_corners(point(px(x0.min(x1)), px(y0.min(y1))), point(px(x0.max(x1)), px(y0.max(y1))));
        window.paint_quad(gpui::quad(b, Corners::all(px(thick / 2.0)), white, Edges::default(), gpui::transparent_black(), BorderStyle::Solid));
    };
    for &(h, ip) in handles {
        let wp = pl.to_window(ip);
        let (x, y) = (f32::from(wp.x), f32::from(wp.y));
        let half = thick / 2.0;
        if h.is_corner() {
            // Arms point into the crop from the corner.
            let arm = 24.0 * z;
            let dx = if matches!(h, CropHandle::TopRight | CropHandle::BottomRight) { -arm } else { arm };
            let dy = if matches!(h, CropHandle::BottomLeft | CropHandle::BottomRight) { -arm } else { arm };
            bar(window, x - half.copysign(dx), y - half, x + dx + half.copysign(dx), y + half);
            bar(window, x - half, y - half.copysign(dy), x + half, y + dy + half.copysign(dy));
        } else {
            let len = 30.0 * z;
            if matches!(h, CropHandle::Top | CropHandle::Bottom) {
                bar(window, x - len / 2.0, y - half, x + len / 2.0, y + half);
            } else {
                bar(window, x - half, y - len / 2.0, x + half, y + len / 2.0);
            }
        }
    }
}

/// Crop handle thickness (`CropHandleThickness`).
const CROP_HANDLE_THICKNESS: f32 = 5.0;

/// The crop handle under `p` (window pixels): 40 x 40 around a corner, 40 x 28 around an edge's middle, scaled with the
/// zoom; the last handle wins, like the topmost control in C#.
fn crop_handle_at(handles: &[(CropHandle, sharex_annotate::Point)], p: Point<Pixels>, pl: Placement) -> Option<CropHandle> {
    let z = pl.zoom;
    handles.iter().rev().find_map(|&(h, ip)| {
        let c = pl.to_window(ip);
        let (w, hgt) = if h.is_corner() {
            (40.0, 40.0)
        } else if matches!(h, CropHandle::Top | CropHandle::Bottom) {
            (40.0, 28.0)
        } else {
            (28.0, 40.0)
        };
        let (dx, dy) = (f32::from(p.x - c.x).abs(), f32::from(p.y - c.y).abs());
        (dx <= w * z / 2.0 && dy <= hgt * z / 2.0).then_some(h)
    })
}

/// The cursor over a crop handle (`CreateResizeHandle`).
fn crop_cursor(h: CropHandle) -> CursorStyle {
    match h {
        CropHandle::TopLeft | CropHandle::BottomRight => CursorStyle::ResizeUpLeftDownRight,
        CropHandle::TopRight | CropHandle::BottomLeft => CursorStyle::ResizeUpRightDownLeft,
        CropHandle::Top | CropHandle::Bottom => CursorStyle::ResizeUpDown,
        CropHandle::Left | CropHandle::Right => CursorStyle::ResizeLeftRight,
        CropHandle::Move => CursorStyle::ClosedHand,
    }
}

impl EditorView {
    /// Gives the options to the host (`EditorConfig::on_options`), once, when the editor closes.
    pub(crate) fn hand_back_options(&mut self, cx: &mut App) {
        if let Some(f) = self.config.on_options.take() {
            f(&self.editor.options, cx);
        }
    }
}
