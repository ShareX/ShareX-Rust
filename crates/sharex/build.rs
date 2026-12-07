//! Embeds the ShareX icon (resource 1, which GPUI uses for its windows), the version information and the application
//! manifest in the Windows executable.

fn main() {
    copy_file_icon();
    #[cfg(windows)]
    {
        let icon = "../sharex-app/assets/ShareX.ico";
        println!("cargo:rerun-if-changed={icon}");
        // GPUI's manifest, which GPUI Kit leaves to the app (`windows-manifest-provided-by-host`): Common Controls 6
        // (`TaskDialogIndirect`, without which the executable doesn't start), per-monitor v2 DPI awareness, Windows 10
        // compatibility and the segment heap.
        let manifest = "assets/sharex.manifest";
        println!("cargo:rerun-if-changed={manifest}");
        let mut res = winresource::WindowsResource::new();
        res.set_icon(icon).set_manifest_file(manifest).set("FileDescription", "ShareX").set("ProductName", "ShareX");
        if let Err(e) = res.compile() {
            println!("cargo:warning=the Windows resources could not be compiled: {e}");
        }
    }
}

/// Puts `ShareX_File_Icon.ico` next to the Windows executable, where the `.sxcu` and `.sxie` file types point their
/// `DefaultIcon` (`IntegrationHelpers.FileIconPath`). Packaging (zip, installer) takes it from there with the exe.
fn copy_file_icon() {
    let icon = "assets/ShareX_File_Icon.ico";
    println!("cargo:rerun-if-changed={icon}");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    // OUT_DIR is `<target>/<profile>/build/<pkg>-<hash>/out`; the executable is in `<target>/<profile>`.
    let Some(profile_dir) = std::env::var_os("OUT_DIR").and_then(|d| std::path::Path::new(&d).ancestors().nth(3).map(std::path::Path::to_path_buf)) else {
        return;
    };
    if let Err(e) = std::fs::copy(icon, profile_dir.join("ShareX_File_Icon.ico")) {
        println!("cargo:warning=ShareX_File_Icon.ico could not be copied next to the executable: {e}");
    }
}
