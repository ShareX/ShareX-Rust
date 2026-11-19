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
    use windows_sys::Win32::Globalization::{GetDateFormatEx, GetTimeFormatEx, DATE_SHORTDATE, TIME_NOSECONDS};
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
            GetDateFormatEx(std::ptr::null(), DATE_SHORTDATE, &st, std::ptr::null(), date.as_mut_ptr(), date.len() as i32, std::ptr::null()),
            GetTimeFormatEx(std::ptr::null(), if seconds { 0 } else { TIME_NOSECONDS }, &st, std::ptr::null(), time.as_mut_ptr(), time.len() as i32),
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
    dt.format(if seconds { "%Y-%m-%d %H:%M:%S" } else { "%Y-%m-%d %H:%M" }).to_string()
}
