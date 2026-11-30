//! The tools against the C# tools: `scripts/pixel-editor-parity/ToolScenarios.cs` plays scripted pointer and key
//! events on the C# Pixel editor window and writes the script, its fixture project (`tests/golden/tools`) and what
//! came out into `tools.json`. This replays each script on the Rust tools and compares every snapshot exactly:
//! the sprite dump (pixels, layers, selection, history), colours, status message, floating pixels and view.

mod common;

use common::{GoldenFile, Rng, buffer, colors, hex, ops_dump};
use serde_json::{Value, json};
use sharex_l10n::{pixel_editor as text, tr};
use sharex_pixel_editor::commands;
use sharex_pixel_editor::editor::Editor;
use sharex_pixel_editor::painter::{BrushPattern, DitherMode, Ink, SymmetryMode};
use sharex_pixel_editor::selection::SelectionMode;
use sharex_pixel_editor::settings::{EditorSettings, TiledMode};
use sharex_pixel_editor::tools::{Key, Modifiers, ToolId, ToolManager, ToolPointer};
use sharex_pixel_editor::view::Guide;
use sharex_pixel_editor::{PointI, RectI, SelectionMask, project};

fn mods(step: &Value) -> Modifiers {
    let text = step["mods"].as_str().unwrap_or("");
    Modifiers { shift: text.contains('S'), control: text.contains('C'), alt: text.contains('A'), meta: false }
}

fn pointer(step: &Value) -> ToolPointer {
    ToolPointer::at(step["fx"].as_f64().unwrap(), step["fy"].as_f64().unwrap(), step["right"].as_bool().unwrap(), mods(step))
}

fn key(name: &str) -> Key {
    match name {
        "Left" => Key::Left,
        "Right" => Key::Right,
        "Up" => Key::Up,
        "Down" => Key::Down,
        "Enter" => Key::Enter,
        "Escape" => Key::Escape,
        "Back" => Key::Back,
        "Delete" => Key::Delete,
        letter if letter.len() == 1 => Key::Letter(letter.chars().next().unwrap()),
        other => panic!("key {other}"),
    }
}

fn set(settings: &mut EditorSettings, key: &str, value: &Value) {
    let int = || value.as_i64().unwrap() as i32;
    let flag = || value.as_bool().unwrap();
    let name = || value.as_str().unwrap();
    match key {
        "PixelPerfect" => settings.pixel_perfect = flag(),
        "BrushSize" => settings.brush_size = int(),
        "BrushRound" => settings.brush_round = flag(),
        "Opacity" => settings.opacity = int(),
        "EraserSize" => settings.eraser_size = int(),
        "SprayRadius" => settings.spray_radius = int(),
        "SprayDensity" => settings.spray_density = int(),
        "FillTolerance" => settings.fill_tolerance = int(),
        "FillContiguous" => settings.fill_contiguous = flag(),
        "FillDiagonal" => settings.fill_diagonal = flag(),
        "FillAllLayers" => settings.fill_all_layers = flag(),
        "GradientRadial" => settings.gradient_radial = flag(),
        "GradientToTransparent" => settings.gradient_to_transparent = flag(),
        "EyedropperAllLayers" => settings.eyedropper_all_layers = flag(),
        "SnapToGrid" => settings.snap_to_grid = flag(),
        "GridWidth" => settings.grid_width = int(),
        "GridHeight" => settings.grid_height = int(),
        "ShowRulers" => settings.show_rulers = flag(),
        "ShapeFilled" => settings.shape_filled = flag(),
        "WandContiguous" => settings.wand_contiguous = flag(),
        "WandAllLayers" => settings.wand_all_layers = flag(),
        "WandTolerance" => settings.wand_tolerance = int(),
        "SmoothRotation" => settings.smooth_rotation = flag(),
        "LockToPalette" => settings.lock_to_palette = flag(),
        "Ink" => {
            settings.ink = match name() {
                "Normal" => Ink::Normal,
                "Replace" => Ink::Replace,
                "LockAlpha" => Ink::LockAlpha,
                "Behind" => Ink::Behind,
                "Lighten" => Ink::Lighten,
                "Darken" => Ink::Darken,
                other => panic!("ink {other}"),
            }
        }
        "Pattern" => {
            settings.pattern = match name() {
                "Solid" => BrushPattern::Solid,
                "Checker" => BrushPattern::Checker,
                "Dots" => BrushPattern::Dots,
                other => panic!("pattern {other}"),
            }
        }
        "Symmetry" => {
            settings.symmetry = match name() {
                "None" => SymmetryMode::None,
                "Horizontal" => SymmetryMode::Horizontal,
                "Vertical" => SymmetryMode::Vertical,
                "Both" => SymmetryMode::Both,
                other => panic!("symmetry {other}"),
            }
        }
        "Tiled" => {
            settings.tiled = match name() {
                "None" => TiledMode::None,
                "Horizontal" => TiledMode::Horizontal,
                "Vertical" => TiledMode::Vertical,
                "Both" => TiledMode::Both,
                other => panic!("tiled {other}"),
            }
        }
        "GradientDither" => {
            settings.gradient_dither = match name() {
                "None" => DitherMode::None,
                "Bayer4" => DitherMode::Bayer4,
                "Bayer8" => DitherMode::Bayer8,
                other => panic!("dither {other}"),
            }
        }
        "SelectionMode" => {
            settings.selection_mode = match name() {
                "Replace" => SelectionMode::Replace,
                "Add" => SelectionMode::Add,
                "Subtract" => SelectionMode::Subtract,
                "Intersect" => SelectionMode::Intersect,
                other => panic!("selection mode {other}"),
            }
        }
        other => panic!("setting {other}"),
    }
}

/// A double as `System.Text.Json` writes it: whole numbers without a fraction.
fn number(v: f64) -> Value {
    if v == v.trunc() && v.abs() < 1e15 && !(v == 0.0 && v.is_sign_negative()) { json!(v as i64) } else { json!(v) }
}

fn snapshot(editor: &Editor, tools: &ToolManager) -> Value {
    let view = editor.view().unwrap();
    let floating = editor.floating().map_or(Value::Null, |f| {
        json!({
            "x": number(f.x), "y": number(f.y), "w": number(f.width), "h": number(f.height), "angle": number(f.angle),
            "flip": [f.flip_x, f.flip_y], "selects": f.selects, "name": f.history_name,
            "source": buffer(&f.source), "base": buffer(&f.base),
        })
    });
    let (pan_x, pan_y) = view.pan();
    json!({
        "sprite": ops_dump(&view.sprite),
        "fg": hex(editor.foreground()),
        "bg": hex(editor.background()),
        "status": editor.status(),
        "tool": tools.active_id().name(),
        "pending": tools.active().has_pending_edit(),
        "recent": colors(&editor.settings.recent_colors),
        "selected_tile": editor.selected_tile(),
        "zoom": number(view.zoom()),
        "pan": [number(pan_x), number(pan_y)],
        "slice": tools.get(ToolId::Slice).selected_slice(editor),
        "floating": floating,
    })
}

fn run(fixture: &str, steps: &[Value]) -> Value {
    let path = format!("{}/tests/golden/tools/{fixture}.sxpixel", env!("CARGO_MANIFEST_DIR"));
    let sprite = project::load_project(path.as_ref()).unwrap_or_else(|e| panic!("{path}: {e:#}"));
    let settings = EditorSettings { auto_save_minutes: 0, ..EditorSettings::default() };
    let mut editor = Editor::new(settings);
    let mut tools = ToolManager::new();
    tools.open_sprite(&mut editor, sprite, None);
    editor.view_mut().unwrap().viewport = (640.0, 480.0);
    let e = &mut editor;
    let mut snaps = Vec::new();
    for step in steps {
        match step["op"].as_str().unwrap() {
            "down" => tools.active_mut().down(e, pointer(step)),
            "drag" => tools.active_mut().drag(e, pointer(step)),
            "up" => tools.active_mut().up(e, pointer(step)),
            "hover" => tools.active_mut().hover(e, pointer(step)),
            "double" => {
                let p = pointer(step);
                if !tools.active_mut().double_click(e, p) {
                    tools.active_mut().down(e, p);
                }
            }
            "key" => {
                tools.active_mut().key_down(e, key(step["key"].as_str().unwrap()), mods(step));
            }
            "shortcut" => {
                tools.handle_shortcut(e, key(step["key"].as_str().unwrap()), mods(step));
            }
            "set" => set(&mut e.settings, step["key"].as_str().unwrap(), &step["value"]),
            "tool" => tools.select(e, ToolId::from_name(step["id"].as_str().unwrap()).unwrap()),
            "fg" => e.set_foreground(u32::from_str_radix(step["color"].as_str().unwrap(), 16).unwrap()),
            "bg" => e.set_background(u32::from_str_radix(step["color"].as_str().unwrap(), 16).unwrap()),
            "selectRect" => {
                let r: Vec<i32> = step["rect"].as_array().unwrap().iter().map(|v| v.as_i64().unwrap() as i32).collect();
                let sprite = e.sprite().unwrap();
                let mask = SelectionMask::from_rect(sprite.width(), sprite.height(), RectI::new(r[0], r[1], r[2], r[3]));
                e.set_selection(Some(std::sync::Arc::new(mask)));
            }
            "layer" => {
                let name = step["name"].as_str().unwrap();
                let id = e.sprite().unwrap().all_layers().iter().find(|l| l.name == name).unwrap().id;
                e.set_active_layer(id);
            }
            "layerFlags" => {
                let name = step["name"].as_str().unwrap();
                let sprite = e.sprite_mut().unwrap();
                let id = sprite.all_layers().iter().find(|l| l.name == name).unwrap().id;
                let layer = sprite.find_layer_mut(id).unwrap();
                layer.visible = step["visible"].as_bool().unwrap();
                layer.locked = step["locked"].as_bool().unwrap();
            }
            "zoom" => {
                let anchor = (step["ax"].as_f64().unwrap(), step["ay"].as_f64().unwrap());
                e.view_mut().unwrap().zoom_to(step["zoom"].as_f64().unwrap(), anchor);
            }
            "update" => {
                let settings = e.settings.clone();
                e.view_mut().unwrap().update(&settings);
            }
            "cancel" => tools.active_mut().cancel(e),
            "undo" => {
                e.sprite_mut().unwrap().undo();
                tools.after_history_change(e);
            }
            "seed" => tools.spray_mut().seed(step["seed"].as_i64().unwrap() as i32),
            "tick" => {
                for _ in 0..step["count"].as_i64().unwrap() {
                    tools.get_mut(ToolId::Spray).tick(e);
                }
            }
            "tile" => e.set_selected_tile(step["tile"].as_i64().unwrap() as i32),
            "guide" => e.view_mut().unwrap().guides.push(Guide {
                vertical: step["vertical"].as_bool().unwrap(),
                position: step["position"].as_i64().unwrap() as i32,
            }),
            "customTip" => {
                e.custom_tip = Some(
                    step["points"].as_array().unwrap().iter().map(|p| PointI::new(p[0].as_i64().unwrap() as i32, p[1].as_i64().unwrap() as i32)).collect(),
                )
            }
            "paste" => {
                let mut rng = Rng::new(step["seed"].as_u64().unwrap() as u32);
                let image = rng.buffer(step["w"].as_i64().unwrap() as i32, step["h"].as_i64().unwrap() as i32, false);
                let (x, y) = (step["x"].as_i64().unwrap() as i32, step["y"].as_i64().unwrap() as i32);
                tools.paste_floating(e, image, x, y, tr(text::Tool_Text));
            }
            "commitFloating" => e.commit_floating(),
            "frame" => e.go_to_frame(step["frame"].as_i64().unwrap() as i32, false),
            "snap" => snaps.push(snapshot(e, &tools)),
            "replacePalette" => {
                let color = u32::from_str_radix(step["color"].as_str().unwrap(), 16).unwrap();
                commands::replace_palette_color(e, step["index"].as_u64().unwrap() as usize, color);
            }
            "range" => {
                let n = |k: &str| step[k].as_i64().unwrap() as i32;
                e.sprite_mut().unwrap().set_range(n("from"), n("to"), n("active"));
            }
            "command" => {
                // `Execute`: a command that can't run now does nothing; the C# side wrote whether it could.
                if step["can"].as_bool().unwrap() {
                    let flag = |name: &str| step[name].as_bool().unwrap();
                    commands::prepare(e, &mut tools, flag("keepsFloating"), flag("stopsPlayback"));
                    let id = step["id"].as_str().unwrap();
                    assert!(commands::run(e, &mut tools, id), "{id} is not a core command");
                }
            }
            other => panic!("step {other}"),
        }
    }
    snaps.push(snapshot(e, &tools));
    Value::Array(snaps)
}

#[test]
fn tools_match_csharp() {
    let mut g = GoldenFile::load("tools");
    let names = g.names();
    assert!(names.len() > 50, "{} scenarios", names.len());
    for name in names {
        let expected = g.take_object(&name);
        let fixture = expected["fixture"].as_str().unwrap().to_owned();
        let steps = expected["steps"].as_array().unwrap().clone();
        let snaps = run(&fixture, &steps);
        g.check(&name, json!({ "fixture": fixture, "steps": steps, "snaps": snaps }));
    }
    g.finish();
}
