//! The installed ICU's simple uppercase mapping (`u_toupper`), which .NET's ordinal casing uses on Linux
//! (`GlobalizationNative_InitOrdinalCasingPage`), so the font list sorts as C#'s `StringComparer.OrdinalIgnoreCase`
//! sorts it on the same machine. ICU is found as .NET 10 finds it (`pal_icushim.c`, [`probe`]). Loaded once; `None`
//! when there is no ICU to load.

use std::ffi::{CString, c_char, c_int, c_void};
use std::sync::OnceLock;

unsafe extern "C" {
    fn dlopen(file: *const c_char, mode: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
    fn dlclose(handle: *mut c_void) -> c_int;
}

const RTLD_LAZY: c_int = 1;
/// `MinICUVersion`.
const MIN_MAJOR: i32 = 60;
/// `MaxICUVersion` is the ICU version .NET was built against plus 30; 127 covers it.
const MAX_MAJOR: i32 = 127;

/// .NET's search for ICU on Linux (`FindICULibs` with no version prefix, then with SUSE's `suse`): the version
/// `DOTNET_ICU_VERSION_OVERRIDE` names (`major[.minor[.sub]]`), then `libicuuc.so.<prefix><major>` from the highest
/// major down, then with `.<minor>` (5 down to 1), then with `.<minor>.<sub>`. A library counts when `libicui18n.so`
/// with the same version opens too and `u_strlen` resolves unversioned or with `_major`, `_major_minor` or
/// `_major_minor_sub` (`FindSymbolVersion`, as far as the name has those parts). `open` opens a library by name and
/// `has` asks whether one has a symbol; the result is the `libicuuc` handle and the symbol suffix.
fn probe<H: Copy>(override_version: Option<&str>, mut open: impl FnMut(&str) -> Option<H>, has: impl Fn(H, &str) -> bool, mut close: impl FnMut(H)) -> Option<(H, String)> {
    let mut try_version = |prefix: &str, major: i32, minor: i32, sub: i32| -> Option<(H, String)> {
        let mut version = format!("{prefix}{major}");
        if minor != -1 {
            version += &format!(".{minor}");
            if sub != -1 {
                version += &format!(".{sub}");
            }
        }
        let uc = open(&format!("libicuuc.so.{version}"))?;
        let mut suffixes = vec![String::new(), format!("_{major}")];
        if minor != -1 {
            suffixes.push(format!("_{major}_{minor}"));
            if sub != -1 {
                suffixes.push(format!("_{major}_{minor}_{sub}"));
            }
        }
        let suffix = suffixes.into_iter().find(|s| has(uc, &format!("u_strlen{s}")));
        match suffix {
            Some(suffix) if open(&format!("libicui18n.so.{version}")).is_some() => Some((uc, suffix)),
            _ => {
                close(uc);
                None
            }
        }
    };
    let parsed: Option<Vec<i32>> = override_version.map(scan_version);
    for prefix in ["", "suse"] {
        if let Some(parts) = parsed.as_ref().filter(|p| !p.is_empty()) {
            let get = |i: usize| parts.get(i).copied().unwrap_or(-1);
            if let Some(found) = try_version(prefix, get(0), get(1), if get(1) == -1 { -1 } else { get(2) }) {
                return Some(found);
            }
        }
        for major in (MIN_MAJOR..=MAX_MAJOR).rev() {
            if let Some(found) = try_version(prefix, major, -1, -1) {
                return Some(found);
            }
        }
        for major in (MIN_MAJOR..=MAX_MAJOR).rev() {
            for minor in (1..=5).rev() {
                if let Some(found) = try_version(prefix, major, minor, -1) {
                    return Some(found);
                }
            }
        }
        for major in (MIN_MAJOR..=MAX_MAJOR).rev() {
            for minor in (1..=5).rev() {
                for sub in (1..=5).rev() {
                    if let Some(found) = try_version(prefix, major, minor, sub) {
                        return Some(found);
                    }
                }
            }
        }
    }
    None
}

/// `sscanf(text, "%d.%d.%d", ...)`'s numbers, as many as it matches: each `%d` skips leading whitespace and reads an
/// optional sign and digits, and each `.` must follow the previous number at once.
fn scan_version(text: &str) -> Vec<i32> {
    let bytes = text.as_bytes();
    let mut at = 0;
    let mut numbers = Vec::new();
    while numbers.len() < 3 {
        if !numbers.is_empty() {
            if bytes.get(at) != Some(&b'.') {
                break;
            }
            at += 1;
        }
        while bytes.get(at).is_some_and(|b| b.is_ascii_whitespace()) {
            at += 1;
        }
        let start = at;
        if matches!(bytes.get(at), Some(b'+' | b'-')) {
            at += 1;
        }
        let digits = at;
        while bytes.get(at).is_some_and(u8::is_ascii_digit) {
            at += 1;
        }
        if at == digits {
            break;
        }
        let Ok(number) = text[start..at].parse::<i32>() else { break };
        numbers.push(number);
    }
    numbers
}

type ToUpper = unsafe extern "C" fn(c: i32) -> i32;

fn to_upper_fn() -> Option<ToUpper> {
    static FUNCTION: OnceLock<Option<usize>> = OnceLock::new();
    let address = *FUNCTION.get_or_init(|| {
        let override_version = std::env::var("DOTNET_ICU_VERSION_OVERRIDE").ok();
        let open = |name: &str| {
            let name = CString::new(name).ok()?;
            let handle = unsafe { dlopen(name.as_ptr(), RTLD_LAZY) };
            (!handle.is_null()).then_some(handle as usize)
        };
        let has = |handle: usize, symbol: &str| CString::new(symbol).is_ok_and(|s| !unsafe { dlsym(handle as *mut c_void, s.as_ptr()) }.is_null());
        let close = |handle: usize| {
            unsafe { dlclose(handle as *mut c_void) };
        };
        // The libraries found stay loaded for the process, as .NET keeps them.
        let (handle, suffix) = probe(override_version.as_deref(), open, has, close)?;
        let name = CString::new(format!("u_toupper{suffix}")).ok()?;
        let symbol = unsafe { dlsym(handle as *mut c_void, name.as_ptr()) };
        (!symbol.is_null()).then_some(symbol as usize)
    });
    // SAFETY: the address is ICU's `UChar32 u_toupper(UChar32)`.
    address.map(|a| unsafe { std::mem::transmute::<usize, ToUpper>(a) })
}

/// ICU's simple uppercase of a character; `None` when ICU can't be loaded.
pub(crate) fn to_upper(c: char) -> Option<char> {
    let f = to_upper_fn()?;
    char::from_u32(unsafe { f(c as i32) } as u32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    /// The probe over a fake file system: the libraries there and each one's symbols; also the names tried.
    fn run(libraries: &[(&str, &[&str])], override_version: Option<&str>) -> (Option<(String, String)>, Vec<String>) {
        let tried = RefCell::new(Vec::new());
        let found = probe(
            override_version,
            |name| {
                tried.borrow_mut().push(name.to_string());
                libraries.iter().position(|(n, _)| *n == name)
            },
            |i, symbol| libraries[i].1.contains(&symbol),
            |_| {},
        );
        (found.map(|(i, s)| (libraries[i].0.to_string(), s)), tried.into_inner())
    }

    #[test]
    fn ubuntu_icu_is_found_by_its_major_version() {
        let (found, _) = run(&[("libicuuc.so.78", &["u_strlen_78"]), ("libicui18n.so.78", &[])], None);
        assert_eq!(found, Some(("libicuuc.so.78".into(), "_78".into())));
    }

    #[test]
    fn suse_icu_is_found_with_its_prefix_and_minor_version() {
        // SLES 15: libicuuc.so.suse65.1 with symbols such as u_strlen_65_1, found after every unprefixed name.
        let (found, tried) = run(&[("libicuuc.so.suse65.1", &["u_strlen_65_1"]), ("libicui18n.so.suse65.1", &[])], None);
        assert_eq!(found, Some(("libicuuc.so.suse65.1".into(), "_65_1".into())));
        assert!(tried.iter().position(|n| n == "libicuuc.so.60.1.1") < tried.iter().position(|n| n == "libicuuc.so.suse127"));
    }

    #[test]
    fn a_library_without_its_i18n_half_or_symbols_is_passed_over() {
        let (found, _) = run(
            &[("libicuuc.so.80", &["u_strlen_80"]), ("libicuuc.so.79", &["u_strlen"]), ("libicuuc.so.72", &["u_strlen_72"]), ("libicui18n.so.79", &[]), ("libicui18n.so.72", &[])],
            None,
        );
        // 80 has no libicui18n; 79 has unversioned symbols.
        assert_eq!(found, Some(("libicuuc.so.79".into(), String::new())));
    }

    #[test]
    fn the_override_is_tried_first() {
        let (found, _) = run(&[("libicuuc.so.80", &["u_strlen_80"]), ("libicui18n.so.80", &[]), ("libicuuc.so.70.1", &["u_strlen_70_1"]), ("libicui18n.so.70.1", &[])], Some("70.1"));
        assert_eq!(found, Some(("libicuuc.so.70.1".into(), "_70_1".into())));
        let (found, _) = run(&[("libicuuc.so.80", &["u_strlen_80"]), ("libicui18n.so.80", &[]), ("libicuuc.so.70.1", &["u_strlen_70_1"]), ("libicui18n.so.70.1", &[])], Some(" 70.1 "));
        assert_eq!(found, Some(("libicuuc.so.70.1".into(), "_70_1".into())));
    }

    #[test]
    fn the_override_is_read_as_sscanf_reads_it() {
        assert_eq!(scan_version("70.1 "), [70, 1]);
        assert_eq!(scan_version(" 70. 1.2x"), [70, 1, 2]);
        assert_eq!(scan_version("70 .1"), [70]);
        assert_eq!(scan_version("+70.1.2.3"), [70, 1, 2]);
        assert_eq!(scan_version("build"), Vec::<i32>::new());
    }
}
