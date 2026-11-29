fn main() {
    println!("cargo:rerun-if-changed=ui/index.html");
    println!("cargo:rerun-if-changed=ui/styles.css");
    println!("cargo:rerun-if-changed=ui/app.js");
    println!("cargo:rerun-if-env-changed=MACRO_WIN7_BUILD_SHA");

    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target_os == "windows" && target_env == "msvc" {
        // Scope Subsystem 6.01 strictly to the final GUI binary so host build.rs scripts keep CONSOLE subsystem.
        println!("cargo:rustc-link-arg-bin=MacroWin7Preview=/SUBSYSTEM:WINDOWS,6.01");
    }
}
