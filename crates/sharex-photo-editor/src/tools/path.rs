//! What the path tools share (`Tools/PathToolBase.cs`): the path they work on, how a change is shown, the overlay
//! and the Make buttons.

use sharex_l10n::photo_editor as s;
use sharex_l10n::tr;

use super::{EditorCommand, EditorHost, Overlay, OverlayPen, ToolOption};
use crate::document::{ActivePath, PhotoDocument, format1};
use crate::layer::{Layer, LayerContent, LayerId};
use crate::shape::ShapeContent;
use crate::vector::{PathAnchor, VectorPath};

/// Whether a pen draws a new shape layer or a path (`PathToolMode`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PathToolMode {
    Shape,
    #[default]
    Path,
}

impl PathToolMode {
    pub const ALL: [PathToolMode; 2] = [PathToolMode::Shape, PathToolMode::Path];

    pub fn name(self) -> &'static str {
        tr(match self {
            PathToolMode::Shape => s::Enum_PathToolMode_Shape,
            PathToolMode::Path => s::Enum_PathToolMode_Path,
        })
    }
}

/// The path a tool works on: a shape layer's path, or the document's active path (a saved path or the work path).
/// C#'s tools hold the `VectorPath` object itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PathTarget {
    Shape(LayerId),
    Active(ActivePath),
}

/// An anchor of a target path: sub-path and index (C# holds the `PathAnchor`).
pub(crate) type AnchorRef = (PathTarget, usize, usize);

/// Tracks whether the anchors and sub-paths a tool holds are still the document's. C#'s tools hold the objects,
/// which an undo or redo takes out of the document, so the rest of an interaction changes nothing visible; Rust's
/// hold indices, which would then point at whatever the restored path has there, so the tool lets go of them.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Freshness(u64);

impl Freshness {
    /// Notes the document's state as the one the held references belong to.
    pub(crate) fn mark(&mut self, host: &dyn EditorHost) {
        self.0 = host.document().map_or(0, |d| d.state_generation());
    }

    /// Whether a restored state replaced the document's since [`Self::mark`].
    pub(crate) fn is_stale(&self, host: &dyn EditorHost) -> bool {
        host.document().is_none_or(|d| d.state_generation() != self.0)
    }
}

/// `Tolerance`: 6 screen pixels in document pixels.
pub(crate) fn tolerance(host: &dyn EditorHost) -> f32 {
    6.0 / host.view().map_or(1.0, |v| v.zoom) as f32
}

/// The path `GetTargetPath` would give, without creating or activating one (for the overlay, which can't change
/// the document; C#'s also makes the work path active there).
pub(crate) fn peek_target(doc: &PhotoDocument, mode: PathToolMode) -> Option<PathTarget> {
    if let Some(layer) = doc.active()
        && matches!(layer.content, LayerContent::Shape(_))
        && (mode == PathToolMode::Shape || doc.active_path.is_none())
    {
        return Some(PathTarget::Shape(layer.id()));
    }
    if let Some(active) = doc.active_path {
        return Some(PathTarget::Active(active));
    }
    doc.work_path.is_some().then_some(PathTarget::Active(ActivePath::Work))
}

/// `GetTargetPath`: the active shape layer's path (in Shape mode, or when no path is active), the active path, or
/// the work path, made active; with `create`, a new empty work path when there is none.
pub(crate) fn target(host: &mut dyn EditorHost, create: bool, mode: PathToolMode) -> Option<PathTarget> {
    let doc = host.document_mut()?;
    if let Some(t @ PathTarget::Shape(_)) = peek_target(doc, mode) {
        return Some(t);
    }
    if let Some(active) = doc.active_path {
        return Some(PathTarget::Active(active));
    }
    if doc.work_path.is_some() {
        doc.active_path = Some(ActivePath::Work);
        return Some(PathTarget::Active(ActivePath::Work));
    }
    if !create {
        return None;
    }
    doc.work_path = Some(VectorPath::default());
    doc.active_path = Some(ActivePath::Work);
    Some(PathTarget::Active(ActivePath::Work))
}

pub(crate) fn path_of(doc: &PhotoDocument, target: PathTarget) -> Option<&VectorPath> {
    match target {
        PathTarget::Shape(id) => match &doc.find_layer(id)?.content {
            LayerContent::Shape(shape) => Some(&shape.path),
            _ => None,
        },
        PathTarget::Active(ActivePath::Saved(i)) => doc.paths.get(i).map(|p| &p.path),
        PathTarget::Active(ActivePath::Work) => doc.work_path.as_ref(),
    }
}

pub(crate) fn path_of_mut(doc: &mut PhotoDocument, target: PathTarget) -> Option<&mut VectorPath> {
    match target {
        PathTarget::Shape(id) => match &mut doc.find_layer_mut(id)?.content {
            LayerContent::Shape(shape) => Some(&mut shape.path),
            _ => None,
        },
        PathTarget::Active(ActivePath::Saved(i)) => doc.paths.get_mut(i).map(|p| &mut p.path),
        PathTarget::Active(ActivePath::Work) => doc.work_path.as_mut(),
    }
}

/// The target's path for changing, through the host.
pub(crate) fn path_mut(host: &mut dyn EditorHost, target: PathTarget) -> Option<&mut VectorPath> {
    path_of_mut(host.document_mut()?, target)
}

/// An anchor of a target path, if it is still there.
pub(crate) fn anchor_mut(host: &mut dyn EditorHost, (target, sub, index): AnchorRef) -> Option<&mut PathAnchor> {
    path_mut(host, target)?.sub_paths.get_mut(sub)?.anchors.get_mut(index)
}

/// `PathChanged`: a shape layer's path redraws the canvas, any other path the overlay.
pub(crate) fn path_changed(host: &mut dyn EditorHost) {
    if host.document().and_then(|d| d.active()).is_some_and(|l| matches!(l.content, LayerContent::Shape(_))) {
        host.invalidate_canvas(None);
    } else {
        host.invalidate_overlay();
    }
}

/// `CreateShapeLayer`: a new shape layer filled with the foreground colour for a new path, made active, with no
/// path active.
pub(crate) fn create_shape_layer(host: &mut dyn EditorHost, path: VectorPath) -> LayerId {
    let fill = host.foreground();
    let doc = host.document_mut().unwrap();
    let number = doc.all_layers().iter().filter(|l| matches!(l.content, LayerContent::Shape(_))).count() + 1;
    let shape = ShapeContent { fill_color: Some(fill), ..ShapeContent::new(path) };
    let layer = Layer::shape(format1(tr(s::EditorCommands_ShapeNumber), number), shape);
    let id = layer.id();
    doc.active_path = None;
    doc.add_layer(layer, None);
    id
}

/// The new path a pen starts in its mode: a new shape layer's, or the target path (made if need be).
pub(crate) fn start_target(host: &mut dyn EditorHost, mode: PathToolMode) -> PathTarget {
    let shape_active = host.document().and_then(|d| d.active()).is_some_and(|l| matches!(l.content, LayerContent::Shape(_)));
    if mode == PathToolMode::Shape && !shape_active {
        PathTarget::Shape(create_shape_layer(host, VectorPath::default()))
    } else {
        target(host, true, mode).unwrap()
    }
}

/// `PathToolBase.DrawOverlay`: the target path and its anchors.
pub(crate) fn draw_path(host: &dyn EditorHost, overlay: &mut Overlay, mode: PathToolMode, selected: Option<(usize, usize)>) {
    let Some(doc) = host.document() else { return };
    let Some(path) = peek_target(doc, mode).and_then(|t| path_of(doc, t)) else { return };
    if path.is_empty() {
        return;
    }
    overlay.path(path, OverlayPen::Accent, None);
    overlay.path_anchors(path, &|s, i| selected == Some((s, i)), true);
}

/// The mode combo the pens show (`EnumCombo(Strings.EditorCommands_ModeColon, ...)`).
pub(crate) fn mode_combo(mode: PathToolMode) -> ToolOption {
    ToolOption::Combo {
        id: "mode",
        label: Some(tr(s::EditorCommands_ModeColon).into()),
        items: PathToolMode::ALL.iter().map(|m| m.name().to_string()).collect(),
        selected: PathToolMode::ALL.iter().position(|&m| m == mode).unwrap_or(0),
        width: 90.0,
        tooltip: None,
    }
}

/// `PenTool.PathOperationButtons`: Make: Selection..., Mask and Shape.
pub(crate) fn path_operation_buttons(options: &mut Vec<ToolOption>) {
    options.push(ToolOption::Separator);
    options.push(ToolOption::Label { text: tr(s::PenTools_MakeColon).into(), tooltip: None });
    options.push(ToolOption::Button { id: "makeselection", text: tr(s::PenTools_SelectionEllipsis).into(), tooltip: None });
    options.push(ToolOption::Button { id: "makemask", text: tr(s::PenTools_Mask).into(), tooltip: None });
    options.push(ToolOption::Button { id: "makeshape", text: tr(s::Enum_ShapeToolMode_Shape).into(), tooltip: None });
}

/// The Make buttons' clicks; true when `id` was one.
pub(crate) fn path_operation(host: &mut dyn EditorHost, id: &str) -> bool {
    let command = match id {
        "makeselection" => EditorCommand::PathToSelection,
        "makemask" => EditorCommand::PathToVectorMask,
        "makeshape" => EditorCommand::PathToShape,
        _ => return false,
    };
    host.run_command(command);
    true
}
