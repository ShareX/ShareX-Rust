//! The annotation canvas input and overlays (`AnnotationCanvas`, `EditorInputController`), shared by the Image Editor
//! and Region Capture so shapes behave and look the same in both: the handle hit test and press, double click
//! editing, the hover outline, the cursor, the selection handles and the Clone / Cut out drag rectangle. Each view
//! only maps between its window pixels and image pixels.

use gpui::{point, px, size, BorderStyle, BoxShadow, Bounds, Corners, CursorStyle, Edges, Pixels, Point, Window};
use sharex_annotate::{Editor, EditorTool, Handle, Kind, Modifiers, PressResult, Rgba8};
use crate::toolbar::ToolbarHost;
use gpui::{Context, SharedString};
use sharex_l10n::{image_editor as s, tr};
use sharex_ui::hsla;
pub use uuid::Uuid;

/// The drawn size of a selection handle, in window pixels.
pub const HANDLE_SIZE: f32 = 15.0;

/// The handle under the window point `p`, topmost first; `to_window` maps image pixels to window pixels.
pub fn handle_at(editor: &Editor, p: Point<Pixels>, to_window: impl Fn(sharex_annotate::Point) -> Point<Pixels>) -> Option<Handle> {
    editor.handles().into_iter().rev().find_map(|(h, ip)| {
        let wp = to_window(ip);
        let d = ((f32::from(wp.x - p.x)).powi(2) + (f32::from(wp.y - p.y)).powi(2)).sqrt();
        (d <= HANDLE_SIZE / 2.0 + 2.0).then_some(h)
    })
}

/// A left press at window point `window_pos` (image point `p`): a handle of the selected annotation resizes, rotates
/// or bends it, else the editor draws, selects or moves. `None` when a handle was pressed.
pub fn press(editor: &mut Editor, window_pos: Point<Pixels>, p: sharex_annotate::Point, mods: Modifiers, to_window: impl Fn(sharex_annotate::Point) -> Point<Pixels>) -> Option<PressResult> {
    match handle_at(editor, window_pos, to_window) {
        Some(h) => {
            editor.press_handle(h, p);
            None
        }
        None => Some(editor.press(p, mods)),
    }
}

/// What a double click on an annotation does (`TryHandleDoubleClickEdit`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DoubleClick {
    /// Edit the text of a text annotation or speech balloon.
    EditText(Uuid),
    /// Pick another emoji for an emoji annotation.
    PickEmoji(Uuid),
    /// Pick another image file for an image annotation (not the captured cursor).
    ReplaceImage(Uuid),
}

/// The double click action for the annotation under image point `p`.
pub fn double_click_target(editor: &Editor, p: sharex_annotate::Point) -> Option<DoubleClick> {
    let id = editor.hit_test(p, None)?;
    let a = editor.document.find(id)?;
    match &a.kind {
        Kind::Text { .. } | Kind::SpeechBalloon { .. } => Some(DoubleClick::EditText(id)),
        Kind::Emoji { .. } => Some(DoubleClick::PickEmoji(id)),
        Kind::Image { .. } if a.tool != EditorTool::Cursor => Some(DoubleClick::ReplaceImage(id)),
        _ => None,
    }
}

/// Picks an image file for the image annotation `id` and puts it in place of its image
/// (`ShowImagePickerForReplacement`).
pub fn replace_image_from_file<H: ToolbarHost + 'static>(id: Uuid, window: &mut Window, cx: &mut Context<H>) {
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
                let _ = this.update_in(cx, |host, window, cx| {
                    let changes = host.editor_mut().replace_annotation_image(id, image, Some(path.to_string_lossy().into_owned()));
                    host.apply(changes, window, cx);
                });
            }
            Err(e) => log::warn!("cannot open {}: {e:#}", path.display()),
        }
    })
    .detach();
}

/// Whether an annotation is being moved, resized or rotated (not drawn): the closed hand cursor.
pub fn dragging_shape(editor: &Editor) -> bool {
    editor.is_interacting() && editor.drawing_id().is_none()
}

/// The canvas cursor for the active tool: an arrow for Select, else a crosshair.
pub fn tool_cursor(tool: EditorTool) -> CursorStyle {
    if tool == EditorTool::Select {
        CursorStyle::Arrow
    } else {
        CursorStyle::Crosshair
    }
}

/// A selection handle centred on window point `c`: a white 15px circle with a soft shadow.
pub fn paint_handle(c: Point<Pixels>, window: &mut Window) {
    let b = Bounds::new(point(c.x - px(HANDLE_SIZE / 2.0), c.y - px(HANDLE_SIZE / 2.0)), size(px(HANDLE_SIZE), px(HANDLE_SIZE)));
    let radius = Corners::all(px(HANDLE_SIZE / 2.0));
    window.paint_drop_shadows(b, radius, &[BoxShadow { color: hsla(Rgba8::argb(0x64000000)), offset: point(px(0.0), px(0.0)), blur_radius: px(8.0), spread_radius: px(0.0), inset: false }]);
    window.paint_quad(gpui::quad(b, radius, hsla(Rgba8::WHITE), Edges::default(), gpui::transparent_black(), BorderStyle::Solid));
}

/// The index of the annotation that gets the hover outline at image point `p`: the shape of the active tool under
/// the pointer (any shape with the Select tool); none for Crop, Cut out and Freehand, or while drawing or dragging.
pub fn hovered_index(editor: &Editor, p: sharex_annotate::Point) -> Option<usize> {
    let tool = editor.tool;
    if matches!(tool, EditorTool::Crop | EditorTool::CutOut | EditorTool::Freehand) || editor.is_interacting() {
        return None;
    }
    let id = editor.hit_test(p, (tool != EditorTool::Select).then_some(tool))?;
    editor.document.annotations.iter().position(|a| a.id == id)
}

/// The rectangle being dragged for the Clone or Cut out tool, in window pixels: Clone is #280078D7 with a dashed
/// DodgerBlue border, Cut out #96000000 with a dashed white border (`EditorInputController`). `border` is the border
/// width in window pixels.
pub fn paint_tool_region(tool: EditorTool, bounds: Bounds<Pixels>, border: f32, window: &mut Window) {
    let (bg, edge) = match tool {
        EditorTool::Clone => (Rgba8::argb(0x280078D7), Rgba8::rgb(0x1E90FF)),
        _ => (Rgba8::argb(0x96000000), Rgba8::WHITE),
    };
    window.paint_quad(gpui::quad(bounds, Corners::default(), hsla(bg), Edges::all(px(border)), hsla(edge), BorderStyle::Dashed));
}

/// The hover outline's shape, in window pixels.
pub enum HoverOutline {
    Polyline(Vec<Point<Pixels>>),
    Polygon(Vec<Point<Pixels>>),
    Ellipse(Bounds<Pixels>),
}

impl HoverOutline {
    /// The outline of annotation `index` in window pixels: along the path of lines, arrows and freehand shapes, an
    /// ellipse for ellipses, round effects and steps without a tail, else the (rotated) bounds, 2px out. `zoom` is
    /// window pixels per image pixel.
    pub fn of(editor: &Editor, index: usize, zoom: f32, to: impl Fn(sharex_annotate::Point) -> Point<Pixels>) -> Option<Self> {
        let a = editor.document.annotations.get(index)?;
        match &a.kind {
            Kind::Line { .. } | Kind::Arrow { .. } => return Some(HoverOutline::Polyline(a.segment_points().into_iter().map(&to).collect())),
            Kind::Freehand { points, .. } => return Some(HoverOutline::Polyline(points.iter().copied().map(&to).collect())),
            _ => {}
        }
        let b = editor.bounds_of(a);
        if b.width() <= 0.0 || b.height() <= 0.0 {
            return None;
        }
        let r = b.inflate(2.0 / zoom, 2.0 / zoom);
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

    /// A 1px line in 3px black and white dashes (a white line under black 3/3 dashes).
    pub fn paint(&self, window: &mut Window) {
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

#[cfg(test)]
mod tests {
    use super::*;
    use sharex_annotate::{EditorOptions, Modifiers, Point as P};

    fn editor_with_rectangle() -> Editor {
        let mut e = Editor::new(image::RgbaImage::new(200, 100), EditorOptions::default());
        e.set_tool(EditorTool::Rectangle);
        e.press(P::new(10.0, 10.0), Modifiers::default());
        e.drag(P::new(110.0, 90.0), Modifiers::default());
        e.release(P::new(110.0, 90.0), Modifiers::default());
        e
    }

    /// A window at scale 2 over the image: window pixels are half the image pixels.
    fn to_window(p: P) -> Point<Pixels> {
        point(px(p.x / 2.0), px(p.y / 2.0))
    }

    #[test]
    fn handle_at_finds_the_selected_shapes_handle_in_window_pixels() {
        let e = editor_with_rectangle();
        assert_eq!(handle_at(&e, point(px(5.0), px(5.0)), to_window), Some(Handle::TopLeft));
        assert_eq!(handle_at(&e, point(px(55.0), px(45.0)), to_window), Some(Handle::BottomRight));
        assert_eq!(handle_at(&e, point(px(30.0), px(25.0)), to_window), None);
    }

    #[test]
    fn press_on_a_handle_resizes_the_selected_shape() {
        let mut e = editor_with_rectangle();
        assert_eq!(press(&mut e, point(px(55.0), px(45.0)), P::new(110.0, 90.0), Modifiers::default(), to_window), None);
        e.drag(P::new(150.0, 95.0), Modifiers::default());
        e.release(P::new(150.0, 95.0), Modifiers::default());
        let b = e.bounds_of(&e.document.annotations[0]);
        assert_eq!((b.right, b.bottom), (150.0, 95.0));
    }

    #[test]
    fn double_click_has_no_action_on_a_rectangle() {
        let e = editor_with_rectangle();
        assert_eq!(double_click_target(&e, P::new(10.0, 50.0)), None);
    }

    #[test]
    fn hover_finds_the_active_tools_shape_and_not_while_cropping() {
        let mut e = editor_with_rectangle();
        assert_eq!(hovered_index(&e, P::new(10.0, 50.0)), Some(0));
        assert_eq!(hovered_index(&e, P::new(150.0, 80.0)), None);
        e.set_tool(EditorTool::Crop);
        assert_eq!(hovered_index(&e, P::new(10.0, 50.0)), None);
        e.set_tool(EditorTool::Select);
        let outline = HoverOutline::of(&e, 0, 0.5, to_window);
        assert!(matches!(outline, Some(HoverOutline::Polygon(ref p)) if p.len() == 4));
    }
}
