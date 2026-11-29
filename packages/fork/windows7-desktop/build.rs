fn main() {
    println!("cargo:rerun-if-changed=ui/index.html");
    println!("cargo:rerun-if-changed=ui/styles.css");
    println!("cargo:rerun-if-changed=ui/app.js");
    println!("cargo:rerun-if-env-changed=MACRO_WIN7_BUILD_SHA");

    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    let profile = std::env::var("PROFILE").unwrap_or_default();
    if target_os == "windows" && target_env == "msvc" && profile == "release" {
        // Apply Win7 GUI subsystem 6.01 + Rust's standard CRT entrypoint strictly on release binary
        // so `cargo test` harness binaries remain CONSOLE subsystem and link cleanly.
        println!("cargo:rustc-link-arg-bin=MacroWin7Preview=/SUBSYSTEM:WINDOWS,6.01");
        println!("cargo:rustc-link-arg-bin=MacroWin7Preview=/ENTRY:mainCRTStartup");
    }
}
