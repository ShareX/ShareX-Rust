//! The texts the window shows for its open sprites, without a window: a document tab (`RefreshTabs`), the status
//! bar's zoom box and sprite readout (`RefreshStatus`), and reading the zoom box (`_zoomBox.KeyDown`).

use sharex_l10n::{pixel_editor as s, tr};
use sharex_pixel_editor::view::SpriteView;

/// `value.ToString("0.##")` with `decimals` optional decimals, as .NET formats a double with a custom format: the
/// value to 15 significant digits, rounded half away from zero at the last decimal shown, trailing zeros dropped.
pub fn format_number(value: f64, decimals: usize) -> String {
    if !value.is_finite() {
        return if value.is_nan() { "NaN".into() } else if value > 0.0 { "Infinity".into() } else { "-Infinity".into() };
    }
    let negative = value < 0.0;
    // 15 significant digits: d.dddddddddddddde±x.
    let sci = format!("{:.14e}", value.abs());
    let (mantissa, exponent) = sci.split_once('e').expect("Rust's exponent format");
    let exponent: i32 = exponent.parse().expect("Rust's exponent format");
    let mut digits: Vec<u8> = mantissa.bytes().filter(u8::is_ascii_digit).map(|b| b - b'0').collect();
    // The value is 0.d1d2...d15 x 10^point.
    let mut point = exponent + 1;
    let keep = point + decimals as i32;
    if keep < 0 || digits.iter().all(|&d| d == 0) {
        return "0".into();
    }
    let keep = keep as usize;
    let round_up = digits.get(keep).is_some_and(|&d| d >= 5);
    digits.truncate(keep);
    digits.resize(keep, 0);
    if round_up {
        let mut i = digits.len();
        loop {
            if i == 0 {
                digits.insert(0, 1);
                point += 1;
                break;
            }
            i -= 1;
            if digits[i] == 9 {
                digits[i] = 0;
            } else {
                digits[i] += 1;
                break;
            }
        }
    }
    let digit = |i: i32| if i >= 0 && (i as usize) < digits.len() { (b'0' + digits[i as usize]) as char } else { '0' };
    let integer: String = if point > 0 { (0..point).map(digit).collect() } else { "0".into() };
    let mut fraction: String = (point..point + decimals as i32).map(digit).collect();
    while fraction.ends_with('0') {
        fraction.pop();
    }
    let integer = integer.trim_start_matches('0');
    let integer = if integer.is_empty() { "0" } else { integer };
    let text = if fraction.is_empty() { integer.to_owned() } else { format!("{integer}.{fraction}") };
    if negative && text != "0" { format!("-{text}") } else { text }
}

/// A document tab's text: `{DisplayName} @ {Zoom * 100:0.#}%`, with ` *` while unsaved.
pub fn tab_text(view: &SpriteView) -> String {
    let sprite = &view.sprite;
    format!("{} @ {}%{}", sprite.display_name(), format_number(view.zoom() * 100.0, 1), if sprite.is_dirty() { " *" } else { "" })
}

/// The zoom box's text, `{Zoom * 100:0.##}%`.
pub fn zoom_text(zoom: f64) -> String {
    format!("{}%", format_number(zoom * 100.0, 2))
}

/// `Status_SpriteInfo`: the sprite's size, the frame shown and its duration.
pub fn sprite_info(view: &SpriteView) -> String {
    let sprite = &view.sprite;
    let frame = view.shown_frame();
    let duration = sprite.frames.get(frame as usize).map_or(0, |f| f.duration);
    tr(s::Status_SpriteInfo)
        .replace("{0}", &sprite.width().to_string())
        .replace("{1}", &sprite.height().to_string())
        .replace("{2}", &(frame + 1).to_string())
        .replace("{3}", &sprite.frame_count().to_string())
        .replace("{4}", &duration.to_string())
}

/// `double.TryParse(text.Replace("%", "").Trim())` as an English system reads it (`NumberStyles.Float |
/// AllowThousands`): an optional sign, digits with `,` between them, an optional fraction and exponent, or
/// `Infinity` and `NaN`.
pub fn parse_percent(text: &str) -> Option<f64> {
    let t = text.replace('%', "");
    let t = t.trim();
    match t.to_ascii_lowercase().trim_start_matches(['+', '-']) {
        "infinity" | "∞" => return Some(if t.starts_with('-') { f64::NEG_INFINITY } else { f64::INFINITY }),
        "nan" => return Some(f64::NAN),
        _ => {}
    }
    // Group separators only in the integer part, after a digit.
    let integer_end = t.find(['.', 'e', 'E']).unwrap_or(t.len());
    let (integer, rest) = t.split_at(integer_end);
    let mut cleaned = String::with_capacity(t.len());
    let mut seen_digit = false;
    for ch in integer.chars() {
        match ch {
            ',' if seen_digit => {}
            '0'..='9' => {
                seen_digit = true;
                cleaned.push(ch);
            }
            '+' | '-' if cleaned.is_empty() => cleaned.push(ch),
            _ => return None,
        }
    }
    cleaned.push_str(rest);
    if !cleaned.chars().all(|c| c.is_ascii_digit() || matches!(c, '+' | '-' | '.' | 'e' | 'E')) {
        return None;
    }
    cleaned.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_formatted_as_dotnet_custom_formats_round_them() {
        assert_eq!(format_number(1600.0, 2), "1600");
        assert_eq!(format_number(12.5, 1), "12.5");
        assert_eq!(format_number(12.5, 0), "13");
        assert_eq!(format_number(33.333_333_333, 2), "33.33");
        // 2.675 is 2.67499999... in binary; .NET rounds its 15 digits, 2.67500000000000, away from zero.
        assert_eq!(format_number(2.675, 2), "2.68");
        assert_eq!(format_number(99.996, 2), "100");
        assert_eq!(format_number(0.004, 2), "0");
        assert_eq!(format_number(0.005, 2), "0.01");
        assert_eq!(format_number(0.0, 2), "0");
        assert_eq!(format_number(-1.25, 1), "-1.3");
        assert_eq!(zoom_text(0.125), "12.5%");
        assert_eq!(zoom_text(16.0), "1600%");
    }

    #[test]
    fn the_zoom_box_reads_numbers_as_an_english_system_does() {
        assert_eq!(parse_percent("200%"), Some(200.0));
        assert_eq!(parse_percent("  150.5 "), Some(150.5));
        assert_eq!(parse_percent("1,000"), Some(1000.0));
        assert_eq!(parse_percent("2e2"), Some(200.0));
        assert_eq!(parse_percent("-50"), Some(-50.0));
        assert_eq!(parse_percent("Infinity"), Some(f64::INFINITY));
        assert_eq!(parse_percent("abc"), None);
        assert_eq!(parse_percent(",5"), None);
        assert_eq!(parse_percent(""), None);
        assert_eq!(parse_percent("inf"), None);
    }
}
