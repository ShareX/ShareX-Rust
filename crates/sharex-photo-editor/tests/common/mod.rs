//! Inputs and goldens shared by the parity tests. The patterns are the same integer formulas as
//! `scripts/photo-editor-parity/Fixtures.cs`, and the dumps print what `Dump` there prints.
#![allow(dead_code)]

use std::collections::HashMap;
use std::fmt::Write;
use std::path::Path;

use sharex_photo_editor::tiny_skia::Pixmap;
use sharex_photo_editor::{Layer, LayerContent, Mask, PhotoDocument, PointI, Surface, color};

pub mod project_doc;

/// The images `Part6.Files` writes: name, and whether the pixels are opaque.
pub fn image_files() -> [(&'static str, bool); 7] {
    [("png.png", false), ("jpeg.jpg", true), ("lossless.webp", false), ("bmp.bmp", false), ("opaque.bmp", true), ("gif.gif", false), ("tiff.tif", false)]
}

pub const SIZE: i32 = 16;

/// A premultiplied `0xAARRGGBB` pixel of a test pattern (`Fixtures.Pattern`).
pub fn pattern(kind: i32, x: i32, y: i32, w: i32, h: i32) -> u32 {
    let (a, r, g, b) = match kind {
        0 => ([255, 255, 200, 128, 64, 0][((x / 3 + y / 5) % 6) as usize], x * 255 / (w - 1), y * 255 / (h - 1), ((x ^ y) * 16) & 255),
        1 => ([255, 180, 90, 255, 30][((x + 2 * y) % 5) as usize], 255 - x * 255 / (w - 1), (x * y * 7) & 255, y * 255 / (h - 1)),
        _ => ([255, 230, 140][((x + y) % 3) as usize], (x * 47) & 255, 255 - y * 255 / (h - 1), (x * y * 13) & 255),
    };
    let p = |c: i32| ((c * a + 127) / 255) as u32;
    ((a as u32) << 24) | (p(r) << 16) | (p(g) << 8) | p(b)
}

pub fn mask_pattern(kind: i32, x: i32, y: i32, w: i32, h: i32) -> u8 {
    match kind {
        0 => ((x + y) * 255 / (w + h - 2)) as u8,
        _ => {
            if x < w / 2 {
                255
            } else {
                (y * 255 / (h - 1)) as u8
            }
        }
    }
}

pub fn pixmap(kind: i32, w: i32, h: i32) -> Pixmap {
    let mut pixmap = Pixmap::new(w as u32, h as u32).unwrap();
    for (i, px) in pixmap.data_mut().chunks_exact_mut(4).enumerate() {
        color::store(px, pattern(kind, i as i32 % w, i as i32 / w, w, h));
    }
    pixmap
}

pub fn surface(kind: i32, w: i32, h: i32) -> Surface {
    Surface::from_pixmap(pixmap(kind, w, h))
}

pub fn mask(kind: i32) -> Mask {
    mask_sized(kind, SIZE, SIZE)
}

pub fn mask_sized(kind: i32, w: i32, h: i32) -> Mask {
    let data = (0..w * h).map(|i| mask_pattern(kind, i % w, i / w, w, h)).collect();
    Mask::from_data(w, h, data)
}

pub fn raster(name: &str, kind: i32) -> Layer {
    raster_at(name, kind, SIZE, SIZE, 0, 0)
}

pub fn raster_at(name: &str, kind: i32, w: i32, h: i32, ox: i32, oy: i32) -> Layer {
    Layer::raster(name, surface(kind, w, h), PointI::new(ox, oy))
}

/// A 16 x 16 document with no background holding these layers, the top one active (`Fixtures.Doc`).
pub fn doc(layers: Vec<Layer>) -> PhotoDocument {
    let mut doc = PhotoDocument::with_options(SIZE, SIZE, 72.0, false, None);
    doc.title = "Test".into();
    let root = doc.root().id();
    for layer in layers {
        doc.add_to_group(root, layer, None);
    }
    doc.active_layer = doc.root().children().last().map(|l| l.id());
    doc
}

pub fn rgba(pixmap: &Pixmap) -> Vec<u8> {
    pixmap.data().to_vec()
}

pub fn hash(data: &[u8]) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for &b in data {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

pub struct Golden {
    pub width: i32,
    pub height: i32,
    pub rgba: Vec<u8>,
}

/// Reads a pixel golden written by `PixelWriter`.
pub fn read_pixels(name: &str) -> Vec<(String, Golden)> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden").join(name);
    let data = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    assert_eq!(&data[..8], b"SXPEGLD1");
    let mut pos = 8;
    let take = |pos: &mut usize, n: usize| {
        let s = data[*pos..*pos + n].to_vec();
        *pos += n;
        s
    };
    let mut out = Vec::new();
    while pos < data.len() {
        let take = |n: usize| take(&mut pos, n);
        let mut take = take;
        let n = u16::from_le_bytes(take(2).try_into().unwrap()) as usize;
        let name = String::from_utf8(take(n)).unwrap();
        let width = i32::from_le_bytes(take(4).try_into().unwrap());
        let height = i32::from_le_bytes(take(4).try_into().unwrap());
        let len = i32::from_le_bytes(take(4).try_into().unwrap()) as usize;
        let rgba = take(len);
        out.push((name, Golden { width, height, rgba }));
    }
    out
}

pub fn read_text(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden").join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display())).replace("\r\n", "\n")
}

/// How far an image is from its golden: the largest channel difference and the number of differing channels.
#[derive(Default, Clone, Copy, Debug)]
pub struct Diff {
    pub max: u8,
    pub channels: usize,
}

pub fn diff(actual: &[u8], expected: &[u8]) -> Diff {
    assert_eq!(actual.len(), expected.len(), "image size");
    let mut d = Diff::default();
    for (a, e) in actual.iter().zip(expected) {
        let delta = a.abs_diff(*e);
        if delta > 0 {
            d.channels += 1;
            d.max = d.max.max(delta);
        }
    }
    d
}

/// Compares every produced image with its golden. `tolerance` gives, for a case name, the largest channel difference
/// and the most channels allowed to differ (`None`: exact). Prints the differences.
pub fn compare_all(golden: &str, produced: &HashMap<String, Pixmap>, tolerance: &dyn Fn(&str) -> Option<(u8, usize)>) {
    let goldens = read_pixels(golden);
    assert_eq!(goldens.len(), produced.len(), "{golden}: number of cases");
    let mut failures = Vec::new();
    let mut report = String::new();
    let (mut exact, mut within) = (0, 0);
    for (name, g) in &goldens {
        let actual = produced.get(name).unwrap_or_else(|| panic!("{golden}: no Rust result for {name}"));
        assert_eq!((actual.width() as i32, actual.height() as i32), (g.width, g.height), "{name}: size");
        let d = diff(actual.data(), &g.rgba);
        let (allowed, channels) = tolerance(name).unwrap_or((0, 0));
        if d.max == 0 {
            exact += 1;
        } else {
            within += 1;
            writeln!(report, "{name}: max {} in {} channels", d.max, d.channels).unwrap();
        }
        if d.max > allowed || d.channels > channels {
            failures.push(format!("{name}: max {} in {} channels, allowed {allowed} in {channels}", d.max, d.channels));
        }
    }
    println!("{golden}: {exact} exact, {within} within tolerance\n{report}");
    assert!(failures.is_empty(), "{golden}:\n{}", failures.join("\n"));
}

pub fn b(v: bool) -> &'static str {
    if v { "1" } else { "0" }
}

/// The document's structure as `Dump.Document` prints it.
pub fn dump_document(doc: &PhotoDocument) -> String {
    let mut s = String::new();
    let name = |id: Option<u64>| id.and_then(|id| doc.find_layer(id)).map_or("-".to_string(), |l| format!("\"{}\"", l.name));
    let selected: Vec<String> = doc.selected_layers().iter().map(|&id| doc.find_layer(id).unwrap().name.clone()).collect();
    let selection = doc.selection().map_or("-".to_string(), |m| hash(m.data()));
    writeln!(
        s,
        "doc {}x{} res={} active={} editingMask={} selected=[{}] selection={}",
        doc.width(),
        doc.height(),
        doc.resolution,
        name(doc.active_layer),
        b(doc.editing_mask),
        selected.join(","),
        selection
    )
    .unwrap();
    fn walk(s: &mut String, layer: &Layer, depth: usize) {
        for child in layer.children() {
            writeln!(s, "{}{}", " ".repeat(depth * 2), dump_layer(child)).unwrap();
            if child.is_group() {
                walk(s, child, depth + 1);
            }
        }
    }
    walk(&mut s, doc.root(), 1);
    s
}

pub fn dump_layer(l: &Layer) -> String {
    let mut s = format!(
        "{} \"{}\" vis={} op={} fill={} blend={} clip={} locks={}{}{}{} bg={} link={} mask={} maskOn={}",
        l.kind().id(),
        l.name,
        b(l.visible),
        l.opacity,
        l.fill_opacity,
        l.blend_mode.id(),
        b(l.is_clipped),
        b(l.lock_transparency),
        b(l.lock_pixels),
        b(l.lock_position),
        b(l.lock_all),
        b(l.is_background),
        l.link_id,
        l.mask.as_ref().map_or("-".to_string(), |m| hash(m.data())),
        b(l.mask_enabled)
    );
    match &l.content {
        LayerContent::Raster(r) => write!(
            s,
            " off={},{} size={}x{} px={}",
            r.offset.x,
            r.offset.y,
            r.surface.width(),
            r.surface.height(),
            hash(r.surface.pixmap().data())
        )
        .unwrap(),
        LayerContent::Group(g) => write!(
            s,
            " expanded={} artboard={}",
            b(g.expanded),
            g.artboard_bounds.map_or("-".to_string(), |a| format!("{},{},{},{}", a.left, a.top, a.right, a.bottom))
        )
        .unwrap(),
        LayerContent::Fill(f) => write!(
            s,
            " fill={} color={} gradient={} pattern={} scale={}",
            f.fill_kind.id(),
            f.color.to_hex(true),
            gradient(&f.gradient),
            f.pattern.as_ref().map_or("-", |p| p.name.as_str()),
            f.pattern_scale
        )
        .unwrap(),
        LayerContent::SmartObject(so) => write!(
            s,
            " source={}x{} px={} transform={} filters={}",
            so.source.width(),
            so.source.height(),
            hash(so.source.pixmap().data()),
            so.transform.values.iter().map(|v| v.to_string()).collect::<Vec<_>>().join(","),
            so.filters.len()
        )
        .unwrap(),
        LayerContent::Adjustment(a) => write!(
            s,
            " adjustment={} values={} gradient={}",
            a.settings.kind.id(),
            a.settings.values.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join(";"),
            a.settings.gradient.as_ref().map_or("-".to_string(), gradient)
        )
        .unwrap(),
        _ => {}
    }
    match &l.style {
        None => s.push_str(" style=-"),
        Some(st) => write!(
            s,
            " style={}{}{}{}{}/{}",
            b(st.drop_shadow),
            b(st.stroke),
            b(st.outer_glow),
            b(st.color_overlay),
            b(st.inner_shadow),
            st.stroke_size
        )
        .unwrap(),
    }
    s
}

pub fn gradient(g: &sharex_photo_editor::GradientDefinition) -> String {
    let stops: Vec<String> = g.stops.iter().map(|s| format!("{}:{}", s.position, s.color.to_hex(true))).collect();
    format!("{}/{}/{}/{}/{}", g.name, g.gradient_type.id(), g.angle, b(g.reverse), stops.join(";"))
}

/// Splits a text golden into its `## label` sections.
pub fn sections(text: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for line in text.lines() {
        if let Some(label) = line.strip_prefix("## ") {
            out.push((label.to_string(), String::new()));
        } else if let Some(last) = out.last_mut() {
            last.1.push_str(line);
            last.1.push('\n');
        }
    }
    out
}

/// Splits a line into its numbers and the text between them.
fn tokens(line: &str) -> (Vec<f64>, Vec<String>) {
    let mut numbers = Vec::new();
    let mut texts = vec![String::new()];
    let mut chars = line.chars().peekable();
    while let Some(&c) = chars.peek() {
        let starts_number = c.is_ascii_digit() || (c == '-' && texts.last().is_some_and(|t| !t.ends_with(|x: char| x.is_alphanumeric())));
        if starts_number {
            let mut n = String::new();
            n.push(c);
            chars.next();
            while let Some(&d) = chars.peek() {
                if d.is_ascii_digit() || d == '.' || d == 'E' || d == 'e' || ((d == '-' || d == '+') && n.ends_with(['E', 'e'])) {
                    n.push(d);
                    chars.next();
                } else {
                    break;
                }
            }
            match n.parse::<f64>() {
                Ok(v) => {
                    numbers.push(v);
                    texts.push(String::new());
                }
                Err(_) => texts.last_mut().unwrap().push_str(&n),
            }
        } else {
            texts.last_mut().unwrap().push(c);
            chars.next();
        }
    }
    (numbers, texts)
}

/// The largest difference between the numbers of two lines whose other text is the same, or `None` when the text
/// differs.
pub fn line_number_diff(a: &str, b: &str) -> Option<f64> {
    let (na, ta) = tokens(a);
    let (nb, tb) = tokens(b);
    if ta != tb || na.len() != nb.len() {
        return None;
    }
    Some(na.iter().zip(&nb).map(|(x, y)| (x - y).abs()).fold(0.0, f64::max))
}

/// Compares two text sections line by line, allowing numbers to differ by up to `tolerance`. Returns the largest
/// number difference, or an error describing the first line that differs otherwise.
pub fn compare_section(actual: &str, expected: &str, tolerance: f64) -> Result<f64, String> {
    let (a, e): (Vec<&str>, Vec<&str>) = (actual.lines().collect(), expected.lines().collect());
    if a.len() != e.len() {
        return Err(format!("{} lines, C# has {}", a.len(), e.len()));
    }
    let mut max = 0.0f64;
    for (x, y) in a.iter().zip(&e) {
        match line_number_diff(x, y) {
            Some(d) if d <= tolerance => max = max.max(d),
            Some(d) => return Err(format!("numbers off by {d}:\nC#:   {y}\nRust: {x}")),
            None => return Err(format!("C#:   {y}\nRust: {x}")),
        }
    }
    Ok(max)
}
