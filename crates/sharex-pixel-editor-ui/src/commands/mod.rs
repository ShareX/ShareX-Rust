//! `CommandRegistry` and `EditorCommands.BuildMenu` without a window: every menu and keyboard command with its text,
//! default key gestures and flags, when each can run and is checked (`CanExecute`, `IsChecked`), the gestures matched
//! as Avalonia's `KeyGesture` does (the Photo editor's port of it), and the main menu's tree. What each command does
//! lives with the window (`run.rs`).

mod table;

use sharex_l10n::{Key, pixel_editor as s, tr};
use sharex_photo_editor_ui::commands::{Gesture, matches, parse};
use sharex_pixel_editor::editor::Editor;
use sharex_pixel_editor::layers::LayerKind;
use sharex_pixel_editor::painter::SymmetryMode;
use sharex_pixel_editor::settings::{EditorSettings, TiledMode};

/// A command as `R(id, text, gesture, ..., keepsFloating, stopsPlayback)` registers it (`EditorCommand`).
#[derive(Clone, Copy, Debug)]
pub struct CommandDef {
    pub id: &'static str,
    pub text: Key,
    /// The default key gestures, comma separated (`"Ctrl+Y,Ctrl+Shift+Z"`).
    pub gesture: Option<&'static str>,
    /// The command works on pixels being moved, so they aren't dropped first.
    pub keeps_floating: bool,
    /// The command changes the sprite, so a running animation stops first.
    pub stops_playback: bool,
}

impl CommandDef {
    /// The menu text, in the current language.
    pub fn text(&self) -> &'static str {
        tr(self.text)
    }
}

/// Every command, in registration order.
pub fn all() -> &'static [CommandDef] {
    table::COMMANDS
}

/// `CommandRegistry.Get`.
pub fn get(id: &str) -> Option<&'static CommandDef> {
    table::COMMANDS.iter().find(|c| c.id == id)
}

/// `CommandRegistry.GetGesture`: the user's gesture for a command (an empty or missing one takes it away), else its
/// default.
pub fn gesture_of(id: &str, settings: &EditorSettings) -> Option<String> {
    match settings.shortcuts.iter().find(|(c, _)| c == id) {
        Some((_, custom)) => custom.clone().filter(|g| !g.trim().is_empty()),
        None => get(id).and_then(|c| c.gesture).map(str::to_owned),
    }
}

/// The gesture a menu shows for a command (`ParseGesture`: the first of the list).
pub fn menu_gesture(id: &str, settings: &EditorSettings) -> Option<Gesture> {
    gesture_of(id, settings).and_then(|text| sharex_photo_editor_ui::commands::first(&text))
}

/// `CommandRegistry.Match`: the first command, in registration order, one of whose gestures is the keystroke (GPUI's
/// key name and exactly these modifiers).
pub fn find(key: &str, ctrl: bool, shift: bool, alt: bool, meta: bool, settings: &EditorSettings) -> Option<&'static CommandDef> {
    find_by(settings, |g| matches(g, key, ctrl, shift, alt, meta))
}

/// [`find`] with the keystroke test given: the first command one of whose gestures passes `test`.
pub fn find_by(settings: &EditorSettings, test: impl Fn(&Gesture) -> bool) -> Option<&'static CommandDef> {
    all().iter().find(|c| gesture_of(c.id, settings).is_some_and(|text| text.split(',').filter_map(parse).any(|g| test(&g))))
}

/// What the commands' `CanExecute` and `IsChecked` read beyond the editor: the copied frames and whether ShareX can
/// upload.
#[derive(Clone, Copy, Debug, Default)]
pub struct Host {
    pub frames_copied: bool,
    pub can_upload: bool,
}

/// `CanExecute`: whether a command can run now; `true` for one without a condition and for an unknown id (which
/// `Execute` ignores anyway).
pub fn can_execute(id: &str, editor: &Editor, host: Host) -> bool {
    condition(id, editor, host).unwrap_or(true)
}

/// The command's `CanExecute`, or `None` when it has none.
fn condition(id: &str, editor: &Editor, host: Host) -> Option<bool> {
    let sprite = editor.sprite();
    let has_sprite = sprite.is_some();
    let has_selection = sprite.is_some_and(|s| s.selection.is_some());
    let active = sprite.and_then(|s| s.active_layer().and_then(|l| s.find_layer(l)));
    let pixel = sprite.and_then(|s| s.active_layer().and_then(|l| s.pixel_layer(l)));
    let has_pixel_layer = pixel.is_some();
    let tilemap = pixel.map(|p| p.tileset.is_some());
    let range = sprite.map(|s| (s.range_from(), s.range_to(), s.frame_count()));
    let multi_range = range.is_some_and(|(from, to, _)| to > from);
    let palette = sprite.map_or(0, |s| s.palette.len());
    let tag_here = sprite.is_some_and(|s| s.tag_at(s.active_frame()).is_some());
    Some(match id {
        "file.close" | "file.closeAll" | "file.save" | "file.saveAs" | "file.export" | "file.exportSheet" | "file.duplicate" | "file.copyImage" => has_sprite,
        "file.upload" => has_sprite && host.can_upload,
        "edit.undo" => sprite.is_some_and(|s| s.history().can_undo()),
        "edit.redo" => sprite.is_some_and(|s| s.history().can_redo()),
        "edit.cut" | "edit.copy" | "edit.clear" | "edit.fill" | "edit.transform" | "edit.flipHorizontal" | "edit.flipVertical" | "edit.rotateCW" | "edit.rotateCCW"
        | "edit.rotate180" | "edit.shiftLeft" | "edit.shiftRight" | "edit.shiftUp" | "edit.shiftDown" | "fx.invert" | "fx.grayscale" | "fx.hueSaturation"
        | "fx.brightnessContrast" | "fx.posterize" | "fx.replaceColor" | "fx.outline" | "fx.dropShadow" | "fx.gradientMap" | "fx.alphaThreshold" | "layer.reference"
        | "cel.clear" | "select.celContent" => has_pixel_layer,
        "edit.copyMerged" | "edit.pasteNewLayer" => has_sprite,
        "edit.stroke" => has_pixel_layer && has_selection,
        "edit.defineBrush" | "sprite.crop" | "select.none" | "select.grow" | "select.shrink" | "select.border" => has_selection,
        "sprite.size" | "sprite.canvas" | "sprite.trim" | "sprite.rotateCW" | "sprite.rotateCCW" | "sprite.rotate180" | "sprite.flipHorizontal" | "sprite.flipVertical"
        | "sprite.reduceColors" | "layer.new" | "layer.newGroup" | "layer.newTilemap" | "layer.importImage" | "layer.flatten" | "layer.above" | "layer.below"
        | "frame.new" | "frame.newEmpty" | "frame.newLinked" | "frame.copy" | "frame.properties" | "frame.first" | "frame.previous" | "frame.next" | "frame.last"
        | "frame.newTag" | "select.all" | "select.inverse" | "select.byColor" | "view.zoomIn" | "view.zoomOut" | "view.fit" | "view.zoomSelection"
        | "view.actualSize" | "view.symmetryReset" | "view.symmetryAxis" | "palette.addForeground" | "palette.load" | "palette.fromSprite" | "palette.ramp" => has_sprite,
        "layer.duplicate" | "layer.delete" | "layer.properties" | "layer.visible" | "layer.lock" | "layer.mergeDown" | "layer.moveUp" | "layer.moveDown"
        | "layer.moveToTop" | "layer.moveToBottom" => active.is_some(),
        "layer.convertToTilemap" => tilemap == Some(false),
        "layer.convertToPixels" | "tiles.removeUnused" | "file.exportTilemap" => tilemap == Some(true),
        "layer.viaCopy" | "layer.viaCut" => has_selection && has_pixel_layer,
        "frame.delete" | "frame.play" => range.is_some_and(|(_, _, frames)| frames > 1),
        "frame.paste" => has_sprite && host.frames_copied,
        "frame.reverse" => multi_range,
        "frame.moveLeft" => range.is_some_and(|(from, _, _)| from > 0),
        "frame.moveRight" => range.is_some_and(|(_, to, frames)| to < frames - 1),
        "frame.tagProperties" | "frame.removeTag" => tag_here,
        "cel.link" => has_pixel_layer && multi_range,
        "cel.unlink" => sprite.is_some_and(|s| {
            s.active_pixel_layer().is_some_and(|l| (s.range_from()..=s.range_to()).any(|f| s.is_linked(l, f)))
        }),
        "cel.properties" => sprite.is_some_and(|s| s.active_pixel_layer().is_some_and(|l| s.get_cel(l, s.active_frame()).is_some())),
        "view.clearGuides" => editor.view().is_some_and(|v| !v.guides.is_empty()),
        "palette.removeForeground" => sprite.is_some_and(|s| s.palette.contains(&editor.foreground())),
        "palette.save" | "palette.remapSprite" | "palette.removeUnused" => palette > 0,
        "palette.sortHue" | "palette.sortBrightness" | "palette.sortSaturation" | "palette.reverse" => palette > 1,
        _ => return None,
    })
}

/// `IsChecked`: whether a toggle command is on, or `None` for a command that isn't a toggle.
pub fn is_checked(id: &str, editor: &Editor) -> Option<bool> {
    let set = &editor.settings;
    let active = editor.sprite().and_then(|s| s.active_layer().and_then(|l| s.find_layer(l)));
    let horizontal = matches!(set.symmetry, SymmetryMode::Horizontal | SymmetryMode::Both);
    let vertical = matches!(set.symmetry, SymmetryMode::Vertical | SymmetryMode::Both);
    Some(match id {
        "layer.visible" => active.is_some_and(|l| l.visible),
        "layer.lock" => active.is_some_and(|l| l.locked),
        "layer.reference" => active.is_some_and(|l| matches!(&l.kind, LayerKind::Pixel(p) if p.is_reference)),
        "frame.loop" => set.loop_playback,
        "frame.playTagOnly" => set.play_tag_only,
        "frame.onionSkin" => set.onion_skin,
        "view.pixelGrid" => set.show_pixel_grid,
        "view.grid" => set.show_grid,
        "view.snapToGrid" => set.snap_to_grid,
        "view.rulers" => set.show_rulers,
        "view.slices" => set.show_slices,
        "view.brushPreview" => set.show_brush_preview,
        "view.symmetryHorizontal" => horizontal,
        "view.symmetryVertical" => vertical,
        "view.tiled" => set.tiled == TiledMode::Both,
        "view.tiledX" => set.tiled == TiledMode::Horizontal,
        "view.tiledY" => set.tiled == TiledMode::Vertical,
        "view.timeline" => set.timeline_visible,
        "view.toolbar" => set.toolbar_visible,
        "view.options" => set.options_visible,
        "view.timelineThumbnails" => set.timeline_thumbnails,
        "view.toolbarColumns" => set.toolbar_two_columns,
        "palette.lock" => set.lock_to_palette,
        _ => return None,
    })
}

/// A node of the main menu (`MenuNode`).
#[derive(Clone, Debug, PartialEq)]
pub enum MenuNode {
    Command(&'static str),
    Separator,
    Submenu(Key, Vec<MenuNode>),
    /// A submenu whose items are made when it opens.
    Dynamic(Key, Dynamic),
}

/// The submenus made when they open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dynamic {
    /// `RecentFiles`: the first 12 recent files that exist.
    RecentFiles,
    /// `PanelItems`: the dock's panels, each checked while shown.
    Panels,
}

/// The menu headers of the title bar, in order.
pub const MENU_HEADERS: [Key; 9] = [s::Menu_File, s::Menu_Edit, s::Menu_Sprite, s::Menu_Layer, s::Menu_Frame, s::Menu_Select, s::Menu_Effects, s::Menu_View, s::Menu_Help];

/// `EditorCommands.BuildMenu`: the items of each top level menu, in the order of [`MENU_HEADERS`].
pub fn main_menu() -> Vec<Vec<MenuNode>> {
    use MenuNode::{Separator as S, Submenu};
    let c = |ids: &[&'static str]| ids.iter().map(|&id| MenuNode::Command(id)).collect::<Vec<_>>();
    let join = |parts: Vec<Vec<MenuNode>>| {
        let mut out = Vec::new();
        for (i, part) in parts.into_iter().enumerate() {
            if i > 0 {
                out.push(S);
            }
            out.extend(part);
        }
        out
    };
    let file = join(vec![
        [c(&["file.new", "file.open"]), vec![MenuNode::Dynamic(s::Menu_OpenRecent, Dynamic::RecentFiles)], c(&["file.newFromClipboard"])].concat(),
        c(&["file.close", "file.closeAll"]),
        c(&["file.save", "file.saveAs"]),
        c(&["file.export", "file.exportSheet"]),
        c(&["file.importSheet", "file.importFrames", "file.duplicate"]),
        c(&["file.upload", "file.copyImage"]),
        c(&["file.exit"]),
    ]);
    let edit = join(vec![
        c(&["edit.undo", "edit.redo"]),
        c(&["edit.cut", "edit.copy", "edit.copyMerged", "edit.paste", "edit.pasteNewLayer", "edit.pasteNewSprite"]),
        c(&["edit.clear", "edit.fill", "edit.stroke", "edit.defineBrush"]),
        [
            c(&["edit.transform", "edit.flipHorizontal", "edit.flipVertical", "edit.rotateCW", "edit.rotateCCW", "edit.rotate180"]),
            vec![Submenu(s::Menu_Shift, c(&["edit.shiftLeft", "edit.shiftRight", "edit.shiftUp", "edit.shiftDown"]))],
        ]
        .concat(),
        c(&["edit.shortcuts", "edit.preferences"]),
    ]);
    let sprite = join(vec![
        c(&["sprite.size", "sprite.canvas"]),
        c(&["sprite.crop", "sprite.trim"]),
        c(&["sprite.rotateCW", "sprite.rotateCCW", "sprite.rotate180", "sprite.flipHorizontal", "sprite.flipVertical"]),
        c(&["sprite.reduceColors"]),
    ]);
    let tilemap = join(vec![c(&["layer.newTilemap", "layer.convertToTilemap", "layer.convertToPixels"]), c(&["tiles.removeUnused", "file.exportTilemap"])]);
    let layer = join(vec![
        c(&["layer.new", "layer.newGroup", "layer.duplicate", "layer.viaCopy", "layer.viaCut", "layer.importImage", "layer.delete"]),
        vec![Submenu(s::Menu_Tilemap, tilemap)],
        c(&["layer.properties", "layer.visible", "layer.lock", "layer.reference"]),
        c(&["layer.mergeDown", "layer.flatten"]),
        c(&["layer.moveUp", "layer.moveDown", "layer.moveToTop", "layer.moveToBottom"]),
        c(&["layer.above", "layer.below"]),
    ]);
    let frame = join(vec![
        c(&["frame.new", "frame.newEmpty", "frame.newLinked", "frame.delete"]),
        c(&["frame.copy", "frame.paste"]),
        c(&["frame.properties", "frame.reverse", "frame.moveLeft", "frame.moveRight"]),
        vec![
            Submenu(s::Menu_Cel, c(&["cel.clear", "cel.link", "cel.unlink", "cel.properties"])),
            Submenu(s::Menu_Tags, c(&["frame.newTag", "frame.tagProperties", "frame.removeTag"])),
        ],
        c(&["frame.play", "frame.loop", "frame.playTagOnly"]),
        c(&["frame.first", "frame.previous", "frame.next", "frame.last"]),
        c(&["frame.onionSkin", "frame.onionSettings"]),
    ]);
    let select = join(vec![c(&["select.all", "select.none", "select.inverse"]), c(&["select.byColor", "select.celContent"]), c(&["select.grow", "select.shrink", "select.border"])]);
    let effects = join(vec![
        c(&["fx.hueSaturation", "fx.brightnessContrast", "fx.invert", "fx.grayscale", "fx.posterize"]),
        c(&["fx.replaceColor", "fx.gradientMap", "fx.outline", "fx.dropShadow", "fx.alphaThreshold"]),
    ]);
    let view = join(vec![
        c(&["view.zoomIn", "view.zoomOut", "view.fit", "view.zoomSelection", "view.actualSize"]),
        c(&["view.pixelGrid", "view.grid", "view.snapToGrid", "view.gridSettings", "view.rulers", "view.clearGuides", "view.slices", "view.brushPreview"]),
        vec![
            Submenu(s::Menu_Symmetry, c(&["view.symmetryHorizontal", "view.symmetryVertical", "view.symmetryReset", "view.symmetryAxis"])),
            Submenu(s::Menu_Tiled, c(&["view.tiled", "view.tiledX", "view.tiledY"])),
        ],
        [
            vec![MenuNode::Dynamic(s::Menu_Panels, Dynamic::Panels)],
            c(&["view.timeline", "view.timelineThumbnails", "view.toolbar", "view.options", "view.toolbarColumns", "view.resetPanels"]),
        ]
        .concat(),
        c(&["view.fullScreen"]),
    ]);
    let help = c(&["help.commandPalette", "edit.shortcuts"]);
    vec![file, edit, sprite, layer, frame, select, effects, view, help]
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn golden() -> Value {
        serde_json::from_str(include_str!("../../tests/golden/commands.json")).unwrap()
    }

    #[test]
    fn the_commands_are_the_registry_of_the_csharp_editor() {
        let golden = golden();
        let expected = golden["commands"].as_array().unwrap();
        assert_eq!(all().len(), expected.len());
        let editor = Editor::new(EditorSettings::default());
        for (c, e) in all().iter().zip(expected) {
            assert_eq!(c.id, e["id"].as_str().unwrap());
            assert_eq!(c.text(), e["text"].as_str().unwrap(), "{}", c.id);
            assert_eq!(c.gesture, e["gesture"].as_str(), "{}", c.id);
            assert_eq!(c.keeps_floating, e["keepsFloating"].as_bool().unwrap(), "{}", c.id);
            assert_eq!(c.stops_playback, e["stopsPlayback"].as_bool().unwrap(), "{}", c.id);
            assert_eq!(condition(c.id, &editor, Host::default()).is_some(), e["canExecute"].as_bool().unwrap(), "CanExecute of {}", c.id);
            assert_eq!(is_checked(c.id, &editor).is_some(), e["isChecked"].as_bool().unwrap(), "IsChecked of {}", c.id);
        }
    }

    fn menu_json(nodes: &[MenuNode]) -> Value {
        Value::Array(
            nodes
                .iter()
                .map(|n| match n {
                    MenuNode::Command(id) => Value::from(*id),
                    MenuNode::Separator => Value::from("-"),
                    MenuNode::Submenu(header, children) => serde_json::json!({ "header": tr(*header), "children": menu_json(children) }),
                    MenuNode::Dynamic(header, _) => serde_json::json!({ "header": tr(*header), "dynamic": true }),
                })
                .collect(),
        )
    }

    #[test]
    fn the_menu_is_the_csharp_main_menu() {
        let menu: Vec<Value> = MENU_HEADERS
            .iter()
            .zip(main_menu())
            .map(|(header, nodes)| serde_json::json!({ "header": tr(*header), "children": menu_json(&nodes) }))
            .collect();
        assert_eq!(Value::Array(menu), golden()["menu"]);
    }

    #[test]
    fn gestures_match_in_registration_order_and_follow_the_settings() {
        let mut set = EditorSettings::default();
        assert_eq!(find("z", true, false, false, false, &set).map(|c| c.id), Some("edit.undo"));
        // "Ctrl+Y,Ctrl+Shift+Z": the second gesture works too.
        assert_eq!(find("z", true, true, false, false, &set).map(|c| c.id), Some("edit.redo"));
        assert_eq!(find("[", false, false, false, false, &set).map(|c| c.id), Some("tool.brushSmaller"));
        assert!(find("z", true, false, true, false, &set).is_none());
        // "Ctrl+OemPlus,Ctrl+Add": the keypad's key as Windows ("+") and X11 or Wayland ("add") name it.
        assert_eq!(find("+", true, false, false, false, &set).map(|c| c.id), Some("view.zoomIn"));
        assert_eq!(find("add", true, false, false, false, &set).map(|c| c.id), Some("view.zoomIn"));
        assert_eq!(find("subtract", true, false, false, false, &set).map(|c| c.id), Some("view.zoomOut"));
        set.shortcuts.push(("edit.undo".into(), Some(String::new())));
        set.shortcuts.push(("file.new".into(), Some("Ctrl+Z".into())));
        assert_eq!(find("z", true, false, false, false, &set).map(|c| c.id), Some("file.new"));
        assert_eq!(gesture_of("edit.undo", &set), None);
        assert_eq!(menu_gesture("edit.redo", &set).map(|g| sharex_photo_editor_ui::commands::display(&g)), Some("Ctrl+Y".into()));
    }

    #[test]
    fn conditions_follow_the_sprite() {
        let mut editor = Editor::new(EditorSettings::default());
        assert!(!can_execute("file.save", &editor, Host::default()));
        assert!(can_execute("file.new", &editor, Host::default()));
        sharex_pixel_editor::tools::ToolManager::new().open_sprite(&mut editor, sharex_pixel_editor::sprite::Sprite::create(8, 8, "a", "Layer 1", 0), None);
        assert!(can_execute("file.save", &editor, Host::default()));
        assert!(can_execute("edit.clear", &editor, Host::default()));
        assert!(!can_execute("select.none", &editor, Host::default()));
        assert!(!can_execute("frame.delete", &editor, Host::default()));
        assert!(!can_execute("file.upload", &editor, Host::default()));
        assert!(can_execute("file.upload", &editor, Host { can_upload: true, ..Host::default() }));
        assert_eq!(is_checked("layer.visible", &editor), Some(true));
        assert_eq!(is_checked("file.save", &editor), None);
    }
}
