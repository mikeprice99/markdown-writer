//! On Windows, builds the app icon and version details into the .exe, so
//! Explorer, the taskbar and the installer show them.

fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico")
            .set("ProductName", "Markdown Writer")
            .set("FileDescription", "Markdown Writer")
            .set("LegalCopyright", "Copyright (c) 2026 Mike Price");
        if let Err(e) = res.compile() {
            // Still build without the icon when no resource compiler is installed.
            println!("cargo:warning=could not add the Windows icon: {e}");
        }
    }
}
