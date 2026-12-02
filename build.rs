fn main() {
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=packaging/windows/spiresmith.ico");
        winresource::WindowsResource::new()
            .set_icon("packaging/windows/spiresmith.ico")
            .set("ProductName", "Spiresmith")
            .set("FileDescription", "Spiresmith Run Coach")
            .compile()
            .expect("Windows SDK resource compiler");
    }
}
