//! `System.Drawing` values as ShareX's JSON stores them: `"x, y"`, `"w, h"` and `"x, y, w, h"` strings.

use serde::{Deserialize, Deserializer, Serialize, Serializer};

fn numbers(s: &str) -> Vec<i32> {
    s.split(',')
        .filter_map(|p| p.trim().parse::<f64>().ok())
        .map(|v| v as i32)
        .collect()
}

/// `System.Drawing.Point`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DPoint {
    pub x: i32,
    pub y: i32,
}

/// `System.Drawing.Size`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DSize {
    pub width: i32,
    pub height: i32,
}

/// `System.Drawing.Rectangle`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl DRect {
    pub fn is_empty(&self) -> bool {
        self.width <= 0 || self.height <= 0
    }
}

macro_rules! string_struct {
    ($ty:ident, [$($field:ident),*]) => {
        impl Serialize for $ty {
            fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                s.serialize_str(&[$(self.$field.to_string()),*].join(", "))
            }
        }

        impl<'de> Deserialize<'de> for $ty {
            fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                let v = serde_json::Value::deserialize(d)?;
                let n = match &v {
                    serde_json::Value::String(s) => numbers(s),
                    _ => Vec::new(),
                };
                let mut it = n.into_iter();
                Ok($ty { $($field: it.next().unwrap_or(0)),* })
            }
        }
    };
}

string_struct!(DPoint, [x, y]);
string_struct!(DSize, [width, height]);
string_struct!(DRect, [x, y, width, height]);

/// `System.Drawing.Color` as Json.NET writes it through its type converter: `"R, G, B"` when opaque, `"A, R, G, B"`
/// otherwise, or a known color name such as `"Transparent"`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DColor(pub sharex_annotate::Rgba8);

impl Default for DColor {
    fn default() -> Self {
        DColor(sharex_annotate::Rgba8::BLACK)
    }
}

impl DColor {
    pub fn parse(s: &str) -> Option<DColor> {
        use sharex_annotate::Rgba8;
        let t = s.trim();
        let parts: Vec<&str> = t.split(',').map(str::trim).collect();
        if parts.len() >= 3 {
            let n: Vec<u8> = parts.iter().filter_map(|p| p.parse::<i32>().ok()).map(|v| v.clamp(0, 255) as u8).collect();
            return match n.as_slice() {
                [r, g, b] => Some(DColor(Rgba8 { r: *r, g: *g, b: *b, a: 255 })),
                [a, r, g, b] => Some(DColor(Rgba8 { r: *r, g: *g, b: *b, a: *a })),
                _ => None,
            };
        }
        let named = match t.to_ascii_lowercase().as_str() {
            "transparent" => Rgba8::TRANSPARENT,
            "black" => Rgba8::BLACK,
            "white" => Rgba8::WHITE,
            "red" => Rgba8::rgb(0xFF0000),
            "lime" => Rgba8::rgb(0x00FF00),
            "blue" => Rgba8::rgb(0x0000FF),
            "yellow" => Rgba8::rgb(0xFFFF00),
            "cornflowerblue" => Rgba8::rgb(0x6495ED),
            _ => return Rgba8::from_known_name(t).or_else(|| Rgba8::parse(t)).map(DColor),
        };
        Some(DColor(named))
    }
}

impl Serialize for DColor {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let c = self.0;
        let text = if c.a == 255 { format!("{}, {}, {}", c.r, c.g, c.b) } else { format!("{}, {}, {}, {}", c.a, c.r, c.g, c.b) };
        s.serialize_str(&text)
    }
}

impl<'de> Deserialize<'de> for DColor {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let v = serde_json::Value::deserialize(d)?;
        Ok(match &v {
            serde_json::Value::String(s) => DColor::parse(s).unwrap_or_default(),
            _ => DColor::default(),
        })
    }
}

#[cfg(test)]
mod color_tests {
    use super::DColor;
    use sharex_annotate::Rgba8;

    #[test]
    fn drawing_colors_round_trip() {
        let c: Vec<DColor> = serde_json::from_str(r##"["255, 0, 0", "128, 1, 2, 3", "Transparent", "#FF00FF00"]"##).unwrap();
        assert_eq!(c[0].0, Rgba8::rgb(0xFF0000));
        assert_eq!(c[1].0, Rgba8 { r: 1, g: 2, b: 3, a: 128 });
        assert_eq!(c[2].0, Rgba8::TRANSPARENT);
        assert_eq!(c[3].0, Rgba8::rgb(0x00FF00));
        // Any `KnownColor` web color name.
        assert_eq!(DColor::parse("LightGray").map(|c| c.0), Some(Rgba8::rgb(0xD3D3D3)));
        assert_eq!(serde_json::to_string(&c[..2]).unwrap(), r#"["255, 0, 0","128, 1, 2, 3"]"#);
    }
}
