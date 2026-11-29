//! Startup timing for Region Capture and the other captures (`SHAREX_PROFILE_STARTUP=1`): how many milliseconds
//! after the hotkey each step finished, logged at info level as `startup: <ms> ms <step>`. When the variable is not
//! set, [`start`] and [`mark`] only read a cached flag.

use std::sync::{Mutex, OnceLock};
use std::time::Instant;

static ENABLED: OnceLock<bool> = OnceLock::new();
static START: Mutex<Option<Instant>> = Mutex::new(None);

/// Whether `SHAREX_PROFILE_STARTUP` is set to something other than `0` or empty.
pub fn enabled() -> bool {
    *ENABLED.get_or_init(|| std::env::var("SHAREX_PROFILE_STARTUP").is_ok_and(|v| !v.is_empty() && v != "0"))
}

/// Starts the clock (a hotkey or a forwarded command was received) and logs `step` at 0 ms.
pub fn start(step: &str) {
    if !enabled() {
        return;
    }
    if let Ok(mut start) = START.lock() {
        *start = Some(Instant::now());
    }
    log::info!("startup: {:>8.1} ms {step}", 0.0);
}

/// Logs the time since [`start`] with `step`; nothing before the clock started.
pub fn mark(step: &str) {
    if !enabled() {
        return;
    }
    let Some(started) = START.lock().ok().and_then(|s| *s) else { return };
    log::info!("startup: {:>8.1} ms {step}", started.elapsed().as_secs_f64() * 1000.0);
}
