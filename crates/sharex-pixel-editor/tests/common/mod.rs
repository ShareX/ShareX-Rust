//! Shared by the parity tests: the generator and encodings of `scripts/pixel-editor-parity/Golden.cs`, and the
//! comparison against its golden files.

#![allow(dead_code)]

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use serde_json::{Value, json};
use sharex_pixel_editor::{CelImage, CelImageId, LayerId, LayerKind, PixelBuffer, RectI, SelectionMask, Sprite, argb, compositor};

/// The harness's xorshift generator.
pub struct Rng(u32);

impl Rng {
    pub fn new(seed: u32) -> Self {
        Rng(if seed == 0 { 1 } else { seed })
    }

    pub fn next(&mut self) -> u32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        x
    }

    pub fn int(&mut self, n: i32) -> i32 {
        (self.next() % n as u32) as i32
    }

    pub fn color(&mut self) -> u32 {
        let rgb = self.next() & 0xFF_FFFF;
        const ALPHAS: [i32; 8] = [0, 255, 255, 255, 128, 127, 1, 254];
        let pick = self.int(10);
        let a = if (pick as usize) < ALPHAS.len() { ALPHAS[pick as usize] } else { self.int(256) };
        ((a as u32) << 24) | rgb
    }

    pub fn coarse_color(&mut self) -> u32 {
        let r = self.int(9) * 32;
        let g = self.int(9) * 32;
        let b = self.int(9) * 32;
        argb::make(255, r, g, b)
    }

    pub fn buffer(&mut self, w: i32, h: i32, coarse: bool) -> PixelBuffer {
        let mut buffer = PixelBuffer::new(w, h);
        for p in buffer.pixels_mut() {
            let c = if coarse { self.coarse_color() } else { self.color() };
            *p = if c >> 24 == 0 { 0 } else { c };
        }
        buffer
    }

    pub fn unit(&mut self) -> f32 {
        self.int(1001) as f32 / 1000.0
    }
}

pub fn hex(c: u32) -> Value {
    Value::String(format!("{c:08X}"))
}

pub fn colors(colors: &[u32]) -> Value {
    Value::Array(colors.iter().map(|&c| hex(c)).collect())
}

pub fn f(v: f32) -> String {
    format!("{:08X}", v.to_bits())
}

pub fn buffer(b: &PixelBuffer) -> Value {
    let mut text = format!("{}x{}:", b.width(), b.height());
    for p in b.pixels() {
        text.push_str(&format!("{p:08X}"));
    }
    Value::String(text)
}

pub fn rect(r: RectI) -> Value {
    json!([r.left, r.top, r.right, r.bottom])
}

pub fn opt_rect(r: Option<RectI>) -> Value {
    r.map_or(Value::Null, rect)
}

pub fn mask(m: Option<&SelectionMask>) -> Value {
    match m {
        None => Value::Null,
        Some(m) => json!({
            "w": m.width(),
            "h": m.height(),
            "bounds": rect(m.bounds()),
            "data": m.data().iter().map(|&v| if v { '1' } else { '0' }).collect::<String>(),
        }),
    }
}

pub fn ints(values: impl IntoIterator<Item = i32>) -> Value {
    Value::Array(values.into_iter().map(Value::from).collect())
}

/// Loads `tests/golden/<name>.json` and compares checks against it, collecting every difference.
pub struct GoldenFile {
    name: String,
    expected: BTreeMap<String, Value>,
    seen: Vec<String>,
    failures: Vec<String>,
}

impl GoldenFile {
    pub fn load(name: &str) -> Self {
        let path = format!("{}/tests/golden/{name}.json", env!("CARGO_MANIFEST_DIR"));
        let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
        let root: Value = serde_json::from_str(&text).expect("golden JSON");
        let mut expected = BTreeMap::new();
        for check in root["checks"].as_array().expect("checks") {
            expected.insert(check["name"].as_str().expect("name").to_owned(), check["value"].clone());
        }
        Self { name: name.to_owned(), expected, seen: Vec::new(), failures: Vec::new() }
    }

    /// The names of the checks in the file, for golden files that carry their own inputs.
    pub fn names(&self) -> Vec<String> {
        self.expected.keys().cloned().collect()
    }

    pub fn check(&mut self, name: &str, actual: Value) {
        self.seen.push(name.to_owned());
        match self.expected.get(name) {
            None => self.failures.push(format!("{name}: not in the golden file")),
            Some(expected) if *expected != actual => {
                let mut detail = String::new();
                describe(&mut detail, name, expected, &actual);
                self.failures.push(detail);
            }
            Some(_) => {}
        }
    }

    /// The expected value of a check the test compares itself (with a tolerance), as an array.
    pub fn take(&mut self, name: &str) -> Vec<Value> {
        self.seen.push(name.to_owned());
        self.expected.get(name).and_then(Value::as_array).cloned().unwrap_or_else(|| panic!("{name}: not an array in the golden file"))
    }

    /// The expected value of a check the test compares itself, as an object.
    pub fn take_object(&mut self, name: &str) -> serde_json::Map<String, Value> {
        self.seen.push(name.to_owned());
        self.expected.get(name).and_then(Value::as_object).cloned().unwrap_or_else(|| panic!("{name}: not an object in the golden file"))
    }

    /// Panics with every difference, and with checks the golden file has that the test never made.
    pub fn finish(self) {
        let mut failures = self.failures;
        for name in self.expected.keys() {
            if !self.seen.contains(name) {
                failures.push(format!("{name}: in the golden file but not checked"));
            }
        }
        assert!(failures.is_empty(), "{}.json: {} difference(s)\n{}", self.name, failures.len(), failures.join("\n"));
    }
}

/// Names the first places two values differ, a few at most.
fn describe(out: &mut String, path: &str, expected: &Value, actual: &Value) {
    if out.lines().count() > 12 {
        return;
    }
    match (expected, actual) {
        (Value::Array(e), Value::Array(a)) if e.len() == a.len() => {
            for (i, (e, a)) in e.iter().zip(a).enumerate() {
                if e != a {
                    describe(out, &format!("{path}[{i}]"), e, a);
                }
            }
        }
        (Value::Object(e), Value::Object(a)) => {
            for (k, ev) in e {
                match a.get(k) {
                    Some(av) if av == ev => {}
                    Some(av) => describe(out, &format!("{path}.{k}"), ev, av),
                    None => out.push_str(&format!("{path}.{k}: missing\n")),
                }
            }
            for k in a.keys().filter(|k| !e.contains_key(*k)) {
                out.push_str(&format!("{path}.{k}: unexpected\n"));
            }
        }
        (Value::String(e), Value::String(a)) if e.contains(':') && e.len() == a.len() => {
            // A buffer: name the first pixel that differs.
            let at = e.bytes().zip(a.bytes()).position(|(x, y)| x != y).unwrap_or(0);
            let start = e.find(':').map_or(0, |i| i + 1);
            let pixel = at.saturating_sub(start) / 8;
            let s = start + pixel * 8;
            out.push_str(&format!("{path}: pixel {pixel} expected {} got {}\n", &e[s..s + 8], &a[s..s + 8]));
        }
        _ => {
            let (mut e, mut a) = (expected.to_string(), actual.to_string());
            e.truncate(200);
            a.truncate(200);
            out.push_str(&format!("{path}: expected {e} got {a}\n"));
        }
    }
}

// ------------------------------------------------------------------ sprites

/// The twin of `DocumentScenarios.Dump`.
pub fn dump(sprite: &Sprite) -> Value {
    let mut numbers: HashMap<CelImageId, usize> = HashMap::new();
    let mut images = Vec::new();
    let mut layers = Vec::new();
    for layer in sprite.all_layers() {
        let mut item = json!({
            "id": layer.id.0,
            "name": layer.name,
            "parent": sprite.parent_of(layer.id).map_or(-1, |p| p.0),
            "depth": sprite.depth(layer.id),
            "visible": layer.visible,
            "locked": layer.locked,
            "opacity": layer.opacity,
            "blend": layer.blend.name(),
            "effectively_visible": sprite.is_effectively_visible(layer.id),
            "effectively_locked": sprite.is_effectively_locked(layer.id),
        });
        match &layer.kind {
            LayerKind::Group(group) => item["collapsed"] = json!(group.collapsed),
            LayerKind::Pixel(pixels) => {
                item["reference"] = json!(pixels.is_reference);
                let mut cels = Vec::new();
                for cel in &pixels.cels {
                    let Some(cel) = cel else {
                        cels.push(Value::Null);
                        continue;
                    };
                    let next = numbers.len();
                    let number = *numbers.entry(cel.image).or_insert_with(|| {
                        images.push(buffer(&sprite.image(cel.image).unwrap().buffer));
                        next
                    });
                    cels.push(json!([number, cel.opacity]));
                }
                item["cels"] = Value::Array(cels);
                item["linked"] = Value::Array((0..pixels.cels.len() as i32).map(|f| Value::Bool(sprite.is_linked(layer.id, f))).collect());
            }
        }
        layers.push(item);
    }
    let h = sprite.history();
    json!({
        "w": sprite.width(),
        "h": sprite.height(),
        "active_layer": sprite.active_layer().map_or(-1, |l| l.0),
        "active_pixel_layer": sprite.active_pixel_layer().map_or(-1, |l| l.0),
        "active_frame": sprite.active_frame(),
        "range": [sprite.range_from(), sprite.range_to()],
        "frames": ints(sprite.frames.iter().map(|f| f.duration)),
        "palette": colors(&sprite.palette),
        "selection": mask(sprite.selection.as_deref()),
        "layers": layers,
        "rows": ints(sprite.root().rows(false).iter().map(|l| l.id.0)),
        "rows_all": ints(sprite.root().rows(true).iter().map(|l| l.id.0)),
        "images": images,
        "flat": Value::Array((0..sprite.frame_count()).map(|f| buffer(&compositor::flatten(sprite, f, false, None))).collect()),
        "history": {
            "index": h.index(),
            "count": h.count(),
            "names": h.names().collect::<Vec<_>>(),
            "can_undo": h.can_undo(),
            "can_redo": h.can_redo(),
            "undo_name": h.undo_name(),
            "redo_name": h.redo_name(),
            "modified": h.is_modified(),
        },
        "tags": Value::Array(sprite.tags.iter().map(|t| json!({
            "name": t.name, "from": t.from, "to": t.to, "color": hex(t.color), "direction": t.direction.name(), "repeat": t.repeat,
        })).collect()),
        "slices": Value::Array(sprite.slices.iter().map(|s| json!({
            "name": s.name, "bounds": rect(s.bounds), "color": hex(s.color), "center": opt_rect(s.center),
            "pivot": s.pivot.map_or(Value::Null, |p| json!([p.x, p.y])),
        })).collect()),
        "dirty": sprite.is_dirty(),
        "display_name": sprite.display_name(),
    })
}

pub fn paint(sprite: &mut Sprite, layer: LayerId, frame: i32, rng: &mut Rng, count: i32) {
    let (w, h) = (sprite.width(), sprite.height());
    let target = sprite.get_writable(layer, frame);
    for _ in 0..count {
        let x = rng.int(w);
        let y = rng.int(h);
        let c = rng.color() | 0xFF00_0000;
        target.set(x, y, c);
    }
}

/// The twin of `OpsScenarios.Dump`.
pub fn ops_dump(sprite: &Sprite) -> Value {
    let mut value = dump(sprite);
    value["total_duration"] = json!(sprite.total_duration());
    value["tag_at"] = Value::Array((-1..sprite.frame_count() + 1).map(|f| sprite.tag_at(f).map_or(Value::Null, |t| json!(t.name))).collect());
    let mut tilesets = Vec::new();
    for id in sprite.pixel_layer_ids() {
        let layer = sprite.pixel_layer(id).unwrap();
        let Some(set) = &layer.tileset else { continue };
        let images: Vec<Option<&CelImage>> = layer.cels.iter().map(|c| c.and_then(|c| sprite.image(c.image))).collect();
        tilesets.push(json!({
            "layer": id.0,
            "tile_width": set.tile_width,
            "tile_height": set.tile_height,
            "tiles": Value::Array(set.tiles.iter().map(|t| buffer(t)).collect()),
            "maps": Value::Array(images.iter().map(|i| i.and_then(|i| i.map.as_ref()).map_or(Value::Null, |m| ints(m.iter().copied()))).collect()),
            "rendered": Value::Array(images.iter().map(|i| i.map_or(Value::Null, |i| json!(i.rendered.as_ref().is_some_and(|r| Arc::ptr_eq(r, &i.buffer))))).collect()),
        }));
    }
    value["tilesets"] = Value::Array(tilesets);
    value
}
