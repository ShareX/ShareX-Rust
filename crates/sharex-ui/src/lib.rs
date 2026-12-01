//! ShareX UI building blocks for GPUI: the theme global, icons, and controls styled like the Avalonia
//! ShareX controls (`ShareX.Avalonia/Theming/ControlStyles.axaml`).

pub mod a11y;
pub mod auto_complete;
pub mod code_menu;
pub mod color_picker;
pub mod combo;
pub mod date_picker;
pub mod controls;
pub mod cursor;
pub mod dismiss;
pub mod dialog;
pub mod drop_target;
pub mod edit_combo;
pub mod escape;
pub mod fields;
pub mod file_drag;
pub mod flyout;
pub mod focus;
pub mod form;
pub mod list_item;
pub mod numeric;
pub mod progress;
pub mod settings;
mod settings_nav;
pub mod size_to_content;
pub mod slider;
pub mod tool_grid;
pub mod hairline;
pub mod icon;
pub mod menu;
pub mod message_box;
pub mod rounded_text;
pub mod save_dialog;
pub mod scroll_bar;
pub mod selectable_text;
pub mod text_area;
pub mod text_menu;
pub mod tooltip;
pub mod vector;
pub mod wheel;
pub mod window_place;
mod sys;

pub use sys::{application, file_thumbnail, native, set_min_size, FILE_THUMBNAILS};

pub use icon::{icon, Icon};

use gpui::{App, Global, Hsla, Rgba};
use sharex_icons::IconPack;
use sharex_theme::{Density, Palette, Rgba8, ThemeKind};

/// The current theme, as a GPUI global.
#[derive(Clone, Debug)]
pub struct Theme {
    pub palette: Palette,
    pub icon_pack: IconPack,
    /// The `ShareX.Density.*` values for the configured spacing (`ThemeManager.ApplySpacing`). Views read their
    /// spacing from here instead of hard-coding the default.
    pub density: Density,
    /// The UI font family: Segoe UI where available, otherwise Inter.
    pub font_family: &'static str,
    /// The font's natural line spacing relative to its size, which Avalonia uses for `TextBlock` lines
    /// (Segoe UI: (2210 + 514) / 2048; Inter: 1.21).
    pub line_height: f32,
    /// The font of text that is not a `TextBlock`: text boxes and the string content of buttons, check boxes, combo
    /// boxes and menu items, which Avalonia's `ContentPresenter` and `TextPresenter` draw in the application's default
    /// font (Inter, `WithInterFont`), not in `ShareX.FontFamily.Default`.
    pub content_font_family: &'static str,
    /// The line spacing of `content_font_family`.
    pub content_line_height: f32,
    /// `ShareX.FontSize.Default`: the size of text in ShareX's global `TextBlock` style, which no window overrides but
    /// the Photo editor.
    pub font_size: f32,
    /// `ThemeOptions.AlwaysExpandScrollBars`: scroll bars stay expanded beside the content instead of a thin line
    /// over it that expands on hover (`scroll_bar`).
    pub always_expand_scroll_bars: bool,
}

impl Global for Theme {}

impl Theme {
    pub fn new(kind: ThemeKind) -> Self {
        let font_family = default_font_family();
        let line_height = if font_family == "Segoe UI" { 2724.0 / 2048.0 } else { 1.21 };
        Self {
            palette: Palette::get(kind),
            icon_pack: IconPack::Modern,
            density: Density::default(),
            font_family,
            line_height,
            content_font_family: fonts::INTER,
            content_line_height: fonts::INTER_LINE_HEIGHT,
            font_size: 13.0,
            always_expand_scroll_bars: false,
        }
    }

    pub fn get(cx: &App) -> &Theme {
        cx.global::<Theme>()
    }

    pub fn init(cx: &mut App, kind: ThemeKind) {
        fonts::load(cx);
        focus::init(cx);
        date_picker::init(cx);
        cx.set_global(Theme::new(kind));
    }
}

/// Whether the pointer has left `window` without GPUI sending a `MouseExitEvent`: Windows only clears its hovered flag
/// on `WM_MOUSELEAVE`, so a view that tracks the pointer checks this when it renders.
pub fn pointer_left_window(window: &gpui::Window) -> bool {
    sys::pointer_left_window(window)
}

/// `v` rounded to whole device pixels at `scale` device pixels a pixel, as Avalonia's layout rounding does
/// (`Math.Round`: halves to even).
pub(crate) fn layout_round(v: f32, scale: f32) -> f32 {
    (v * scale).round_ties_even() / scale
}

/// The bundled fonts.
pub mod fonts {
    use gpui::App;
    use std::borrow::Cow;

    /// Inter as `Avalonia.Fonts.Inter` 12.1.6 ships it (the reference's default font, version 3.019), under the SIL
    /// Open Font License (`assets/fonts/Inter-LICENSE.txt`). The reference reaches the Regular, SemiBold and Bold
    /// faces: Avalonia files each face under its typographic family name as well (name ID 16, "Inter" in all of
    /// them), so SemiBold text in Inter is drawn with the real SemiBold face, at its own widths (#575; the label of
    /// a plain `CheckBox`, a `ToggleSwitch` header, a `Button.primary`). Thin, Light and Medium are never asked for.
    pub const INTER: &str = "Inter";
    /// Inter's line spacing relative to its size: (ascender 1984 + descender 494) / 2048.
    pub const INTER_LINE_HEIGHT: f32 = 2478.0 / 2048.0;

    /// The font files of [`INTER`] (Regular, SemiBold and Bold), also for text drawn outside GPUI (the Stats
    /// window's snapshot).
    pub static FILES: [&[u8]; 3] = [
        include_bytes!("../assets/fonts/Inter-Regular.ttf"),
        include_bytes!("../assets/fonts/Inter-SemiBold.ttf"),
        include_bytes!("../assets/fonts/Inter-Bold.ttf"),
    ];

    struct Loaded;
    impl gpui::Global for Loaded {}

    /// Adds the bundled fonts to the text system, once.
    pub fn load(cx: &mut App) {
        if cx.has_global::<Loaded>() {
            return;
        }
        if let Err(e) = cx.text_system().add_fonts(FILES.iter().map(|f| Cow::Borrowed(*f)).collect()) {
            log::error!("loading the bundled fonts failed: {e:#}");
        }
        cx.set_global(Loaded);
    }
}

/// `ShareX.FontFamily.Default`: `Segoe UI, Inter`.
fn default_font_family() -> &'static str {
    if cfg!(target_os = "windows") { "Segoe UI" } else { "Inter" }
}

/// Text drawn like Avalonia's `ContentPresenter` and `TextPresenter` draw it: in Inter with Inter's line spacing
/// (text boxes and the string content of buttons, check boxes and combo boxes).
pub fn content_text<E: gpui::Styled>(element: E) -> E {
    element.font_family(fonts::INTER).line_height(gpui::relative(fonts::INTER_LINE_HEIGHT))
}

/// Converts a theme color to a GPUI color.
pub fn rgba8(c: Rgba8) -> Rgba {
    Rgba { r: c.r as f32 / 255.0, g: c.g as f32 / 255.0, b: c.b as f32 / 255.0, a: c.a as f32 / 255.0 }
}

pub fn hsla(c: Rgba8) -> Hsla {
    rgba8(c).into()
}

/// `ShareX.Brush.Accent`: the accent gradient from the top-left to the bottom-right corner.
pub fn accent_gradient(p: &Palette) -> gpui::Background {
    gpui::linear_gradient(135.0, gpui::linear_color_stop(hsla(p.accent_start), 0.0), gpui::linear_color_stop(hsla(p.accent_end), 1.0))
        .color_space(gpui::ColorSpace::Srgb)
}
