//! The Pixel editor's preferences, tool options and workspace layout (`UI/EditorSettings.cs`), with the C# defaults.
//! They serialize with the C# property names (System.Text.Json's defaults with enums as strings), so either app reads
//! what the other wrote; the window crate keeps them in `PixelEditor.json` with the window state.

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::export::SheetLayout;
use crate::painter::{BrushPattern, DitherMode, Ink, SymmetryMode};
use crate::pixel_font;
use crate::selection::SelectionMode;

/// Which edges of the sprite wrap around while painting, for drawing tiling textures.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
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
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct DockGroupLayout {
    #[serde(deserialize_with = "strings")]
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

/// A `null` in the file reads as the default (`RecentFiles ??= []` and the other `??=` of `Normalize`).
fn nullable<'de, D: Deserializer<'de>, T: Deserialize<'de> + Default>(d: D) -> Result<T, D::Error> {
    Ok(Option::<T>::deserialize(d)?.unwrap_or_default())
}

/// A list of strings, `null` read as empty and `null` items dropped (C# keeps them, and every use of them skips a
/// null: `File.Exists(null)` is false).
fn strings<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<String>, D::Error> {
    Ok(Option::<Vec<Option<String>>>::deserialize(d)?.unwrap_or_default().into_iter().flatten().collect())
}

/// An enum as `JsonStringEnumConverter` reads it: its number (a JSON number, or a string that is only the number),
/// or a comma-separated list of names in any case, whose values are OR-ed (`"Horizontal, Vertical"` is `Both`), with
/// at most one trailing comma. Numbers inside a list, empty entries and numbers outside `Int32` fail as in C#; a value
/// past the last one reads as the default, where C# would keep an undefined value.
trait NamedEnum: Sized + Default + Copy + 'static {
    const VALUES: &'static [(&'static str, Self)];
}

fn named<'de, D: Deserializer<'de>, T: NamedEnum>(d: D) -> Result<T, D::Error> {
    use serde::de::Error;
    let by_value = |v: i32| usize::try_from(v).ok().and_then(|i| T::VALUES.get(i)).map_or(T::default(), |v| v.1);
    // The values are the declaration order, as the C# enums number them.
    let name_value = |part: &str| -> Option<i32> {
        let part = part.trim();
        T::VALUES.iter().position(|v| v.0 == part).or_else(|| T::VALUES.iter().position(|v| v.0.eq_ignore_ascii_case(part))).map(|i| i as i32)
    };
    match serde_json::Value::deserialize(d)? {
        serde_json::Value::Number(n) => n.as_i64().and_then(|v| i32::try_from(v).ok()).map(by_value).ok_or_else(|| D::Error::custom("not an Int32 enum number")),
        serde_json::Value::String(text) => {
            if let Ok(number) = text.trim().parse::<i32>() {
                return Ok(by_value(number));
            }
            let list = text.trim();
            let list = list.strip_suffix(',').unwrap_or(list);
            let mut value = 0;
            for part in list.split(',') {
                value |= name_value(part).ok_or_else(|| D::Error::custom(format!("unknown enum value {text}")))?;
            }
            Ok(by_value(value))
        }
        other => Err(D::Error::custom(format!("not an enum value: {other}"))),
    }
}

macro_rules! named_enum {
    ($ty:ty: $($name:ident),+) => {
        impl NamedEnum for $ty {
            const VALUES: &'static [(&'static str, Self)] = &[$((stringify!($name), <$ty>::$name)),+];
        }
    };
}

named_enum!(TiledMode: None, Horizontal, Vertical, Both);
named_enum!(SymmetryMode: None, Horizontal, Vertical, Both);
named_enum!(Ink: Normal, Replace, LockAlpha, Behind, Erase, Lighten, Darken, ReplaceColor);
named_enum!(BrushPattern: Solid, Checker, Sparse, Dense, HorizontalLines, VerticalLines, Diagonal, Dots);
named_enum!(DitherMode: None, Bayer4, Bayer8);
named_enum!(SelectionMode: Replace, Add, Subtract, Intersect);
named_enum!(SheetLayout: Horizontal, Vertical, Grid, Packed);

/// `Panels.RemoveAll(p => p == null)`.
fn panel_groups<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<DockGroupLayout>, D::Error> {
    Ok(Option::<Vec<Option<DockGroupLayout>>>::deserialize(d)?.unwrap_or_default().into_iter().flatten().collect())
}

/// `Dictionary<string, string>`, an object in the file, kept in the order it was read. A `null` value stays: it takes
/// the command's shortcut away (`CommandRegistry.GetGesture` gives none for a null or blank one).
fn shortcuts_out<S: Serializer>(value: &[(String, Option<String>)], s: S) -> Result<S::Ok, S::Error> {
    use serde::ser::SerializeMap;
    let mut map = s.serialize_map(Some(value.len()))?;
    for (k, v) in value {
        map.serialize_entry(k, v)?;
    }
    map.end()
}

fn shortcuts_in<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<(String, Option<String>)>, D::Error> {
    struct Visitor;
    impl<'de> serde::de::Visitor<'de> for Visitor {
        type Value = Vec<(String, Option<String>)>;

        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("an object of strings, or null")
        }

        fn visit_unit<E>(self) -> Result<Self::Value, E> {
            Ok(Vec::new())
        }

        fn visit_none<E>(self) -> Result<Self::Value, E> {
            Ok(Vec::new())
        }

        fn visit_some<D2: Deserializer<'de>>(self, d: D2) -> Result<Self::Value, D2::Error> {
            d.deserialize_map(self)
        }

        fn visit_map<A: serde::de::MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
            let mut out: Vec<(String, Option<String>)> = Vec::new();
            while let Some((k, v)) = map.next_entry::<String, Option<String>>()? {
                // A repeated key keeps its place and the last value, as the dictionary's indexer does.
                match out.iter().position(|(key, _)| *key == k) {
                    Some(i) => out[i].1 = v,
                    None => out.push((k, v)),
                }
            }
            Ok(out)
        }
    }
    d.deserialize_option(Visitor)
}

/// `StringComparison.OrdinalIgnoreCase`'s key: each character mapped to its simple upper case on its own. Rust gives
/// the full mapping, which is one character for all but a few: those with no simple upper case keep themselves (`ß`
/// stays `ß`, where `to_uppercase` gives `SS`), and the Greek letters with a subscript iota take their title-case
/// letter (`ᾀ` is `ᾈ`). .NET's ordinal casing also leaves non-ASCII letters that would become ASCII alone (the
/// dotless `ı`, the long `ſ`).
fn ordinal_upper(text: &str) -> String {
    text.chars()
        .map(|c| {
            if let Some(title) = iota_subscript_upper(c) {
                return title;
            }
            if newer_than_dotnet_casing(c) {
                return c;
            }
            let mut upper = c.to_uppercase();
            match (upper.next(), upper.next()) {
                (Some(u), None) if c.is_ascii() || !u.is_ascii() => u,
                _ => c,
            }
        })
        .collect()
}

/// Small letters whose upper-case pair Rust's Unicode tables have and .NET 11's ordinal casing table doesn't yet
/// (case pairs added in Unicode 16): .NET keeps them apart from their capitals. Measured by comparing every letter
/// [`ordinal_upper`] folds with `string.Equals(.., OrdinalIgnoreCase)` on .NET 11.0.100: these 33 differ, and .NET folds
/// nothing this doesn't. A newer Rust may add more; the test names two of them.
fn newer_than_dotnet_casing(c: char) -> bool {
    matches!(c as u32, 0x019B | 0x0264 | 0x1C8A | 0xA7CD | 0xA7CF | 0xA7D3 | 0xA7D5 | 0xA7DB | 0x16EBB..=0x16ED3)
}

/// The simple upper case of the Greek small letters with a subscript iota (`UnicodeData.txt`), whose full upper case
/// is two letters.
fn iota_subscript_upper(c: char) -> Option<char> {
    let u = c as u32;
    let mapped = match u {
        0x1F80..=0x1F87 | 0x1F90..=0x1F97 | 0x1FA0..=0x1FA7 => u + 8,
        0x1FB3 => 0x1FBC,
        0x1FC3 => 0x1FCC,
        0x1FF3 => 0x1FFC,
        _ => return None,
    };
    char::from_u32(mapped)
}

/// `EditorSettings`, field for field. The window state (`WindowState`) is kept by the window crate's settings file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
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
    #[serde(deserialize_with = "nullable")]
    pub grid_color: String,
    pub snap_to_grid: bool,
    pub checker_size: i32,
    #[serde(deserialize_with = "nullable")]
    pub checker_color1: String,
    #[serde(deserialize_with = "nullable")]
    pub checker_color2: String,
    pub show_slices: bool,
    #[serde(deserialize_with = "named")]
    pub tiled: TiledMode,
    #[serde(deserialize_with = "named")]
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
    #[serde(deserialize_with = "named")]
    pub ink: Ink,
    pub opacity: i32,
    #[serde(deserialize_with = "named")]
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
    #[serde(deserialize_with = "named")]
    pub gradient_dither: DitherMode,
    pub gradient_to_transparent: bool,
    #[serde(deserialize_with = "named")]
    pub selection_mode: SelectionMode,
    pub wand_tolerance: i32,
    pub wand_contiguous: bool,
    pub wand_all_layers: bool,
    pub eyedropper_all_layers: bool,
    #[serde(deserialize_with = "nullable")]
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
    #[serde(deserialize_with = "strings")]
    pub brushes: Vec<String>,
    /// Colours painted with most recently, newest first.
    #[serde(deserialize_with = "nullable")]
    pub recent_colors: Vec<u32>,
    #[serde(deserialize_with = "nullable")]
    pub foreground: String,
    #[serde(deserialize_with = "nullable")]
    pub background: String,
    pub new_width: i32,
    pub new_height: i32,
    pub new_transparent: bool,
    pub new_frames: i32,
    #[serde(deserialize_with = "nullable")]
    pub new_palette: String,
    #[serde(deserialize_with = "strings")]
    pub recent_files: Vec<String>,
    /// Painting on a tile of a tilemap layer changes that tile everywhere it is used, instead of giving the cell a
    /// tile of its own.
    pub tile_edits_shared: bool,
    /// Rotating moved pixels by angles other than right angles smooths their edges.
    pub smooth_rotation: bool,
    /// Minutes between recovery copies of sprites with unsaved changes; 0 turns them off.
    pub auto_save_minutes: i32,
    /// Command palette entries run most recently, newest first.
    #[serde(deserialize_with = "strings")]
    pub recent_commands: Vec<String>,
    pub history_states: i32,
    #[serde(deserialize_with = "nullable")]
    pub export_format: String,
    pub export_scale: i32,
    pub export_smooth_scale: bool,
    /// 0 writes one file, 1 one file per layer, 2 one file per tag.
    pub export_split: i32,
    #[serde(deserialize_with = "named")]
    pub sheet_layout: SheetLayout,
    pub sheet_columns: i32,
    pub sheet_padding: i32,
    pub sheet_spacing: i32,
    pub sheet_metadata: bool,
    pub sheet_trim: bool,
    pub sheet_merge_duplicates: bool,

    // Workspace
    /// Command id to shortcut text, for shortcuts the user changed; `None` (or blank) takes the shortcut away.
    #[serde(serialize_with = "shortcuts_out", deserialize_with = "shortcuts_in")]
    pub shortcuts: Vec<(String, Option<String>)>,
    #[serde(deserialize_with = "panel_groups")]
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

    /// Replaces missing or out-of-range values read from a hand-edited or older settings file (`Normalize`). The
    /// `??=` of the C# code are the `null` handling of the deserializer.
    pub fn normalize(&mut self) {
        self.auto_save_minutes = self.auto_save_minutes.clamp(0, 60);
        self.brush_size = self.brush_size.clamp(1, 64);
        self.eraser_size = self.eraser_size.clamp(1, 64);
        self.opacity = self.opacity.clamp(1, 100);
        self.grid_width = self.grid_width.clamp(1, 1024);
        self.grid_height = self.grid_height.clamp(1, 1024);
        self.checker_size = self.checker_size.clamp(1, 64);
        self.pixel_grid_zoom = self.pixel_grid_zoom.clamp(2, 64);
        self.onion_previous = self.onion_previous.clamp(0, 5);
        self.onion_next = self.onion_next.clamp(0, 5);
        self.onion_opacity = self.onion_opacity.clamp(5, 100);
        self.history_states = self.history_states.clamp(10, 1000);
        self.new_width = self.new_width.clamp(1, crate::sprite::Sprite::MAX_SIZE);
        self.new_height = self.new_height.clamp(1, crate::sprite::Sprite::MAX_SIZE);
        self.export_scale = self.export_scale.clamp(1, 64);
        self.timeline_cell_size = self.timeline_cell_size.clamp(16, 48);
        self.text_size = self.text_size.clamp(4, 256);
        // C#'s `!(x >= 0)` is true for NaN too.
        if self.right_dock_width.is_nan() || self.right_dock_width < 0.0 {
            self.right_dock_width = 290.0;
        }
        if self.timeline_height.is_nan() || self.timeline_height < 0.0 {
            self.timeline_height = 196.0;
        }
        if self.export_format.is_empty() {
            self.export_format = ".png".into();
        }
        if self.text_font.is_empty() {
            self.text_font = pixel_font::BUILT_IN_NAME.into();
        }
    }

    /// `AddRecentFile`: moves a path to the front (compared without case), keeping 15.
    pub fn add_recent_file(&mut self, path: &str) {
        let key = ordinal_upper(path);
        self.recent_files.retain(|p| ordinal_upper(p) != key);
        self.recent_files.insert(0, path.to_owned());
        self.recent_files.truncate(15);
    }

    /// `ParseColor`: a `#RRGGBB(AA)` colour, or `fallback`. A `null` colour in the file reads as `""` and is written
    /// back so (C# writes `null`); both parse to the fallback.
    pub fn parse_color(text: &str, fallback: u32) -> u32 {
        crate::argb::try_parse_hex(text).unwrap_or(fallback)
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_and_writes_the_csharp_names() {
        let json = r#"{"ShowPixelGrid":false,"BrushSize":200,"Ink":"LockAlpha","Tiled":"Both","SheetLayout":"Packed",
            "SelectionMode":"Intersect","GradientDither":"None","RecentColors":[4278190335],"RecentFiles":null,
            "Shortcuts":{"edit.undo":"Ctrl+Z","view.fit":"Ctrl+0","edit.undo":"Alt+Back"},"Panels":[null,{"Panels":null,"Height":2.5}],
            "RightDockWidth":-1,"TextFont":"","CheckerColor1":null,"Unknown":1}"#;
        let mut s: EditorSettings = serde_json::from_str(json).unwrap();
        s.normalize();
        assert!(!s.show_pixel_grid);
        assert_eq!(s.brush_size, 64);
        assert_eq!((s.ink, s.tiled, s.sheet_layout), (Ink::LockAlpha, TiledMode::Both, SheetLayout::Packed));
        assert_eq!((s.selection_mode, s.gradient_dither), (SelectionMode::Intersect, DitherMode::None));
        assert_eq!(s.recent_colors, [0xFF00_00FF]);
        assert!(s.recent_files.is_empty());
        assert_eq!(s.shortcuts, [("edit.undo".to_string(), Some("Alt+Back".to_string())), ("view.fit".to_string(), Some("Ctrl+0".to_string()))]);
        assert_eq!(s.panels, [DockGroupLayout { height: 2.5, ..DockGroupLayout::default() }]);
        assert_eq!(s.right_dock_width, 290.0);
        assert_eq!(s.text_font, pixel_font::BUILT_IN_NAME);
        assert_eq!(s.checker_color1, "");
        // Missing values keep the C# defaults.
        assert_eq!(s.timeline_height, 196.0);
        assert!(s.pixel_perfect);
        let written = serde_json::to_value(&s).unwrap();
        assert_eq!(written["Ink"], "LockAlpha");
        assert_eq!(written["Shortcuts"]["view.fit"], "Ctrl+0");
        assert_eq!(written["CheckerColor2"], "#A6A6A6");
        assert_eq!(serde_json::from_value::<EditorSettings>(written).unwrap(), s);
    }

    #[test]
    fn enums_read_in_any_case_or_as_numbers_and_nulls_in_lists_are_dropped() {
        let json = r#"{"Ink":"lockalpha","Tiled":"Horizontal, vertical","Pattern":"7","SheetLayout":" grid ","Symmetry":99,
            "RecentFiles":["a",null,"b"],"Shortcuts":{"edit.undo":null,"view.fit":"Ctrl+0","edit.undo":"Ctrl+Y"}}"#;
        let s: EditorSettings = serde_json::from_str(json).unwrap();
        assert_eq!((s.ink, s.tiled, s.pattern, s.sheet_layout), (Ink::LockAlpha, TiledMode::Both, BrushPattern::Dots, SheetLayout::Grid));
        assert_eq!(s.symmetry, SymmetryMode::None);
        assert_eq!(s.recent_files, ["a", "b"]);
        // A null shortcut stays (it takes the shortcut away); a repeated key keeps its first place.
        assert_eq!(s.shortcuts, [("edit.undo".to_string(), Some("Ctrl+Y".to_string())), ("view.fit".to_string(), Some("Ctrl+0".to_string()))]);
        let unbound: EditorSettings = serde_json::from_str(r#"{"Shortcuts":{"edit.undo":null}}"#).unwrap();
        assert_eq!(unbound.shortcuts, [("edit.undo".to_string(), None)]);
        assert_eq!(serde_json::to_value(&unbound).unwrap()["Shortcuts"]["edit.undo"], serde_json::Value::Null);
        assert!(serde_json::from_str::<EditorSettings>(r#"{"Ink":"Sparkle"}"#).is_err());
        assert!(serde_json::from_str::<EditorSettings>(r#"{"Ink":4294967296}"#).is_err());
        // One trailing comma is allowed; numbers inside a list and empty entries aren't.
        let trailing: EditorSettings = serde_json::from_str(r#"{"Tiled":"Horizontal,"}"#).unwrap();
        assert_eq!(trailing.tiled, TiledMode::Horizontal);
        for bad in [r#"{"Tiled":"Horizontal, 2"}"#, r#"{"Tiled":"1, 2"}"#, r#"{"Tiled":"Horizontal,,Vertical"}"#, r#"{"Tiled":","}"#] {
            assert!(serde_json::from_str::<EditorSettings>(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn recent_files_move_to_the_front_without_case() {
        let mut s = EditorSettings::default();
        for i in 0..20 {
            s.add_recent_file(&format!("C:\\a{i}.sxpixel"));
        }
        s.add_recent_file("c:\\A5.SXPIXEL");
        assert_eq!(s.recent_files.len(), 15);
        assert_eq!(s.recent_files[0], "c:\\A5.SXPIXEL");
        assert!(!s.recent_files[1..].iter().any(|p| p.eq_ignore_ascii_case("C:\\a5.sxpixel")));
        // One character at a time, as OrdinalIgnoreCase: ß isn't SS.
        s.add_recent_file("Straße.png");
        s.add_recent_file("STRASSE.png");
        s.add_recent_file("straße.PNG");
        assert_eq!(&s.recent_files[..2], ["straße.PNG", "STRASSE.png"]);
        // Nor is the dotless ı an I, or the long ſ an S.
        s.add_recent_file("ı.png");
        s.add_recent_file("I.png");
        s.add_recent_file("ſ.png");
        s.add_recent_file("s.png");
        assert_eq!(&s.recent_files[..4], ["s.png", "ſ.png", "I.png", "ı.png"]);
        // ᾀ and its title-case letter ᾈ are the same file.
        s.add_recent_file("\u{1F80}.png");
        s.add_recent_file("\u{1F88}.png");
        assert_eq!(s.recent_files[0], "\u{1F88}.png");
        assert_ne!(s.recent_files[1], "\u{1F80}.png");
        // Letters whose case pair .NET 11 doesn't know stay apart from their capitals, as there.
        s.add_recent_file("\u{0264}.png");
        s.add_recent_file("\u{A7CB}.png");
        s.add_recent_file("\u{1C8A}.png");
        s.add_recent_file("\u{1C89}.png");
        assert_eq!(&s.recent_files[..4], ["\u{1C89}.png", "\u{1C8A}.png", "\u{A7CB}.png", "\u{0264}.png"]);
    }
}
