//! Gives this crate's test executables on Windows the Common Controls 6 manifest dependency: GPUI's window code imports
//! `TaskDialogIndirect`, which only Common Controls 6 has, and GPUI Kit leaves the manifest to the app
//! (`windows-manifest-provided-by-host`; the app's own is `crates/sharex/assets/sharex.manifest`). Without it a test
//! executable doesn't start (`STATUS_ENTRYPOINT_NOT_FOUND`). The crate is a library, so only its tests are linked here.

fn main() {
    sharex_ui_build::test_manifest();
}

mod sharex_ui_build {
    /// The linker embeds a manifest with the dependency in the test executables (MSVC only).
    pub fn test_manifest() {
        let msvc = std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") && std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc");
        if !msvc {
            return;
        }
        println!("cargo:rustc-link-arg=/MANIFEST:EMBED");
        println!(
            "cargo:rustc-link-arg=/MANIFESTDEPENDENCY:type='win32' name='Microsoft.Windows.Common-Controls' version='6.0.0.0' processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'"
        );
    }
}
