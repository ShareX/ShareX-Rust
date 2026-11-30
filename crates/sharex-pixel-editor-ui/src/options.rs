//! What the options bar shows for the active tool (`ToolBase.BuildOptions` through `OptionsBuilder`), without a
//! window: labels, separators, number boxes, check boxes, combo boxes, rows of icon choices, toggles and buttons, each
//! with what it changes. [`crate::options_bar`] draws them.

use std::rc::Rc;

use gpui::{Context, Window};
use sharex_icons::pixel_editor as icons;
use sharex_l10n::{pixel_editor as s, tr};
use sharex_pixel_editor::editor::Floating;
use sharex_pixel_editor::painter::{BrushPattern, DitherMode, Ink};
use sharex_pixel_editor::selection::SelectionMode;
use sharex_pixel_editor::settings::EditorSettings;
use sharex_pixel_editor::editor::Editor;
use sharex_pixel_editor::tools::{Key, Modifiers, ToolId, ToolManager};
use sharex_pixel_editor::{RectI, Sprite};

use crate::window::PixelEditorWindow;

type Cx<'a> = Context<'a, PixelEditorWindow>;
pub(crate) type OnInt = Rc<dyn Fn(&mut PixelEditorWindow, i32, &mut Window, &mut Cx)>;
pub(crate) type OnBool = Rc<dyn Fn(&mut PixelEditorWindow, bool, &mut Window, &mut Cx)>;
pub(crate) type OnClick = Rc<dyn Fn(&mut PixelEditorWindow, &mut Window, &mut Cx)>;
/// A change of a setting of type `T`.
pub(crate) type OnValue<T> = Rc<dyn Fn(&mut PixelEditorWindow, T, &mut Window, &mut Cx)>;

/// One control of the options bar.
pub(crate) enum Item {
    /// Dim text (`Label`).
    Label(String),
    /// A thin vertical line (`Separator`).
    Separator,
    /// A label, a number box and a dim suffix (`Number`).
    Number { label: String, min: i32, max: i32, value: i32, suffix: Option<&'static str>, set: OnInt },
    /// A check box (`Check`).
    Check { label: String, value: bool, tip: Option<String>, set: OnBool },
    /// A label and a combo box; `set` gets the index of the item chosen (`Combo`).
    Combo { label: String, items: Vec<String>, selected: usize, set: OnInt },
    /// A row of icon buttons of which one is checked; `set` gets its index (`Choice`).
    Choice { items: Vec<(&'static str, String)>, selected: usize, set: OnInt },
    /// A text button, the accent outline when primary (`Button`).
    Button { text: String, primary: bool, click: OnClick },
    /// A small icon button (`IconButton`).
    IconButton { icon: &'static str, tip: String, click: OnClick },
    /// A label and a colour swatch that opens the colour picker (`ColorButton`).
    ColorButton { label: String, color: u32, set: OnValue<u32> },
    /// The brush library's picker (`BrushLibrary.CreatePicker`).
    BrushPicker,
}

/// A short description of an item, for tests: its kind, label and value.
#[cfg(test)]
pub(crate) fn describe(item: &Item) -> String {
    match item {
        Item::Label(t) => format!("label {t}"),
        Item::Separator => "|".into(),
        Item::Number { label, min, max, value, suffix, .. } => format!("number {label} {min}..{max} = {value}{}", suffix.unwrap_or("")),
        Item::Check { label, value, .. } => format!("check {label} = {value}"),
        Item::Combo { label, items, selected, .. } => format!("combo {label} = {}", items[*selected]),
        Item::Choice { items, selected, .. } => format!("choice {}", items[*selected].1),
        Item::Button { text, primary, .. } => format!("button {text}{}", if *primary { " (primary)" } else { "" }),
        Item::IconButton { tip, .. } => format!("icon {tip}"),
        Item::ColorButton { label, color, .. } => format!("color {label} #{color:08X}"),
        Item::BrushPicker => "brushes".into(),
    }
}

/// A setting changed from the options bar: the canvas shows it (`_editor.Canvas.InvalidateVisual()`).
fn setting<T: 'static>(apply: fn(&mut EditorSettings, T)) -> OnValue<T> {
    Rc::new(move |w, v, _, cx| {
        apply(&mut w.editor.settings, v);
        w.editor.invalidate_overlay();
        cx.notify();
    })
}

fn number(label: String, min: i32, max: i32, value: i32, suffix: Option<&'static str>, apply: fn(&mut EditorSettings, i32)) -> Item {
    Item::Number { label, min, max, value: value.clamp(min, max), suffix, set: setting(apply) }
}

fn check(label: String, value: bool, tip: Option<String>, apply: fn(&mut EditorSettings, bool)) -> Item {
    Item::Check { label, value, tip, set: setting(apply) }
}

/// A combo box over a list of values; `apply` gets the value chosen.
fn combo<T: Copy + PartialEq + 'static>(label: String, items: Vec<(String, T)>, value: T, apply: fn(&mut EditorSettings, T)) -> Item {
    let selected = items.iter().position(|(_, v)| *v == value).unwrap_or(0);
    let values: Vec<T> = items.iter().map(|(_, v)| *v).collect();
    let set = setting(apply);
    Item::Combo {
        label,
        items: items.into_iter().map(|(t, _)| t).collect(),
        selected,
        set: Rc::new(move |w, i, window, cx| {
            if let Some(&v) = values.get(i as usize) {
                set(w, v, window, cx);
            }
        }),
    }
}

/// A row of icon choices over a list of values.
fn choice<T: Copy + PartialEq + 'static>(items: Vec<(&'static str, String, T)>, value: T, apply: fn(&mut EditorSettings, T)) -> Item {
    let selected = items.iter().position(|(_, _, v)| *v == value).unwrap_or(0);
    let values: Vec<T> = items.iter().map(|(_, _, v)| *v).collect();
    let set = setting(apply);
    Item::Choice {
        items: items.into_iter().map(|(i, t, _)| (i, t)).collect(),
        selected,
        set: Rc::new(move |w, i, window, cx| {
            if let Some(&v) = values.get(i as usize) {
                set(w, v, window, cx);
            }
        }),
    }
}

/// A button that runs a command (`Editor.Execute`).
fn command(text: String, primary: bool, id: &'static str) -> Item {
    Item::Button { text, primary, click: Rc::new(move |w, window, cx| w.execute(id, window, cx)) }
}

fn icon_command(icon: &'static str, tip: String, id: &'static str) -> Item {
    Item::IconButton { icon, tip, click: Rc::new(move |w, window, cx| w.execute(id, window, cx)) }
}

/// `EnumNames.Inks`, `Patterns` and `Dithers`.
fn inks() -> Vec<(String, Ink)> {
    vec![
        (tr(s::Ink_Normal).into(), Ink::Normal),
        (tr(s::Ink_Replace).into(), Ink::Replace),
        (tr(s::Ink_LockAlpha).into(), Ink::LockAlpha),
        (tr(s::Ink_Behind).into(), Ink::Behind),
        (tr(s::Ink_Lighten).into(), Ink::Lighten),
        (tr(s::Ink_Darken).into(), Ink::Darken),
    ]
}

fn patterns() -> Vec<(String, BrushPattern)> {
    vec![
        (tr(s::Pattern_Solid).into(), BrushPattern::Solid),
        (tr(s::Pattern_Checker).into(), BrushPattern::Checker),
        (tr(s::Pattern_Sparse).into(), BrushPattern::Sparse),
        (tr(s::Pattern_Dense).into(), BrushPattern::Dense),
        (tr(s::Pattern_HorizontalLines).into(), BrushPattern::HorizontalLines),
        (tr(s::Pattern_VerticalLines).into(), BrushPattern::VerticalLines),
        (tr(s::Pattern_Diagonal).into(), BrushPattern::Diagonal),
        (tr(s::Pattern_Dots).into(), BrushPattern::Dots),
    ]
}

fn dithers() -> Vec<(String, DitherMode)> {
    vec![(tr(s::Dither_None).into(), DitherMode::None), (tr(s::Dither_Bayer4).into(), DitherMode::Bayer4), (tr(s::Dither_Bayer8).into(), DitherMode::Bayer8)]
}

fn opacity(set: &EditorSettings) -> Item {
    number(tr(s::Options_Opacity).into(), 1, 100, set.opacity, Some("%"), |s, v| s.opacity = v)
}

fn tip_choice(set: &EditorSettings) -> Item {
    choice(
        vec![(icons::TIP_ROUND, tr(s::Options_RoundTip).into(), true), (icons::TIP_SQUARE, tr(s::Options_SquareTip).into(), false)],
        set.brush_round,
        |s, v| s.brush_round = v,
    )
}

/// `PaintToolBase.BrushOptions`: the brush picker, the size and tip (or the custom brush), the opacity, the ink and
/// the pattern.
fn brush_options(editor: &Editor, ink: bool, out: &mut Vec<Item>) {
    let set = &editor.settings;
    out.push(Item::BrushPicker);
    if editor.custom_tip.is_some() {
        out.push(Item::Label(tr(s::Options_CustomBrush).into()));
        out.push(Item::Button {
            text: tr(s::Options_ClearCustomBrush).into(),
            primary: false,
            click: Rc::new(|w, _, cx| {
                w.editor.custom_tip = None;
                w.editor.invalidate_overlay();
                cx.notify();
            }),
        });
    } else {
        out.push(number(tr(s::Options_Size).into(), 1, 64, set.brush_size, Some("px"), |s, v| s.brush_size = v));
        out.push(tip_choice(set));
    }
    out.push(Item::Separator);
    out.push(opacity(set));
    if ink {
        out.push(combo(tr(s::Options_Ink).into(), inks(), set.ink, |s, v| s.ink = v));
    }
    out.push(combo(tr(s::Options_Pattern).into(), patterns(), set.pattern, |s, v| s.pattern = v));
}

/// `SelectToolBase.ModeOptions`.
fn mode_options(set: &EditorSettings) -> Item {
    choice(
        vec![
            (icons::SELECT_NEW, tr(s::Options_SelectNew).into(), SelectionMode::Replace),
            (icons::SELECT_ADD, tr(s::Options_SelectAdd).into(), SelectionMode::Add),
            (icons::SELECT_SUBTRACT, tr(s::Options_SelectSubtract).into(), SelectionMode::Subtract),
            (icons::SELECT_INTERSECT, tr(s::Options_SelectIntersect).into(), SelectionMode::Intersect),
        ],
        set.selection_mode,
        |s, v| s.selection_mode = v,
    )
}

fn fill_choice(set: &EditorSettings) -> Item {
    choice(
        vec![(icons::SHAPE_OUTLINE, tr(s::Options_Outline).into(), false), (icons::SHAPE_FILLED, tr(s::Options_Filled).into(), true)],
        set.shape_filled,
        |s, v| s.shape_filled = v,
    )
}

/// Changes the floating pixels and draws them again (`MoveTool`'s `Change`).
fn floating_number(label: String, min: i32, max: i32, value: f64, suffix: Option<&'static str>, apply: fn(&mut Floating, i32)) -> Item {
    Item::Number {
        label,
        min,
        max,
        value: (value.round_ties_even() as i32).clamp(min, max),
        suffix,
        set: Rc::new(move |w, v, _, cx| {
            if let Some(f) = w.editor.floating_mut() {
                apply(f, v);
                w.editor.render_floating();
                cx.notify();
            }
        }),
    }
}

fn floating_button(icon: &'static str, tip: String, apply: fn(&mut Floating)) -> Item {
    Item::IconButton {
        icon,
        tip,
        click: Rc::new(move |w, _, cx| {
            if let Some(f) = w.editor.floating_mut() {
                apply(f);
                w.editor.render_floating();
                cx.notify();
            }
        }),
    }
}

/// Moves or resizes the selected slice and commits it (`SliceTool`'s `Change`); a size under 1 does nothing.
fn slice_number(label: String, min: i32, value: i32, index: usize, change: fn(RectI, i32) -> RectI) -> Item {
    Item::Number {
        label,
        min,
        max: Sprite::MAX_SIZE,
        value: value.clamp(min, Sprite::MAX_SIZE),
        suffix: None,
        set: Rc::new(move |w, v, _, cx| {
            let Some(slice) = w.editor.sprite_mut().and_then(|s| s.slices.get_mut(index)) else { return };
            let b = change(slice.bounds, v);
            if b.width() < 1 || b.height() < 1 {
                return;
            }
            slice.bounds = b;
            w.editor.commit(tr(s::History_MoveSlice));
            cx.notify();
        }),
    }
}

/// `BuildOptions` of the active tool.
pub(crate) fn tool_options(editor: &Editor, tools: &ToolManager) -> Vec<Item> {
    let set = &editor.settings;
    let mut out = Vec::new();
    match tools.active_id() {
        ToolId::Pencil => {
            brush_options(editor, true, &mut out);
            out.push(Item::Separator);
            out.push(check(tr(s::Options_PixelPerfect).into(), set.pixel_perfect, Some(tr(s::Options_PixelPerfect_Tip).into()), |s, v| s.pixel_perfect = v));
        }
        ToolId::Eraser => {
            out.push(number(tr(s::Options_Size).into(), 1, 64, set.eraser_size, Some("px"), |s, v| s.eraser_size = v));
            out.push(tip_choice(set));
            out.push(Item::Separator);
            out.push(opacity(set));
        }
        ToolId::Spray => {
            out.push(number(tr(s::Options_Radius).into(), 1, 64, set.spray_radius, Some("px"), |s, v| s.spray_radius = v));
            out.push(number(tr(s::Options_Density).into(), 1, 100, set.spray_density, None, |s, v| s.spray_density = v));
            out.push(Item::Separator);
            brush_options(editor, true, &mut out);
        }
        ToolId::Shade => {
            brush_options(editor, false, &mut out);
            out.push(Item::Separator);
            out.push(Item::Label(tr(s::Options_ShadeHint).into()));
        }
        ToolId::ColorReplace => {
            brush_options(editor, false, &mut out);
            out.push(Item::Separator);
            out.push(number(tr(s::Options_Tolerance).into(), 0, 255, set.fill_tolerance, None, |s, v| s.fill_tolerance = v));
        }
        ToolId::Bucket => {
            out.push(number(tr(s::Options_Tolerance).into(), 0, 255, set.fill_tolerance, None, |s, v| s.fill_tolerance = v));
            out.push(check(tr(s::Options_Contiguous).into(), set.fill_contiguous, Some(tr(s::Options_Contiguous_Tip).into()), |s, v| s.fill_contiguous = v));
            out.push(check(tr(s::Options_Diagonal).into(), set.fill_diagonal, Some(tr(s::Options_Diagonal_Tip).into()), |s, v| s.fill_diagonal = v));
            out.push(check(tr(s::Options_AllLayers).into(), set.fill_all_layers, Some(tr(s::Options_AllLayers_Tip).into()), |s, v| s.fill_all_layers = v));
            out.push(Item::Separator);
            out.push(opacity(set));
            out.push(combo(tr(s::Options_Ink).into(), inks(), set.ink, |s, v| s.ink = v));
            out.push(combo(tr(s::Options_Pattern).into(), patterns(), set.pattern, |s, v| s.pattern = v));
        }
        ToolId::Gradient => {
            out.push(choice(
                vec![(icons::GRADIENT_LINEAR, tr(s::Options_Linear).into(), false), (icons::GRADIENT_RADIAL, tr(s::Options_Radial).into(), true)],
                set.gradient_radial,
                |s, v| s.gradient_radial = v,
            ));
            out.push(combo(tr(s::Options_Dither).into(), dithers(), set.gradient_dither, |s, v| s.gradient_dither = v));
            out.push(check(
                tr(s::Options_ToTransparent).into(),
                set.gradient_to_transparent,
                Some(tr(s::Options_ToTransparent_Tip).into()),
                |s, v| s.gradient_to_transparent = v,
            ));
            out.push(Item::Separator);
            out.push(opacity(set));
        }
        ToolId::Eyedropper => {
            out.push(check(
                tr(s::Options_AllLayers).into(),
                set.eyedropper_all_layers,
                Some(tr(s::Options_SampleAllLayers_Tip).into()),
                |s, v| s.eyedropper_all_layers = v,
            ));
            out.push(Item::Separator);
            out.push(Item::Label(tr(s::Options_EyedropperHint).into()));
        }
        ToolId::RectSelect | ToolId::EllipseSelect | ToolId::Lasso | ToolId::PolygonLasso => out.push(mode_options(set)),
        ToolId::MagicWand => {
            out.push(mode_options(set));
            out.push(Item::Separator);
            out.push(number(tr(s::Options_Tolerance).into(), 0, 255, set.wand_tolerance, None, |s, v| s.wand_tolerance = v));
            out.push(check(tr(s::Options_Contiguous).into(), set.wand_contiguous, Some(tr(s::Options_Contiguous_Tip).into()), |s, v| s.wand_contiguous = v));
            out.push(check(tr(s::Options_AllLayers).into(), set.wand_all_layers, Some(tr(s::Options_SampleAllLayers_Tip).into()), |s, v| s.wand_all_layers = v));
        }
        ToolId::Line | ToolId::Curve => brush_options(editor, true, &mut out),
        ToolId::Rectangle | ToolId::Ellipse | ToolId::Contour => {
            out.push(fill_choice(set));
            out.push(Item::Separator);
            brush_options(editor, true, &mut out);
        }
        ToolId::Move => move_options(editor, &mut out),
        ToolId::TileStamp => tile_options(editor, &mut out),
        ToolId::Hand => {
            out.push(command(tr(s::Command_FitOnScreen).into(), false, "view.fit"));
            out.push(command("100%".into(), false, "view.actualSize"));
        }
        ToolId::Zoom => {
            out.push(icon_command(icons::ZOOM_IN, tr(s::Command_ZoomIn).into(), "view.zoomIn"));
            out.push(icon_command(icons::ZOOM_OUT, tr(s::Command_ZoomOut).into(), "view.zoomOut"));
            out.push(Item::Separator);
            out.push(command(tr(s::Command_FitOnScreen).into(), false, "view.fit"));
            out.push(command("100%".into(), false, "view.actualSize"));
        }
        ToolId::Text => out.push(Item::Label(tr(s::Options_TextHint).into())),
        ToolId::Slice => slice_options(editor, tools, &mut out),
    }
    out
}

/// `MoveTool.BuildOptions`: the floating pixels' place, size and angle, flips, smooth rotation, Apply and Cancel; or a
/// hint and Transform while nothing floats.
fn move_options(editor: &Editor, out: &mut Vec<Item>) {
    let Some(f) = editor.floating() else {
        out.push(Item::Label(tr(s::Options_MoveHint).into()));
        out.push(Item::Separator);
        out.push(command(tr(s::Options_Transform).into(), false, "edit.transform"));
        return;
    };
    let max = Sprite::MAX_SIZE;
    out.push(floating_number("X".into(), -max, max, f.x, None, |c, v| c.x = v as f64));
    out.push(floating_number("Y".into(), -max, max, f.y, None, |c, v| c.y = v as f64));
    out.push(floating_number(tr(s::Options_Width).into(), 1, max, f.width, None, |c, v| c.width = v as f64));
    out.push(floating_number(tr(s::Options_Height).into(), 1, max, f.height, None, |c, v| c.height = v as f64));
    out.push(floating_number(tr(s::Options_Angle).into(), 0, 359, f.angle, Some("°"), |c, v| c.angle = v as f64));
    out.push(Item::Separator);
    out.push(floating_button(icons::FLIP_HORIZONTAL, tr(s::Command_FlipHorizontal).into(), |c| c.flip_x = !c.flip_x));
    out.push(floating_button(icons::FLIP_VERTICAL, tr(s::Command_FlipVertical).into(), |c| c.flip_y = !c.flip_y));
    out.push(floating_button(icons::ROTATE_RIGHT, tr(s::Command_Rotate90CW).into(), |c| c.angle = (c.angle + 90.0) % 360.0));
    out.push(Item::Check {
        label: tr(s::Options_SmoothRotation).into(),
        value: editor.settings.smooth_rotation,
        tip: Some(tr(s::Options_SmoothRotationTip).into()),
        set: Rc::new(|w, v, _, cx| {
            w.editor.settings.smooth_rotation = v;
            w.editor.render_floating();
            cx.notify();
        }),
    });
    out.push(Item::Separator);
    out.push(Item::Button {
        text: tr(s::Options_Apply).into(),
        primary: true,
        click: Rc::new(|w, _, cx| {
            w.editor.commit_floating();
            cx.notify();
        }),
    });
    out.push(Item::Button {
        text: tr(s::Options_Cancel).into(),
        primary: false,
        click: Rc::new(|w, _, cx| {
            w.editor.cancel_floating();
            cx.notify();
        }),
    });
}

/// `TileStampTool.BuildOptions`: the selected tile and its size, and whether tile edits are shared; or a hint and New
/// tilemap layer while the active layer has no tiles.
fn tile_options(editor: &Editor, out: &mut Vec<Item>) {
    let tiles = editor.sprite().and_then(|s| s.active_layer().and_then(|l| s.pixel_layer(l))).and_then(|l| l.tileset.as_ref());
    let Some(set) = tiles else {
        out.push(Item::Label(tr(s::Status_SelectTilemapLayer).into()));
        out.push(Item::Separator);
        out.push(command(tr(s::Command_NewTilemapLayer).replace("...", ""), false, "layer.newTilemap"));
        return;
    };
    let tile = editor.selected_tile().clamp(0, (set.tiles.len() as i32 - 1).max(0));
    out.push(Item::Label(
        tr(s::Options_TileInfo).replace("{0}", &tile.to_string()).replace("{1}", &set.tile_width.to_string()).replace("{2}", &set.tile_height.to_string()),
    ));
    out.push(Item::Separator);
    out.push(check(tr(s::Tiles_EditsShared).into(), editor.settings.tile_edits_shared, Some(tr(s::Tiles_EditsShared_Tip).into()), |s, v| {
        s.tile_edits_shared = v
    }));
}

/// `SliceTool.BuildOptions`: the selected slice's name, place and size, colour, properties and delete; or a hint.
fn slice_options(editor: &Editor, tools: &ToolManager, out: &mut Vec<Item>) {
    let selected = tools.active().selected_slice(editor);
    let Some((index, slice)) = selected.and_then(|i| editor.sprite()?.slices.get(i).map(|s| (i, s))) else {
        out.push(Item::Label(tr(s::Options_SliceHint).into()));
        return;
    };
    let b = slice.bounds;
    out.push(Item::Label(slice.name.clone()));
    out.push(Item::Separator);
    out.push(slice_number("X".into(), 0, b.left, index, |b, v| RectI::from_xywh(v, b.top, b.width(), b.height())));
    out.push(slice_number("Y".into(), 0, b.top, index, |b, v| RectI::from_xywh(b.left, v, b.width(), b.height())));
    out.push(slice_number(tr(s::Options_Width).into(), 1, b.width(), index, |b, v| RectI::from_xywh(b.left, b.top, v, b.height())));
    out.push(slice_number(tr(s::Options_Height).into(), 1, b.height(), index, |b, v| RectI::from_xywh(b.left, b.top, b.width(), v)));
    out.push(Item::Separator);
    // The slice the colour is for: the picker's answer only applies while that sprite and its slice list are the same
    // (C# keeps the slice object).
    let view_id = editor.view().map(|v| v.id());
    let list = editor.sprite().map(|s| s.slice_list_id());
    out.push(Item::ColorButton {
        label: tr(s::Dialog_Color).into(),
        color: slice.color,
        set: Rc::new(move |w, c, _, cx| {
            if w.editor.view().map(|v| v.id()) != view_id || w.editor.sprite().map(|s| s.slice_list_id()) != list {
                return;
            }
            let Some(slice) = w.editor.sprite_mut().and_then(|s| s.slices.get_mut(index)) else { return };
            slice.color = c;
            w.editor.commit(tr(s::History_RenameSlice));
            cx.notify();
        }),
    });
    // `Rename`: the slice's properties (`SliceDialog`).
    let slice_list = list.unwrap_or_default();
    out.push(Item::Button {
        text: tr(s::Slice_Properties).into(),
        primary: false,
        click: Rc::new(move |w, window, cx| w.slice_dialog(index, slice_list, window, cx)),
    });
    out.push(Item::Button {
        text: tr(s::Command_Delete).into(),
        primary: false,
        click: Rc::new(|w, _, cx| {
            w.tools.active_mut().key_down(&mut w.editor, Key::Delete, Modifiers::NONE);
            w.after_tool(cx);
        }),
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The options of a tool as the bar lists them, from these settings.
    fn listed(tool: ToolId, settings: EditorSettings) -> Vec<String> {
        let mut editor = Editor::new(settings);
        let mut tools = ToolManager::new();
        tools.select(&mut editor, tool);
        tool_options(&editor, &tools).iter().map(describe).collect()
    }

    #[test]
    fn the_pencil_has_the_brush_options_and_pixel_perfect() {
        let defaults = EditorSettings::default();
        let got = listed(ToolId::Pencil, defaults.clone());
        assert_eq!(
            got,
            [
                "brushes".to_owned(),
                format!("number Size 1..64 = {}px", defaults.brush_size),
                format!("choice {}", if defaults.brush_round { "Round tip" } else { "Square tip" }),
                "|".into(),
                format!("number Opacity 1..100 = {}%", defaults.opacity),
                "combo Ink = Normal".into(),
                "combo Pattern = Solid".into(),
                "|".into(),
                format!("check Pixel perfect = {}", defaults.pixel_perfect),
            ]
        );
    }

    #[test]
    fn select_tools_have_the_mode_and_the_wand_its_tolerance() {
        let defaults = EditorSettings::default();
        assert_eq!(listed(ToolId::Lasso, defaults.clone()), ["choice New selection"]);
        let wand = listed(ToolId::MagicWand, defaults.clone());
        assert_eq!(
            wand[1..],
            [
                "|".to_owned(),
                format!("number Tolerance 0..255 = {}", defaults.wand_tolerance),
                format!("check Contiguous = {}", defaults.wand_contiguous),
                format!("check All layers = {}", defaults.wand_all_layers),
            ]
        );
    }

    #[test]
    fn the_move_tool_offers_transform_while_nothing_floats_and_the_slice_tool_a_hint() {
        assert_eq!(listed(ToolId::Move, EditorSettings::default())[1..], ["|", "button Transform"]);
        assert_eq!(listed(ToolId::Slice, EditorSettings::default()).len(), 1);
        assert_eq!(listed(ToolId::Hand, EditorSettings::default()), ["button Fit on Screen", "button 100%"]);
    }
}
