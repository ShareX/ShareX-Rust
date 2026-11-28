//! ONNX Runtime allows one environment per process, and `ort` refuses a second one even after the first is dropped, so
//! every model runner (`sharex-ocr`, `sharex-background-remover`) builds its sessions on this one. Sessions keep it
//! alive.

use std::sync::{Mutex, OnceLock};

/// The process's ONNX Runtime environment, built on first use. Built under a lock, so two first callers cannot race;
/// a failed build is tried again next time.
pub fn environment() -> anyhow::Result<&'static ort::environment::Environment> {
    static ENVIRONMENT: OnceLock<ort::environment::Environment> = OnceLock::new();
    static INIT: Mutex<()> = Mutex::new(());
    if let Some(environment) = ENVIRONMENT.get() {
        return Ok(environment);
    }
    let _guard = INIT.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(environment) = ENVIRONMENT.get() {
        return Ok(environment);
    }
    let environment = ort::init().with_name("ShareX").build()?;
    Ok(ENVIRONMENT.get_or_init(|| environment))
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_caller_gets_the_same_environment() {
        let first = super::environment().unwrap() as *const _;
        let second = std::thread::spawn(|| super::environment().unwrap() as *const _ as usize).join().unwrap();
        assert_eq!(first as usize, second);
    }
}
