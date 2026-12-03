//! The Filter menu (`Imaging/Filters.cs`: `FilterParameter`, `FilterContext`, `FilterDefinition`, `Filters.All`):
//! every filter with its category, name, parameters and how it runs. The pixel operations are in
//! [`crate::imaging::filter_ops`].

use sharex_l10n::{Key, photo_editor as s};
use std::sync::OnceLock;
use tiny_skia::Pixmap;

use crate::color::Color;
use crate::imaging::filter_ops as ops;

/// A filter's parameter as the generic dialog shows it (`FilterParameter`): a slider, or a choice of `options`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FilterParameter {
    pub key: &'static str,
    pub label_key: Key,
    pub minimum: f32,
    pub maximum: f32,
    pub default: f32,
    pub step: f32,
    pub options: Option<&'static [Key]>,
}

impl FilterParameter {
    pub fn label(&self) -> &'static str {
        sharex_l10n::tr(self.label_key)
    }
}

/// The colours and seed a filter runs with (`FilterContext`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FilterContext {
    pub foreground: Color,
    pub background: Color,
    pub seed: i32,
}

impl Default for FilterContext {
    fn default() -> Self {
        Self { foreground: Color::BLACK, background: Color::WHITE, seed: 1 }
    }
}

/// A filter's values by parameter key, in the order they were set (a C# `Dictionary<string, float>`).
pub type FilterValues = Vec<(String, f32)>;

/// A filter of the Filter menu (`FilterDefinition`).
pub struct FilterDefinition {
    pub category: &'static str,
    /// The stable identifier, used in command ids and saved smart filters (`Name`).
    pub name: &'static str,
    pub display_key: Key,
    pub parameters: &'static [FilterParameter],
    apply: fn(&Pixmap, &FilterValues, &FilterContext) -> Pixmap,
}

impl std::fmt::Debug for FilterDefinition {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "FilterDefinition({}|{})", self.category, self.name)
    }
}

impl FilterDefinition {
    pub fn display_name(&self) -> &'static str {
        sharex_l10n::tr(self.display_key)
    }

    /// Runs the filter on a copy of `source` (`Apply`).
    pub fn apply(&self, source: &Pixmap, values: &FilterValues, context: &FilterContext) -> Pixmap {
        (self.apply)(source, values, context)
    }

    /// Every parameter at its default (`Defaults`).
    pub fn defaults(&self) -> FilterValues {
        self.parameters.iter().map(|p| (p.key.to_string(), p.default)).collect()
    }

    /// `Key`: the name and the values sorted by key, which tells two filter settings apart.
    pub fn key(&self, values: &FilterValues) -> String {
        let mut sorted: Vec<&(String, f32)> = values.iter().collect();
        sorted.sort_by(|a, b| a.0.cmp(&b.0));
        let list: Vec<String> = sorted.iter().map(|(k, v)| format!("{k}={}", dotnet_float(*v))).collect();
        format!("{}:{}", self.name, list.join(","))
    }

    /// `Category + "|" + Name`, how a smart filter's recipe names its filter.
    pub fn id(&self) -> String {
        format!("{}|{}", self.category, self.name)
    }
}

/// `float.ToString()` on .NET (Core 3.0 and later): the shortest digits that read back the same, in fixed notation
/// unless the decimal exponent is 9 or more or -5 or less, then as `1.5E+15` (the general format at float's
/// precision of 9 digits).
pub fn dotnet_float(v: f32) -> String {
    if v.is_nan() {
        return "NaN".into();
    }
    if v.is_infinite() {
        return if v > 0.0 { "Infinity".into() } else { "-Infinity".into() };
    }
    if v == 0.0 {
        return if v.is_sign_negative() { "-0".into() } else { "0".into() };
    }
    let sci = format!("{v:e}");
    let (mantissa, exponent) = sci.split_once('e').unwrap();
    let exponent: i32 = exponent.parse().unwrap();
    if !(-4..9).contains(&exponent) {
        let sign = if exponent < 0 { '-' } else { '+' };
        return format!("{mantissa}E{sign}{:02}", exponent.abs());
    }
    format!("{v}")
}

/// `Filters.GetCategoryName`.
pub fn category_name(category: &str) -> &str {
    let key = match category {
        "Blur" => s::Filters_CategoryBlur,
        "Distort" => s::Filters_CategoryDistort,
        "Noise" => s::Filters_CategoryNoise,
        "Pixelate" => s::Filters_CategoryPixelate,
        "Render" => s::Filters_CategoryRender,
        "Sharpen" => s::Filters_CategorySharpen,
        "Stylize" => s::Filters_CategoryStylize,
        "Other" => s::Filters_CategoryOther,
        _ => return category,
    };
    sharex_l10n::tr(key)
}

/// `P`: a value, 0 when it is not set.
fn p(values: &FilterValues, key: &str) -> f32 {
    values.iter().find(|(k, _)| k == key).map_or(0.0, |(_, v)| *v)
}

const fn param(key: &'static str, label_key: Key, minimum: f32, maximum: f32, default: f32) -> FilterParameter {
    FilterParameter { key, label_key, minimum, maximum, default, step: 1.0, options: None }
}

const fn stepped(key: &'static str, label_key: Key, minimum: f32, maximum: f32, default: f32, step: f32) -> FilterParameter {
    FilterParameter { key, label_key, minimum, maximum, default, step, options: None }
}

const fn choice(key: &'static str, label_key: Key, maximum: f32, default: f32, options: &'static [Key]) -> FilterParameter {
    FilterParameter { key, label_key, minimum: 0.0, maximum, default, step: 1.0, options: Some(options) }
}

macro_rules! params {
    ($($p:expr),* $(,)?) => {{
        const P: &[FilterParameter] = &[$($p),*];
        P
    }};
}

fn def(category: &'static str, name: &'static str, display_key: Key, parameters: &'static [FilterParameter], apply: fn(&Pixmap, &FilterValues, &FilterContext) -> Pixmap) -> FilterDefinition {
    FilterDefinition { category, name, display_key, parameters, apply }
}

/// `(int)P(v, key)`: the value truncated (and saturated).
fn int(v: &FilterValues, key: &str) -> i32 {
    p(v, key) as i32
}

/// `Filters.All`: every filter of the Filter menu, in its order.
pub fn all() -> &'static [FilterDefinition] {
    static ALL: OnceLock<Vec<FilterDefinition>> = OnceLock::new();
    ALL.get_or_init(definitions)
}

/// The filter `Category|Name` names (a smart filter recipe's `Id`).
pub fn find(id: &str) -> Option<&'static FilterDefinition> {
    all().iter().find(|d| d.category.len() + 1 + d.name.len() == id.len() && id.split_once('|') == Some((d.category, d.name)))
}

fn definitions() -> Vec<FilterDefinition> {
    vec![
        def("Blur", "Average", s::Filters_Average, params![], |b, _, _| ops::average(b)),
        def("Blur", "Blur", s::Filters_Blur, params![], |b, _, _| ops::convolve(b, &[1.0, 2.0, 1.0, 2.0, 4.0, 2.0, 1.0, 2.0, 1.0], 3, 16.0, 0.0, false)),
        def("Blur", "Blur More", s::Filters_BlurMore, params![], |b, _, _| ops::gaussian_blur(b, 2.0)),
        def("Blur", "Box Blur", s::Filters_BoxBlur, params![param("radius", s::Filters_ParamRadius, 1.0, 200.0, 5.0)], |b, v, _| ops::box_blur(b, int(v, "radius"))),
        def("Blur", "Gaussian Blur", s::Filters_GaussianBlur, params![stepped("radius", s::Filters_ParamRadius, 0.1, 250.0, 4.0, 0.1)], |b, v, _| {
            ops::gaussian_blur(b, p(v, "radius"))
        }),
        def(
            "Blur",
            "Motion Blur",
            s::Filters_MotionBlur,
            params![param("angle", s::Filters_ParamAngle, -90.0, 90.0, 0.0), param("distance", s::Filters_ParamDistance, 1.0, 500.0, 20.0)],
            |b, v, _| ops::motion_blur(b, p(v, "angle"), int(v, "distance")),
        ),
        def(
            "Blur",
            "Radial Blur",
            s::Filters_RadialBlur,
            params![
                param("amount", s::Filters_ParamAmount, 1.0, 100.0, 10.0),
                choice("method", s::Filters_ParamMethod, 1.0, 0.0, &[s::Filters_OptionSpin, s::Filters_OptionZoom])
            ],
            |b, v, _| ops::radial_blur(b, p(v, "amount"), p(v, "method") > 0.0),
        ),
        def(
            "Blur",
            "Surface Blur",
            s::Filters_SurfaceBlur,
            params![param("radius", s::Filters_ParamRadius, 1.0, 30.0, 5.0), param("threshold", s::Filters_ParamThreshold, 2.0, 255.0, 15.0)],
            |b, v, _| ops::surface_blur(b, int(v, "radius"), p(v, "threshold")),
        ),
        def("Distort", "Pinch", s::Filters_Pinch, params![param("amount", s::Filters_ParamAmount, -100.0, 100.0, 50.0)], |b, v, _| {
            ops::pinch(b, p(v, "amount") / 100.0)
        }),
        def(
            "Distort",
            "Polar Coordinates",
            s::Filters_PolarCoordinates,
            params![choice("mode", s::Filters_ParamMode, 1.0, 0.0, &[s::Filters_OptionRectangularToPolar, s::Filters_OptionPolarToRectangular])],
            |b, v, _| ops::polar(b, p(v, "mode") < 1.0),
        ),
        def(
            "Distort",
            "Ripple",
            s::Filters_Ripple,
            params![
                param("amount", s::Filters_ParamAmount, -999.0, 999.0, 100.0),
                choice("size", s::Filters_ParamSize, 2.0, 1.0, &[s::Filters_OptionSmall, s::Filters_OptionMedium, s::Filters_OptionLarge])
            ],
            |b, v, _| {
                let wavelength = 8.0 + p(v, "size") * 12.0;
                ops::wave(b, p(v, "amount") / 100.0 * 4.0, wavelength, wavelength)
            },
        ),
        def("Distort", "Spherize", s::Filters_Spherize, params![param("amount", s::Filters_ParamAmount, -100.0, 100.0, 100.0)], |b, v, _| {
            ops::spherize(b, p(v, "amount") / 100.0)
        }),
        def("Distort", "Twirl", s::Filters_Twirl, params![param("angle", s::Filters_ParamAngle, -999.0, 999.0, 50.0)], |b, v, _| ops::twirl(b, p(v, "angle"))),
        def(
            "Distort",
            "Wave",
            s::Filters_Wave,
            params![param("amplitude", s::Filters_ParamAmplitude, 1.0, 200.0, 10.0), param("wavelength", s::Filters_ParamWavelength, 2.0, 500.0, 60.0)],
            |b, v, _| ops::wave(b, p(v, "amplitude"), p(v, "wavelength"), p(v, "wavelength") * 1.3),
        ),
        def(
            "Noise",
            "Add Noise",
            s::Filters_AddNoise,
            params![
                stepped("amount", s::Filters_ParamAmount, 0.1, 400.0, 12.5, 0.1),
                choice("gaussian", s::Filters_ParamDistribution, 1.0, 1.0, &[s::Filters_OptionUniform, s::Filters_OptionGaussian]),
                choice("mono", s::Filters_ParamMonochromatic, 1.0, 0.0, &[s::Filters_OptionOff, s::Filters_OptionOn])
            ],
            |b, v, c| ops::add_noise(b, p(v, "amount"), p(v, "gaussian") > 0.0, p(v, "mono") > 0.0, c.seed),
        ),
        def("Noise", "Despeckle", s::Filters_Despeckle, params![], |b, _, _| ops::despeckle(b)),
        def(
            "Noise",
            "Dust & Scratches",
            s::Filters_DustScratches,
            params![param("radius", s::Filters_ParamRadius, 1.0, 16.0, 1.0), param("threshold", s::Filters_ParamThreshold, 0.0, 255.0, 0.0)],
            |b, v, _| ops::dust_and_scratches(b, int(v, "radius"), p(v, "threshold")),
        ),
        def("Noise", "Median", s::Filters_Median, params![param("radius", s::Filters_ParamRadius, 1.0, 30.0, 2.0)], |b, v, _| ops::median(b, int(v, "radius"))),
        def(
            "Noise",
            "Reduce Noise",
            s::Filters_ReduceNoise,
            params![param("strength", s::Filters_ParamStrength, 0.0, 10.0, 6.0), param("details", s::Filters_ParamPreserveDetails, 0.0, 100.0, 60.0)],
            |b, v, _| ops::surface_blur(b, (1.0 + p(v, "strength") / 2.0) as i32, 40.0 - p(v, "details") * 0.35 + p(v, "strength") * 2.0),
        ),
        def("Pixelate", "Crystallize", s::Filters_Crystallize, params![param("size", s::Filters_ParamCellSize, 3.0, 300.0, 10.0)], |b, v, c| {
            ops::crystallize(b, int(v, "size"), c.seed)
        }),
        def("Pixelate", "Facet", s::Filters_Facet, params![], |b, _, _| ops::median(b, 2)),
        def("Pixelate", "Mosaic", s::Filters_Mosaic, params![param("size", s::Filters_ParamCellSize, 2.0, 200.0, 8.0)], |b, v, _| ops::mosaic(b, int(v, "size"))),
        def("Pixelate", "Pointillize", s::Filters_Pointillize, params![param("size", s::Filters_ParamCellSize, 3.0, 300.0, 8.0)], |b, v, c| {
            ops::pointillize(b, int(v, "size"), c.background, c.seed)
        }),
        def("Render", "Clouds", s::Filters_Clouds, params![], |b, _, c| ops::clouds(b, c.foreground, c.background, c.seed, false)),
        def("Render", "Difference Clouds", s::Filters_DifferenceClouds, params![], |b, _, c| ops::clouds(b, c.foreground, c.background, c.seed, true)),
        def(
            "Render",
            "Fibers",
            s::Filters_Fibers,
            params![param("variance", s::Filters_ParamVariance, 1.0, 64.0, 16.0), param("strength", s::Filters_ParamStrength, 1.0, 64.0, 4.0)],
            |b, v, c| ops::fibers(b, c.foreground, c.background, p(v, "variance"), p(v, "strength"), c.seed),
        ),
        def(
            "Render",
            "Lighting Vignette",
            s::Filters_LightingVignette,
            params![param("amount", s::Filters_ParamAmount, 0.0, 100.0, 50.0), param("size", s::Filters_ParamSize, 10.0, 100.0, 60.0)],
            |b, v, _| ops::vignette(b, p(v, "amount") / 100.0, p(v, "size") / 100.0),
        ),
        def("Sharpen", "Sharpen", s::Filters_Sharpen, params![], |b, _, _| ops::convolve(b, &[0.0, -1.0, 0.0, -1.0, 6.0, -1.0, 0.0, -1.0, 0.0], 3, 2.0, 0.0, false)),
        def("Sharpen", "Sharpen Edges", s::Filters_SharpenEdges, params![], |b, _, _| ops::unsharp_mask(b, 1.0, 0.6, 12.0)),
        def("Sharpen", "Sharpen More", s::Filters_SharpenMore, params![], |b, _, _| {
            ops::convolve(b, &[-1.0, -1.0, -1.0, -1.0, 12.0, -1.0, -1.0, -1.0, -1.0], 3, 4.0, 0.0, false)
        }),
        def(
            "Sharpen",
            "Smart Sharpen",
            s::Filters_SmartSharpen,
            params![
                param("amount", s::Filters_ParamAmount, 1.0, 500.0, 200.0),
                stepped("radius", s::Filters_ParamRadius, 0.1, 64.0, 1.0, 0.1),
                param("noise", s::Filters_ParamReduceNoise, 0.0, 100.0, 10.0)
            ],
            |b, v, _| ops::unsharp_mask(b, p(v, "radius"), p(v, "amount") / 100.0, p(v, "noise") * 0.3),
        ),
        def(
            "Sharpen",
            "Unsharp Mask",
            s::Filters_UnsharpMask,
            params![
                param("amount", s::Filters_ParamAmount, 1.0, 500.0, 100.0),
                stepped("radius", s::Filters_ParamRadius, 0.1, 250.0, 1.0, 0.1),
                param("threshold", s::Filters_ParamThreshold, 0.0, 255.0, 0.0)
            ],
            |b, v, _| ops::unsharp_mask(b, p(v, "radius"), p(v, "amount") / 100.0, p(v, "threshold")),
        ),
        def("Stylize", "Diffuse", s::Filters_Diffuse, params![], |b, _, c| ops::diffuse(b, 2, c.seed)),
        def(
            "Stylize",
            "Emboss",
            s::Filters_Emboss,
            params![
                param("angle", s::Filters_ParamAngle, -180.0, 180.0, 135.0),
                param("height", s::Filters_ParamHeight, 1.0, 10.0, 3.0),
                param("amount", s::Filters_ParamAmount, 1.0, 500.0, 100.0)
            ],
            |b, v, _| ops::emboss(b, p(v, "angle"), p(v, "height"), p(v, "amount") / 100.0),
        ),
        def("Stylize", "Find Edges", s::Filters_FindEdges, params![], |b, _, _| ops::find_edges(b)),
        def(
            "Stylize",
            "Oil Paint",
            s::Filters_OilPaint,
            params![param("radius", s::Filters_ParamRadius, 1.0, 10.0, 4.0), param("levels", s::Filters_ParamLevels, 4.0, 64.0, 20.0)],
            |b, v, _| ops::oil_paint(b, int(v, "radius"), int(v, "levels")),
        ),
        def("Stylize", "Solarize", s::Filters_Solarize, params![], |b, _, _| {
            let f = |c: f32| if c > 0.5 { 1.0 - c } else { c };
            ops::map_pixels(b, &|r, g, bb| (f(r), f(g), f(bb)))
        }),
        def(
            "Stylize",
            "Tiles",
            s::Filters_Tiles,
            params![param("count", s::Filters_ParamNumberOfTiles, 1.0, 99.0, 10.0), param("offset", s::Filters_ParamMaximumOffsetPercent, 1.0, 99.0, 10.0)],
            |b, v, c| ops::tiles(b, int(v, "count"), p(v, "offset") / 100.0, c.seed),
        ),
        def("Other", "High Pass", s::Filters_HighPass, params![stepped("radius", s::Filters_ParamRadius, 0.1, 250.0, 10.0, 0.1)], |b, v, _| {
            ops::high_pass(b, p(v, "radius"))
        }),
        def("Other", "Maximum", s::Filters_Maximum, params![param("radius", s::Filters_ParamRadius, 1.0, 100.0, 1.0)], |b, v, _| {
            ops::morphology(b, int(v, "radius"), true)
        }),
        def("Other", "Minimum", s::Filters_Minimum, params![param("radius", s::Filters_ParamRadius, 1.0, 100.0, 1.0)], |b, v, _| {
            ops::morphology(b, int(v, "radius"), false)
        }),
        def(
            "Other",
            "Offset",
            s::Filters_Offset,
            params![param("x", s::Filters_ParamHorizontal, -2000.0, 2000.0, 50.0), param("y", s::Filters_ParamVertical, -2000.0, 2000.0, 50.0)],
            |b, v, _| ops::offset(b, int(v, "x"), int(v, "y")),
        ),
    ]
}
