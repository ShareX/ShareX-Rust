//! File name patterns (`ShareX.HelpersLib.NameParser`): `%y-%mo`, `%ra{10}`, `%pn_%t`, ...

use chrono::{Datelike, Local, Timelike};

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

        let now = Local::now();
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
            .replace("%ms", &pad((now.timestamp_subsec_millis()).to_string(), 3))
            .replace("%wy", &week_of_year(now.date_naive()).to_string())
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
}
