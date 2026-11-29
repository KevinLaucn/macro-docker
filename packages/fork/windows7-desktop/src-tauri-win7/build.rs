fn main() {
    println!("cargo:rerun-if-changed=c_shims/win7_shims.c");
    println!("cargo:rerun-if-changed=../polyfills/win7-webview109-init.js");
    println!("cargo:rerun-if-changed=../tauri.win7.conf.json");

    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    let profile = std::env::var("PROFILE").unwrap_or_default();

    if target_os == "windows" && target_env == "msvc" {
        cc::Build::new()
            .file("c_shims/win7_shims.c")
            .warnings(false)
            .compile("win7_shims");

        // Force all `__imp_*` compatibility pointers from `win7_shims.lib` into the binary
        // BEFORE system import libraries are searched, eliminating Win8/Win10 DLL imports,
        // and block `/DEFAULTLIB:msvcrt.lib` from prebuilt libs so CRT stays 100% static.
        println!("cargo:rustc-link-arg-bin=MacroWin7=/WHOLEARCHIVE:win7_shims.lib");
        println!("cargo:rustc-link-arg-bin=MacroWin7=/NODEFAULTLIB:msvcrt.lib");

        if profile == "release" {
            println!("cargo:rustc-link-arg-bin=MacroWin7=/SUBSYSTEM:WINDOWS,6.01");
            println!("cargo:rustc-link-arg-bin=MacroWin7=/ENTRY:mainCRTStartup");
        }
    }

    tauri_build::build();
}
