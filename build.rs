fn main() {
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=packaging/windows/spirepilot.ico");
        winresource::WindowsResource::new()
            .set_icon("packaging/windows/spirepilot.ico")
            .set("ProductName", "Spirepilot")
            .set("FileDescription", "Spirepilot Run Coach")
            .compile()
            .expect("Windows SDK resource compiler");
    }
}
