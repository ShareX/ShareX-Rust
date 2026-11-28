//! Shared by the parity tests: the generator and encodings of `scripts/pixel-editor-parity/Golden.cs`, and the
//! comparison against its golden files.

#![allow(dead_code)]

use std::collections::BTreeMap;

use serde_json::{Value, json};
use sharex_pixel_editor::{PixelBuffer, RectI, SelectionMask, argb};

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
