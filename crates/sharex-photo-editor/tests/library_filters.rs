//! Parity tests for the imaging port's fourth part (PE-03 part 4): the Image Editor's effects as smart filters,
//! against what `scripts/photo-editor-parity/Part10.cs` writes from the C# code: the effect types found by
//! reflection, every effect run through `SmartFilterFactory.LibraryFunc`, and library recipes' keys, values and
//! restores.

mod common;

use std::collections::HashMap;
use std::fmt::Write;

use common::*;
use sharex_photo_editor::imaging::library_effects::{self, LibraryType};
use sharex_photo_editor::imaging::smart_filters;
use sharex_photo_editor::kinds::SmartFilterRecipe;
use sharex_photo_editor::tiny_skia::Pixmap;
use sharex_imaging::effects::{ParamKind, Value, Values};

const W: i32 = 24;
const H: i32 = 20;

/// One effect type of `library_types.txt`: full name, class name, id, and its parameters as C# describes them.
struct Dumped {
    full_name: String,
    name: String,
    id: String,
    params: Vec<(String, String)>,
}

fn dumped() -> Vec<Dumped> {
    let mut out: Vec<Dumped> = Vec::new();
    for line in read_text("library_types.txt").lines() {
        if let Some(rest) = line.strip_prefix("type ") {
            let f: Vec<&str> = rest.splitn(5, '|').collect();
            out.push(Dumped { full_name: f[0].into(), name: f[1].into(), id: f[2].into(), params: Vec::new() });
        } else if let Some(rest) = line.strip_prefix("  ") {
            let (key, desc) = rest.split_once('|').unwrap();
            out.last_mut().unwrap().params.push((key.into(), desc.into()));
        }
    }
    out
}

#[test]
fn the_type_table_is_the_csharp_assembly() {
    let dump = dumped();
    assert_eq!(dump.len(), LibraryType::all().len(), "number of effect types");
    let mut missing = Vec::new();
    for (d, t) in dump.iter().zip(LibraryType::all()) {
        assert_eq!((d.full_name.as_str(), d.name.as_str(), d.id.as_str()), (t.full_name, t.name, t.id));
        let enums: Vec<(&str, &str)> = d.params.iter().filter(|(_, desc)| desc.starts_with("enum ")).map(|(k, desc)| (k.as_str(), desc.as_str())).collect();
        assert_eq!(enums.len(), t.enums.len(), "{}: choice parameters", t.id);
        for ((key, desc), e) in enums.iter().zip(t.enums) {
            assert_eq!(*key, e.key);
            let members: Vec<&str> = desc.split_once(' ').unwrap().1.split_once(' ').unwrap().1.split(';').map(|o| o.rsplit('|').next().unwrap()).collect();
            assert_eq!(members, e.members, "{}.{key}", t.id);
        }
        // The port has the effect, with the same parameters in the same order.
        match t.definition() {
            None => missing.push(t.id.to_string()),
            Some(def) => {
                let keys: Vec<&str> = def.params.iter().map(|p| p.key).collect();
                let csharp: Vec<&str> = d.params.iter().map(|(k, _)| k.as_str()).collect();
                assert_eq!(keys, csharp, "{}: parameter keys", t.id);
            }
        }
    }
    assert!(missing.is_empty(), "effects sharex-imaging does not have: {missing:?}");
}

#[test]
fn premultiplication_matches_skia() {
    let goldens = read_pixels("library.bin");
    let get = |n: &str| &goldens.iter().find(|(name, _)| name == n).unwrap().1;
    let straight = library_effects::unpremultiply(&pixmap(0, W, H));
    if let Ok(dir) = std::env::var("PE_DEBUG_DIR") {
        let g = &get("roundtrip/straight").rgba;
        let src = pixmap(0, W, H);
        let lines: Vec<String> = straight.as_raw().chunks(4).zip(g.chunks(4)).zip(src.data().chunks(4)).filter(|((a, b), _)| a != b).map(|((a, b), p)| format!("{p:?} rust {a:?} c# {b:?}")).collect();
        std::fs::write(format!("{dir}/unpremul.txt"), lines.join("
")).unwrap();
    }
    let d = diff(straight.as_raw(), &get("roundtrip/straight").rgba);
    assert_eq!(d.channels, 0, "unpremultiply: max {} in {} channels", d.max, d.channels);
    let back = library_effects::premultiply(&straight);
    let d = diff(back.data(), &get("roundtrip/back").rgba);
    assert_eq!(d.channels, 0, "premultiply: max {} in {} channels", d.max, d.channels);
}

/// `Part10.Alternate`: each number about a quarter of the way from its default to its maximum (on a snapping
/// slider's ticks, whole in a number box), the other boolean, the last option, a colour, a text.
fn alternate(values: &mut Values) {
    for (i, p) in values.params().iter().enumerate() {
        let v = match p.kind {
            ParamKind::Slider { max, default, tick, snap, .. } => {
                Value::Number(if snap && tick > 0.0 { default + ((max - default) / 4.0 / tick).round_ties_even() * tick } else { default + (max - default) / 4.0 })
            }
            ParamKind::Number { max, default, .. } => Value::Number(default + ((max - default) / 4.0).round_ties_even()),
            ParamKind::Toggle { default } => Value::Bool(!default),
            ParamKind::Choice { options, .. } => Value::Choice(options.len() - 1),
            ParamKind::Color { .. } => Value::Color([10, 200, 30, 180]),
            ParamKind::Text { .. } => Value::Text("Abc".into()),
            ParamKind::FilePath { default } => Value::Text(default.into()),
        };
        values.set(i, v);
    }
}

/// `Part10.Sampled`: a 48 x 48 grid of a big image.
fn sampled(image: &Pixmap) -> Pixmap {
    let mut grid = Pixmap::new(48, 48).unwrap();
    let (w, h) = (image.width() as usize, image.height() as usize);
    for y in 0..48 {
        for x in 0..48 {
            let s = ((y * h / 48) * w + x * w / 48) * 4;
            let d = (y * 48 + x) * 4;
            grid.data_mut()[d..d + 4].copy_from_slice(&image.data()[s..s + 4]);
        }
    }
    grid
}

/// The effects that give other pixels each time they run (random without a fixed seed), in C# as in the port, found
/// by running each twice at both sets of values. Their pixels can't be compared; their sizes are.
fn random_effects() -> std::collections::HashSet<&'static str> {
    let source = pixmap(0, W, H);
    let mut random = std::collections::HashSet::new();
    for t in LibraryType::all() {
        let Some(def) = t.definition() else { continue };
        let mut alt = def.defaults();
        alternate(&mut alt);
        for values in [def.defaults(), alt] {
            let run = || library_effects::premultiply(&def.apply(&library_effects::unpremultiply(&source), &values));
            if run().data() != run().data() {
                random.insert(t.id);
            }
        }
    }
    random
}

/// Every effect run on the test image through a library recipe, as `Part10.Write` does; also the sizes.
fn effect_runs() -> (HashMap<String, Pixmap>, String) {
    let mut images = HashMap::new();
    let mut sizes = String::new();
    let source = pixmap(0, W, H);
    for t in LibraryType::all() {
        let Some(def) = t.definition() else { continue };
        if t.id == "gamma" {
            // C# throws for it (`ArgumentNullException`), so it has no golden.
            continue;
        }
        for label in ["defaults", "alternate"] {
            let recipe = if label == "defaults" {
                SmartFilterRecipe { kind: smart_filters::LIBRARY_KIND.into(), id: t.full_name.into(), library: Some(Vec::new()), ..SmartFilterRecipe::default() }
            } else {
                if def.params.is_empty() {
                    continue;
                }
                let mut values = def.defaults();
                alternate(&mut values);
                library_effects::create_library(t, def.name, &values, 0).recipe.unwrap()
            };
            let result = library_effects::apply(&recipe, &source);
            writeln!(sizes, "size {}/{label}: {}x{}", t.id, result.width(), result.height()).unwrap();
            let image = if result.width() * result.height() <= 64 * 64 { result } else { sampled(&result) };
            images.insert(format!("effect/{}/{label}", t.id), image);
        }
    }
    (images, sizes)
}

/// The measured difference of every effect run from C#'s, in `library_baseline.txt`: `name max channels`. The effects
/// are `sharex-imaging`'s port of the Image Editor's (#198); 93 of them differ from C# even at their defaults on this
/// image. The test fails when a run gets further from C# than its baseline; `PE_WRITE_BASELINE=1` rewrites it.
fn baseline() -> HashMap<String, (u8, usize)> {
    read_text("library_baseline.txt")
        .lines()
        .filter(|l| !l.starts_with('#'))
        .map(|l| {
            let mut t = l.split(' ');
            (t.next().unwrap().to_string(), (t.next().unwrap().parse().unwrap(), t.next().unwrap().parse().unwrap()))
        })
        .collect()
}

#[test]
fn effects_through_library_recipes_match_csharp() {
    let (images, sizes) = effect_runs();
    let random = random_effects();
    // Every result has C#'s size, but for the random effects (`slice` cuts at random places).
    let effect = |line: &str| line.split(['/', ' ']).nth(1).unwrap_or("").to_string();
    let golden_sizes: Vec<String> = read_text("library.txt").lines().filter(|l| l.starts_with("size ") && !random.contains(effect(l).as_str())).map(String::from).collect();
    let sizes: Vec<String> = sizes.lines().filter(|l| !random.contains(effect(l).as_str())).map(String::from).collect();
    assert_eq!(sizes, golden_sizes, "result sizes");
    let goldens = read_pixels("library.bin");
    let mut measured = String::from("# name max-level-difference differing-channels (see tests/library_filters.rs)
");
    let base = if std::env::var("PE_WRITE_BASELINE").is_ok() { HashMap::new() } else { baseline() };
    // These draw text in Windows' fonts, so the baseline (measured on Windows) holds only where they are installed.
    const FONT_EFFECTS: [&str; 6] = ["draw_text", "text_watermark", "ascii_art", "macos_window", "polaroid_frame", "windows11_window"];
    let fonts = sharex_photo_editor::font::Font::family_exists("Segoe UI");
    if !fonts {
        println!("Segoe UI is not installed: skipping the effects that draw text ({FONT_EFFECTS:?})");
    }
    let (mut exact, mut total, mut worse) = (0, 0, Vec::new());
    for (name, g) in goldens.iter().filter(|(n, _)| n.starts_with("effect/")) {
        let id = name.split('/').nth(1).unwrap();
        if random.contains(id) || (!fonts && FONT_EFFECTS.contains(&id)) {
            continue;
        }
        total += 1;
        let p = images.get(name).unwrap_or_else(|| panic!("no Rust result for {name}"));
        let d = if p.data().len() == g.rgba.len() { diff(p.data(), &g.rgba) } else { Diff { max: 255, channels: g.rgba.len() } };
        if d.max == 0 {
            exact += 1;
            continue;
        }
        writeln!(measured, "{name} {} {}", d.max, d.channels).unwrap();
        let (max, channels) = base.get(name).copied().unwrap_or((0, 0));
        if d.max > max || d.channels > channels {
            worse.push(format!("{name}: max {} in {} channels, baseline {max} in {channels}", d.max, d.channels));
        }
    }
    println!("library.bin: {exact} of {total} exact");
    if std::env::var("PE_WRITE_BASELINE").is_ok() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/library_baseline.txt");
        std::fs::write(path, measured).unwrap();
        return;
    }
    assert!(worse.is_empty(), "{} effect runs moved further from C#:
{}", worse.len(), worse.join("
"));
}

#[test]
fn a_library_recipe_runs_its_effect_on_exactly_the_stored_values() {
    // Running through the recipe (encode, decode, convert to the effect's values) gives the pixels of running the
    // effect on the values directly, for every effect at its other values.
    let source = pixmap(0, W, H);
    let random = random_effects();
    for t in LibraryType::all() {
        let Some(def) = t.definition() else { continue };
        if def.params.is_empty() || random.contains(t.id) {
            continue;
        }
        let mut values = def.defaults();
        alternate(&mut values);
        let recipe = library_effects::create_library(t, def.name, &values, 0).recipe.unwrap();
        let direct = library_effects::premultiply(&def.apply(&library_effects::unpremultiply(&source), &values));
        assert_eq!(library_effects::apply(&recipe, &source).data(), direct.data(), "{}", t.id);
    }
}

#[test]
fn library_recipes_match_csharp() {
    let golden = read_text("library.txt");
    let mut s = String::new();
    for line in golden.lines().filter(|l| l.starts_with("smart ")) {
        let full_name = line.split('|').nth(3).unwrap();
        let t = LibraryType::by_full_name(full_name).unwrap();
        let def = t.definition().unwrap();
        // The golden lists each type twice: alternate values at index 2, then defaults at index 0.
        let alt = !s.lines().any(|l| l.split('|').nth(3) == Some(full_name));
        let mut values = def.defaults();
        if alt {
            alternate(&mut values);
        }
        let f = library_effects::create_library(t, def.name, &values, if alt { 2 } else { 0 });
        let r = f.recipe.unwrap();
        let lib: Vec<String> = r.library.unwrap().iter().map(|(k, v)| format!("{k}={v}")).collect();
        writeln!(s, "smart {}|{}|{}|{}|{}", f.name, f.key, r.kind, r.id, lib.join(",")).unwrap();
    }
    let produced: String = s;
    let expected: String = golden.lines().filter(|l| l.starts_with("smart ")).map(|l| format!("{l}\n")).collect();
    let mismatches: Vec<String> = expected.lines().zip(produced.lines()).filter(|(a, b)| a != b).map(|(a, b)| format!("C#:   {a}\nRust: {b}")).collect();
    assert!(mismatches.is_empty(), "{}", mismatches.join("\n"));

    let first = LibraryType::all().iter().find(|t| t.definition().is_some_and(|d| d.params.len() > 1)).unwrap();
    let recipe = |library: Option<Vec<(&str, &str)>>, id: &str| SmartFilterRecipe {
        kind: "library".into(),
        id: id.into(),
        library: library.map(|l| l.into_iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()),
        ..SmartFilterRecipe::default()
    };
    let cases = [
        ("known", recipe(Some(vec![("x", "d:1.5")]), first.full_name)),
        ("noValues", recipe(None, first.full_name)),
        ("unknownType", recipe(None, "ShareX.ImageEditor.Core.ImageEffects.Nothing")),
        ("badNumber", recipe(Some(vec![("x", "d:abc")]), first.full_name)),
        ("badEnum", recipe(Some(vec![("x", "e:Nope.Type|Value")]), first.full_name)),
        ("short", recipe(Some(vec![("x", "d")]), first.full_name)),
    ];
    let mut s = String::new();
    for (label, r) in &cases {
        let text = smart_filters::restore("Name", "Key", false, Some(r)).map_or("-".to_string(), |f| format!("{}|{}|{}", f.name, f.key, if f.enabled { "True" } else { "False" }));
        writeln!(s, "restore {label}: {text}").unwrap();
    }
    let expected: String = golden.lines().filter(|l| l.starts_with("restore ")).map(|l| format!("{l}\n")).collect();
    assert_eq!(s, expected);
}
