//! Embeds the ShareX icon (resource 1, which GPUI uses for its windows) and the version information in the
//! Windows executable.

fn main() {
    #[cfg(windows)]
    {
        let icon = "../../legacy/ShareX/ShareX_Icon.ico";
        println!("cargo:rerun-if-changed={icon}");
        let mut res = winresource::WindowsResource::new();
        res.set_icon(icon).set("FileDescription", "ShareX").set("ProductName", "ShareX");
        if let Err(e) = res.compile() {
            println!("cargo:warning=the Windows resources could not be compiled: {e}");
        }
    }
}
