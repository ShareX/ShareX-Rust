//! Adjustment settings (`Imaging/Adjustments.cs`: `AdjustmentKind`, `AdjustmentSettings`; `ColorLut`'s data), which
//! adjustment layers and smart filters store. Applying an adjustment to pixels (`Adjustments.Apply`) is part of the
//! imaging port (PE-03); until then the compositor draws adjustment layers as if they changed nothing.

use sharex_l10n::{Key, photo_editor as s};

use crate::color::Color;
use crate::geometry::Point;
use crate::resources::GradientDefinition;

macro_rules! kinds {
    ($($kind:ident => $key:ident),* $(,)?) => {
        /// An adjustment (`AdjustmentKind`), in the C# declaration order.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum AdjustmentKind { $($kind),* }

        impl AdjustmentKind {
            pub const ALL: &'static [AdjustmentKind] = &[$(AdjustmentKind::$kind),*];

            /// The C# enum member name, which files store.
            pub fn id(self) -> &'static str {
                match self { $(AdjustmentKind::$kind => stringify!($kind)),* }
            }

            pub fn from_id(id: &str) -> Option<AdjustmentKind> {
                Self::ALL.iter().copied().find(|k| k.id() == id)
            }

            /// The adjustment's name (`AdjustmentSettings.GetName`).
            pub fn name_key(self) -> Key {
                match self { $(AdjustmentKind::$kind => s::$key),* }
            }
        }
    };
}

kinds! {
    BrightnessContrast => Adjustments_BrightnessContrast,
    Levels => Adjustments_Levels,
    Curves => Adjustments_Curves,
    Exposure => Adjustments_Exposure,
    Vibrance => Adjustments_Vibrance,
    HueSaturation => Adjustments_HueSaturation,
    ColorBalance => Adjustments_ColorBalance,
    BlackAndWhite => Adjustments_BlackAndWhite,
    PhotoFilter => Adjustments_PhotoFilter,
    ChannelMixer => Adjustments_ChannelMixer,
    ColorLookup => Adjustments_ColorLookup,
    Invert => Adjustments_Invert,
    Posterize => Adjustments_Posterize,
    Threshold => Adjustments_Threshold,
    GradientMap => Adjustments_GradientMap,
    SelectiveColor => Adjustments_SelectiveColor,
    HdrToning => Adjustments_HdrToning,
    Desaturate => Adjustments_Desaturate,
    MatchColor => Adjustments_MatchColor,
    ReplaceColor => Adjustments_ReplaceColor,
}

impl AdjustmentKind {
    pub fn name(self) -> &'static str {
        sharex_l10n::tr(self.name_key())
    }
}

/// A 3D color lookup table's data (`ColorLut`): RGB triples as little-endian 16-bit values, red fastest. The bytes are
/// shared between copies, as the C# object is shared by history.
#[derive(Clone, Debug, PartialEq)]
pub struct ColorLut {
    pub name: String,
    pub size: i32,
    pub data: std::sync::Arc<[u8]>,
    pub domain_min: [f32; 3],
    pub domain_max: [f32; 3],
}

impl Default for ColorLut {
    fn default() -> Self {
        Self { name: String::new(), size: 0, data: std::sync::Arc::from(Vec::new()), domain_min: [0.0; 3], domain_max: [1.0; 3] }
    }
}

/// The Levels channels (`LevelsChannels`).
pub const LEVELS_CHANNELS: [&str; 4] = ["rgb", "r", "g", "b"];

/// An adjustment's parameters (`AdjustmentSettings`). Values keep the order they were first set in, as .NET's
/// `Dictionary` does, so files list them the same way.
#[derive(Clone, Debug, PartialEq)]
pub struct AdjustmentSettings {
    pub kind: AdjustmentKind,
    pub values: Vec<(String, f32)>,
    /// Curves for RGB, red, green and blue in 0..255 space; `None` where C# has no list.
    pub curves: [Option<Vec<Point>>; 4],
    pub color: Color,
    pub gradient: Option<GradientDefinition>,
    pub lut: Option<ColorLut>,
    pub sample_colors: Vec<Color>,
    pub excluded_colors: Vec<Color>,
}

impl AdjustmentSettings {
    /// The settings an adjustment starts with (`new AdjustmentSettings(kind)`).
    pub fn new(kind: AdjustmentKind) -> Self {
        let mut s = Self {
            kind,
            values: Vec::new(),
            curves: [None, None, None, None],
            color: Color::rgb(0x80, 0x80, 0x80),
            gradient: None,
            lut: None,
            sample_colors: Vec::new(),
            excluded_colors: Vec::new(),
        };
        let identity = || Some(vec![Point::new(0.0, 0.0), Point::new(255.0, 255.0)]);
        use AdjustmentKind as K;
        if matches!(kind, K::Curves | K::HdrToning) {
            s.curves = [identity(), identity(), identity(), identity()];
        }
        let mut set = |pairs: &[(&str, f32)]| {
            for &(k, v) in pairs {
                s.set(k, v);
            }
        };
        match kind {
            K::BlackAndWhite => set(&[("reds", 40.0), ("yellows", 60.0), ("greens", 40.0), ("cyans", 60.0), ("blues", 20.0), ("magentas", 80.0)]),
            K::ChannelMixer => set(&[("r.r", 100.0), ("g.g", 100.0), ("b.b", 100.0)]),
            K::PhotoFilter => set(&[("density", 25.0), ("preserve", 1.0)]),
            // HdrToning.ApplyPreset(this, 0): the Default preset.
            K::HdrToning => set(&[
                ("radius", 300.0),
                ("strength", 0.52),
                ("smoothEdges", 0.0),
                ("gamma", 1.0),
                ("exposure", 0.0),
                ("detail", 30.0),
                ("shadow", 0.0),
                ("highlight", 0.0),
                ("vibrance", 0.0),
                ("saturation", 20.0),
            ]),
            K::ReplaceColor => set(&[("fuzziness", 40.0)]),
            K::MatchColor => set(&[("luminance", 100.0), ("intensity", 100.0)]),
            K::Posterize => set(&[("levels", 4.0)]),
            K::Threshold => set(&[("level", 128.0)]),
            K::ColorBalance => set(&[("preserve", 1.0)]),
            K::Exposure => set(&[("gamma", 1.0)]),
            K::Levels => {
                for ch in LEVELS_CHANNELS {
                    set(&[(&format!("{ch}.inWhite"), 255.0), (&format!("{ch}.gamma"), 1.0), (&format!("{ch}.outWhite"), 255.0)]);
                }
            }
            _ => {}
        }
        if kind == K::PhotoFilter {
            s.color = Color::rgb(0xEC, 0x8A, 0x00);
        }
        s
    }

    /// A value, or `default` when it is not set (`Get`).
    pub fn get(&self, key: &str, default: f32) -> f32 {
        self.values.iter().find(|(k, _)| k == key).map_or(default, |(_, v)| *v)
    }

    /// Sets a value, keeping its place when it is already set (`Set`).
    pub fn set(&mut self, key: &str, value: f32) {
        match self.values.iter_mut().find(|(k, _)| k == key) {
            Some(entry) => entry.1 = value,
            None => self.values.push((key.to_string(), value)),
        }
    }
}
