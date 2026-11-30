//! The Pixel editor's look. Its window applies the Photo editor's theme (`PhotoEditorTheme.Apply`), so it shares
//! [`crate::photo_editor`]'s colours and metrics; what differs is here: its own literal colours (`UI/Ui.cs`), the
//! window's size, the start screen's layout (`UI/StartScreen.cs`), the canvas (`UI/CanvasView.cs`), the document tabs
//! and the status bar (`PixelEditorWindow.cs`).

/// `Ui.*` brushes that differ from the Photo editor theme's keys. The others (`Chrome`, `Deep`, `Gutter`, `Divider`,
/// `Hover`, `RowSelected`, `TextBrush`) are the theme's own values.
pub mod colors {
    use crate::Rgba8;

    /// `Ui.DimBrush`, which texts made with `Ui.Text(dim: true)` use; the `dim` style class is the theme's
    /// `TEXT_DIM`.
    pub const DIM_BRUSH: Rgba8 = Rgba8::rgb(0x9E9E9E);
    /// `Ui.Strip`.
    pub const STRIP: Rgba8 = Rgba8::rgb(0x282828);
    /// `StartScreen.CardHoverBrush`, `ThumbBrush` and its `Background`.
    pub const START_CARD_HOVER: Rgba8 = Rgba8::rgb(0x3E3E3E);
    pub const START_THUMB: Rgba8 = Rgba8::rgb(0x262626);
    pub const START_BACKGROUND: Rgba8 = Rgba8::rgb(0x282828);
    /// `CanvasView.Pasteboard`, around the sprite.
    pub const PASTEBOARD: Rgba8 = Rgba8::rgb(0x282828);
    /// The sprite's shadow (`Color.FromArgb(110, 0, 0, 0)`, 2 screen pixels around it).
    pub const SHADOW: Rgba8 = Rgba8 { r: 0, g: 0, b: 0, a: 110 };
    /// The pixel grid's pen (`Color.FromArgb(46, 0, 0, 0)`).
    pub const PIXEL_GRID: Rgba8 = Rgba8 { r: 0, g: 0, b: 0, a: 46 };
    /// A document tab that isn't the active one (`Color.FromRgb(0x2A, 0x2A, 0x2A)`).
    pub const TAB_INACTIVE: Rgba8 = Rgba8::rgb(0x2A2A2A);
    /// The tile grid of a tilemap layer (`Color.FromRgb(0xFF, 0x9F, 0x1C)` at 0.85).
    pub const TILE_GRID: Rgba8 = Rgba8 { r: 0xFF, g: 0x9F, b: 0x1C, a: 217 };
    /// The frame round the real sprite among its repeats in tiled mode (`Color.FromArgb(160, 255, 255, 255)`).
    pub const TILED_FRAME: Rgba8 = Rgba8 { r: 255, g: 255, b: 255, a: 160 };
    /// A guide (`Ruler.GuideBrush`).
    pub const GUIDE: Rgba8 = Rgba8::rgb(0x2ED4F0);
    /// The rulers (`Ruler`): the background, the sprite's extent, the ticks and numbers, the pointer marker.
    pub const RULER_BACKGROUND: Rgba8 = Rgba8::rgb(0x2B2B2B);
    pub const RULER_SPRITE: Rgba8 = Rgba8::rgb(0x363636);
    pub const RULER_TICK: Rgba8 = Rgba8::rgb(0x808080);
    pub const RULER_MARKER: Rgba8 = Rgba8::rgb(0xFFFFFF);
    /// A slice's name label text (`Brushes.White`).
    pub const SLICE_LABEL_TEXT: Rgba8 = Rgba8::rgb(0xFFFFFF);
    /// The command palette (`CommandPalette`): the dimmed window behind it, the selected row, the box's shadow
    /// (`0 10 28 0 #90000000`).
    pub const PALETTE_BACKDROP: Rgba8 = Rgba8 { r: 0, g: 0, b: 0, a: 60 };
    pub const PALETTE_SELECTED: Rgba8 = Rgba8::rgb(0x2F5D8C);
    pub const PALETTE_SHADOW: Rgba8 = Rgba8 { r: 0, g: 0, b: 0, a: 0x90 };
}

/// Sizes in DIPs.
pub mod metrics {
    /// The window's size before any remembered one, and its minimum.
    pub const WINDOW_WIDTH: f32 = 1400.0;
    pub const WINDOW_HEIGHT: f32 = 880.0;
    pub const WINDOW_MIN_WIDTH: f32 = 900.0;
    pub const WINDOW_MIN_HEIGHT: f32 = 600.0;
    /// The command palette's box: its width, its distance from the top, and the most its list grows before it scrolls.
    pub const PALETTE_WIDTH: f32 = 580.0;
    pub const PALETTE_TOP: f32 = 64.0;
    pub const PALETTE_LIST_MAX_HEIGHT: f32 = 400.0;
    /// The title bar's command palette button: a 14px icon, 6 right of it (`Ui.IconButton(..., 14)`).
    pub const SEARCH_ICON_SIZE: f32 = 14.0;
    pub const SEARCH_MARGIN_RIGHT: f32 = 6.0;
    /// The dock splitter and the timeline splitter (`GridSplitter`, `Width = 2`; Fluent's 6px minimum wins).
    pub const SPLITTER_SIZE: f32 = 6.0;
    /// The timeline row's height range and minimum (`Math.Clamp(TimelineHeight, 90, 600)`, `MinHeight = 80`).
    pub const TIMELINE_MIN_HEIGHT: f32 = 90.0;
    pub const TIMELINE_MAX_HEIGHT: f32 = 600.0;

    /// The start screen: 56 around, the action column 200 wide, 48 between the columns, at most 980 wide.
    pub const START_MARGIN: f32 = 56.0;
    pub const START_ACTIONS_WIDTH: f32 = 200.0;
    pub const START_COLUMN_GAP: f32 = 48.0;
    pub const START_MAX_WIDTH: f32 = 980.0;
    /// The recent file rows: a 44px thumbnail, 6 padding, radius 3.
    pub const START_THUMB_SIZE: f32 = 44.0;

    /// The sprite's shadow reaches 2 screen pixels past it (`area.Inflate(2 / zoom)`).
    pub const SHADOW_SIZE: f32 = 2.0;
    /// A document tab (`RefreshTabs`): padding 12 left and 6 right, 1 between tabs, 8 between the text and the close
    /// button, a 2px accent line on top of the active one; the close button 16 square with a 10px icon, padded 3.
    pub const TAB_PADDING_LEFT: f32 = 12.0;
    pub const TAB_PADDING_RIGHT: f32 = 6.0;
    pub const TAB_GAP: f32 = 1.0;
    pub const TAB_SPACING: f32 = 8.0;
    pub const TAB_ACCENT: f32 = 2.0;
    pub const TAB_CLOSE_SIZE: f32 = 16.0;
    pub const TAB_CLOSE_ICON_SIZE: f32 = 10.0;
    /// The close button of a tab that isn't active (`Opacity = 0.6`).
    pub const TAB_CLOSE_INACTIVE_OPACITY: f32 = 0.6;
    /// The status bar (`statusBar`): the zoom box 54 by 18 with 4 padding across, then the sprite and pointer readouts
    /// 10 in from each side (the pointer's at least 150 wide), 4 apart.
    pub const ZOOM_BOX_WIDTH: f32 = 54.0;
    pub const ZOOM_BOX_HEIGHT: f32 = 18.0;
    pub const ZOOM_BOX_PADDING_X: f32 = 4.0;
    pub const STATUS_INFO_MARGIN_X: f32 = 10.0;
    pub const CURSOR_INFO_MIN_WIDTH: f32 = 150.0;
    pub const STATUS_SPACING: f32 = 4.0;
    /// The rulers' thickness (`Ruler.Thickness`) and their numbers' size.
    pub const RULER_SIZE: f32 = 18.0;
    pub const RULER_LABEL_SIZE: f32 = 9.0;
    /// A slice's name label: 10px text, 3 in from the sides and 1 down, 2 above the slice.
    pub const SLICE_LABEL_SIZE: f32 = 10.0;
}
