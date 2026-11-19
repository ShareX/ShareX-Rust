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
        for name in [
            "Smileys",
            "AnimalsNature",
            "FoodDrink",
            "TravelPlaces",
            "Objects",
        ] {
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
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    if lines.is_empty() {
        String::new()
    } else {
        lines[fastrand::usize(..lines.len())].to_string()
    }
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
    if s.chars().count() >= digits {
        s
    } else {
        "0".repeat(digits - s.chars().count()) + &s
    }
}

/// `.NET` `GetWeekOfYear(date, CalendarWeekRule.FirstDay, DayOfWeek.Monday)`.
pub fn week_of_year(date: chrono::NaiveDate) -> u32 {
    let jan1 = chrono::NaiveDate::from_ymd_opt(date.year(), 1, 1).unwrap();
    let offset = jan1.weekday().num_days_from_monday();
    (date.ordinal0() + offset) / 7 + 1
}

/// `NameParser.CustomTimeZone` / `TaskSettingsUpload.CustomTimeZone`: a time zone as ShareX's settings store
/// it, which is .NET's `TimeZoneInfo` serialization. The id (`"Asia/Tokyo"`, written as a Windows id such as
/// `"W. Europe Standard Time"` by ShareX on Windows) names the zone for this port: it is resolved to an IANA
/// zone, Windows ids through the CLDR map, and an id neither knows uses the base offset ShareX stored with
/// it. That matches the C# app only when the stored object has no daylight rules; with rules, C# applies them and
/// this port does not. `TimeZoneInfo.Utc` is the default.
///
/// An object that was read is written back unchanged, so ShareX's own files keep their exact value. A zone
/// this port resolves itself is written as the same seven-key object with the standard offset and no rule
/// arrays: .NET takes `BaseUtcOffset` and `AdjustmentRules` from the object as written and does not look the
/// id up, so that is exact for a zone without daylight time, and one hour off in summer for one with it
/// (TODO #140 writes the rules; until then it is warned about, not written silently).
#[derive(Clone, Debug, Eq)]
pub struct TimeZone {
    id: String,
    zone: Resolved,
    /// The object as it was read, written back unchanged when set, so a settings file keeps exactly what
    /// ShareX wrote for it, rule arrays included.
    raw: Option<serde_json::Value>,
}

impl PartialEq for TimeZone {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id && self.zone == other.zone
    }
}

/// The zone the id resolved to: IANA when something knows it, otherwise the offset stored with the id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Resolved {
    Iana(chrono_tz::Tz),
    Fixed(chrono::FixedOffset),
}

impl TimeZone {
    /// `TimeZoneInfo.Utc`.
    pub fn utc() -> Self {
        Self {
            id: "UTC".into(),
            zone: Resolved::Iana(chrono_tz::Tz::UTC),
            raw: None,
        }
    }

    /// The id as ShareX stores it (`TimeZoneInfo.Id`).
    pub fn id(&self) -> &str {
        &self.id
    }

    /// `TimeZoneInfo.ConvertTime`: the wall time `now` is in this zone. The naming entries are wall-clock
    /// only, so the naive time carries them.
    pub fn convert(&self, now: chrono::DateTime<chrono::Local>) -> chrono::NaiveDateTime {
        match self.zone {
            Resolved::Iana(tz) => now.with_timezone(&tz).naive_local(),
            Resolved::Fixed(offset) => now.with_timezone(&offset).naive_local(),
        }
    }

    /// Resolves a `TimeZoneInfo.Id` on its own: an IANA id directly, a Windows id through the CLDR map, else
    /// UTC (the settings reader, which knows the stored offset, prefers that over UTC).
    pub fn parse(id: &str) -> Self {
        Self::resolve(id, None)
    }

    /// Resolves the zone the way the settings carry it: the id when it is known, else the stored
    /// `BaseUtcOffset` as a fixed offset, else UTC.
    fn resolve(id: &str, base_utc_offset: Option<chrono::FixedOffset>) -> Self {
        let zone = id
            .parse::<chrono_tz::Tz>()
            .ok()
            .map(Resolved::Iana)
            .or_else(|| windows_zone(id).map(Resolved::Iana))
            .unwrap_or(Resolved::Fixed(
                base_utc_offset.unwrap_or_else(|| chrono::FixedOffset::east_opt(0).unwrap()),
            ));
        Self {
            id: id.to_string(),
            zone,
            raw: None,
        }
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
    static PAIRS: std::sync::OnceLock<Vec<(&'static str, &'static str)>> =
        std::sync::OnceLock::new();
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
fn base_utc_offset(zone: Resolved) -> chrono::FixedOffset {
    let (jan, jul) = mid_year_offsets(zone);
    if jan.local_minus_utc() <= jul.local_minus_utc() {
        jan
    } else {
        jul
    }
}

/// Whether the zone's offset changes this year (the January and July offsets differ). Every daylight zone
/// shifts between the two, so this is the offset change the written rules would have to reproduce.
fn has_daylight_time(zone: Resolved) -> bool {
    let (jan, jul) = mid_year_offsets(zone);
    jan.local_minus_utc() != jul.local_minus_utc()
}

fn mid_year_offsets(zone: Resolved) -> (chrono::FixedOffset, chrono::FixedOffset) {
    let zero = chrono::FixedOffset::east_opt(0).unwrap();
    let mid = |tz: chrono_tz::Tz, month: u32| {
        chrono::NaiveDate::from_ymd_opt(2026, month, 15)
            .and_then(|d| d.and_hms_opt(12, 0, 0))
            .and_then(|t| t.and_local_timezone(tz).single())
            .map(|d| d.offset().fix())
    };
    match zone {
        Resolved::Fixed(offset) => (offset, offset),
        Resolved::Iana(tz) => (mid(tz, 1).unwrap_or(zero), mid(tz, 7).unwrap_or(zero)),
    }
}

/// `.NET TimeSpan.ToString()`: `09:00:00`, `-12:00:00`.
fn format_time_span(offset: &chrono::FixedOffset) -> String {
    let secs = offset.local_minus_utc().unsigned_abs();
    format!(
        "{}{:02}:{:02}:{:02}",
        if offset.local_minus_utc() < 0 {
            "-"
        } else {
            ""
        },
        secs / 3600,
        (secs % 3600) / 60,
        secs % 60
    )
}

/// The offsets .NET's `TimeSpan` spelling writes: `[-]hh:mm:ss[.fffffff]`.
fn parse_time_span(text: &str) -> Option<chrono::FixedOffset> {
    let (sign, rest) = text.strip_prefix('-').map_or((1i64, text), |t| (-1, t));
    let parts: Vec<&str> = rest.split(':').collect();
    if parts.len() != 3 {
        return None;
    }
    let h: i64 = parts[0].parse().ok()?;
    let m: i64 = parts[1].parse().ok()?;
    let s: i64 = parts[2].split('.').next()?.parse().ok()?;
    chrono::FixedOffset::east_opt((sign * (h * 3600 + m * 60 + s)) as i32)
}

impl Serialize for TimeZone {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        // What was read is what is written, so ShareX's own files keep their exact value.
        if let Some(raw) = &self.raw {
            return raw.serialize(serializer);
        }
        // Otherwise the same seven-key TimeZoneInfo shape the C# app reads: every key must be present, and
        // .NET takes BaseUtcOffset and AdjustmentRules from it as written, it does not look the id up. So a
        // zone without daylight time is exact, and one with it is missing its rules.
        // TODO #140: write AdjustmentRules, so a daylight zone is right for the C# app in summer too.
        if has_daylight_time(self.zone) {
            static WARNED: std::sync::atomic::AtomicBool =
                std::sync::atomic::AtomicBool::new(false);
            if !WARNED.swap(true, std::sync::atomic::Ordering::Relaxed) {
                log::warn!(
                    "CustomTimeZone {} has daylight time; written without AdjustmentRules, which the C# app reads as a fixed offset (issue #140)",
                    self.id
                );
            }
        }
        let mut s = serializer.serialize_struct("TimeZone", 7)?;
        s.serialize_field("Id", &self.id)?;
        s.serialize_field("DisplayName", &Option::<&str>::None)?;
        s.serialize_field("StandardName", &Option::<&str>::None)?;
        s.serialize_field("DaylightName", &Option::<&str>::None)?;
        s.serialize_field(
            "BaseUtcOffset",
            &format_time_span(&base_utc_offset(self.zone)),
        )?;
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
                let mut base_utc_offset = None;
                let mut raw = serde_json::Map::new();
                while let Some(key) = map.next_key::<String>()? {
                    let value = map.next_value::<serde_json::Value>()?;
                    match key.as_str() {
                        "Id" => id = value.as_str().map(str::to_string),
                        "BaseUtcOffset" => {
                            base_utc_offset = value.as_str().and_then(parse_time_span)
                        }
                        _ => {}
                    }
                    raw.insert(key, value);
                }
                let mut zone = TimeZone::resolve(id.as_deref().unwrap_or("UTC"), base_utc_offset);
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
    name.trim()
        .chars()
        .filter(|c| !invalid_file_name_char(*c))
        .collect()
}

/// `FileHelpers.SanitizePath`: keeps the root and separators.
pub fn sanitize_path(path: &str) -> String {
    let root_len = if path.len() >= 3 && &path[1..3] == ":\\" {
        3
    } else {
        0
    };
    let (root, rest) = path.split_at(root_len);
    let rest: String = rest
        .trim()
        .chars()
        .filter(|c| matches!(c, '\\' | '/') || !invalid_file_name_char(*c))
        .collect();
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
        out.push((
            format!("{open}{args}}}"),
            args.split(',').map(|a| a.to_string()).collect(),
        ));
        rest = &after[end + 1..];
    }
    out
}

fn entries_with_values(text: &str, entry: &str) -> Vec<(String, Vec<i64>)> {
    entries_with_args(text, entry)
        .into_iter()
        .map(|(t, a)| (t, a.iter().map(|v| v.trim().parse().unwrap_or(0)).collect()))
        .collect()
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
        Self {
            kind,
            allow_file_read: true,
            ..Self::default()
        }
    }

    pub fn parse_with(kind: NameParserType, pattern: &str) -> String {
        Self::new(kind).parse(pattern)
    }

    fn sanitize_input(&self, input: &str) -> String {
        let s = input.trim().replace(' ', "_");
        if matches!(
            self.kind,
            NameParserType::FileName | NameParserType::FilePath
        ) {
            sanitize_file_name(&s)
        } else {
            s
        }
    }

    pub fn parse(&mut self, pattern: &str) -> String {
        self.parse_at(pattern, Local::now())
    }

    /// `Parse` at a given instant, so the naming entries can be tested at a pinned time instead of the clock.
    pub fn parse_at(&mut self, pattern: &str, instant: chrono::DateTime<chrono::Local>) -> String {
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
        let width = if self.image_width > 0 {
            self.image_width.to_string()
        } else {
            String::new()
        };
        let height = if self.image_height > 0 {
            self.image_height.to_string()
        } else {
            String::new()
        };
        s = s.replace("%width", &width).replace("%height", &height);

        // `NameParser.Parse`: DateTime.Now, converted to CustomTimeZone when one is set
        // (`TimeZoneInfo.ConvertTime`). The entries are wall-clock only, so the naive time carries them.
        let now = match self.custom_time_zone.as_ref() {
            Some(tz) => tz.convert(instant),
            None => instant.naive_local(),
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
            .replace(
                "%ms",
                &pad((now.and_utc().timestamp_subsec_millis()).to_string(), 3),
            )
            .replace("%wy", &week_of_year(now.date()).to_string())
            .replace("%w2", &day_en)
            .replace("%w", &day_en)
            .replace("%pm", if now.hour() >= 12 { "PM" } else { "AM" });
        // `%unix` is the UTC instant itself (`DateTimeOffset.UtcNow`), whatever zone the entries use.
        s = s.replace(
            "%unix",
            &instant.with_timezone(&chrono::Utc).timestamp().to_string(),
        );

        if [
            "%i", "%ib", "%iB", "%iAa", "%iaA", "%ia", "%iA", "%ix", "%iX",
        ]
        .iter()
        .any(|e| s.contains(e))
        {
            self.auto_increment_number += 1;
            let n = self.auto_increment_number;
            for (t, v) in entries_with_values(&s, "%ib") {
                let radix = *v.first().unwrap_or(&0) as usize;
                if (2..=ALPHANUMERIC.len()).contains(&radix) {
                    s = s.replace(
                        &t,
                        &pad(
                            to_base(n, radix, ALPHANUMERIC_INVERSE),
                            *v.get(1).unwrap_or(&0) as usize,
                        ),
                    );
                }
            }
            for (t, v) in entries_with_values(&s, "%iB") {
                let radix = *v.first().unwrap_or(&0) as usize;
                if (2..=ALPHANUMERIC.len()).contains(&radix) {
                    s = s.replace(
                        &t,
                        &pad(
                            to_base(n, radix, ALPHANUMERIC),
                            *v.get(1).unwrap_or(&0) as usize,
                        ),
                    );
                }
            }
            for (t, v) in entries_with_values(&s, "%iAa") {
                s = s.replace(&t, &pad(to_base(n, 62, ALPHANUMERIC), v[0] as usize));
            }
            s = s.replace("%iAa", &to_base(n, 62, ALPHANUMERIC));
            for (t, v) in entries_with_values(&s, "%iaA") {
                s = s.replace(
                    &t,
                    &pad(to_base(n, 62, ALPHANUMERIC_INVERSE), v[0] as usize),
                );
            }
            s = s.replace("%iaA", &to_base(n, 62, ALPHANUMERIC_INVERSE));
            for (t, v) in entries_with_values(&s, "%ia") {
                s = s.replace(
                    &t,
                    &pad(to_base(n, 36, ALPHANUMERIC), v[0] as usize).to_lowercase(),
                );
            }
            s = s.replace("%ia", &to_base(n, 36, ALPHANUMERIC).to_lowercase());
            for (t, v) in entries_with_values(&s, "%iA") {
                s = s.replace(
                    &t,
                    &pad(to_base(n, 36, ALPHANUMERIC), v[0] as usize).to_uppercase(),
                );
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

        let user = std::env::var("USERNAME")
            .or_else(|_| std::env::var("USER"))
            .unwrap_or_default();
        let domain = std::env::var("USERDOMAIN").unwrap_or_else(|_| hostname());
        s = s
            .replace("%uln", &domain)
            .replace("%un", &user)
            .replace("%cn", &hostname());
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
                std::fs::read_to_string(&path)
                    .map(|t| random_line(&t))
                    .unwrap_or_default()
            } else {
                String::new()
            };
            s = s.replace(&t, &line);
        }
        let repeats: [(&str, &dyn Fn() -> String); 6] = [
            ("%rna", &|| random_char(BASE56).to_string()),
            ("%rn", &|| random_char(NUMBERS).to_string()),
            ("%ra", &|| random_char(ALPHANUMERIC).to_string()),
            ("%rx", &|| {
                random_char(&HEXADECIMAL.to_lowercase()).to_string()
            }),
            ("%rX", &|| random_char(HEXADECIMAL).to_string()),
            ("%remoji", &|| {
                let list = emojis();
                if list.is_empty() {
                    String::new()
                } else {
                    list[fastrand::usize(..list.len())].clone()
                }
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
        s = replace_all(&s, "%guid", || {
            uuid::Uuid::new_v4().to_string().to_lowercase()
        });
        s = replace_all(&s, "%GUID", || {
            uuid::Uuid::new_v4().to_string().to_uppercase()
        });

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
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone as _;
    #[test]
    fn date_and_random() {
        let now = Local::now();
        assert_eq!(
            NameParser::parse_with(NameParserType::FilePath, "%y-%mo"),
            format!("{}-{:02}", now.year(), now.month())
        );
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
        // 2026-07-15T12:00:00Z: the instants below are pinned, so these hold on any machine's local zone.
        let summer = chrono::Utc.with_ymd_and_hms(2026, 7, 15, 12, 0, 0).unwrap();
        assert_eq!(TimeZone::default().id(), "UTC");
        assert_eq!(
            TimeZone::default()
                .convert(summer.with_timezone(&Local))
                .to_string(),
            "2026-07-15 12:00:00"
        );
        assert_eq!(
            TimeZone::parse("Asia/Tokyo")
                .convert(summer.with_timezone(&Local))
                .to_string(),
            "2026-07-15 21:00:00"
        );
        assert_eq!(
            TimeZone::parse("UTC")
                .convert(summer.with_timezone(&Local))
                .to_string(),
            "2026-07-15 12:00:00"
        );
        // Settings written by ShareX on Windows keep a Windows id, which the CLDR map resolves.
        let berlin = TimeZone::parse("W. Europe Standard Time");
        assert_eq!(berlin.id(), "W. Europe Standard Time");
        assert_eq!(
            berlin.convert(summer.with_timezone(&Local)).to_string(),
            "2026-07-15 14:00:00"
        ); // CEST.
        // An id nothing knows on its own falls back to UTC, keeping its text.
        let unknown = TimeZone::parse("Mars/Phobos");
        assert_eq!(unknown.id(), "Mars/Phobos");
        assert_eq!(
            unknown.convert(summer.with_timezone(&Local)).to_string(),
            "2026-07-15 12:00:00"
        );
    }

    #[test]
    fn every_vendored_windows_zone_resolves() {
        for line in WINDOWS_ZONE_DATA.lines() {
            let Some((_, iana)) = line.split_once(" = ") else {
                continue;
            };
            assert!(
                iana.parse::<chrono_tz::Tz>().is_ok(),
                "{iana} is not a zone chrono-tz knows"
            );
        }
    }

    #[test]
    fn time_zone_reads_sharex_json() {
        // A minimal TimeZoneInfo object, the shape this port writes: .NET reads the offset from it as
        // written, so what was read is written back unchanged.
        let json = r#"{"Id":"Asia/Tokyo","DisplayName":null,"StandardName":null,"DaylightName":null,
            "BaseUtcOffset":"09:00:00","AdjustmentRules":null,"SupportsDaylightSavingTime":false}"#;
        let tz: TimeZone = serde_json::from_str(json).unwrap();
        let summer = chrono::Utc
            .with_ymd_and_hms(2026, 7, 15, 12, 0, 0)
            .unwrap()
            .with_timezone(&Local);
        assert_eq!(tz.id(), "Asia/Tokyo");
        assert_eq!(tz.convert(summer).to_string(), "2026-07-15 21:00:00");
        assert_eq!(
            serde_json::to_value(&tz).unwrap(),
            serde_json::from_str::<serde_json::Value>(json).unwrap()
        );

        // Rule arrays .NET writes survive the round-trip too, not just the id.
        let written = r#"{"Id":"Europe/Amsterdam","DisplayName":"(UTC+01:00) Amsterdam","StandardName":"W. Europe Standard Time",
            "DaylightName":"W. Europe Summer Time","BaseUtcOffset":"01:00:00","AdjustmentRules":[{"DateStart":"0001-01-01T00:00:00",
            "DateEnd":"9999-12-31T23:59:59.9999999Z","DaylightDelta":"01:00:00","DaylightTransitionStart":{"TimeOfDay":"0001-01-01T02:00:00",
            "Month":3,"Week":5,"Day":1,"DayOfWeek":"Sunday","IsFixedDateRule":false},"DaylightTransitionEnd":{"TimeOfDay":"0001-01-01T03:00:00",
            "Month":10,"Week":5,"Day":1,"DayOfWeek":"Sunday","IsFixedDateRule":false},"BaseUtcOffsetDelta":"00:00:00","NoDaylightTransitions":false}],
            "SupportsDaylightSavingTime":true}"#;
        let amsterdam: TimeZone = serde_json::from_str(written).unwrap();
        assert_eq!(amsterdam.convert(summer).to_string(), "2026-07-15 14:00:00"); // CEST, rules and all.
        assert_eq!(
            serde_json::to_value(&amsterdam).unwrap(),
            serde_json::from_str::<serde_json::Value>(written).unwrap()
        );

        // An id neither chrono-tz nor the CLDR map knows keeps the offset ShareX stored with it, as the C#
        // app would use it, instead of UTC.
        let fixed = r#"{"Id":"Future/CustomZone","DisplayName":null,"StandardName":null,"DaylightName":null,
            "BaseUtcOffset":"05:30:00","AdjustmentRules":null,"SupportsDaylightSavingTime":false}"#;
        let fixed: TimeZone = serde_json::from_str(fixed).unwrap();
        assert_eq!(fixed.convert(summer).to_string(), "2026-07-15 17:30:00");
        let west = r#"{"Id":"Old/Zone","BaseUtcOffset":"-07:00:00","DisplayName":null}"#;
        let west: TimeZone = serde_json::from_str(west).unwrap();
        assert_eq!(west.convert(summer).to_string(), "2026-07-15 05:00:00");

        // A settings file can also carry a Windows id, null, or a bare id.
        let win: TimeZone =
            serde_json::from_str(r#"{"Id":"W. Europe Standard Time","DisplayName":null}"#).unwrap();
        assert_eq!(win.convert(summer).to_string(), "2026-07-15 14:00:00");
        assert_eq!(
            serde_json::from_str::<TimeZone>("null").unwrap(),
            TimeZone::utc()
        );
        assert_eq!(
            serde_json::from_str::<TimeZone>(r#""Asia/Tokyo""#)
                .unwrap()
                .id(),
            "Asia/Tokyo"
        );
        assert_eq!(
            serde_json::from_str::<TimeZone>("{}").unwrap(),
            TimeZone::utc()
        );

        // A zone this port writes itself has the same seven-key shape, UTC by default.
        assert_eq!(
            serde_json::to_value(TimeZone::default()).unwrap(),
            serde_json::json!({
                "Id": "UTC", "DisplayName": null, "StandardName": null, "DaylightName": null,
                "BaseUtcOffset": "00:00:00", "AdjustmentRules": null, "SupportsDaylightSavingTime": false
            })
        );
        // Tokyo has no daylight time, so writing it without AdjustmentRules is exact for the C# app.
        assert_eq!(
            serde_json::to_value(TimeZone::parse("Asia/Tokyo")).unwrap(),
            serde_json::json!({
                "Id": "Asia/Tokyo", "DisplayName": null, "StandardName": null, "DaylightName": null,
                "BaseUtcOffset": "09:00:00", "AdjustmentRules": null, "SupportsDaylightSavingTime": false
            })
        );
        // Berlin has daylight time, so until #140 writes the rules it is only partly right for the C# app;
        // the id and the standard offset are still there.
        let berlin = serde_json::to_value(TimeZone::parse("Europe/Berlin")).unwrap();
        assert_eq!(berlin["Id"], "Europe/Berlin");
        assert_eq!(berlin["BaseUtcOffset"], "01:00:00");
        assert!(berlin["AdjustmentRules"].is_null());

        // BaseUtcOffset is the standard offset, with the .NET TimeSpan spelling.
        let offset = |id: &str| {
            serde_json::to_value(TimeZone::parse(id)).unwrap()["BaseUtcOffset"]
                .as_str()
                .unwrap()
                .to_string()
        };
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
        // Pinned instants: noon UTC in summer and in winter, and the wall times below are hand-derived, so
        // they hold whatever the machine's local zone is.
        let summer = chrono::Utc.with_ymd_and_hms(2026, 7, 15, 12, 0, 0).unwrap();
        let winter = chrono::Utc.with_ymd_and_hms(2026, 1, 15, 12, 0, 0).unwrap();
        let name_at = |zone: &str, pattern: &str, instant: chrono::DateTime<chrono::Utc>| {
            let mut p = NameParser::new(NameParserType::FileName);
            p.custom_time_zone = Some(TimeZone::parse(zone));
            p.parse_at(pattern, instant.with_timezone(&Local))
        };

        // Europe/Berlin: CEST (+02) in July, CET (+01) in January.
        assert_eq!(
            name_at("Europe/Berlin", "%y-%mo-%d_%h-%mi", summer),
            "2026-07-15_14-00"
        );
        assert_eq!(
            name_at("Europe/Berlin", "%y-%mo-%d_%h-%mi", winter),
            "2026-01-15_13-00"
        );
        // America/New_York: EDT (-04) in July, EST (-05) in January.
        assert_eq!(
            name_at("America/New_York", "%y-%mo-%d_%h-%mi", summer),
            "2026-07-15_08-00"
        );
        assert_eq!(
            name_at("America/New_York", "%y-%mo-%d_%h-%mi", winter),
            "2026-01-15_07-00"
        );
        // Asia/Tokyo has no daylight time: +09 all year.
        assert_eq!(
            name_at("Asia/Tokyo", "%y-%mo-%d_%h-%mi", summer),
            "2026-07-15_21-00"
        );
        assert_eq!(
            name_at("Asia/Tokyo", "%y-%mo-%d_%h-%mi", winter),
            "2026-01-15_21-00"
        );
        // Pacific/Kiritimati (+14) is on the next day already.
        assert_eq!(
            name_at("Pacific/Kiritimati", "%y-%mo-%d_%h-%mi", summer),
            "2026-07-16_02-00"
        );

        // `%unix` is the UTC instant itself, not the zoned wall time.
        assert_eq!(
            name_at("Asia/Tokyo", "%unix", summer),
            summer.timestamp().to_string()
        );
        assert_eq!(
            name_at("America/New_York", "%unix", winter),
            winter.timestamp().to_string()
        );
    }

    #[test]
    fn dates_stay_local_without_a_custom_zone() {
        let summer = chrono::Utc.with_ymd_and_hms(2026, 7, 15, 12, 0, 0).unwrap();
        let now = summer.with_timezone(&Local);
        let mut p = NameParser::new(NameParserType::FileName);
        assert_eq!(
            p.parse_at("%y-%mo-%d_%h-%mi", now),
            format!(
                "{}-{:02}-{:02}_{:02}-{:02}",
                now.year(),
                now.month(),
                now.day(),
                now.hour(),
                now.minute()
            )
        );
        assert_eq!(p.parse_at("%unix", now), summer.timestamp().to_string());
    }
}
