# windows7-desktop

## What it is

Isolated Windows 7 SP1 x64 experimental mail client (`Macro Win7 Preview`, `com.macro.app.win7.preview`). Targets the Rust 1.77.2 Win7 Tier-1 floor, static VC Runtime (`+crt-static`), PE Subsystem `6.01`, and Microsoft Edge WebView2 `109.0.1518.x` (`WebView2Loader.dll` `1.0.1518.46`).

## Start here

- `src/main.rs`: Win7 DPI probe, isolated single-instance mutex, Chinese fatal dialog on unavailable `D:\MacroData-Win7\<SID>`
- `src/storage.rs`: Protected DACL (`SYSTEM` + current user SID only), DPAPI session encryption, atomic JSON persistence
- `src/outbox.rs`: Crash-resilient local drafts and idempotent outbox recovery across network drops
- `scripts/check_win7_compat.py`: Static PE64 import/subsystem/CRT inspector and Chromium 109 JS/CSS gate

## Scope

- Owns: All Windows 7 SP1 x64 client host code, Chromium-109-compatible Chinese mail UI, NSIS installer, and static compatibility checks
- Not here: Windows 10+ Tauri desktop client → `packages/fork/windows-desktop`; shared web bundle → `apps/web`

## Checks

- `bash packages/fork/windows7-desktop/scripts/build.sh`
- On Windows builder: `pwsh -File packages/fork/windows7-desktop/scripts/build.ps1`

## Gotchas

- Do not upgrade `rust-toolchain.toml` past `1.77.2`: Rust 1.78+ `std` imports Win10-only `ProcessPrng` and `WaitOnAddress`.
- Never fall back to `C:\`, `%APPDATA%`, or `D:\MacroData` when `D:\MacroData-Win7\<SID>` fails; surface a Chinese error and exit.
- Never register `macro://`, disable Chromium sandbox, or skip `rustls` TLS certificate verification.
