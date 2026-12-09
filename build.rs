fn main() {
    println!("cargo:rerun-if-env-changed=SPIRE_VISOR_BUILD_SHA");
    println!("cargo:rerun-if-env-changed=SPIREPILOT_BUILD_SHA");

    let build_sha = std::env::var("SPIRE_VISOR_BUILD_SHA")
        .or_else(|_| std::env::var("SPIREPILOT_BUILD_SHA"))
        .ok()
        .map(|s| s.trim().to_owned())
        .unwrap_or_default();

    println!("cargo:rustc-env=SPIRE_VISOR_BUILD_SHA={build_sha}");

    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let app_version =
            std::env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.0.0".to_owned());
        println!("cargo:rerun-if-changed=packaging/windows/spire-visor.ico");
        winresource::WindowsResource::new()
            .set_icon("packaging/windows/spire-visor.ico")
            .set("ProductName", "Spire Visor")
            .set("FileDescription", "Spire Visor Run Coach")
            .set("ProductVersion", &app_version)
            .set("FileVersion", &app_version)
            .compile()
            .expect("Windows SDK resource compiler");
    }
}
