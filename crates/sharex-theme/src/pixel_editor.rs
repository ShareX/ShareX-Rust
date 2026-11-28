//! The Pixel editor's look. Its window applies the Photo editor's theme (`PhotoEditorTheme.Apply`), so it shares
//! [`crate::photo_editor`]'s colours and metrics; what differs is here: its own literal colours (`UI/Ui.cs`), the
//! window's size and the start screen's layout (`UI/StartScreen.cs`).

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
}

/// Sizes in DIPs.
pub mod metrics {
    /// The window's size before any remembered one, and its minimum.
    pub const WINDOW_WIDTH: f32 = 1400.0;
    pub const WINDOW_HEIGHT: f32 = 880.0;
    pub const WINDOW_MIN_WIDTH: f32 = 900.0;
    pub const WINDOW_MIN_HEIGHT: f32 = 600.0;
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
}
