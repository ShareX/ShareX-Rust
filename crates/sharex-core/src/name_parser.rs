//! File name patterns (`ShareX.HelpersLib.NameParser`): `%y-%mo`, `%ra{10}`, `%pn_%t`, ...

use chrono::{Datelike, Local, Offset, Timelike};
use serde::de::{self, Deserializer, MapAccess, Visitor};
use serde::ser::{SerializeStruct, Serializer};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NameParserType {
    #[default]
    Default,
    /// Allows new lines (`%n`).
    Text,
    FileName,
    FilePath,
    /// URL path encodes.
    Url,
}

const NUMBERS: &str = "0123456789";
const ALPHANUMERIC: &str = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
const ALPHANUMERIC_INVERSE: &str = "0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ";
const HEXADECIMAL: &str = "0123456789ABCDEF";
const BASE56: &str = "23456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnpqrstuvwxyz";

const ADJECTIVES: &str = include_str!("../../../legacy/ShareX.HelpersLib/Resources/adjectives.txt");
const ANIMALS: &str = include_str!("../../../legacy/ShareX.HelpersLib/Resources/animals.txt");
const EMOJI_SOURCE: &str = include_str!("../../../legacy/ShareX.HelpersLib/Emoji.cs");

/// `Emoji.Emojis`: the smileys, animals and nature, food and drink, travel and places, and objects lists.
fn emojis() -> &'static [String] {
    static LIST: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    LIST.get_or_init(|| {
        let mut out = Vec::new();
        for name in ["Smileys", "AnimalsNature", "FoodDrink", "TravelPlaces", "Objects"] {
            let marker = format!("public static string[] {name} = new string[] {{");
            if let Some(start) = EMOJI_SOURCE.find(&marker) {
                let rest = &EMOJI_SOURCE[start + marker.len()..];
                let body = &rest[..rest.find('}').unwrap_or(rest.len())];
                out.extend(body.split('"').skip(1).step_by(2).map(str::to_string));
            }
        }
        out
    })
}

fn random_line(text: &str) -> String {
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    if lines.is_empty() { String::new() } else { lines[fastrand::usize(..lines.len())].to_string() }
}

fn random_char(chars: &str) -> char {
    let v: Vec<char> = chars.chars().collect();
    v[fastrand::usize(..v.len())]
}

fn title_case(s: &str) -> String {
    s.split(' ')
        .map(|w| {
            let mut c = w.chars();
            match c.next() {
                Some(f) => f.to_uppercase().collect::<String>() + &c.as_str().to_lowercase(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn to_base(value: i64, radix: usize, digits: &str) -> String {
    let digits: Vec<char> = digits.chars().collect();
    let mut q = value.unsigned_abs() as usize;
    let mut out = Vec::new();
    while q > 0 {
        out.push(digits[q % radix]);
        q /= radix;
    }
    out.iter().rev().collect()
}

fn pad(s: String, digits: usize) -> String {
    if s.chars().count() >= digits { s } else { "0".repeat(digits - s.chars().count()) + &s }
}

/// `.NET` `GetWeekOfYear(date, CalendarWeekRule.FirstDay, DayOfWeek.Monday)`.
pub fn week_of_year(date: chrono::NaiveDate) -> u32 {
    let jan1 = chrono::NaiveDate::from_ymd_opt(date.year(), 1, 1).unwrap();
    let offset = jan1.weekday().num_days_from_monday();
    (date.ordinal0() + offset) / 7 + 1
}

/// `NameParser.CustomTimeZone` / `TaskSettingsUpload.CustomTimeZone`: a time zone as ShareX's settings store
/// it, which is .NET's `TimeZoneInfo` serialization. `Id` is the only meaningful key (`"Asia/Tokyo"`,
/// written as a Windows id such as `"W. Europe Standard Time"` by ShareX on Windows), so it is resolved to an
/// IANA zone for naming and kept as written so the settings round-trip unchanged. `TimeZoneInfo.Utc` is the
/// default, and an id nothing knows (chrono-tz, the Windows map) falls back to UTC.
#[derive(Clone, Debug, Eq)]
pub struct TimeZone {
    id: String,
    zone: chrono_tz::Tz,
    /// The object as it was read, written back unchanged when set, so a settings file keeps exactly what
    /// ShareX wrote for it, rule arrays included.
    raw: Option<serde_json::Value>,
}

impl PartialEq for TimeZone {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id && self.zone == other.zone
    }
}

impl TimeZone {
    /// `TimeZoneInfo.Utc`.
    pub fn utc() -> Self {
        Self { id: "UTC".into(), zone: chrono_tz::Tz::UTC, raw: None }
    }

    /// The id as ShareX stores it (`TimeZoneInfo.Id`).
    pub fn id(&self) -> &str {
        &self.id
    }

    /// The resolved IANA zone; UTC when the id is not known.
    pub fn zone(&self) -> chrono_tz::Tz {
        self.zone
    }

    /// Resolves a `TimeZoneInfo.Id`: an IANA id directly, a Windows id through the CLDR map, else UTC.
    pub fn parse(id: &str) -> Self {
        let zone = id.parse::<chrono_tz::Tz>().ok().or_else(|| windows_zone(id)).unwrap_or(chrono_tz::Tz::UTC);
        Self { id: id.to_string(), zone, raw: None }
    }
}

impl Default for TimeZone {
    fn default() -> Self {
        Self::utc()
    }
}

/// Windows time zone ids to their primary IANA zone (CLDR `windowsZones.xml`, territory 001), as .NET uses to
/// translate Windows ids.
const WINDOWS_ZONE_DATA: &str = include_str!("windows_time_zones.txt");

fn windows_zone(id: &str) -> Option<chrono_tz::Tz> {
    static PAIRS: std::sync::OnceLock<Vec<(&'static str, &'static str)>> = std::sync::OnceLock::new();
    PAIRS
        .get_or_init(|| {
            WINDOWS_ZONE_DATA
                .lines()
                .filter_map(|l| l.split_once(" = ").map(|(w, i)| (w, i)))
                .collect()
        })
        .iter()
        .find(|(w, _)| *w == id)
        .and_then(|(_, iana)| iana.parse().ok())
}

/// `.NET TimeZoneInfo.BaseUtcOffset`: the zone's standard offset. Daylight time only adds to the standard
/// offset, so the smaller of the January and July offsets is the base one.
fn base_utc_offset(zone: chrono_tz::Tz) -> chrono::FixedOffset {
    let mid = |month: u32| {
        chrono::NaiveDate::from_ymd_opt(2026, month, 15)
            .and_then(|d| d.and_hms_opt(12, 0, 0))
            .and_then(|t| t.and_local_timezone(zone).single())
            .map(|d| d.offset().fix())
    };
    match (mid(1), mid(7)) {
        (Some(jan), Some(jul)) if jan.local_minus_utc() <= jul.local_minus_utc() => jan,
        (_, Some(jul)) => jul,
        (Some(jan), _) => jan,
        _ => chrono::FixedOffset::east_opt(0).unwrap(),
    }
}

/// `.NET TimeSpan.ToString()`: `09:00:00`, `-12:00:00`.
fn format_time_span(offset: &chrono::FixedOffset) -> String {
    let secs = offset.local_minus_utc().unsigned_abs();
    format!(
        "{}{:02}:{:02}:{:02}",
        if offset.local_minus_utc() < 0 { "-" } else { "" },
        secs / 3600,
        (secs % 3600) / 60,
        secs % 60
    )
}

impl Serialize for TimeZone {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        // What was read is what is written, so ShareX's own files keep their exact value.
        if let Some(raw) = &self.raw {
            return raw.serialize(serializer);
        }
        // Otherwise .NET's TimeZoneInfo serialization. Every key must be present for C# to read it back, and
        // .NET re-resolves the zone from Id when it can, so the other keys are the minimal fallback shape.
        let mut s = serializer.serialize_struct("TimeZone", 7)?;
        s.serialize_field("Id", &self.id)?;
        s.serialize_field("DisplayName", &Option::<&str>::None)?;
        s.serialize_field("StandardName", &Option::<&str>::None)?;
        s.serialize_field("DaylightName", &Option::<&str>::None)?;
        s.serialize_field("BaseUtcOffset", &format_time_span(&base_utc_offset(self.zone)))?;
        s.serialize_field("AdjustmentRules", &Option::<&str>::None)?;
        s.serialize_field("SupportsDaylightSavingTime", &false)?;
        s.end()
    }
}

impl<'de> Deserialize<'de> for TimeZone {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct TimeZoneVisitor;

        impl<'de> Visitor<'de> for TimeZoneVisitor {
            type Value = TimeZone;

            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a ShareX TimeZoneInfo object")
            }

            fn visit_str<E: de::Error>(self, id: &str) -> Result<Self::Value, E> {
                Ok(TimeZone::parse(id))
            }

            fn visit_none<E: de::Error>(self) -> Result<Self::Value, E> {
                Ok(TimeZone::utc())
            }

            fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
                Ok(TimeZone::utc())
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut id = None;
                let mut raw = serde_json::Map::new();
                while let Some(key) = map.next_key::<String>()? {
                    let value = map.next_value::<serde_json::Value>()?;
                    if key == "Id" {
                        id = value.as_str().map(str::to_string);
                    }
                    raw.insert(key, value);
                }
                let mut zone = TimeZone::parse(id.as_deref().unwrap_or("UTC"));
                zone.raw = Some(serde_json::Value::Object(raw));
                Ok(zone)
            }
        }

        deserializer.deserialize_any(TimeZoneVisitor)
    }
}

/// Characters not allowed in file names (`Path.GetInvalidFileNameChars` on Windows).
fn invalid_file_name_char(c: char) -> bool {
    (c as u32) < 32 || matches!(c, '"' | '<' | '>' | '|' | ':' | '*' | '?' | '\\' | '/')
}

/// `FileHelpers.SanitizeFileName`.
pub fn sanitize_file_name(name: &str) -> String {
    name.trim().chars().filter(|c| !invalid_file_name_char(*c)).collect()
}

/// `FileHelpers.SanitizePath`: keeps the root and separators.
pub fn sanitize_path(path: &str) -> String {
    let root_len = if path.len() >= 3 && &path[1..3] == ":\\" { 3 } else { 0 };
    let (root, rest) = path.split_at(root_len);
    let rest: String = rest.trim().chars().filter(|c| matches!(c, '\\' | '/') || !invalid_file_name_char(*c)).collect();
    format!("{root}{rest}")
}

/// `HttpUtility.UrlPathEncode`: encodes spaces and non-ASCII characters.
fn url_path_encode(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if c == ' ' {
            out.push_str("%20");
        } else if c.is_ascii() && !c.is_ascii_control() {
            out.push(c);
        } else {
            let mut buf = [0u8; 4];
            for b in c.encode_utf8(&mut buf).bytes() {
                out.push_str(&format!("%{b:02x}"));
            }
        }
    }
    out
}

/// Replaces every `from` with a newly generated value each time.
fn replace_all(s: &str, from: &str, mut f: impl FnMut() -> String) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find(from) {
        out.push_str(&rest[..i]);
        out.push_str(&f());
        rest = &rest[i + from.len()..];
    }
    out.push_str(rest);
    out
}

/// `%entry{a,b}` occurrences: the full text and the arguments.
fn entries_with_args(text: &str, entry: &str) -> Vec<(String, Vec<String>)> {
    let open = format!("{entry}{{");
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(i) = rest.find(&open) {
        let after = &rest[i + open.len()..];
        let Some(end) = after.find('}') else { break };
        let args = &after[..end];
        out.push((format!("{open}{args}}}"), args.split(',').map(|a| a.to_string()).collect()));
        rest = &after[end + 1..];
    }
    out
}

fn entries_with_values(text: &str, entry: &str) -> Vec<(String, Vec<i64>)> {
    entries_with_args(text, entry).into_iter().map(|(t, a)| (t, a.iter().map(|v| v.trim().parse().unwrap_or(0)).collect())).collect()
}

#[derive(Clone, Debug, Default)]
pub struct NameParser {
    pub kind: NameParserType,
    pub max_name_length: usize,
    pub max_title_length: usize,
    /// `%i` and the other auto increment entries; incremented when a pattern uses it.
    pub auto_increment_number: i64,
    pub image_width: u32,
    pub image_height: u32,
    pub window_text: Option<String>,
    pub process_name: Option<String>,
    /// The date and time entries name this zone instead of local time when set (`NameParser.CustomTimeZone`).
    pub custom_time_zone: Option<TimeZone>,
    /// `%rf` reads files: only for trusted patterns.
    pub allow_file_read: bool,
}

impl NameParser {
    pub fn new(kind: NameParserType) -> Self {
        Self { kind, allow_file_read: true, ..Self::default() }
    }

    pub fn parse_with(kind: NameParserType, pattern: &str) -> String {
        Self::new(kind).parse(pattern)
    }

    fn sanitize_input(&self, input: &str) -> String {
        let s = input.trim().replace(' ', "_");
        if matches!(self.kind, NameParserType::FileName | NameParserType::FilePath) { sanitize_file_name(&s) } else { s }
    }

    pub fn parse(&mut self, pattern: &str) -> String {
        if pattern.is_empty() {
            return String::new();
        }
        let mut s = pattern.to_string();
        if let Some(t) = &self.window_text {
            let mut t = self.sanitize_input(t);
            if self.max_title_length > 0 {
                t = t.chars().take(self.max_title_length).collect();
            }
            s = s.replace("%t", &t);
        }
        if let Some(p) = &self.process_name {
            s = s.replace("%pn", &self.sanitize_input(p));
        }
        let width = if self.image_width > 0 { self.image_width.to_string() } else { String::new() };
        let height = if self.image_height > 0 { self.image_height.to_string() } else { String::new() };
        s = s.replace("%width", &width).replace("%height", &height);

        // `NameParser.Parse`: DateTime.Now, converted to CustomTimeZone when one is set
        // (`TimeZoneInfo.ConvertTime`).
        let now = match self.custom_time_zone.as_ref() {
            Some(tz) => Local::now().with_timezone(&tz.zone()).naive_local(),
            None => Local::now().naive_local(),
        };
        let month_en = now.format("%B").to_string();
        let day_en = now.format("%A").to_string();
        s = s
            .replace("%mon2", &month_en)
            .replace("%mon", &month_en)
            .replace("%yy", &now.format("%y").to_string())
            .replace("%y", &now.year().to_string())
            .replace("%mo", &pad(now.month().to_string(), 2))
            .replace("%d", &pad(now.day().to_string(), 2));
        let hour = if s.contains("%pm") {
            match now.hour() {
                0 => "12".to_string(),
                h if h > 12 => pad((h - 12).to_string(), 2),
                h => pad(h.to_string(), 2),
            }
        } else {
            pad(now.hour().to_string(), 2)
        };
        s = s
            .replace("%h", &hour)
            .replace("%mi", &pad(now.minute().to_string(), 2))
            .replace("%s", &pad(now.second().to_string(), 2))
            .replace("%ms", &pad((now.and_utc().timestamp_subsec_millis()).to_string(), 3))
            .replace("%wy", &week_of_year(now.date()).to_string())
            .replace("%w2", &day_en)
            .replace("%w", &day_en)
            .replace("%pm", if now.hour() >= 12 { "PM" } else { "AM" });
        s = s.replace("%unix", &chrono::Utc::now().timestamp().to_string());

        if ["%i", "%ib", "%iB", "%iAa", "%iaA", "%ia", "%iA", "%ix", "%iX"].iter().any(|e| s.contains(e)) {
            self.auto_increment_number += 1;
            let n = self.auto_increment_number;
            for (t, v) in entries_with_values(&s, "%ib") {
                let radix = *v.first().unwrap_or(&0) as usize;
                if (2..=ALPHANUMERIC.len()).contains(&radix) {
                    s = s.replace(&t, &pad(to_base(n, radix, ALPHANUMERIC_INVERSE), *v.get(1).unwrap_or(&0) as usize));
                }
            }
            for (t, v) in entries_with_values(&s, "%iB") {
                let radix = *v.first().unwrap_or(&0) as usize;
                if (2..=ALPHANUMERIC.len()).contains(&radix) {
                    s = s.replace(&t, &pad(to_base(n, radix, ALPHANUMERIC), *v.get(1).unwrap_or(&0) as usize));
                }
            }
            for (t, v) in entries_with_values(&s, "%iAa") {
                s = s.replace(&t, &pad(to_base(n, 62, ALPHANUMERIC), v[0] as usize));
            }
            s = s.replace("%iAa", &to_base(n, 62, ALPHANUMERIC));
            for (t, v) in entries_with_values(&s, "%iaA") {
                s = s.replace(&t, &pad(to_base(n, 62, ALPHANUMERIC_INVERSE), v[0] as usize));
            }
            s = s.replace("%iaA", &to_base(n, 62, ALPHANUMERIC_INVERSE));
            for (t, v) in entries_with_values(&s, "%ia") {
                s = s.replace(&t, &pad(to_base(n, 36, ALPHANUMERIC), v[0] as usize).to_lowercase());
            }
            s = s.replace("%ia", &to_base(n, 36, ALPHANUMERIC).to_lowercase());
            for (t, v) in entries_with_values(&s, "%iA") {
                s = s.replace(&t, &pad(to_base(n, 36, ALPHANUMERIC), v[0] as usize).to_uppercase());
            }
            s = s.replace("%iA", &to_base(n, 36, ALPHANUMERIC).to_uppercase());
            for (t, v) in entries_with_values(&s, "%ix") {
                s = s.replace(&t, &format!("{:0width$x}", n, width = v[0] as usize));
            }
            s = s.replace("%ix", &format!("{n:x}"));
            for (t, v) in entries_with_values(&s, "%iX") {
                s = s.replace(&t, &format!("{:0width$X}", n, width = v[0] as usize));
            }
            s = s.replace("%iX", &format!("{n:X}"));
            for (t, v) in entries_with_values(&s, "%i") {
                s = s.replace(&t, &format!("{:0width$}", n, width = v[0] as usize));
            }
            s = s.replace("%i", &n.to_string());
        }

        let user = std::env::var("USERNAME").or_else(|_| std::env::var("USER")).unwrap_or_default();
        let domain = std::env::var("USERDOMAIN").unwrap_or_else(|_| hostname());
        s = s.replace("%uln", &domain).replace("%un", &user).replace("%cn", &hostname());
        if self.kind == NameParserType::Text {
            s = s.replace("%n", if cfg!(windows) { "\r\n" } else { "\n" });
        }

        s = replace_all(&s, "%radjective", || title_case(&random_line(ADJECTIVES)));
        s = replace_all(&s, "%ranimal", || title_case(&random_line(ANIMALS)));
        for (t, args) in entries_with_args(&s, "%rf") {
            if !self.allow_file_read {
                s = s.replace(&t, "");
                continue;
            }
            let path = std::path::PathBuf::from(args.first().cloned().unwrap_or_default());
            let line = if crate::files::is_text_file(&path) {
                std::fs::read_to_string(&path).map(|t| random_line(&t)).unwrap_or_default()
            } else {
                String::new()
            };
            s = s.replace(&t, &line);
        }
        let repeats: [(&str, &dyn Fn() -> String); 6] = [
            ("%rna", &|| random_char(BASE56).to_string()),
            ("%rn", &|| random_char(NUMBERS).to_string()),
            ("%ra", &|| random_char(ALPHANUMERIC).to_string()),
            ("%rx", &|| random_char(&HEXADECIMAL.to_lowercase()).to_string()),
            ("%rX", &|| random_char(HEXADECIMAL).to_string()),
            ("%remoji", &|| {
                let list = emojis();
                if list.is_empty() { String::new() } else { list[fastrand::usize(..list.len())].clone() }
            }),
        ];
        for (entry, generate) in repeats {
            for (t, v) in entries_with_values(&s, entry) {
                s = replace_all(&s, &t, || (0..v[0].max(0)).map(|_| generate()).collect());
            }
        }
        for (entry, generate) in repeats {
            s = replace_all(&s, entry, generate);
        }
        s = replace_all(&s, "%guid", || uuid::Uuid::new_v4().to_string().to_lowercase());
        s = replace_all(&s, "%GUID", || uuid::Uuid::new_v4().to_string().to_uppercase());

        s = match self.kind {
            NameParserType::FileName => sanitize_file_name(&s),
            NameParserType::FilePath => sanitize_path(&s),
            NameParserType::Url => url_path_encode(&s),
            _ => s,
        };
        if self.max_name_length > 0 {
            s = s.chars().take(self.max_name_length).collect();
        }
        s
    }
}

fn hostname() -> String {
    std::env::var("COMPUTERNAME").or_else(|_| std::env::var("HOSTNAME")).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn date_and_random() {
        let now = Local::now();
        assert_eq!(NameParser::parse_with(NameParserType::FilePath, "%y-%mo"), format!("{}-{:02}", now.year(), now.month()));
        let r = NameParser::parse_with(NameParserType::FileName, "%ra{10}");
        assert_eq!(r.len(), 10);
        assert!(r.chars().all(|c| c.is_ascii_alphanumeric()));
        assert!(!NameParser::parse_with(NameParserType::FileName, "%ranimal").is_empty());
        assert!(!NameParser::parse_with(NameParserType::FileName, "%remoji").is_empty());
    }

    #[test]
    fn auto_increment() {
        let mut p = NameParser::new(NameParserType::FileName);
        p.auto_increment_number = 9;
        assert_eq!(p.parse("img_%i{3}_%ix"), "img_010_a");
        assert_eq!(p.auto_increment_number, 10);
    }

    #[test]
    fn window_text_sanitized() {
        let mut p = NameParser::new(NameParserType::FileName);
        p.window_text = Some("My: Window".into());
        p.process_name = Some("app".into());
        assert_eq!(p.parse("%pn_%t"), "app_My_Window");
    }

    #[test]
    fn weeks() {
        let d = chrono::NaiveDate::from_ymd_opt(2026, 1, 5).unwrap(); // Jan 1 2026 is a Thursday.
        assert_eq!(week_of_year(d), 2);
    }

    #[test]
    fn time_zone_resolves_ids() {
        assert_eq!(TimeZone::default().id(), "UTC");
        assert_eq!(TimeZone::default().zone(), chrono_tz::Tz::UTC);
        assert_eq!(TimeZone::parse("Asia/Tokyo").zone(), "Asia/Tokyo".parse().unwrap());
        assert_eq!(TimeZone::parse("UTC").zone(), chrono_tz::Tz::UTC);
        // Settings written by ShareX on Windows keep a Windows id.
        let berlin = TimeZone::parse("W. Europe Standard Time");
        assert_eq!(berlin.id(), "W. Europe Standard Time");
        assert_eq!(berlin.zone(), "Europe/Berlin".parse().unwrap());
        // An id nothing knows falls back to UTC, keeping its text.
        let unknown = TimeZone::parse("Mars/Phobos");
        assert_eq!(unknown.id(), "Mars/Phobos");
        assert_eq!(unknown.zone(), chrono_tz::Tz::UTC);
    }

    #[test]
    fn every_vendored_windows_zone_resolves() {
        for line in WINDOWS_ZONE_DATA.lines() {
            let Some((_, iana)) = line.split_once(" = ") else { continue };
            assert!(iana.parse::<chrono_tz::Tz>().is_ok(), "{iana} is not a zone chrono-tz knows");
        }
    }

    #[test]
    fn time_zone_reads_sharex_json() {
        // The object .NET writes for a zone chosen on Linux, rule array omitted: only Id matters.
        let json = r#"{"Id":"Asia/Tokyo","DisplayName":null,"StandardName":null,"DaylightName":null,
            "BaseUtcOffset":"09:00:00","AdjustmentRules":null,"SupportsDaylightSavingTime":false}"#;
        let tz: TimeZone = serde_json::from_str(json).unwrap();
        assert_eq!(tz.id(), "Asia/Tokyo");
        assert_eq!(tz.zone(), "Asia/Tokyo".parse().unwrap());
        // What was read is written back unchanged.
        assert_eq!(serde_json::to_value(&tz).unwrap(), serde_json::from_str::<serde_json::Value>(json).unwrap());

        // Rule arrays .NET writes survive the round-trip too, not just the id.
        let written = r#"{"Id":"Europe/Amsterdam","DisplayName":"(UTC+01:00) Amsterdam","StandardName":"W. Europe Standard Time",
            "DaylightName":"W. Europe Summer Time","BaseUtcOffset":"01:00:00","AdjustmentRules":[{"DateStart":"0001-01-01T00:00:00",
            "DateEnd":"9999-12-31T23:59:59.9999999Z","DaylightDelta":"01:00:00","DaylightTransitionStart":{"TimeOfDay":"0001-01-01T02:00:00",
            "Month":3,"Week":5,"Day":1,"DayOfWeek":"Sunday","IsFixedDateRule":false},"DaylightTransitionEnd":{"TimeOfDay":"0001-01-01T03:00:00",
            "Month":10,"Week":5,"Day":1,"DayOfWeek":"Sunday","IsFixedDateRule":false},"BaseUtcOffsetDelta":"00:00:00","NoDaylightTransitions":false}],
            "SupportsDaylightSavingTime":true}"#;
        let amsterdam: TimeZone = serde_json::from_str(written).unwrap();
        assert_eq!(amsterdam.zone(), "Europe/Amsterdam".parse().unwrap());
        assert_eq!(serde_json::to_value(&amsterdam).unwrap(), serde_json::from_str::<serde_json::Value>(written).unwrap());

        // A settings file can also carry a Windows id, null, or a bare id.
        let win: TimeZone = serde_json::from_str(r#"{"Id":"W. Europe Standard Time","DisplayName":null}"#).unwrap();
        assert_eq!(win.zone(), "Europe/Berlin".parse().unwrap());
        assert_eq!(serde_json::from_str::<TimeZone>("null").unwrap(), TimeZone::utc());
        assert_eq!(serde_json::from_str::<TimeZone>(r#""Asia/Tokyo""#).unwrap().id(), "Asia/Tokyo");
        assert_eq!(serde_json::from_str::<TimeZone>("{}").unwrap(), TimeZone::utc());

        // A zone this port writes itself has the same seven-key shape, UTC by default.
        assert_eq!(
            serde_json::to_value(TimeZone::default()).unwrap(),
            serde_json::json!({
                "Id": "UTC", "DisplayName": null, "StandardName": null, "DaylightName": null,
                "BaseUtcOffset": "00:00:00", "AdjustmentRules": null, "SupportsDaylightSavingTime": false
            })
        );

        // BaseUtcOffset is the standard offset, with the .NET TimeSpan spelling.
        let offset = |id: &str| serde_json::to_value(TimeZone::parse(id)).unwrap()["BaseUtcOffset"].as_str().unwrap().to_string();
        assert_eq!(offset("Asia/Tokyo"), "09:00:00");
        assert_eq!(offset("Pacific/Chatham"), "12:45:00");
        assert_eq!(offset("Australia/Sydney"), "10:00:00"); // Standard, not the daylight 11:00.
        assert_eq!(offset("Etc/GMT+12"), "-12:00:00"); // POSIX sign: Etc/GMT+12 is UTC-12.

        // A written zone reads back identically.
        let tokyo = TimeZone::parse("Asia/Tokyo");
        let back: TimeZone = serde_json::from_str(&serde_json::to_string(&tokyo).unwrap()).unwrap();
        assert_eq!(back, tokyo);
    }

    #[test]
    fn custom_time_zone_used_for_dates() {
        let zone = "Asia/Tokyo";
        let expected = |now: chrono::DateTime<chrono_tz::Tz>| {
            format!("{}-{:02}-{:02}_{:02}-{:02}", now.year(), now.month(), now.day(), now.hour(), now.minute())
        };
        let before = Local::now().with_timezone(&zone.parse().unwrap());
        let mut p = NameParser::new(NameParserType::FileName);
        p.custom_time_zone = Some(TimeZone::parse(zone));
        let name = p.parse("%y-%mo-%d_%h-%mi");
        let after = Local::now().with_timezone(&zone.parse().unwrap());
        // The clock can tick a minute between the two reads; both sides are then correct.
        assert!(
            name == expected(before) || name == expected(after),
            "{name} is neither {} (before) nor {} (after)",
            expected(before),
            expected(after)
        );
    }

    #[test]
    fn dates_stay_local_without_a_custom_zone() {
        let expected = |now: chrono::DateTime<chrono::Local>| {
            format!("{}-{:02}-{:02}_{:02}-{:02}", now.year(), now.month(), now.day(), now.hour(), now.minute())
        };
        let before = Local::now();
        let name = NameParser::parse_with(NameParserType::FileName, "%y-%mo-%d_%h-%mi");
        let after = Local::now();
        assert!(name == expected(before) || name == expected(after));
    }
}
