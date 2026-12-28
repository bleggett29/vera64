// (C) 2026 VERA Labs by Brian Scott. GPL-3.0-or-later.
// Give vera64-gui.exe the VERA64 icon on Windows. The window and taskbar icon is set at
// run time in main.rs; this is the icon Windows shows for the file in Explorer.
fn main() {
    println!("cargo:rerun-if-changed=../assets/vera64.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../assets/vera64.ico");
        res.compile().expect("embedding the VERA64 icon");
    }
}
