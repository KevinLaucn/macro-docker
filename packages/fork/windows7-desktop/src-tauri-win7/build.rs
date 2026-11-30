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
            .static_crt(true)
            .warnings(false)
            .compile("win7_shims");

        // Force all `__imp_*` compatibility pointers from `win7_shims.lib` into the binary
        // BEFORE system import libraries or `raw-dylib` archives are searched, eliminating
        // Win8/Win10 DLL imports (`combase.dll`, `bcryptprimitives.dll`, `api-ms-win-core-*`,
        // `webauthn.dll`), and force 100% static VC/Universal CRT (`libcmt` + `libvcruntime`
        // + `libucrt`) so zero `api-ms-win-crt-*.dll` or `vcruntime140*.dll` are imported.
        // Rust 1.80+ appends `/NODEFAULTLIB:libucrt.lib /DEFAULTLIB:ucrt.lib` even under `+crt-static`.
        // Block dynamic `ucrt.lib` via `/NODEFAULTLIB:ucrt.lib` and pass `libcmt.lib`, `libvcruntime.lib`,
        // and `libucrt.lib` as explicit positional inputs (which MSVC `link.exe` never suppresses under `/NODEFAULTLIB`).
        println!("cargo:rustc-link-arg-bin=MacroWin7=/WHOLEARCHIVE:win7_shims.lib");
        println!("cargo:rustc-link-arg-bin=MacroWin7=/NODEFAULTLIB:msvcrt.lib");
        println!("cargo:rustc-link-arg-bin=MacroWin7=/NODEFAULTLIB:msvcrtd.lib");
        println!("cargo:rustc-link-arg-bin=MacroWin7=/NODEFAULTLIB:vcruntime.lib");
        println!("cargo:rustc-link-arg-bin=MacroWin7=/NODEFAULTLIB:vcruntimed.lib");
        println!("cargo:rustc-link-arg-bin=MacroWin7=/NODEFAULTLIB:ucrt.lib");
        println!("cargo:rustc-link-arg-bin=MacroWin7=/NODEFAULTLIB:ucrtd.lib");
        println!("cargo:rustc-link-arg-bin=MacroWin7=libcmt.lib");
        println!("cargo:rustc-link-arg-bin=MacroWin7=libvcruntime.lib");
        println!("cargo:rustc-link-arg-bin=MacroWin7=libucrt.lib");
        println!("cargo:rustc-link-arg-bin=MacroWin7=/ignore:4099");

        if profile == "release" {
            println!("cargo:rustc-link-arg-bin=MacroWin7=/SUBSYSTEM:WINDOWS,6.01");
            println!("cargo:rustc-link-arg-bin=MacroWin7=/ENTRY:mainCRTStartup");
        }
    }

    tauri_build::build();
}
