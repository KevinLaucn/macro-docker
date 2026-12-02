# windows7-desktop

## What it is

Formal Macro Windows 7 SP1 x64 desktop client (`Macro (Windows 7)`, app ID `com.macro.app.win7`, baseline `main` commit `f10f206963b6a03edfbacb2a4050d71f1720dd4c`). Directly reuses the official `apps/web` frontend and `apps/web/tauri/src-tauri` (`app_lib`) native host, adding only Windows 7 SP1 x64 PE/CRT/WebView2 109 compatibility shims and isolated storage (`D:\MacroData-Win7\<SID>`).

## Start here

- `vite.win7.config.mts` builds for WebView2 109 and connects the shared auth and navigation modules to `auth-tauri-core.ts`. Keep the bridge behind these Win7-only imports. The WebView polyfills leave Tauri's read-only IPC methods intact.
- `login-picker.tsx` adds one-time code redemption to the shared sign-in view. The loopback page may display only a validated session code, never a provider token. Keep automatic navigation active.
- `password-login.tsx` uses the existing Macro account password endpoint and shared session initialization. It takes the password from the form and clears the form on submission.
- `auth-context.ts` joins simultaneous automatic and manual code exchanges and session initialization. `auth-session-transport.ts` bounds the exchange through the shared native HTTP cookie jar. The Win7 C shim passes the supported certificate chain parameter layout to CryptoAPI.
- `src-tauri-win7/`: Standalone Cargo workspace wrapping `apps/web/tauri/src-tauri` (`default-features = false`), static CRT (`+crt-static`), PE Subsystem `6.01`, COFF `win7_shims.c` thunks, DACL-isolated `D:\MacroData-Win7\<SID>`, and `auth_loopback.rs`
- `installer/macro-win7.nsi`: Simplified Chinese NSIS x64 installer verifying SP1, `D:\` writability, and WebView2 109 (`109.0.1518.x`)
- `scripts/check_win7_compat.py`: Static PE64 import/CRT/subsystem verifier and WebView2 109 frontend bundle inspector

## Scope

- Owns: All Windows 7 SP1 x64 compatibility wrappers, polyfills, C COFF shims, NSIS installer, and static/unit verification tests
- Not here: Official web UI/mail business logic → `apps/web`; shared Tauri host & cache plugins → `apps/web/tauri`; Windows 10+ packaging → `packages/fork/windows-desktop`

## Checks

- `bash packages/fork/windows7-desktop/scripts/build.sh`
- On Windows CI runner: `pwsh -File packages/fork/windows7-desktop/scripts/build.ps1`
- When wrapper dependencies change, update `src-tauri-win7/Cargo.lock` with `cargo update --workspace` from the wrapper directory. CI tests and builds with `--locked`.
- Keep the Win7 static CRT configuration in `src-tauri-win7/.cargo/config.toml` so the wrapper, Windows tests, and shared Tauri library use the same libraries.

## Gotchas

- Never duplicate mail UI, send/receive logic, or GraphQL/Turso cache code here; always reuse `apps/web` and `apps/web/tauri/src-tauri`.
- Never fall back to `C:\`, `%APPDATA%`, or `D:\MacroData` when `D:\MacroData-Win7\<SID>` is unavailable; display the Simplified Chinese fatal error dialog and exit.
- Never register `macro://`, carry `Preview` branding, disable Chromium sandbox, or bypass TLS certificate verification.
