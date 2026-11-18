//! Enums serialized the way ShareX's Newtonsoft.Json `StringEnumConverter` writes them: by name, with
//! `[Flags]` enums as comma separated names. Reading is lenient like ShareX's settings loader: numbers are
//! accepted and unknown names fall back to the default.

/// Defines an enum written by name. The first variant is the default (C#'s `default(T)`).
#[macro_export]
macro_rules! named_enum {
    (
        $(#[$meta:meta])*
        $vis:vis enum $name:ident { $($(#[$vmeta:meta])* $variant:ident),* $(,)? }
    ) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        $vis enum $name { $($(#[$vmeta])* $variant),* }

        impl Default for $name {
            fn default() -> Self {
                Self::ALL[0]
            }
        }

        impl $name {
            pub const ALL: &'static [$name] = &[$($name::$variant),*];

            pub fn name(self) -> &'static str {
                match self { $($name::$variant => stringify!($variant)),* }
            }

            pub fn from_name(s: &str) -> Option<Self> {
                let s = s.trim();
                Self::ALL.iter().copied().find(|v| v.name().eq_ignore_ascii_case(s))
            }

            pub fn index(self) -> usize {
                Self::ALL.iter().position(|v| *v == self).unwrap_or(0)
            }
        }

        impl serde::Serialize for $name {
            fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                s.serialize_str(self.name())
            }
        }

        impl<'de> serde::Deserialize<'de> for $name {
            fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                let v = serde_json::Value::deserialize(d)?;
                Ok(match v {
                    serde_json::Value::String(s) => Self::from_name(&s).unwrap_or_default(),
                    serde_json::Value::Number(n) => n.as_u64().and_then(|i| Self::ALL.get(i as usize).copied()).unwrap_or_default(),
                    _ => Self::default(),
                })
            }
        }
    };
}

/// Defines a `[Flags]` enum: `None` is 0 and each flag is a bit. Written as `"A, B"` in ascending bit order.
#[macro_export]
macro_rules! flags_enum {
    (
        $(#[$meta:meta])*
        $vis:vis struct $name:ident { $($flag:ident = $bit:expr),* $(,)? }
    ) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
        $vis struct $name(pub u64);

        #[allow(non_upper_case_globals)]
        impl $name {
            pub const None: $name = $name(0);
            $(pub const $flag: $name = $name(1u64 << $bit);)*
            /// The flags with their names, in bit order.
            pub const ALL: &'static [($name, &'static str)] = &[$(($name(1u64 << $bit), stringify!($flag))),*];

            pub fn contains(self, other: $name) -> bool {
                other.0 != 0 && self.0 & other.0 == other.0
            }

            pub fn is_empty(self) -> bool {
                self.0 == 0
            }

            pub fn set(&mut self, other: $name, on: bool) {
                if on { self.0 |= other.0 } else { self.0 &= !other.0 }
            }

            /// Toggles `other` (`EnumExtensions.Swap`).
            pub fn toggle(&mut self, other: $name) {
                self.0 ^= other.0;
            }

            pub fn name_of(flag: $name) -> &'static str {
                Self::ALL.iter().find(|(f, _)| *f == flag).map(|(_, n)| *n).unwrap_or("None")
            }

            pub fn to_names(self) -> String {
                if self.0 == 0 {
                    return "None".to_string();
                }
                Self::ALL.iter().filter(|(f, _)| self.contains(*f)).map(|(_, n)| *n).collect::<Vec<_>>().join(", ")
            }

            pub fn from_names(s: &str) -> Self {
                let mut out = $name(0);
                for part in s.split(',') {
                    let part = part.trim();
                    if let Some((f, _)) = Self::ALL.iter().find(|(_, n)| n.eq_ignore_ascii_case(part)) {
                        out.0 |= f.0;
                    } else if let Ok(n) = part.parse::<u64>() {
                        out.0 |= n;
                    }
                }
                out
            }
        }

        impl std::ops::BitOr for $name {
            type Output = $name;
            fn bitor(self, rhs: $name) -> $name {
                $name(self.0 | rhs.0)
            }
        }

        impl std::ops::BitOrAssign for $name {
            fn bitor_assign(&mut self, rhs: $name) {
                self.0 |= rhs.0;
            }
        }

        impl serde::Serialize for $name {
            fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                s.serialize_str(&self.to_names())
            }
        }

        impl<'de> serde::Deserialize<'de> for $name {
            fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                let v = serde_json::Value::deserialize(d)?;
                Ok(match v {
                    serde_json::Value::String(s) => Self::from_names(&s),
                    serde_json::Value::Number(n) => $name(n.as_u64().unwrap_or(0)),
                    _ => $name(0),
                })
            }
        }
    };
}
