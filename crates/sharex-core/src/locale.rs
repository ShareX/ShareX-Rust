//! Dates and times in the user's regional format, like .NET's `{0:g}` (short date and time) and `{0:G}` (short
//! date and long time) with the current culture.

use chrono::{Datelike, NaiveDateTime, Timelike};

/// The short date and the time without seconds (`g`).
pub fn short_date_time(dt: &NaiveDateTime) -> String {
    format(dt, false)
}

/// The short date and the time with seconds (`G`).
pub fn date_time(dt: &NaiveDateTime) -> String {
    format(dt, true)
}

#[cfg(windows)]
fn format(dt: &NaiveDateTime, seconds: bool) -> String {
    use windows_sys::Win32::Foundation::SYSTEMTIME;
    use windows_sys::Win32::Globalization::{
        DATE_SHORTDATE, GetDateFormatEx, GetTimeFormatEx, TIME_NOSECONDS,
    };
    let st = SYSTEMTIME {
        wYear: dt.year() as u16,
        wMonth: dt.month() as u16,
        wDayOfWeek: dt.weekday().num_days_from_sunday() as u16,
        wDay: dt.day() as u16,
        wHour: dt.hour() as u16,
        wMinute: dt.minute() as u16,
        wSecond: dt.second() as u16,
        wMilliseconds: 0,
    };
    let mut date = [0u16; 128];
    let mut time = [0u16; 128];
    // SAFETY: the buffers are valid for their lengths; a null locale name is the user's default locale.
    let (dn, tn) = unsafe {
        (
            GetDateFormatEx(
                std::ptr::null(),
                DATE_SHORTDATE,
                &st,
                std::ptr::null(),
                date.as_mut_ptr(),
                date.len() as i32,
                std::ptr::null(),
            ),
            GetTimeFormatEx(
                std::ptr::null(),
                if seconds { 0 } else { TIME_NOSECONDS },
                &st,
                std::ptr::null(),
                time.as_mut_ptr(),
                time.len() as i32,
            ),
        )
    };
    if dn <= 1 || tn <= 1 {
        return fallback(dt, seconds);
    }
    let date = String::from_utf16_lossy(&date[..dn as usize - 1]);
    let time = String::from_utf16_lossy(&time[..tn as usize - 1]);
    format!("{date} {time}")
}

#[cfg(not(windows))]
fn format(dt: &NaiveDateTime, seconds: bool) -> String {
    fallback(dt, seconds)
}

fn fallback(dt: &NaiveDateTime, seconds: bool) -> String {
    dt.format(if seconds {
        "%Y-%m-%d %H:%M:%S"
    } else {
        "%Y-%m-%d %H:%M"
    })
    .to_string()
}

#[cfg(windows)]
fn locale_info(lc_type: u32) -> Option<String> {
    use windows_sys::Win32::Globalization::GetLocaleInfoEx;
    let mut buf = [0u16; 128];
    // SAFETY: the buffer is valid for its length; a null locale name is the user's default locale.
    let n = unsafe {
        GetLocaleInfoEx(
            std::ptr::null(),
            lc_type,
            buf.as_mut_ptr(),
            buf.len() as i32,
        )
    };
    (n > 1).then(|| String::from_utf16_lossy(&buf[..n as usize - 1]))
}

#[cfg(not(windows))]
fn locale_info(_lc_type: u32) -> Option<String> {
    None
}

const ENGLISH_DAYS: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];
const ENGLISH_MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// The first day of the week of the user's region (`DateTimeFormat.FirstDayOfWeek`).
pub fn first_day_of_week() -> chrono::Weekday {
    // LOCALE_IFIRSTDAYOFWEEK: 0 is Monday.
    match locale_info(0x100C).and_then(|s| s.trim().parse::<u8>().ok()) {
        Some(n) if n < 7 => chrono::Weekday::try_from(n).unwrap_or(chrono::Weekday::Mon),
        _ => chrono::Weekday::Mon,
    }
}

/// The name of a day of the week, abbreviated or full.
pub fn day_name(day: chrono::Weekday, abbreviated: bool) -> String {
    let i = day.num_days_from_monday();
    let lc = if abbreviated { 0x31 } else { 0x2A } + i;
    locale_info(lc).unwrap_or_else(|| {
        let name = ENGLISH_DAYS[i as usize];
        if abbreviated {
            name[..3].to_string()
        } else {
            name.to_string()
        }
    })
}

/// The name of a month (1 to 12), abbreviated or full.
pub fn month_name(month: u32, abbreviated: bool) -> String {
    let i = month.clamp(1, 12) - 1;
    let lc = if abbreviated { 0x44 } else { 0x38 } + i;
    locale_info(lc).unwrap_or_else(|| {
        let name = ENGLISH_MONTHS[i as usize];
        if abbreviated {
            name[..3].to_string()
        } else {
            name.to_string()
        }
    })
}

/// The short date pattern of the user's region (`ShortDatePattern`), in .NET/Win32 picture syntax. Elsewhere it is
/// the ISO order the short dates above fall back to.
pub fn short_date_pattern() -> String {
    // LOCALE_SSHORTDATE.
    locale_info(0x1F).unwrap_or_else(|| "yyyy-MM-dd".into())
}

/// The long date pattern of the user's region (`LongDatePattern`), in .NET/Win32 picture syntax.
pub fn long_date_pattern() -> String {
    locale_info(0x20).unwrap_or_else(|| "dddd, d MMMM yyyy".into())
}

/// Formats a date with a Win32 date picture (`d`, `dd`, `ddd`, `dddd`, `M` .. `MMMM`, `y` .. `yyyy`, quoted text).
pub fn format_date_pattern(date: &chrono::NaiveDate, pattern: &str) -> String {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::SYSTEMTIME;
        use windows_sys::Win32::Globalization::GetDateFormatEx;
        let st = SYSTEMTIME {
            wYear: date.year() as u16,
            wMonth: date.month() as u16,
            wDayOfWeek: date.weekday().num_days_from_sunday() as u16,
            wDay: date.day() as u16,
            wHour: 0,
            wMinute: 0,
            wSecond: 0,
            wMilliseconds: 0,
        };
        let picture: Vec<u16> = pattern.encode_utf16().chain(std::iter::once(0)).collect();
        let mut buf = [0u16; 256];
        // SAFETY: the buffers are valid; the picture is NUL-terminated.
        let n = unsafe {
            GetDateFormatEx(
                std::ptr::null(),
                0,
                &st,
                picture.as_ptr(),
                buf.as_mut_ptr(),
                buf.len() as i32,
                std::ptr::null(),
            )
        };
        if n > 1 {
            return String::from_utf16_lossy(&buf[..n as usize - 1]);
        }
    }
    // A minimal interpreter for other platforms.
    let mut out = String::new();
    let chars: Vec<char> = pattern.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let mut n = 1;
        while i + n < chars.len() && chars[i + n] == c {
            n += 1;
        }
        match c {
            'd' => out.push_str(&match n {
                1 => date.day().to_string(),
                2 => format!("{:02}", date.day()),
                3 => day_name(date.weekday(), true),
                _ => day_name(date.weekday(), false),
            }),
            'M' => out.push_str(&match n {
                1 => date.month().to_string(),
                2 => format!("{:02}", date.month()),
                3 => month_name(date.month(), true),
                _ => month_name(date.month(), false),
            }),
            'y' => out.push_str(&if n <= 2 {
                format!("{:02}", date.year() % 100)
            } else {
                date.year().to_string()
            }),
            '\'' => {
                let end = chars[i + 1..]
                    .iter()
                    .position(|&ch| ch == '\'')
                    .map(|p| i + 1 + p)
                    .unwrap_or(chars.len());
                out.extend(&chars[i + 1..end]);
                i = end + 1;
                continue;
            }
            _ => out.extend(std::iter::repeat_n(c, n)),
        }
        i += n;
    }
    out
}

/// A number with the region's digit grouping (`N0`).
pub fn number(n: i64) -> String {
    let sep = locale_info(0x0F).unwrap_or_else(|| ",".into());
    let digits = n.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push_str(&sep);
        }
        out.push(c);
    }
    if n < 0 { format!("-{out}") } else { out }
}

/// A number with `places` decimals and the region's decimal separator, rounded half away from zero like .NET's
/// `0` and `0.0` formats.
pub fn decimal(value: f64, places: u32) -> String {
    let scale = 10f64.powi(places as i32);
    let text = format!("{:.*}", places as usize, (value * scale).round() / scale);
    match locale_info(0x0E) {
        Some(separator) if places > 0 => text.replacen('.', &separator, 1),
        _ => text,
    }
}

/// The time without seconds (`t`).
pub fn short_time(dt: &NaiveDateTime) -> String {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::SYSTEMTIME;
        use windows_sys::Win32::Globalization::{GetTimeFormatEx, TIME_NOSECONDS};
        let st = SYSTEMTIME {
            wYear: dt.year() as u16,
            wMonth: dt.month() as u16,
            wDayOfWeek: dt.weekday().num_days_from_sunday() as u16,
            wDay: dt.day() as u16,
            wHour: dt.hour() as u16,
            wMinute: dt.minute() as u16,
            wSecond: dt.second() as u16,
            wMilliseconds: 0,
        };
        let mut buf = [0u16; 128];
        // SAFETY: the buffer is valid for its length; a null locale name is the user's default locale.
        let n = unsafe { GetTimeFormatEx(std::ptr::null(), TIME_NOSECONDS, &st, std::ptr::null(), buf.as_mut_ptr(), buf.len() as i32) };
        if n > 1 {
            return String::from_utf16_lossy(&buf[..n as usize - 1]);
        }
    }
    dt.format("%H:%M").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounds_decimals_half_away_from_zero() {
        let separator = locale_info(0x0E).unwrap_or_else(|| ".".into());
        assert_eq!(decimal(2.5, 0), "3");
        assert_eq!(decimal(12.4, 0), "12");
        assert_eq!(decimal(0.25, 1), format!("0{separator}3"));
        assert_eq!(decimal(100.0, 1), format!("100{separator}0"));
        assert_eq!(decimal(66.666, 1), format!("66{separator}7"));
    }
}
