//! The Pixel editor's tools (`ShareX.PixelEditor/Tools`), as state machines over pointer and key events that change
//! the active sprite through an [`Editor`]. They have no window: the canvas turns its input into [`ToolPointer`]s and
//! [`Key`]s, and draws the [`Overlay`]s a tool asks for. `scripts/pixel-editor-parity` runs the C# tools on scripted
//! events and `tests/tools_parity.rs` replays the same scripts here.

mod move_tool;
mod other;
mod paint;
mod select;
mod shape;
mod tile;

use sharex_l10n::{Key as Text, pixel_editor as text};

use crate::editor::Editor;
use crate::geometry::{PointI, RectI};

pub use move_tool::MoveTool;
pub use other::{HandTool, SliceTool, TextTool, ZoomTool};
pub use paint::{BucketTool, ColorReplaceTool, EraserTool, EyedropperTool, GradientTool, PencilTool, ShadeTool, SprayTool};
pub use select::{EllipseSelectTool, LassoTool, MagicWandTool, PolygonLassoTool, RectSelectTool};
pub use shape::{ContourTool, CurveTool, EllipseTool, LineTool, RectangleTool};
pub use tile::TileStampTool;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ToolId {
    Move,
    RectSelect,
    EllipseSelect,
    Lasso,
    PolygonLasso,
    MagicWand,
    Pencil,
    Spray,
    Eraser,
    Shade,
    ColorReplace,
    Bucket,
    Gradient,
    Eyedropper,
    Line,
    Curve,
    Rectangle,
    Ellipse,
    Contour,
    Text,
    Slice,
    TileStamp,
    Hand,
    Zoom,
}

impl ToolId {
    pub const ALL: [ToolId; 24] = [
        ToolId::Move,
        ToolId::RectSelect,
        ToolId::EllipseSelect,
        ToolId::Lasso,
        ToolId::PolygonLasso,
        ToolId::MagicWand,
        ToolId::Pencil,
        ToolId::Spray,
        ToolId::Eraser,
        ToolId::Shade,
        ToolId::ColorReplace,
        ToolId::Bucket,
        ToolId::Gradient,
        ToolId::Eyedropper,
        ToolId::Line,
        ToolId::Curve,
        ToolId::Rectangle,
        ToolId::Ellipse,
        ToolId::Contour,
        ToolId::Text,
        ToolId::Slice,
        ToolId::TileStamp,
        ToolId::Hand,
        ToolId::Zoom,
    ];

    /// The C# enum name, as the settings and the harness write it.
    pub fn name(self) -> &'static str {
        match self {
            ToolId::Move => "Move",
            ToolId::RectSelect => "RectSelect",
            ToolId::EllipseSelect => "EllipseSelect",
            ToolId::Lasso => "Lasso",
            ToolId::PolygonLasso => "PolygonLasso",
            ToolId::MagicWand => "MagicWand",
            ToolId::Pencil => "Pencil",
            ToolId::Spray => "Spray",
            ToolId::Eraser => "Eraser",
            ToolId::Shade => "Shade",
            ToolId::ColorReplace => "ColorReplace",
            ToolId::Bucket => "Bucket",
            ToolId::Gradient => "Gradient",
            ToolId::Eyedropper => "Eyedropper",
            ToolId::Line => "Line",
            ToolId::Curve => "Curve",
            ToolId::Rectangle => "Rectangle",
            ToolId::Ellipse => "Ellipse",
            ToolId::Contour => "Contour",
            ToolId::Text => "Text",
            ToolId::Slice => "Slice",
            ToolId::TileStamp => "TileStamp",
            ToolId::Hand => "Hand",
            ToolId::Zoom => "Zoom",
        }
    }

    pub fn from_name(name: &str) -> Option<ToolId> {
        Self::ALL.into_iter().find(|t| t.name() == name)
    }

    /// The tool's name, which is also the name of the history step it records.
    pub fn title(self) -> Text {
        match self {
            ToolId::Move => text::Tool_Move,
            ToolId::RectSelect => text::Tool_RectSelect,
            ToolId::EllipseSelect => text::Tool_EllipseSelect,
            ToolId::Lasso => text::Tool_Lasso,
            ToolId::PolygonLasso => text::Tool_PolygonLasso,
            ToolId::MagicWand => text::Tool_MagicWand,
            ToolId::Pencil => text::Tool_Pencil,
            ToolId::Spray => text::Tool_Spray,
            ToolId::Eraser => text::Tool_Eraser,
            ToolId::Shade => text::Tool_Shade,
            ToolId::ColorReplace => text::Tool_ColorReplace,
            ToolId::Bucket => text::Tool_Bucket,
            ToolId::Gradient => text::Tool_Gradient,
            ToolId::Eyedropper => text::Tool_Eyedropper,
            ToolId::Line => text::Tool_Line,
            ToolId::Curve => text::Tool_Curve,
            ToolId::Rectangle => text::Tool_Rectangle,
            ToolId::Ellipse => text::Tool_Ellipse,
            ToolId::Contour => text::Tool_Contour,
            ToolId::Text => text::Tool_Text,
            ToolId::Slice => text::Tool_Slice,
            ToolId::TileStamp => text::Tool_TileStamp,
            ToolId::Hand => text::Tool_Hand,
            ToolId::Zoom => text::Tool_Zoom,
        }
    }

    /// Shown in the status bar while the tool is active.
    pub fn hint(self) -> Text {
        match self {
            ToolId::Move => text::Tool_Move_Hint,
            ToolId::RectSelect | ToolId::EllipseSelect => text::Tool_Select_Hint,
            ToolId::Lasso => text::Tool_Lasso_Hint,
            ToolId::PolygonLasso => text::Tool_PolygonLasso_Hint,
            ToolId::MagicWand => text::Tool_MagicWand_Hint,
            ToolId::Pencil => text::Tool_Pencil_Hint,
            ToolId::Spray => text::Tool_Spray_Hint,
            ToolId::Eraser => text::Tool_Eraser_Hint,
            ToolId::Shade => text::Tool_Shade_Hint,
            ToolId::ColorReplace => text::Tool_ColorReplace_Hint,
            ToolId::Bucket => text::Tool_Bucket_Hint,
            ToolId::Gradient => text::Tool_Gradient_Hint,
            ToolId::Eyedropper => text::Tool_Eyedropper_Hint,
            ToolId::Line => text::Tool_Line_Hint,
            ToolId::Curve => text::Tool_Curve_Hint,
            ToolId::Rectangle => text::Tool_Rectangle_Hint,
            ToolId::Ellipse => text::Tool_Ellipse_Hint,
            ToolId::Contour => text::Tool_Contour_Hint,
            ToolId::Text => text::Tool_Text_Hint,
            ToolId::Slice => text::Tool_Slice_Hint,
            ToolId::TileStamp => text::Tool_TileStamp_Hint,
            ToolId::Hand => text::Tool_Hand_Hint,
            ToolId::Zoom => text::Tool_Zoom_Hint,
        }
    }

    /// Whether the tool paints (`is PaintToolBase`): Alt switches it to the Eyedropper while held, and its brush
    /// preview is mirrored by the symmetry axes.
    pub fn is_paint(self) -> bool {
        matches!(
            self,
            ToolId::Pencil
                | ToolId::Eraser
                | ToolId::Spray
                | ToolId::Shade
                | ToolId::ColorReplace
                | ToolId::Bucket
                | ToolId::Gradient
                | ToolId::Line
                | ToolId::Curve
                | ToolId::Rectangle
                | ToolId::Ellipse
                | ToolId::Contour
        )
    }

    /// The letter that selects the tool; tools sharing a letter take turns.
    pub fn shortcut(self) -> char {
        match self {
            ToolId::Move => 'V',
            ToolId::RectSelect | ToolId::EllipseSelect => 'M',
            ToolId::Lasso | ToolId::PolygonLasso => 'Q',
            ToolId::MagicWand => 'W',
            ToolId::Pencil | ToolId::Spray => 'B',
            ToolId::Eraser => 'E',
            ToolId::Shade | ToolId::ColorReplace => 'O',
            ToolId::Bucket | ToolId::Gradient => 'G',
            ToolId::Eyedropper => 'I',
            ToolId::Line | ToolId::Curve => 'L',
            ToolId::Rectangle | ToolId::Ellipse | ToolId::Contour => 'U',
            ToolId::Text => 'T',
            ToolId::Slice => 'C',
            ToolId::TileStamp => 'A',
            ToolId::Hand => 'H',
            ToolId::Zoom => 'Z',
        }
    }
}

/// Which modifier keys are held.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Modifiers {
    pub shift: bool,
    pub control: bool,
    pub alt: bool,
    /// Command on macOS, the Windows key elsewhere (`KeyModifiers.Meta`).
    pub meta: bool,
}

impl Modifiers {
    pub const NONE: Modifiers = Modifiers { shift: false, control: false, alt: false, meta: false };
    pub const SHIFT: Modifiers = Modifiers { shift: true, ..Modifiers::NONE };

    pub fn is_none(self) -> bool {
        self == Self::NONE
    }
}

/// The keys tools react to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    /// A letter key, upper case.
    Letter(char),
    Left,
    Right,
    Up,
    Down,
    Enter,
    Escape,
    Back,
    Delete,
    Other,
}

/// A pointer position on the sprite: the pixel under the cursor and the exact position inside it (`ToolPointer`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ToolPointer {
    pub x: i32,
    pub y: i32,
    pub fx: f64,
    pub fy: f64,
    pub right: bool,
    pub modifiers: Modifiers,
}

impl ToolPointer {
    /// The pointer at a sprite position, as the canvas makes it: the pixel is the floor of the position.
    pub fn at(fx: f64, fy: f64, right: bool, modifiers: Modifiers) -> Self {
        Self { x: fx.floor() as i32, y: fy.floor() as i32, fx, fy, right, modifiers }
    }

    pub fn shift(&self) -> bool {
        self.modifiers.shift
    }

    pub fn control(&self) -> bool {
        self.modifiers.control
    }

    pub fn alt(&self) -> bool {
        self.modifiers.alt
    }

    pub fn pixel(&self) -> PointI {
        PointI::new(self.x, self.y)
    }

    /// The pixel corner nearest to the pointer, where box tools start and end.
    pub(crate) fn corner(&self) -> PointI {
        PointI::new(self.fx.round_ties_even() as i32, self.fy.round_ties_even() as i32)
    }
}

/// The pointer shape a tool shows over the canvas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CursorKind {
    Cross,
    SizeAll,
    Hand,
    IBeam,
}

/// Something a tool draws over the canvas (`OverlayContext`), in sprite coordinates.
#[derive(Clone, Debug, PartialEq)]
pub enum Overlay {
    Line { x0: f64, y0: f64, x1: f64, y1: f64 },
    RectOutline(RectI),
    EllipseOutline(RectI),
    /// A path through pixel centres.
    PixelPath { points: Vec<PointI>, closed: bool },
    /// A transform handle; round for the rotation handle.
    Handle { x: f64, y: f64, round: bool },
    /// A slice of the sprite, by index into `Sprite::slices`.
    Slice { index: usize, selected: bool },
}

/// What every tool can do (`ToolBase`). Each call gets the editor the tool acts on.
pub trait Tool: std::any::Any {
    fn id(&self) -> ToolId;

    fn cursor(&self) -> CursorKind {
        CursorKind::Cross
    }

    /// The brush tip outlined under the cursor, or `None` for tools without one.
    fn preview_tip(&self, _editor: &Editor) -> Option<Vec<PointI>> {
        None
    }

    /// True while the tool holds uncommitted changes between pointer presses.
    fn has_pending_edit(&self) -> bool {
        false
    }

    fn down(&mut self, _editor: &mut Editor, _p: ToolPointer) {}

    fn drag(&mut self, _editor: &mut Editor, _p: ToolPointer) {}

    fn up(&mut self, _editor: &mut Editor, _p: ToolPointer) {}

    /// The pointer moved without a button held.
    fn hover(&mut self, _editor: &mut Editor, _p: ToolPointer) {}

    /// Handles a double-click. When it returns false the second click is an ordinary press, so quick taps still draw.
    fn double_click(&mut self, _editor: &mut Editor, _p: ToolPointer) -> bool {
        false
    }

    fn key_down(&mut self, _editor: &mut Editor, _key: Key, _modifiers: Modifiers) -> bool {
        false
    }

    /// Abandons the edit in progress.
    fn cancel(&mut self, _editor: &mut Editor) {}

    fn activate(&mut self, _editor: &mut Editor) {}

    fn deactivate(&mut self, editor: &mut Editor) {
        self.cancel(editor);
    }

    /// How often [`Tool::tick`] should run while a button is held, in milliseconds (the Spray tool's timer).
    fn tick_interval(&self) -> Option<u32> {
        None
    }

    fn tick(&mut self, _editor: &mut Editor) {}

    fn overlay(&self, _editor: &Editor, _out: &mut Vec<Overlay>) {}

    /// The Slice tool's selected slice, for the options bar; `None` also when it no longer belongs to the sprite.
    fn selected_slice(&self, _editor: &Editor) -> Option<usize> {
        None
    }
}

/// Snaps a pixel to the sprite grid when grid snapping is on, and to guides within a few screen pixels.
pub(crate) fn snap_to_grid(editor: &Editor, mut p: PointI) -> PointI {
    let s = &editor.settings;
    if s.snap_to_grid {
        let (gw, gh) = (s.grid_width.max(1), s.grid_height.max(1));
        p = PointI::new(
            (p.x as f64 / gw as f64).round_ties_even() as i32 * gw,
            (p.y as f64 / gh as f64).round_ties_even() as i32 * gh,
        );
    }
    if let Some(view) = editor.view().filter(|v| s.show_rulers && !v.guides.is_empty()) {
        let reach = 6.0 / view.zoom();
        let nearest = |vertical: bool, at: i32| {
            // `MinBy` keeps the first of equally near guides.
            let mut best: Option<(i32, i32)> = None;
            for g in view.guides.iter().filter(|g| g.vertical == vertical && ((g.position - at).abs() as f64) <= reach) {
                let d = (g.position - at).abs();
                if best.is_none_or(|(bd, _)| d < bd) {
                    best = Some((d, g.position));
                }
            }
            best.map(|(_, position)| position)
        };
        p = PointI::new(nearest(true, p.x).unwrap_or(p.x), nearest(false, p.y).unwrap_or(p.y));
    }
    p
}

/// Constrains a line end to the angles that make clean pixel lines: horizontal, vertical, diagonal and 2:1 slopes.
pub fn constrain_angle(from: PointI, to: PointI) -> PointI {
    let (dx, dy) = (to.x - from.x, to.y - from.y);
    let (ax, ay) = (dx.abs(), dy.abs());
    if ax == 0 && ay == 0 {
        return to;
    }
    let angle = (ay as f64).atan2(ax as f64) * 180.0 / std::f64::consts::PI;
    let (sx, sy) = (dx.signum(), dy.signum());
    if angle < 13.3 {
        PointI::new(to.x, from.y)
    } else if angle < 35.8 {
        PointI::new(from.x + sx * ax, from.y + sy * (ax / 2))
    } else if angle < 54.2 {
        PointI::new(from.x + sx * ax.max(ay), from.y + sy * ax.max(ay))
    } else if angle < 76.7 {
        PointI::new(from.x + sx * (ay / 2), from.y + sy * ay)
    } else {
        PointI::new(from.x, to.y)
    }
}

/// Makes a dragged box square.
pub fn constrain_square(from: PointI, to: PointI) -> PointI {
    let (dx, dy) = (to.x - from.x, to.y - from.y);
    let size = dx.abs().max(dy.abs());
    PointI::new(from.x + if dx < 0 { -size } else { size }, from.y + if dy < 0 { -size } else { size })
}

/// The box between two corners (`SKRectI(l, t, r, b)` of the min and max).
pub(crate) fn box_of(a: PointI, b: PointI) -> RectI {
    RectI::new(a.x.min(b.x), a.y.min(b.y), a.x.max(b.x), a.y.max(b.y))
}

/// `"{w} × {h} px"`, the size readout of the box tools (not localized in C#).
pub(crate) fn size_status(w: i32, h: i32) -> String {
    format!("{w} \u{d7} {h} px")
}

// ------------------------------------------------------------------ the tool manager

/// A group of related tools sharing one toolbar button (`ToolGroup`).
pub struct ToolGroup {
    pub section: i32,
    pub tools: Vec<ToolId>,
    /// The tool of the group shown on the toolbar: the one used last.
    pub current: ToolId,
}

/// All tools, their groups and the active one (`ToolManager`).
pub struct ToolManager {
    groups: Vec<ToolGroup>,
    tools: Vec<Box<dyn Tool>>,
    active: ToolId,
    revision: u64,
}

impl Default for ToolManager {
    fn default() -> Self {
        Self::new()
    }
}

impl ToolManager {
    pub fn new() -> Self {
        let group = |section: i32, tools: &[ToolId]| ToolGroup { section, tools: tools.to_vec(), current: tools[0] };
        use ToolId::*;
        let groups = vec![
            group(0, &[Move]),
            group(0, &[RectSelect, EllipseSelect]),
            group(0, &[Lasso, PolygonLasso]),
            group(0, &[MagicWand]),
            group(1, &[Pencil, Spray]),
            group(1, &[Eraser]),
            group(1, &[Shade, ColorReplace]),
            group(1, &[Bucket, Gradient]),
            group(1, &[Eyedropper]),
            group(2, &[Line, Curve]),
            group(2, &[Rectangle, Ellipse, Contour]),
            group(2, &[Text]),
            group(2, &[Slice]),
            group(2, &[TileStamp]),
            group(3, &[Hand]),
            group(3, &[Zoom]),
        ];
        let tools = groups.iter().flat_map(|g| g.tools.iter().map(|&id| create(id))).collect();
        Self { groups, tools, active: Pencil, revision: 0 }
    }

    pub fn groups(&self) -> &[ToolGroup] {
        &self.groups
    }

    /// Every tool in toolbar order.
    pub fn all(&self) -> impl Iterator<Item = ToolId> + '_ {
        self.groups.iter().flat_map(|g| g.tools.iter().copied())
    }

    pub fn active_id(&self) -> ToolId {
        self.active
    }

    pub fn active(&self) -> &dyn Tool {
        self.get(self.active)
    }

    pub fn active_mut(&mut self) -> &mut dyn Tool {
        self.get_mut(self.active)
    }

    pub fn get(&self, id: ToolId) -> &dyn Tool {
        self.tools.iter().find(|t| t.id() == id).expect("every tool exists").as_ref()
    }

    pub fn get_mut(&mut self, id: ToolId) -> &mut dyn Tool {
        self.tools.iter_mut().find(|t| t.id() == id).expect("every tool exists").as_mut()
    }

    /// The Spray tool, to seed its generator in tests.
    pub fn spray_mut(&mut self) -> &mut SprayTool {
        let tool: &mut dyn std::any::Any = self.get_mut(ToolId::Spray);
        tool.downcast_mut::<SprayTool>().expect("the Spray tool")
    }

    pub fn group_of(&self, id: ToolId) -> &ToolGroup {
        self.groups.iter().find(|g| g.tools.contains(&id)).expect("every tool has a group")
    }

    /// Grows whenever the active tool changes (`ActiveChanged`).
    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn select(&mut self, editor: &mut Editor, id: ToolId) {
        if id == self.active {
            return;
        }
        self.active_mut().deactivate(editor);
        // A moved or pasted selection is dropped in place when another tool takes over.
        if id != ToolId::Move {
            editor.commit_floating();
        }
        self.active = id;
        if let Some(group) = self.groups.iter_mut().find(|g| g.tools.contains(&id)) {
            group.current = id;
        }
        self.active_mut().activate(editor);
        // `OnToolChanged`: the new tool's hint replaces any message, and the cursor and brush preview change.
        editor.set_status(None);
        editor.panels_changed();
        editor.invalidate_overlay();
        self.revision += 1;
    }

    /// Selects the tool bound to a key; pressing the key again cycles through the tools sharing it.
    pub fn handle_shortcut(&mut self, editor: &mut Editor, key: Key, modifiers: Modifiers) -> bool {
        if modifiers != Modifiers::NONE && modifiers != Modifiers::SHIFT {
            return false;
        }
        let Key::Letter(letter) = key else { return false };
        let matches: Vec<ToolId> = self.all().filter(|t| t.shortcut() == letter).collect();
        if matches.is_empty() {
            return false;
        }
        let next = match matches.iter().position(|&t| t == self.active) {
            Some(i) => matches[(i + 1) % matches.len()],
            None => matches[0],
        };
        self.select(editor, next);
        true
    }

    /// Makes another view (or none) the active one, as `ActivateView`.
    pub fn activate_view(&mut self, editor: &mut Editor, index: Option<usize>) {
        if editor.active_index() == index {
            return;
        }
        editor.commit_floating();
        editor.stop_playback();
        self.active_mut().deactivate(editor);
        editor.set_active_view(index);
        self.active_mut().activate(editor);
    }

    /// Opens a sprite in a new view and activates it (`OpenSprite`).
    pub fn open_sprite(&mut self, editor: &mut Editor, sprite: crate::sprite::Sprite, history_name: Option<&str>) {
        let index = editor.add_sprite(sprite, history_name);
        self.activate_view(editor, Some(index));
    }

    /// Closes a view after any save question was answered (the rest of `CloseViewAsync`).
    pub fn close_view(&mut self, editor: &mut Editor, index: usize) {
        if editor.active_index() == Some(index) {
            editor.commit_floating();
            editor.stop_playback();
        }
        if let Some(next) = editor.remove_view(index) {
            match next {
                Some(next) => {
                    // The closed view was active: the editor has none now, so this always activates `next`.
                    self.activate_view(editor, Some(next));
                }
                None => editor.set_active_view(None),
            }
        }
    }

    /// Places an image as floating pixels and switches to the Move tool (`PasteFloating`).
    pub fn paste_floating(&mut self, editor: &mut Editor, image: crate::buffer::PixelBuffer, x: i32, y: i32, history_name: &str) {
        if editor.paste_floating_image(image, x, y, history_name) {
            self.select(editor, ToolId::Move);
            editor.panels_changed();
        }
    }

    /// Resets the tools after undo, redo or a jump in the history (`AfterHistoryChange`). The canvas aborts its own
    /// stroke first.
    pub fn after_history_change(&mut self, editor: &mut Editor) {
        editor.drop_floating();
        let tool = self.active_mut();
        tool.cancel(editor);
        tool.activate(editor);
        editor.invalidate_canvas(None);
        editor.panels_changed();
    }
}

/// Makes a fresh tool.
pub fn create(id: ToolId) -> Box<dyn Tool> {
    match id {
        ToolId::Move => Box::new(MoveTool::default()),
        ToolId::RectSelect => Box::new(RectSelectTool::default()),
        ToolId::EllipseSelect => Box::new(EllipseSelectTool::default()),
        ToolId::Lasso => Box::new(LassoTool::default()),
        ToolId::PolygonLasso => Box::new(PolygonLassoTool::default()),
        ToolId::MagicWand => Box::new(MagicWandTool),
        ToolId::Pencil => Box::new(PencilTool::default()),
        ToolId::Spray => Box::new(SprayTool::default()),
        ToolId::Eraser => Box::new(EraserTool::default()),
        ToolId::Shade => Box::new(ShadeTool::default()),
        ToolId::ColorReplace => Box::new(ColorReplaceTool::default()),
        ToolId::Bucket => Box::new(BucketTool::default()),
        ToolId::Gradient => Box::new(GradientTool::default()),
        ToolId::Eyedropper => Box::new(EyedropperTool),
        ToolId::Line => Box::new(LineTool::default()),
        ToolId::Curve => Box::new(CurveTool::default()),
        ToolId::Rectangle => Box::new(RectangleTool::default()),
        ToolId::Ellipse => Box::new(EllipseTool::default()),
        ToolId::Contour => Box::new(ContourTool::default()),
        ToolId::Text => Box::new(TextTool),
        ToolId::Slice => Box::new(SliceTool::default()),
        ToolId::TileStamp => Box::new(TileStampTool::default()),
        ToolId::Hand => Box::new(HandTool::default()),
        ToolId::Zoom => Box::new(ZoomTool),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::EditorSettings;

    #[test]
    fn angles_snap_to_clean_pixel_lines() {
        let o = PointI::new(0, 0);
        assert_eq!(constrain_angle(o, PointI::new(10, 1)), PointI::new(10, 0));
        assert_eq!(constrain_angle(o, PointI::new(10, 4)), PointI::new(10, 5));
        assert_eq!(constrain_angle(o, PointI::new(-7, 6)), PointI::new(-7, 7));
        assert_eq!(constrain_angle(o, PointI::new(3, -8)), PointI::new(4, -8));
        assert_eq!(constrain_angle(o, PointI::new(1, 10)), PointI::new(0, 10));
        assert_eq!(constrain_angle(o, o), o);
        assert_eq!(constrain_square(o, PointI::new(-3, 5)), PointI::new(-5, 5));
    }

    #[test]
    fn shortcuts_cycle_through_tools_sharing_a_letter() {
        let mut e = Editor::new(EditorSettings::default());
        let mut tools = ToolManager::new();
        assert_eq!(tools.active_id(), ToolId::Pencil);
        assert!(tools.handle_shortcut(&mut e, Key::Letter('U'), Modifiers::NONE));
        assert_eq!(tools.active_id(), ToolId::Rectangle);
        assert!(tools.handle_shortcut(&mut e, Key::Letter('U'), Modifiers::SHIFT));
        assert_eq!(tools.active_id(), ToolId::Ellipse);
        tools.handle_shortcut(&mut e, Key::Letter('U'), Modifiers::NONE);
        tools.handle_shortcut(&mut e, Key::Letter('U'), Modifiers::NONE);
        assert_eq!(tools.active_id(), ToolId::Rectangle);
        assert_eq!(tools.group_of(ToolId::Ellipse).current, ToolId::Rectangle);
        assert!(!tools.handle_shortcut(&mut e, Key::Letter('U'), Modifiers { control: true, ..Modifiers::NONE }));
        assert!(!tools.handle_shortcut(&mut e, Key::Letter('U'), Modifiers { meta: true, ..Modifiers::NONE }));
        assert!(!tools.handle_shortcut(&mut e, Key::Letter('X'), Modifiers::NONE));
        assert!(!tools.handle_shortcut(&mut e, Key::Enter, Modifiers::NONE));
        assert_eq!(ToolId::ALL.len(), tools.all().count());
    }

    #[test]
    fn guides_pull_points_within_six_screen_pixels() {
        let mut e = Editor::new(EditorSettings::default());
        let mut tools = ToolManager::new();
        tools.open_sprite(&mut e, crate::sprite::Sprite::create(32, 32, "t", "Layer 1", 0), None);
        e.settings.show_rulers = true;
        let view = e.view_mut().unwrap();
        view.zoom_to(2.0, (0.0, 0.0));
        view.guides.push(crate::view::Guide { vertical: true, position: 10 });
        view.guides.push(crate::view::Guide { vertical: true, position: 12 });
        view.guides.push(crate::view::Guide { vertical: false, position: 20 });
        // Reach is 3 sprite pixels at 2x; 11 is as near to 10 as to 12 and takes the first.
        assert_eq!(snap_to_grid(&e, PointI::new(11, 16)), PointI::new(10, 16));
        assert_eq!(snap_to_grid(&e, PointI::new(15, 17)), PointI::new(12, 20));
        assert_eq!(snap_to_grid(&e, PointI::new(16, 25)), PointI::new(16, 25));
        e.settings.snap_to_grid = true;
        e.settings.grid_width = 8;
        // 13 / 8 = 1.625 → 16, then no guide within 3 of 16 (12 is 4 away).
        assert_eq!(snap_to_grid(&e, PointI::new(13, 3)), PointI::new(16, 0));
    }
}

/// What the harness can't see: the C# overlays draw straight onto the canvas, so they are checked here by hand
/// against `DrawOverlay` in each tool.
#[cfg(test)]
mod overlay_tests {
    use super::*;
    use crate::editor::EditorRequest;
    use crate::settings::EditorSettings;
    use crate::sprite::Sprite;

    fn open(w: i32, h: i32) -> (Editor, ToolManager) {
        let mut e = Editor::new(EditorSettings::default());
        let mut tools = ToolManager::new();
        tools.open_sprite(&mut e, Sprite::create(w, h, "t", "Layer 1", 0), None);
        (e, tools)
    }

    fn p(fx: f64, fy: f64) -> ToolPointer {
        ToolPointer::at(fx, fy, false, Modifiers::NONE)
    }

    fn overlays(e: &Editor, tools: &ToolManager) -> Vec<Overlay> {
        let mut out = Vec::new();
        tools.active().overlay(e, &mut out);
        out
    }

    #[test]
    fn box_selection_outlines_while_dragging() {
        let (mut e, mut tools) = open(16, 16);
        tools.select(&mut e, ToolId::RectSelect);
        tools.active_mut().down(&mut e, p(1.4, 2.6));
        tools.active_mut().drag(&mut e, p(6.2, 5.5));
        assert_eq!(overlays(&e, &tools), [Overlay::RectOutline(RectI::new(1, 3, 6, 6))]);
        assert_eq!(e.status(), Some("5 \u{d7} 3 px"));
        tools.active_mut().up(&mut e, p(6.2, 5.5));
        assert!(overlays(&e, &tools).is_empty());
        tools.select(&mut e, ToolId::EllipseSelect);
        tools.active_mut().down(&mut e, p(0.0, 0.0));
        tools.active_mut().drag(&mut e, p(4.0, 4.0));
        assert_eq!(overlays(&e, &tools), [Overlay::EllipseOutline(RectI::new(0, 0, 4, 4))]);
    }

    #[test]
    fn polygon_lasso_previews_to_the_cursor() {
        let (mut e, mut tools) = open(16, 16);
        tools.select(&mut e, ToolId::PolygonLasso);
        tools.active_mut().down(&mut e, p(1.5, 1.5));
        tools.active_mut().hover(&mut e, ToolPointer::at(9.5, 2.5, false, Modifiers::SHIFT));
        assert_eq!(
            overlays(&e, &tools),
            [Overlay::PixelPath { points: vec![PointI::new(1, 1), PointI::new(9, 1)], closed: false }]
        );
        assert!(tools.active_mut().key_down(&mut e, Key::Escape, Modifiers::NONE));
        assert!(overlays(&e, &tools).is_empty());
        assert!(!tools.active_mut().key_down(&mut e, Key::Escape, Modifiers::NONE));
    }

    #[test]
    fn move_tool_draws_the_frame_rotation_handle_and_eight_handles() {
        let (mut e, mut tools) = open(16, 16);
        let layer = e.sprite().unwrap().active_layer().unwrap();
        e.sprite_mut().unwrap().get_writable(layer, 0).fill(0xFF00_00FF);
        e.view_mut().unwrap().zoom_to(2.0, (0.0, 0.0));
        tools.select(&mut e, ToolId::Move);
        assert_eq!(tools.active().cursor(), CursorKind::SizeAll);
        tools.active_mut().down(&mut e, p(3.0, 3.0));
        tools.active_mut().up(&mut e, p(3.0, 3.0));
        let out = overlays(&e, &tools);
        assert_eq!(out.len(), 4 + 1 + 1 + 8);
        assert_eq!(out[0], Overlay::Line { x0: 0.0, y0: 0.0, x1: 16.0, y1: 0.0 });
        // The rotation handle sits 22 screen pixels above the top edge.
        assert_eq!(out[5], Overlay::Handle { x: 8.0, y: -11.0, round: true });
        assert_eq!(out[6], Overlay::Handle { x: 0.0, y: 0.0, round: false });
    }

    #[test]
    fn slice_tool_shows_every_slice_when_slices_are_hidden() {
        let (mut e, mut tools) = open(16, 16);
        tools.select(&mut e, ToolId::Slice);
        for (a, b) in [((1.0, 1.0), (5.0, 5.0)), ((8.0, 8.0), (12.0, 12.0))] {
            tools.active_mut().down(&mut e, p(a.0, a.1));
            tools.active_mut().drag(&mut e, p(b.0, b.1));
            if a.0 == 8.0 {
                assert_eq!(overlays(&e, &tools), [Overlay::RectOutline(RectI::new(8, 8, 12, 12))]);
            }
            tools.active_mut().up(&mut e, p(b.0, b.1));
        }
        assert_eq!(overlays(&e, &tools), [Overlay::Slice { index: 1, selected: true }]);
        e.settings.show_slices = false;
        assert_eq!(
            overlays(&e, &tools),
            [Overlay::Slice { index: 0, selected: false }, Overlay::Slice { index: 1, selected: false }, Overlay::Slice { index: 1, selected: true }]
        );
        assert!(tools.active_mut().double_click(&mut e, p(9.0, 9.0)));
        let list = e.sprite().unwrap().slice_list_id();
        assert_eq!(e.take_requests(), [EditorRequest::SliceProperties { slice: 1, list }]);
        // Undo gives the sprite new slice objects: the tool finds its slice again by name while drawing.
        e.sprite_mut().unwrap().undo();
        e.sprite_mut().unwrap().redo();
        assert_eq!(tools.active().selected_slice(&e), None);
        let _ = overlays(&e, &tools);
        assert_eq!(tools.active().selected_slice(&e), Some(1));
    }

    #[test]
    fn a_lost_slice_opens_no_properties() {
        let (mut e, mut tools) = open(16, 16);
        tools.select(&mut e, ToolId::Slice);
        tools.active_mut().down(&mut e, p(1.0, 1.0));
        tools.active_mut().drag(&mut e, p(5.0, 5.0));
        tools.active_mut().up(&mut e, p(5.0, 5.0));
        e.sprite_mut().unwrap().undo();
        e.sprite_mut().unwrap().redo();
        // C# opens the dialog for the detached slice here (D073); the double-click is still taken.
        assert!(tools.active_mut().double_click(&mut e, p(2.0, 2.0)));
        assert!(e.take_requests().is_empty());
    }

    #[test]
    fn tile_stamp_outlines_the_cell_under_the_pointer() {
        let (mut e, mut tools) = open(16, 12);
        let layer = e.sprite().unwrap().active_layer().unwrap();
        e.sprite_mut().unwrap().pixel_layer_mut(layer).unwrap().tileset = Some(crate::layers::Tileset::new(4, 4));
        tools.select(&mut e, ToolId::TileStamp);
        tools.active_mut().hover(&mut e, p(5.5, 9.0));
        assert_eq!(overlays(&e, &tools), [Overlay::RectOutline(RectI::new(4, 8, 8, 12))]);
        tools.active_mut().hover(&mut e, p(5.5, 13.0));
        assert!(overlays(&e, &tools).is_empty());
        tools.active_mut().hover(&mut e, p(5.5, 9.0));
        tools.select(&mut e, ToolId::Pencil);
        tools.select(&mut e, ToolId::TileStamp);
        assert!(overlays(&e, &tools).is_empty());
    }

    #[test]
    fn gradient_previews_its_line_and_text_asks_for_a_dialog() {
        let (mut e, mut tools) = open(16, 16);
        tools.select(&mut e, ToolId::Gradient);
        tools.active_mut().down(&mut e, p(1.2, 1.8));
        tools.active_mut().drag(&mut e, p(9.9, 1.1));
        assert_eq!(overlays(&e, &tools), [Overlay::Line { x0: 1.5, y0: 1.5, x1: 9.5, y1: 1.5 }]);
        assert!(tools.active().preview_tip(&e).is_none());
        tools.active_mut().up(&mut e, p(9.9, 1.1));
        tools.select(&mut e, ToolId::Text);
        assert_eq!(tools.active().cursor(), CursorKind::IBeam);
        tools.active_mut().down(&mut e, p(3.5, 4.5));
        assert_eq!(e.take_requests(), [EditorRequest::TextDialog { x: 3, y: 4 }]);
        // The press made no history step of its own.
        assert_eq!(e.sprite().unwrap().history().count(), 2);
    }

    #[test]
    fn spray_ticks_only_while_held() {
        let (mut e, mut tools) = open(16, 16);
        tools.select(&mut e, ToolId::Spray);
        assert_eq!(tools.active().tick_interval(), None);
        tools.active_mut().down(&mut e, p(8.0, 8.0));
        assert_eq!(tools.active().tick_interval(), Some(40));
        assert!(tools.active().has_pending_edit());
        tools.active_mut().up(&mut e, p(8.0, 8.0));
        assert_eq!(tools.active().tick_interval(), None);
        assert_eq!(tools.active().preview_tip(&e).map(|t| t.len()), Some(crate::raster::brush_tip(16, true).len()));
    }
}
