fn main() {
    println!("cargo:rerun-if-env-changed=SPIREPILOT_APP_VERSION");
    println!("cargo:rerun-if-env-changed=SPIREPILOT_BUILD_SHA");

    let app_version = std::env::var("SPIREPILOT_APP_VERSION")
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            std::env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.0.0".to_owned())
        });
    let build_sha = std::env::var("SPIREPILOT_BUILD_SHA")
        .ok()
        .map(|s| s.trim().to_owned())
        .unwrap_or_default();

    println!("cargo:rustc-env=SPIREPILOT_APP_VERSION={app_version}");
    println!("cargo:rustc-env=SPIREPILOT_BUILD_SHA={build_sha}");

    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=packaging/windows/spirepilot.ico");
        winresource::WindowsResource::new()
            .set_icon("packaging/windows/spirepilot.ico")
            .set("ProductName", "Spirepilot")
            .set("FileDescription", "Spirepilot Run Coach")
            .set("ProductVersion", &app_version)
            .set("FileVersion", &app_version)
            .compile()
            .expect("Windows SDK resource compiler");
    }
}
