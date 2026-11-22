//! Color helpers shared by the color pickers and Region Capture's info text (`ColorHelpers`,
//! `CodeMenuEntryPixelInfo`).

/// `KnownColor.AliceBlue` to `KnownColor.YellowGreen`, in the enum's order: the named web colors.
pub const KNOWN_COLORS: [(&str, u32); 140] = [
    ("AliceBlue", 0xF0F8FF), ("AntiqueWhite", 0xFAEBD7), ("Aqua", 0x00FFFF), ("Aquamarine", 0x7FFFD4), ("Azure", 0xF0FFFF),
    ("Beige", 0xF5F5DC), ("Bisque", 0xFFE4C4), ("Black", 0x000000), ("BlanchedAlmond", 0xFFEBCD), ("Blue", 0x0000FF),
    ("BlueViolet", 0x8A2BE2), ("Brown", 0xA52A2A), ("BurlyWood", 0xDEB887), ("CadetBlue", 0x5F9EA0), ("Chartreuse", 0x7FFF00),
    ("Chocolate", 0xD2691E), ("Coral", 0xFF7F50), ("CornflowerBlue", 0x6495ED), ("Cornsilk", 0xFFF8DC), ("Crimson", 0xDC143C),
    ("Cyan", 0x00FFFF), ("DarkBlue", 0x00008B), ("DarkCyan", 0x008B8B), ("DarkGoldenrod", 0xB8860B), ("DarkGray", 0xA9A9A9),
    ("DarkGreen", 0x006400), ("DarkKhaki", 0xBDB76B), ("DarkMagenta", 0x8B008B), ("DarkOliveGreen", 0x556B2F), ("DarkOrange", 0xFF8C00),
    ("DarkOrchid", 0x9932CC), ("DarkRed", 0x8B0000), ("DarkSalmon", 0xE9967A), ("DarkSeaGreen", 0x8FBC8F), ("DarkSlateBlue", 0x483D8B),
    ("DarkSlateGray", 0x2F4F4F), ("DarkTurquoise", 0x00CED1), ("DarkViolet", 0x9400D3), ("DeepPink", 0xFF1493), ("DeepSkyBlue", 0x00BFFF),
    ("DimGray", 0x696969), ("DodgerBlue", 0x1E90FF), ("Firebrick", 0xB22222), ("FloralWhite", 0xFFFAF0), ("ForestGreen", 0x228B22),
    ("Fuchsia", 0xFF00FF), ("Gainsboro", 0xDCDCDC), ("GhostWhite", 0xF8F8FF), ("Gold", 0xFFD700), ("Goldenrod", 0xDAA520),
    ("Gray", 0x808080), ("Green", 0x008000), ("GreenYellow", 0xADFF2F), ("Honeydew", 0xF0FFF0), ("HotPink", 0xFF69B4),
    ("IndianRed", 0xCD5C5C), ("Indigo", 0x4B0082), ("Ivory", 0xFFFFF0), ("Khaki", 0xF0E68C), ("Lavender", 0xE6E6FA),
    ("LavenderBlush", 0xFFF0F5), ("LawnGreen", 0x7CFC00), ("LemonChiffon", 0xFFFACD), ("LightBlue", 0xADD8E6), ("LightCoral", 0xF08080),
    ("LightCyan", 0xE0FFFF), ("LightGoldenrodYellow", 0xFAFAD2), ("LightGray", 0xD3D3D3), ("LightGreen", 0x90EE90), ("LightPink", 0xFFB6C1),
    ("LightSalmon", 0xFFA07A), ("LightSeaGreen", 0x20B2AA), ("LightSkyBlue", 0x87CEFA), ("LightSlateGray", 0x778899), ("LightSteelBlue", 0xB0C4DE),
    ("LightYellow", 0xFFFFE0), ("Lime", 0x00FF00), ("LimeGreen", 0x32CD32), ("Linen", 0xFAF0E6), ("Magenta", 0xFF00FF),
    ("Maroon", 0x800000), ("MediumAquamarine", 0x66CDAA), ("MediumBlue", 0x0000CD), ("MediumOrchid", 0xBA55D3), ("MediumPurple", 0x9370DB),
    ("MediumSeaGreen", 0x3CB371), ("MediumSlateBlue", 0x7B68EE), ("MediumSpringGreen", 0x00FA9A), ("MediumTurquoise", 0x48D1CC), ("MediumVioletRed", 0xC71585),
    ("MidnightBlue", 0x191970), ("MintCream", 0xF5FFFA), ("MistyRose", 0xFFE4E1), ("Moccasin", 0xFFE4B5), ("NavajoWhite", 0xFFDEAD),
    ("Navy", 0x000080), ("OldLace", 0xFDF5E6), ("Olive", 0x808000), ("OliveDrab", 0x6B8E23), ("Orange", 0xFFA500),
    ("OrangeRed", 0xFF4500), ("Orchid", 0xDA70D6), ("PaleGoldenrod", 0xEEE8AA), ("PaleGreen", 0x98FB98), ("PaleTurquoise", 0xAFEEEE),
    ("PaleVioletRed", 0xDB7093), ("PapayaWhip", 0xFFEFD5), ("PeachPuff", 0xFFDAB9), ("Peru", 0xCD853F), ("Pink", 0xFFC0CB),
    ("Plum", 0xDDA0DD), ("PowderBlue", 0xB0E0E6), ("Purple", 0x800080), ("Red", 0xFF0000), ("RosyBrown", 0xBC8F8F),
    ("RoyalBlue", 0x4169E1), ("SaddleBrown", 0x8B4513), ("Salmon", 0xFA8072), ("SandyBrown", 0xF4A460), ("SeaGreen", 0x2E8B57),
    ("SeaShell", 0xFFF5EE), ("Sienna", 0xA0522D), ("Silver", 0xC0C0C0), ("SkyBlue", 0x87CEEB), ("SlateBlue", 0x6A5ACD),
    ("SlateGray", 0x708090), ("Snow", 0xFFFAFA), ("SpringGreen", 0x00FF7F), ("SteelBlue", 0x4682B4), ("Tan", 0xD2B48C),
    ("Teal", 0x008080), ("Thistle", 0xD8BFD8), ("Tomato", 0xFF6347), ("Turquoise", 0x40E0D0), ("Violet", 0xEE82EE),
    ("Wheat", 0xF5DEB3), ("White", 0xFFFFFF), ("WhiteSmoke", 0xF5F5F5), ("Yellow", 0xFFFF00), ("YellowGreen", 0x9ACD32),
];

fn channels(rgb: u32) -> [i32; 3] {
    [(rgb >> 16 & 0xFF) as i32, (rgb >> 8 & 0xFF) as i32, (rgb & 0xFF) as i32]
}

/// `ColorHelpers.FindClosestKnownColor`: the named color with the smallest sum of channel differences. Black wins
/// ties it starts with, then the earlier name.
pub fn closest_known_color(rgb: [u8; 3]) -> &'static str {
    let diff = |c: u32| {
        let k = channels(c);
        (0..3).map(|i| (rgb[i] as i32 - k[i]).abs()).sum::<i32>()
    };
    let mut best = ("Black", 0x000000u32);
    for &(name, c) in KNOWN_COLORS.iter() {
        if diff(c) < diff(best.1) {
            best = (name, c);
        }
    }
    best.0
}

/// `Helpers.GetProperName`: `DarkSlateBlue` becomes `Dark slate blue`.
pub fn proper_name(name: &str) -> String {
    let mut out = String::new();
    let mut number = false;
    for (i, c) in name.chars().enumerate() {
        if i > 0 && (c.is_uppercase() || (!number && c.is_numeric())) {
            out.push(' ');
            out.extend(c.to_lowercase());
        } else {
            out.push(c);
        }
        number = c.is_numeric();
    }
    out
}

/// `ColorHelpers.GetColorName`.
pub fn color_name(rgb: [u8; 3]) -> String {
    proper_name(closest_known_color(rgb))
}

/// `ColorHelpers.ColorToCMYK`: cyan, magenta, yellow and key, 0..1.
pub fn to_cmyk(rgb: [u8; 3]) -> [f64; 4] {
    if rgb == [0, 0, 0] {
        return [0.0, 0.0, 0.0, 1.0];
    }
    let c = 1.0 - rgb[0] as f64 / 255.0;
    let m = 1.0 - rgb[1] as f64 / 255.0;
    let y = 1.0 - rgb[2] as f64 / 255.0;
    let k = c.min(m).min(y);
    [(c - k) / (1.0 - k), (m - k) / (1.0 - k), (y - k) / (1.0 - k), k]
}

/// .NET's `Math.Round(value, digits, MidpointRounding.AwayFromZero).ToString()`: no trailing zeros.
fn round_text(value: f64, digits: u32) -> String {
    let f = 10f64.powi(digits as i32);
    let v = (value * f).round() / f;
    let mut s = format!("{v:.*}", digits as usize);
    if s.contains('.') {
        while s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
    }
    s
}

/// Replaces `pattern` with `with`, ignoring ASCII case when `ignore_case`.
fn replace(input: &str, pattern: &str, with: &str, ignore_case: bool) -> String {
    if !ignore_case {
        return input.replace(pattern, with);
    }
    let lower = input.to_ascii_lowercase();
    let p = pattern.to_ascii_lowercase();
    let mut out = String::with_capacity(input.len());
    let mut last = 0;
    let mut from = 0;
    while let Some(i) = lower[from..].find(&p) {
        let at = from + i;
        out.push_str(&input[last..at]);
        out.push_str(with);
        last = at + p.len();
        from = last;
    }
    out.push_str(&input[last..]);
    out
}

/// `CodeMenuEntryPixelInfo.Parse`: `$r255 $g255 $b255 $rHEX $gHEX $bHEX $rhex $ghex $bhex $HEX $hex $c100 $m100
/// $y100 $k100 $name $x $y $n $r1 $g1 $b1` (with `{digits}` after the normalized ones) and the old `$r $g $b`.
pub fn pixel_info(format: &str, rgb: [u8; 3], x: i32, y: i32) -> String {
    let [r, g, b] = rgb;
    let hex = format!("{r:02X}{g:02X}{b:02X}");
    let cmyk = to_cmyk(rgb);
    let pct = |v: f64| round_text(v * 100.0, 2);
    let mut s = format.to_string();
    for (p, w, ic) in [
        ("$r255", r.to_string(), true),
        ("$g255", g.to_string(), true),
        ("$b255", b.to_string(), true),
        ("$rHEX", format!("{r:02X}"), false),
        ("$gHEX", format!("{g:02X}"), false),
        ("$bHEX", format!("{b:02X}"), false),
        ("$rhex", format!("{r:02x}"), true),
        ("$ghex", format!("{g:02x}"), true),
        ("$bhex", format!("{b:02x}"), true),
        ("$HEX", hex.clone(), false),
        ("$hex", hex.to_ascii_lowercase(), true),
        ("$c100", pct(cmyk[0]), true),
        ("$m100", pct(cmyk[1]), true),
        ("$y100", pct(cmyk[2]), true),
        ("$k100", pct(cmyk[3]), true),
        ("$name", color_name(rgb), true),
        ("$x", x.to_string(), true),
        ("$y", y.to_string(), true),
        ("$n", "\n".to_string(), true),
    ] {
        s = replace(&s, p, &w, ic);
    }
    for (entry, value) in [("$r1", r), ("$g1", g), ("$b1", b)] {
        // `$r1{digits}`.
        loop {
            let lower = s.to_ascii_lowercase();
            let Some(start) = lower.find(&format!("{entry}{{")) else { break };
            let open = start + entry.len() + 1;
            let Some(len) = s[open..].find('}') else { break };
            let digits = s[open..open + len].trim().parse::<i32>().unwrap_or(0).clamp(0, 15) as u32;
            s.replace_range(start..open + len + 1, &round_text(value as f64 / 255.0, digits));
        }
        s = replace(&s, entry, &round_text(value as f64 / 255.0, 3), true);
    }
    for (p, v) in [("$r", r), ("$g", g), ("$b", b)] {
        s = replace(&s, p, &v.to_string(), true);
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closest_names() {
        assert_eq!(color_name([255, 0, 0]), "Red");
        assert_eq!(color_name([0, 0, 0]), "Black");
        assert_eq!(color_name([72, 61, 140]), "Dark slate blue");
        // Aqua and Cyan are the same color; the earlier name wins.
        assert_eq!(closest_known_color([0, 255, 255]), "Aqua");
        assert_eq!(proper_name("LightGoldenrodYellow"), "Light goldenrod yellow");
    }

    #[test]
    fn cmyk() {
        assert_eq!(to_cmyk([0, 0, 0]), [0.0, 0.0, 0.0, 1.0]);
        let c = to_cmyk([255, 0, 0]);
        assert_eq!(c, [0.0, 1.0, 1.0, 0.0]);
    }

    #[test]
    fn default_custom_info_text() {
        let text = pixel_info("X: $x, Y: $y$nR: $r, G: $g, B: $b$nHex: $hex", [242, 60, 60], 10, -20);
        assert_eq!(text, "X: 10, Y: -20\nR: 242, G: 60, B: 60\nHex: f23c3c");
    }

    #[test]
    fn all_codes() {
        let text = pixel_info("$HEX $rHEX $bhex $r255 $c100 $k100 $name $r1 $g1{1} $B", [255, 128, 0], 1, 2);
        assert_eq!(text, "FF8000 FF 00 255 0 0 Dark orange 1 0.5 0");
    }
}
