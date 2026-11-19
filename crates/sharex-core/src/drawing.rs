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
