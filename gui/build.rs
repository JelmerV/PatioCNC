// Embeds the app icon in the Windows executable (Explorer, taskbar, Alt-Tab).
fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rerun-if-changed=src/finder.m");
        cc::Build::new()
            .file("src/finder.m")
            .flag("-fobjc-arc")
            .flag("-fblocks")
            .compile("patio_finder");
        println!("cargo:rustc-link-lib=framework=AppKit");
    }
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../assets/patiocnc.ico");
        res.set("ProductName", "PatioCNC");
        res.set("FileDescription", "PatioCNC");
        if let Err(e) = res.compile() {
            println!("cargo:warning=could not embed the icon: {e}");
        }
    }
    println!("cargo:rerun-if-changed=../assets/patiocnc.ico");
}
