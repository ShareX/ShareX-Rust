//! The installed ICU's simple uppercase mapping (`u_toupper`), which .NET's ordinal casing uses on Linux
//! (`GlobalizationNative_InitOrdinalCasingPage`), so the font list sorts as C#'s `StringComparer.OrdinalIgnoreCase`
//! sorts it on the same machine. ICU is found as .NET finds it (`pal_icushim.c`): `libicuuc.so.<major>` for the
//! version `DOTNET_ICU_VERSION_OVERRIDE` names, else the highest major from 127 down to 60, and `u_toupper` without a
//! version suffix or with `_<major>`. Loaded once; `None` when there is no ICU to load.

use std::ffi::{CString, c_char, c_int, c_void};
use std::sync::OnceLock;

unsafe extern "C" {
    fn dlopen(file: *const c_char, mode: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
}

const RTLD_LAZY: c_int = 1;

type ToUpper = unsafe extern "C" fn(c: i32) -> i32;

fn to_upper_fn() -> Option<ToUpper> {
    static FUNCTION: OnceLock<Option<usize>> = OnceLock::new();
    let address = *FUNCTION.get_or_init(|| {
        let wanted = std::env::var("DOTNET_ICU_VERSION_OVERRIDE").ok().and_then(|v| v.split('.').next()?.parse::<u32>().ok());
        wanted.into_iter().chain((60..=127).rev()).find_map(|major| {
            let library = CString::new(format!("libicuuc.so.{major}")).ok()?;
            // A library opened here stays loaded for the process, as .NET keeps it.
            let handle = unsafe { dlopen(library.as_ptr(), RTLD_LAZY) };
            if handle.is_null() {
                return None;
            }
            ["u_toupper".to_string(), format!("u_toupper_{major}")].into_iter().find_map(|name| {
                let name = CString::new(name).ok()?;
                let symbol = unsafe { dlsym(handle, name.as_ptr()) };
                (!symbol.is_null()).then_some(symbol as usize)
            })
        })
    });
    // SAFETY: the address is ICU's `UChar32 u_toupper(UChar32)`.
    address.map(|a| unsafe { std::mem::transmute::<usize, ToUpper>(a) })
}

/// ICU's simple uppercase of a character; `None` when ICU can't be loaded.
pub(crate) fn to_upper(c: char) -> Option<char> {
    let f = to_upper_fn()?;
    char::from_u32(unsafe { f(c as i32) } as u32)
}
