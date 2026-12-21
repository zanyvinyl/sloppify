// Gives the Windows program its icon and file details (the window itself gets its icon at run time).
fn main() {
    println!("cargo:rerun-if-changed=assets/sloppify.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winres::WindowsResource::new();
        res.set_icon("assets/sloppify.ico");
        res.set("ProductName", "Sloppify");
        res.set("FileDescription", "Sloppify music player");
        // building for windows from another system (mingw cross compiler): its tools have a prefix
        let on_windows = std::env::var("HOST").map(|h| h.contains("windows")).unwrap_or(false);
        let gnu = std::env::var("TARGET").map(|t| t.contains("gnu")).unwrap_or(false);
        if !on_windows && gnu {
            let arch = std::env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_else(|_| "x86_64".into());
            res.set_windres_path(&format!("{arch}-w64-mingw32-windres"));
            res.set_ar_path(&format!("{arch}-w64-mingw32-ar"));
        }
        if let Err(e) = res.compile() {
            // the app still works without the embedded icon
            println!("cargo:warning=could not embed the windows icon: {e}");
        }
    }
}
