//! The Drawings effects that draw text: Text (`DrawTextEffect`) and Text watermark (`TextWatermarkEffect`), with
//! `DrawingEffectHelpers.ExpandTextVariables`.

use super::super::helpers::*;
use super::super::skia::*;
use super::super::{effect, params, EffectCategory::*, EffectDefinition, Param, Values};
use super::{expand_environment, get_position, round_rect_path, solid, stroke, RectI, PLACEMENTS};
use image::RgbaImage;
use tiny_skia::{FillRule, LineCap, LineJoin, Path, PathBuilder, Pixmap, Rect, Transform};

pub(super) fn definitions() -> Vec<EffectDefinition> {
    vec![
        effect(
            "draw_text",
            "Text",
            "Draws text on the image.",
            "image-editor/text",
            Drawings,
            params![
                Param::text("text", "Text", "Text"),
                Param::choice("placement", "Placement", PLACEMENTS, 0),
                Param::int_number("offset_x", "Offset X", -10000, 10000, 0),
                Param::int_number("offset_y", "Offset Y", -10000, 10000, 0),
                Param::int_number("angle", "Angle", -360, 360, 0),
                Param::toggle("auto_hide", "Auto hide", false),
                Param::text("font_family", "Font family", "Arial"),
                Param::slider("font_size", "Font size", 1.0, 500.0, 36.0),
                Param::toggle("bold", "Bold", false),
                Param::toggle("italic", "Italic", false),
                Param::color("color", "Color", [235, 235, 235, 255]),
                Param::toggle("outline", "Outline", false),
                Param::int_number("outline_size", "Outline size", 1, 100, 5),
                Param::color("outline_color", "Outline color", [235, 0, 0, 255]),
                Param::toggle("shadow", "Shadow", false),
                Param::int_number("shadow_offset_x", "Shadow offset X", -1000, 1000, 0),
                Param::int_number("shadow_offset_y", "Shadow offset Y", -1000, 1000, 5),
                Param::color("shadow_color", "Shadow color", [0, 0, 0, 125]),
            ],
            draw_text_effect,
        ),
        effect(
            "text_watermark",
            "Text watermark",
            "Draws a text watermark with background on the image.",
            "image-effect/text-cursor",
            Drawings,
            params![
                Param::text("text", "Text", "Text watermark"),
                Param::choice("placement", "Placement", PLACEMENTS, 8),
                Param::int_number("offset_x", "Offset X", -10000, 10000, 5),
                Param::int_number("offset_y", "Offset Y", -10000, 10000, 5),
                Param::toggle("auto_hide", "Auto hide", false),
                Param::text("font_family", "Font family", "Arial"),
                Param::slider("font_size", "Font size", 1.0, 500.0, 15.0),
                Param::toggle("bold", "Bold", false),
                Param::toggle("italic", "Italic", false),
                Param::color("text_color", "Text color", [235, 235, 235, 255]),
                Param::toggle("draw_text_shadow", "Draw text shadow", false),
                Param::color("text_shadow_color", "Text shadow color", [0, 0, 0, 255]),
                Param::int_number("text_shadow_offset_x", "Text shadow offset X", -1000, 1000, -1),
                Param::int_number("text_shadow_offset_y", "Text shadow offset Y", -1000, 1000, -1),
                Param::int_number("corner_radius", "Corner radius", 0, 100, 4),
                Param::int_number("padding_left", "Padding left", 0, 100, 5),
                Param::int_number("padding_top", "Padding top", 0, 100, 5),
                Param::int_number("padding_right", "Padding right", 0, 100, 5),
                Param::int_number("padding_bottom", "Padding bottom", 0, 100, 5),
                Param::toggle("draw_border", "Draw border", true),
                Param::color("border_color", "Border color", [0, 0, 0, 255]),
                Param::int_number("border_size", "Border size", 0, 50, 1),
                Param::toggle("draw_background", "Draw background", true),
                Param::color("background_color", "Background color", [42, 47, 56, 255]),
            ],
            text_watermark,
        ),
    ]
}

// ---------------------------------------------------------------------------------------------------------------------
// Fonts (`SKFont`)

/// A font as the effects make one: `SKTypeface.FromFamilyName(family, bold, italic)` at `size` pixels.
struct Font<'a> {
    family: &'a str,
    size: f32,
    bold: bool,
    italic: bool,
}

/// `SKFontMetrics`: `ascent` above the baseline (negative), `descent` below it, `leading` between lines.
struct Metrics {
    ascent: f32,
    descent: f32,
    leading: f32,
}

/// Arial's ascent + descent and line gap per pixel of size (its `hhea`/`OS/2` values 1854 + 434 and 67 of 2048).
const ASCENT_PLUS_DESCENT: f32 = (1854.0 + 434.0) / 2048.0;
const LEADING: f32 = 67.0 / 2048.0;

impl Font<'_> {
    /// The font's metrics. The shared text engine gives only where it puts the first baseline, centred in a line of
    /// `LINE_HEIGHT` x size, which fixes ascent - descent; ascent + descent and the line gap are taken as Arial's
    /// (exact for the default font, close for most others).
    fn metrics(&self) -> Metrics {
        let baseline = text_path("H", self.family, self.size, self.bold, self.italic).baseline;
        let difference = 2.0 * baseline - self.size * sharex_render::text::LINE_HEIGHT;
        let sum = ASCENT_PLUS_DESCENT * self.size;
        Metrics { ascent: -(sum + difference) / 2.0, descent: (sum - difference) / 2.0, leading: LEADING * self.size }
    }

    /// `SKFont.GetTextPath(line, (0, 0))` and `SKFont.MeasureText(line)`: the glyph outlines with the baseline at
    /// y = 0, and the advance width. Glyphs are placed one by one at their advances, as Skia does (no kerning or
    /// shaping).
    fn line(&self, line: &str) -> (Option<Path>, f32) {
        let mut pb = PathBuilder::new();
        let mut x = 0.0;
        for (i, c) in line.char_indices() {
            let glyph = &line[i..i + c.len_utf8()];
            let t = text_path(glyph, self.family, self.size, self.bold, self.italic);
            if let Some(path) = t.path.and_then(|p| p.transform(Transform::from_translate(x, -t.baseline))) {
                pb.push_path(&path);
            }
            x += measure_text(glyph, self.family, self.size, self.bold, self.italic);
        }
        (pb.finish(), x)
    }
}

/// The lines of a text (`text.Replace("\r\n", "\n").Split('\n')`).
fn split_lines(text: &str) -> Vec<String> {
    text.replace("\r\n", "\n").split('\n').map(str::to_string).collect()
}

// ---------------------------------------------------------------------------------------------------------------------
// DrawTextEffect

/// `DrawTextEffect`: text as outlines, rotated, placed, with an optional outline and shadow.
fn draw_text_effect(source: &RgbaImage, v: &Values) -> RgbaImage {
    let text = v.text("text");
    let font = Font { family: v.text("font_family"), size: v.f32("font_size"), bold: v.bool("bold"), italic: v.bool("italic") };
    if text.trim().is_empty() || font.size < 1.0 {
        return source.clone();
    }
    // CreateTextPath: one path for every line, each line's baseline a line height below the last.
    let metrics = font.metrics();
    let line_height = (metrics.descent - metrics.ascent + metrics.leading).max(font.size);
    let baseline_offset = -metrics.ascent;
    let mut pb = PathBuilder::new();
    for (i, line) in split_lines(text).iter().enumerate() {
        if line.is_empty() {
            continue;
        }
        let y = baseline_offset + i as f32 * line_height;
        if let Some(path) = font.line(line).0.and_then(|p| p.transform(Transform::from_translate(0.0, y))) {
            pb.push_path(&path);
        }
    }
    let Some(mut path) = pb.finish() else { return source.clone() };
    let angle = v.int("angle");
    if angle != 0 {
        let Some(rotated) = path.transform(Transform::from_rotate(angle as f32)) else { return source.clone() };
        path = rotated;
    }
    let bounds = path.bounds();
    if bounds.width() <= 0.0 || bounds.height() <= 0.0 {
        return source.clone();
    }
    let text_size = (bounds.width().ceil() as i32 + 1, bounds.height().ceil() as i32 + 1);
    let (sw, sh) = (source.width() as i32, source.height() as i32);
    let (x, y) = get_position(v.choice("placement"), (v.int("offset_x"), v.int("offset_y")), (sw, sh), text_size);
    let rect = RectI::new(x, y, x + text_size.0, y + text_size.1);
    if v.bool("auto_hide") && !RectI::new(0, 0, sw, sh).contains(&rect) {
        return source.clone();
    }
    let Some(path) = path.transform(Transform::from_translate(rect.left as f32 - bounds.left(), rect.top as f32 - bounds.top())) else {
        return source.clone();
    };
    let mut canvas = to_pixmap(source);
    let outline_size = v.int("outline_size");
    let outline = v.bool("outline") && outline_size > 0;
    let shadow_color = v.color("shadow_color");
    if v.bool("shadow") && shadow_color[3] > 0 {
        let offset = Transform::from_translate(v.int("shadow_offset_x") as f32, v.int("shadow_offset_y") as f32);
        if outline {
            stroke_text(&mut canvas, &path, outline_size, shadow_color, offset);
        } else {
            fill_text(&mut canvas, &path, shadow_color, offset);
        }
    }
    if outline {
        stroke_text(&mut canvas, &path, outline_size, v.color("outline_color"), Transform::identity());
    }
    fill_text(&mut canvas, &path, v.color("color"), Transform::identity());
    from_pixmap(&canvas)
}

/// `DrawTextEffect.DrawStroke`: a round-joined outline of at least one pixel.
fn stroke_text(canvas: &mut Pixmap, path: &Path, size: i32, color: Px, ts: Transform) {
    if color[3] == 0 {
        return;
    }
    canvas.stroke_path(path, &solid(color, true), &stroke(size.max(1) as f32, LineCap::Butt, LineJoin::Round), ts, None);
}

/// `DrawTextEffect.DrawFill`.
fn fill_text(canvas: &mut Pixmap, path: &Path, color: Px, ts: Transform) {
    if color[3] == 0 {
        return;
    }
    canvas.fill_path(path, &solid(color, true), FillRule::Winding, ts, None);
}

// ---------------------------------------------------------------------------------------------------------------------
// TextWatermarkEffect

/// `TextWatermarkEffect`: text on a rounded, bordered box at a placement; `%width`, `%y`, ... and environment
/// variables in the text are expanded.
fn text_watermark(source: &RgbaImage, v: &Values) -> RgbaImage {
    let font = Font { family: v.text("font_family"), size: v.f32("font_size"), bold: v.bool("bold"), italic: v.bool("italic") };
    if font.size < 1.0 {
        return source.clone();
    }
    let (sw, sh) = (source.width() as i32, source.height() as i32);
    let text = expand_text_variables(v.text("text"), (sw, sh));
    if text.trim().is_empty() {
        return source.clone();
    }
    let padding_left = v.int("padding_left").max(0);
    let padding_top = v.int("padding_top").max(0);
    let padding_right = v.int("padding_right").max(0);
    let padding_bottom = v.int("padding_bottom").max(0);
    let lines = split_lines(&text);
    let metrics = font.metrics();
    let raw_text_height = (metrics.descent - metrics.ascent).max(font.size);
    let line_height = (raw_text_height + metrics.leading).max(font.size);
    let baseline_offset = -metrics.ascent;
    let laid_out: Vec<(Option<Path>, f32)> = lines.iter().map(|l| font.line(l)).collect();
    let max_text_width = laid_out.iter().fold(0f32, |m, l| m.max(l.1));
    let total_text_height = raw_text_height + 0.max(lines.len() as i32 - 1) as f32 * line_height;
    if max_text_width <= 0.0 && total_text_height <= 0.0 {
        return source.clone();
    }
    let size = (
        (max_text_width + padding_left as f32 + padding_right as f32).ceil() as i32,
        (total_text_height + padding_top as f32 + padding_bottom as f32).ceil() as i32,
    );
    if size.0 <= 0 || size.1 <= 0 {
        return source.clone();
    }
    let (x, y) = get_position(v.choice("placement"), (v.int("offset_x"), v.int("offset_y")), (sw, sh), size);
    let rect = RectI::new(x, y, x + size.0, y + size.1);
    if v.bool("auto_hide") && !RectI::new(0, 0, sw, sh).contains(&rect) {
        return source.clone();
    }
    let mut canvas = to_pixmap(source);
    let radius = (v.int("corner_radius").max(0) as f32).min(rect.width().min(rect.height()) as f32 / 2.0);
    let box_path = Rect::from_ltrb(rect.left as f32, rect.top as f32, rect.right as f32, rect.bottom as f32).and_then(|r| round_rect_path(r, radius, radius));
    if let Some(box_path) = &box_path {
        let background = v.color("background_color");
        if v.bool("draw_background") && background[3] > 0 {
            canvas.fill_path(box_path, &solid(background, true), FillRule::Winding, Transform::identity(), None);
        }
        let border = v.color("border_color");
        if v.bool("draw_border") && border[3] > 0 {
            let s = stroke(v.int("border_size").max(1) as f32, LineCap::Butt, LineJoin::Miter);
            canvas.stroke_path(box_path, &solid(border, true), &s, Transform::identity(), None);
        }
    }
    let text_x = (rect.left + padding_left) as f32;
    let text_y = (rect.top + padding_top) as f32 + baseline_offset;
    let draw_lines = |canvas: &mut Pixmap, x: f32, y: f32, color: Px| {
        for (i, (path, _)) in laid_out.iter().enumerate() {
            if let Some(path) = path {
                let ts = Transform::from_translate(x, y + i as f32 * line_height);
                canvas.fill_path(path, &solid(color, true), FillRule::Winding, ts, None);
            }
        }
    };
    let shadow = v.color("text_shadow_color");
    if v.bool("draw_text_shadow") && shadow[3] > 0 {
        draw_lines(&mut canvas, text_x + v.int("text_shadow_offset_x") as f32, text_y + v.int("text_shadow_offset_y") as f32, shadow);
    }
    draw_lines(&mut canvas, text_x, text_y, v.color("text_color"));
    from_pixmap(&canvas)
}

// ---------------------------------------------------------------------------------------------------------------------
// ExpandTextVariables

/// A date and time broken into its fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct DateTime {
    year: i64,
    month: u32,
    day: u32,
    hour: u32,
    minute: u32,
    second: u32,
    millisecond: u32,
    /// 0 is Sunday (`DayOfWeek`).
    day_of_week: u32,
}

impl DateTime {
    /// The UTC date and time `unix_ms` milliseconds after 1970-01-01 (Howard Hinnant's `civil_from_days`).
    fn from_unix_ms(unix_ms: i64) -> Self {
        let days = unix_ms.div_euclid(86_400_000);
        let ms_of_day = unix_ms.rem_euclid(86_400_000);
        let z = days + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z.rem_euclid(146_097);
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
        let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
        let year = yoe + era * 400 + if month <= 2 { 1 } else { 0 };
        Self {
            year,
            month,
            day,
            hour: (ms_of_day / 3_600_000) as u32,
            minute: (ms_of_day / 60_000 % 60) as u32,
            second: (ms_of_day / 1000 % 60) as u32,
            millisecond: (ms_of_day % 1000) as u32,
            day_of_week: (days + 4).rem_euclid(7) as u32,
        }
    }
}

const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];

/// `DrawingEffectHelpers.ExpandTextVariables`: environment variables, then the `%width`, `%height`, date and time,
/// user and computer name tokens, matched ignoring case. The time is UTC (`DateTime.Now` is local in C#), and month
/// and day names are English in both the current-culture and invariant tokens.
fn expand_text_variables(text: &str, image_size: (i32, i32)) -> String {
    if text.is_empty() {
        return String::new();
    }
    let now_ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
    let env = |names: &[&str]| names.iter().find_map(|n| std::env::var(n).ok().filter(|v| !v.is_empty()));
    let user = env(&["USERNAME", "USER", "LOGNAME"]).unwrap_or_default();
    let machine = env(&["COMPUTERNAME", "HOSTNAME"]).unwrap_or_default();
    let domain = env(&["USERDOMAIN"]).unwrap_or_else(|| machine.clone());
    expand_tokens(&expand_environment(text), image_size, DateTime::from_unix_ms(now_ms), now_ms.div_euclid(1000), &user, &domain, &machine)
}

/// The token replacements of [`expand_text_variables`], in their order.
fn expand_tokens(text: &str, image_size: (i32, i32), now: DateTime, unix_seconds: i64, user: &str, domain: &str, machine: &str) -> String {
    let twelve_hour = find_ignore_case(text, "%pm", 0).is_some();
    let hour12 = match now.hour % 12 {
        0 => 12,
        h => h,
    };
    let month = MONTHS[(now.month - 1) as usize];
    let day = DAYS[now.day_of_week as usize];
    let replacements: [(&str, String); 20] = [
        ("%width", image_size.0.to_string()),
        ("%height", image_size.1.to_string()),
        ("%unix", unix_seconds.to_string()),
        ("%mon2", month.to_string()),
        ("%mon", month.to_string()),
        ("%yy", format!("{:02}", now.year.rem_euclid(100))),
        ("%y", now.year.to_string()),
        ("%mo", format!("{:02}", now.month)),
        ("%mi", format!("{:02}", now.minute)),
        ("%ms", format!("{:03}", now.millisecond)),
        ("%pm", if now.hour >= 12 { "PM" } else { "AM" }.to_string()),
        ("%w2", day.to_string()),
        ("%w", day.to_string()),
        ("%d", format!("{:02}", now.day)),
        ("%h", format!("{:02}", if twelve_hour { hour12 } else { now.hour })),
        ("%s", format!("{:02}", now.second)),
        ("%un", user.to_string()),
        ("%uln", domain.to_string()),
        ("%cn", machine.to_string()),
        // Environment.NewLine; the effect splits lines on "\n" after turning "\r\n" into "\n", so one form serves.
        ("%n", "\n".to_string()),
    ];
    let mut expanded = text.to_string();
    for (token, value) in &replacements {
        expanded = replace_ignore_case(&expanded, token, value);
    }
    expanded
}

/// The byte index of the first `needle` (ASCII) in `haystack` at or after `from`, ignoring ASCII case.
fn find_ignore_case(haystack: &str, needle: &str, from: usize) -> Option<usize> {
    let (h, n) = (haystack.as_bytes(), needle.as_bytes());
    if n.is_empty() || h.len() < n.len() {
        return None;
    }
    (from..=h.len() - n.len()).find(|&i| h[i..i + n.len()].eq_ignore_ascii_case(n))
}

/// `string.Replace(token, value, StringComparison.OrdinalIgnoreCase)` for an ASCII token.
fn replace_ignore_case(text: &str, token: &str, value: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    while let Some(i) = find_ignore_case(text, token, last) {
        out.push_str(&text[last..i]);
        out.push_str(value);
        last = i + token.len();
    }
    out.push_str(&text[last..]);
    out
}
