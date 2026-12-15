//! Embeds the app's icon and name in the Windows executable.

fn main() {
    println!("cargo:rerun-if-changed=assets/brand/app-icon.ico");
    #[cfg(windows)]
    winresource::WindowsResource::new()
        .set_icon("assets/brand/app-icon.ico")
        .set("ProductName", "GUC Station")
        .set("FileDescription", "GUC Station")
        .set("LegalCopyright", "Copyright (c) 2026 WISPOFLIFE. MIT License.")
        .compile()
        .expect("embed the app's icon and name");
}
