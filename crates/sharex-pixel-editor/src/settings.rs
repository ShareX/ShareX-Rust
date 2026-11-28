//! The Pixel editor's preferences, tool options and workspace layout (`UI/EditorSettings.cs`), with the C# defaults.
//! Reading and writing the settings file comes with the window's settings (PE-05 part 9); the tools only read and
//! change the values.

use crate::export::SheetLayout;
use crate::painter::{BrushPattern, DitherMode, Ink, SymmetryMode};
use crate::pixel_font;
use crate::selection::SelectionMode;

/// Which edges of the sprite wrap around while painting, for drawing tiling textures.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TiledMode {
    #[default]
    None,
    Horizontal,
    Vertical,
    Both,
}

impl TiledMode {
    pub fn horizontal(self) -> bool {
        matches!(self, TiledMode::Horizontal | TiledMode::Both)
    }

    pub fn vertical(self) -> bool {
        matches!(self, TiledMode::Vertical | TiledMode::Both)
    }
}

/// A group of panels in the dock (`DockGroupLayout`).
#[derive(Clone, Debug, PartialEq)]
pub struct DockGroupLayout {
    pub panels: Vec<String>,
    pub selected: Option<String>,
    pub collapsed: bool,
    pub height: f64,
}

impl Default for DockGroupLayout {
    fn default() -> Self {
        Self { panels: Vec::new(), selected: None, collapsed: false, height: 1.0 }
    }
}

/// `EditorSettings`, field for field. The window state (`WindowState`) is kept by the window.
#[derive(Clone, Debug, PartialEq)]
pub struct EditorSettings {
    // View
    pub show_pixel_grid: bool,
    pub pixel_grid_zoom: i32,
    pub show_grid: bool,
    pub show_rulers: bool,
    /// Painted colours snap to the nearest palette colour.
    pub lock_to_palette: bool,
    pub grid_width: i32,
    pub grid_height: i32,
    pub grid_color: String,
    pub snap_to_grid: bool,
    pub checker_size: i32,
    pub checker_color1: String,
    pub checker_color2: String,
    pub show_slices: bool,
    pub tiled: TiledMode,
    pub symmetry: SymmetryMode,
    pub onion_skin: bool,
    pub onion_previous: i32,
    pub onion_next: i32,
    pub onion_opacity: i32,
    pub onion_tint: bool,
    /// Onion skins show only frames of the tag the current frame is in.
    pub onion_tag_only: bool,
    /// Onion skins wrap around from the last frame to the first, as a looping animation does.
    pub onion_loop: bool,
    pub show_brush_preview: bool,

    // Tools
    pub brush_size: i32,
    pub brush_round: bool,
    pub ink: Ink,
    pub opacity: i32,
    pub pattern: BrushPattern,
    pub pixel_perfect: bool,
    pub eraser_size: i32,
    pub spray_radius: i32,
    pub spray_density: i32,
    pub fill_tolerance: i32,
    pub fill_contiguous: bool,
    pub fill_diagonal: bool,
    pub fill_all_layers: bool,
    pub shape_filled: bool,
    pub gradient_radial: bool,
    pub gradient_dither: DitherMode,
    pub gradient_to_transparent: bool,
    pub selection_mode: SelectionMode,
    pub wand_tolerance: i32,
    pub wand_contiguous: bool,
    pub wand_all_layers: bool,
    pub eyedropper_all_layers: bool,
    pub text_font: String,
    pub text_size: i32,
    pub text_bold: bool,
    pub text_italic: bool,
    pub text_antialias: bool,

    // Animation
    pub loop_playback: bool,
    pub play_tag_only: bool,
    pub timeline_cell_size: i32,
    /// Cels show a small picture of their pixels instead of a dot.
    pub timeline_thumbnails: bool,
    pub preview_zoom: i32,

    // Documents
    /// Brushes made from selections, each written as space-separated `x,y` offsets.
    pub brushes: Vec<String>,
    /// Colours painted with most recently, newest first.
    pub recent_colors: Vec<u32>,
    pub foreground: String,
    pub background: String,
    pub new_width: i32,
    pub new_height: i32,
    pub new_transparent: bool,
    pub new_frames: i32,
    pub new_palette: String,
    pub recent_files: Vec<String>,
    /// Painting on a tile of a tilemap layer changes that tile everywhere it is used, instead of giving the cell a
    /// tile of its own.
    pub tile_edits_shared: bool,
    /// Rotating moved pixels by angles other than right angles smooths their edges.
    pub smooth_rotation: bool,
    /// Minutes between recovery copies of sprites with unsaved changes; 0 turns them off.
    pub auto_save_minutes: i32,
    /// Command palette entries run most recently, newest first.
    pub recent_commands: Vec<String>,
    pub history_states: i32,
    pub export_format: String,
    pub export_scale: i32,
    pub export_smooth_scale: bool,
    /// 0 writes one file, 1 one file per layer, 2 one file per tag.
    pub export_split: i32,
    pub sheet_layout: SheetLayout,
    pub sheet_columns: i32,
    pub sheet_padding: i32,
    pub sheet_spacing: i32,
    pub sheet_metadata: bool,
    pub sheet_trim: bool,
    pub sheet_merge_duplicates: bool,

    // Workspace
    /// Command id to shortcut text, for shortcuts the user changed.
    pub shortcuts: Vec<(String, String)>,
    pub panels: Vec<DockGroupLayout>,
    pub right_dock_width: f64,
    pub timeline_height: f64,
    pub right_dock_visible: bool,
    pub timeline_visible: bool,
    pub toolbar_visible: bool,
    pub toolbar_two_columns: bool,
    pub options_visible: bool,
    pub remember_window_state: bool,
}

impl EditorSettings {
    pub const MAX_RECENT_COLORS: usize = 16;
}

impl Default for EditorSettings {
    fn default() -> Self {
        Self {
            show_pixel_grid: true,
            pixel_grid_zoom: 8,
            show_grid: false,
            show_rulers: false,
            lock_to_palette: false,
            grid_width: 16,
            grid_height: 16,
            grid_color: "#00A0FF".into(),
            snap_to_grid: false,
            checker_size: 8,
            checker_color1: "#8C8C8C".into(),
            checker_color2: "#A6A6A6".into(),
            show_slices: true,
            tiled: TiledMode::None,
            symmetry: SymmetryMode::None,
            onion_skin: false,
            onion_previous: 1,
            onion_next: 1,
            onion_opacity: 45,
            onion_tint: true,
            onion_tag_only: false,
            onion_loop: false,
            show_brush_preview: true,
            brush_size: 1,
            brush_round: true,
            ink: Ink::Normal,
            opacity: 100,
            pattern: BrushPattern::Solid,
            pixel_perfect: true,
            eraser_size: 1,
            spray_radius: 8,
            spray_density: 20,
            fill_tolerance: 0,
            fill_contiguous: true,
            fill_diagonal: false,
            fill_all_layers: false,
            shape_filled: false,
            gradient_radial: false,
            gradient_dither: DitherMode::Bayer4,
            gradient_to_transparent: false,
            selection_mode: SelectionMode::Replace,
            wand_tolerance: 0,
            wand_contiguous: true,
            wand_all_layers: false,
            eyedropper_all_layers: true,
            text_font: pixel_font::BUILT_IN_NAME.into(),
            text_size: 12,
            text_bold: false,
            text_italic: false,
            text_antialias: false,
            loop_playback: true,
            play_tag_only: true,
            timeline_cell_size: 24,
            timeline_thumbnails: true,
            preview_zoom: 0,
            brushes: Vec::new(),
            recent_colors: Vec::new(),
            foreground: "#000000".into(),
            background: "#FFFFFF".into(),
            new_width: 32,
            new_height: 32,
            new_transparent: true,
            new_frames: 1,
            new_palette: String::new(),
            recent_files: Vec::new(),
            tile_edits_shared: true,
            smooth_rotation: true,
            auto_save_minutes: 2,
            recent_commands: Vec::new(),
            history_states: 100,
            export_format: ".png".into(),
            export_scale: 1,
            export_smooth_scale: false,
            export_split: 0,
            sheet_layout: SheetLayout::Horizontal,
            sheet_columns: 8,
            sheet_padding: 0,
            sheet_spacing: 0,
            sheet_metadata: true,
            sheet_trim: false,
            sheet_merge_duplicates: false,
            shortcuts: Vec::new(),
            panels: Vec::new(),
            right_dock_width: 290.0,
            timeline_height: 196.0,
            right_dock_visible: true,
            timeline_visible: true,
            toolbar_visible: true,
            toolbar_two_columns: false,
            options_visible: true,
            remember_window_state: true,
        }
    }
}
