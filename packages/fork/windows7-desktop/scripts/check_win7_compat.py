#!/usr/bin/env python3
"""Static Windows 7 SP1 x64 & WebView2 109 (Chromium 109) compatibility verifier
for the formal Macro Windows 7 desktop client.

Verifies:
1. PE64 Header: Machine == AMD64 (0x8664), OS & Subsystem version <= 6.1 (Windows 7 SP1).
2. PE Import Table:
   - Zero Windows 8/10+ DLLs (`api-ms-win-core-synch-l1-2-0.dll`, `bcryptprimitives.dll`,
     `api-ms-win-core-winrt-*.dll`, `combase.dll`, `shcore.dll`, `webauthn.dll`).
   - Zero dynamic VC/UCRT runtime DLLs (`vcruntime140*.dll`, `msvcp140*.dll`,
     `api-ms-win-crt-*.dll`, `ucrtbase.dll`).
   - Zero Windows 8/10+ imported symbols (`ProcessPrng`, `WaitOnAddress`,
     `WakeByAddressSingle`, `WakeByAddressAll`, `GetSystemTimePreciseAsFileTime`,
     `CoIncrementMTAUsage`, `EventSetInformation`, `RoGetActivationFactory`,
     `WebAuthNAuthenticatorGetAssertion`, `WebAuthNFreeAssertion`, `GetDpiForWindow`,
     `SetProcessDpiAwarenessContext`, `CreateFile2`).
3. Built Frontend Bundle (`--dist-dir`, when provided):
   - Verifies `index.html` contains the injected `__MACRO_WIN7_COMPAT_INSTALLED__`
     early compatibility runtime and has no raw `oklch(` / `color-mix(` in `#boot-shell`.
   - Verifies all `.wasm` files have valid WebAssembly v1 headers.
4. Module Source & Installer Guardrails:
   - Rejects any leftover `Preview` / `试验版` branding in Win7 product configs or installer.
   - Rejects any registration of `macro://` or reference to `com.macro.app.prod`.
   - Rejects disabling Chromium sandbox or TLS certificate verification.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import pathlib
import re
import struct
import sys
from typing import Any

IMAGE_FILE_MACHINE_AMD64 = 0x8664
PE32_PLUS_MAGIC = 0x20B

FORBIDDEN_WIN8_PLUS_DLLS = {
    "api-ms-win-core-synch-l1-2-0.dll",
    "api-ms-win-core-path-l1-1-0.dll",
    "api-ms-win-core-winrt-l1-1-0.dll",
    "api-ms-win-core-winrt-string-l1-1-0.dll",
    "api-ms-win-shcore-scaling-l1-1-1.dll",
    "bcryptprimitives.dll",
    "combase.dll",
    "shcore.dll",
    "webauthn.dll",
}

DYNAMIC_CRT_DLL_PREFIXES = (
    "vcruntime140",
    "msvcp140",
    "api-ms-win-crt-",
    "ucrtbase.dll",
)

FORBIDDEN_WIN8_PLUS_IMPORTS = {
    "ProcessPrng",
    "WaitOnAddress",
    "WakeByAddressSingle",
    "WakeByAddressAll",
    "GetSystemTimePreciseAsFileTime",
    "CoIncrementMTAUsage",
    "EventSetInformation",
    "RoGetActivationFactory",
    "WindowsCreateStringReference",
    "WebAuthNAuthenticatorGetAssertion",
    "WebAuthNFreeAssertion",
    "GetDpiForWindow",
    "GetDpiForSystem",
    "SetProcessDpiAwarenessContext",
    "SetProcessDpiAwareness",
    "AdjustWindowRectExForDpi",
    "GetSystemMetricsForDpi",
    "RoInitialize",
    "CreateFile2",
    "PrefetchVirtualMemory",
    "DiscardVirtualMemory",
}

FORBIDDEN_SECURITY_BYPASS_PATTERNS = [
    (r"--no-sandbox\b", "Disabling Chromium sandbox is strictly prohibited"),
    (r"--ignore-certificate-errors\b", "Ignoring TLS certificate errors is strictly prohibited"),
    (r"--disable-web-security\b", "Disabling web security is strictly prohibited"),
    (r"danger_accept_invalid_certs", "Disabling Rust TLS certificate verification is strictly prohibited"),
    (r"danger_accept_invalid_hostnames", "Disabling Rust TLS hostname verification is strictly prohibited"),
]


def sha256_file(path: pathlib.Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for chunk in iter(lambda: handle.read(65536), b""):
            digest.update(chunk)
    return digest.hexdigest()


def _rva_to_offset(rva: int, sections: list[tuple[str, int, int, int, int]]) -> int | None:
    for _name, virt_addr, virt_size, raw_ptr, raw_size in sections:
        span = max(virt_size, raw_size)
        if virt_addr <= rva < virt_addr + span:
            return raw_ptr + (rva - virt_addr)
    return None


def _read_cstring(data: bytes, offset: int) -> str:
    end = data.find(b"\x00", offset)
    if end == -1:
        end = len(data)
    return data[offset:end].decode("ascii", errors="replace")


def inspect_pe(path: pathlib.Path, allow_dynamic_crt: bool = False) -> dict[str, Any]:
    data = path.read_bytes()
    errors: list[str] = []
    if len(data) < 0x40 or data[:2] != b"MZ":
        return {"path": str(path), "valid_pe": False, "errors": ["Not a valid MZ/PE binary"]}

    pe_offset = struct.unpack_from("<I", data, 0x3C)[0]
    if pe_offset + 24 > len(data) or data[pe_offset : pe_offset + 4] != b"PE\x00\x00":
        return {"path": str(path), "valid_pe": False, "errors": ["Invalid PE signature"]}

    machine, num_sections, _ts, _sym_ptr, _num_sym, opt_hdr_size, _chars = struct.unpack_from(
        "<HHIIIHH", data, pe_offset + 4
    )
    if machine != IMAGE_FILE_MACHINE_AMD64:
        errors.append(f"Expected x86_64 PE machine 0x8664, got 0x{machine:04x}")

    opt_offset = pe_offset + 24
    magic = struct.unpack_from("<H", data, opt_offset)[0]
    if magic != PE32_PLUS_MAGIC:
        errors.append(f"Expected PE32+ (64-bit) magic 0x20b, got 0x{magic:04x}")
        return {"path": str(path), "valid_pe": False, "errors": errors}

    os_major, os_minor = struct.unpack_from("<HH", data, opt_offset + 40)
    sub_major, sub_minor = struct.unpack_from("<HH", data, opt_offset + 48)
    subsystem = struct.unpack_from("<H", data, opt_offset + 68)[0]
    num_rva_and_sizes = struct.unpack_from("<I", data, opt_offset + 108)[0]

    if (os_major, os_minor) > (6, 1):
        errors.append(f"OS version {os_major}.{os_minor} exceeds Windows 7 SP1 (6.1)")
    if (sub_major, sub_minor) > (6, 1):
        errors.append(f"Subsystem version {sub_major}.{sub_minor} exceeds Windows 7 SP1 (6.1)")

    sections: list[tuple[str, int, int, int, int]] = []
    sec_table_offset = opt_offset + opt_hdr_size
    for idx in range(num_sections):
        off = sec_table_offset + idx * 40
        raw_name, virt_size, virt_addr, raw_size, raw_ptr = struct.unpack_from("<8sIIII", data, off)
        sec_name = raw_name.split(b"\x00", 1)[0].decode("ascii", errors="replace")
        sections.append((sec_name, virt_addr, virt_size, raw_ptr, raw_size))

    imports: dict[str, list[str]] = {}
    if num_rva_and_sizes >= 2:
        import_dir_rva, import_dir_size = struct.unpack_from("<II", data, opt_offset + 120)
        if import_dir_rva != 0 and import_dir_size != 0:
            desc_off = _rva_to_offset(import_dir_rva, sections)
            if desc_off is not None:
                while desc_off + 20 <= len(data):
                    orig_thunk, _ts2, _fwd, name_rva, first_thunk = struct.unpack_from("<IIIII", data, desc_off)
                    if orig_thunk == 0 and name_rva == 0 and first_thunk == 0:
                        break
                    desc_off += 20
                    name_off = _rva_to_offset(name_rva, sections)
                    if name_off is None:
                        continue
                    dll_name = _read_cstring(data, name_off)
                    dll_lower = dll_name.lower()
                    funcs: list[str] = []
                    thunk_rva = orig_thunk if orig_thunk != 0 else first_thunk
                    thunk_off = _rva_to_offset(thunk_rva, sections)
                    if thunk_off is not None:
                        while thunk_off + 8 <= len(data):
                            entry = struct.unpack_from("<Q", data, thunk_off)[0]
                            if entry == 0:
                                break
                            thunk_off += 8
                            if entry & (1 << 63):
                                funcs.append(f"ordinal#{entry & 0xFFFF}")
                            else:
                                hint_name_off = _rva_to_offset(entry & 0x7FFFFFFF, sections)
                                if hint_name_off is not None and hint_name_off + 2 < len(data):
                                    funcs.append(_read_cstring(data, hint_name_off + 2))
                    imports[dll_name] = funcs

                    if dll_lower in FORBIDDEN_WIN8_PLUS_DLLS:
                        errors.append(
                            f"Forbidden Win8/Win10+ DLL imported: {dll_name} (symbols: {', '.join(funcs)})"
                        )
                    if not allow_dynamic_crt and any(dll_lower.startswith(p) for p in DYNAMIC_CRT_DLL_PREFIXES):
                        errors.append(
                            f"Dynamic VC/UCRT dependency imported ({dll_name}); link with +crt-static for clean Win7 SP1"
                        )
                    for fn in funcs:
                        if fn in FORBIDDEN_WIN8_PLUS_IMPORTS:
                            errors.append(f"Forbidden Win8/Win10+ symbol imported: {dll_name}!{fn}")

    return {
        "path": str(path),
        "sha256": sha256_file(path),
        "valid_pe": True,
        "os_version": f"{os_major}.{os_minor}",
        "subsystem_version": f"{sub_major}.{sub_minor}",
        "subsystem": subsystem,
        "imported_dlls": sorted(imports.keys()),
        "import_count": sum(len(v) for v in imports.values()),
        "errors": errors,
    }


def scan_module_contracts(module_root: pathlib.Path) -> dict[str, Any]:
    errors: list[str] = []
    checked: list[str] = []

    # Check product branding & isolation in configs, installer, polyfills, and Rust wrapper
    target_paths = [
        module_root / "deps-lock.json",
        module_root / "tauri.win7.conf.json",
        module_root / "vite.win7.config.mts",
    ]
    for sub in ("polyfills", "installer", "src-tauri-win7/src", "src-tauri-win7/c_shims"):
        folder = module_root / sub
        if folder.exists():
            target_paths.extend(sorted(p for p in folder.rglob("*") if p.is_file()))

    for file_path in target_paths:
        if not file_path.exists():
            errors.append(f"Missing expected module file: {file_path.relative_to(module_root)}")
            continue
        rel = str(file_path.relative_to(module_root))
        checked.append(rel)
        text = file_path.read_text(encoding="utf-8", errors="ignore")

        for pat, desc in FORBIDDEN_SECURITY_BYPASS_PATTERNS:
            if re.search(pat, text):
                errors.append(f"{rel}: {desc}")

        if re.search(r"Software\\Classes\\macro(?![-a-zA-Z0-9])", text):
            errors.append(f"{rel}: must never register existing macro:// scheme")

        if re.search(r"com\.macro\.app\.prod", text):
            errors.append(f"{rel}: must never reference existing client ID com.macro.app.prod")

        if file_path.name in ("tauri.win7.conf.json", "macro-win7.nsi"):
            if re.search(r"\bPreview\b|试验版", text, re.I):
                errors.append(f"{rel}: formal Windows 7 client must not carry Preview/试验版 branding")

    return {"checked_files": checked, "errors": errors}


def scan_built_frontend_dist(dist_dir: pathlib.Path) -> dict[str, Any]:
    errors: list[str] = []
    index_html = dist_dir / "index.html"
    if not index_html.is_file():
        return {"dist_dir": str(dist_dir), "wasm_count": 0, "errors": ["Missing dist/index.html"]}

    html_text = index_html.read_text(encoding="utf-8", errors="ignore")
    if "__MACRO_WIN7_COMPAT_INSTALLED__" not in html_text:
        errors.append("dist/index.html is missing the injected Win7 WebView2 109 runtime polyfill")

    # Verify `#boot-shell` inline CSS was lowered for frame-0 paint on Chromium 109
    style_match = re.search(r"<style>(.*?)</style>", html_text, re.S)
    if style_match:
        boot_css = style_match.group(1)
        if "oklch(" in boot_css or "color-mix(" in boot_css:
            errors.append("dist/index.html #boot-shell inline <style> still contains raw oklch()/color-mix()")

    wasm_files = sorted(dist_dir.rglob("*.wasm"))
    for wasm_path in wasm_files:
        header = wasm_path.read_bytes()[:8]
        if header != b"\x00asm\x01\x00\x00\x00":
            errors.append(f"Invalid WASM v1 binary header in {wasm_path.relative_to(dist_dir)}")

    manifest_path = dist_dir / "bundle-manifest.json"
    if not manifest_path.is_file():
        errors.append("Missing dist/bundle-manifest.json required by Tauri native host")

    return {
        "dist_dir": str(dist_dir),
        "wasm_count": len(wasm_files),
        "js_chunk_count": len(list(dist_dir.rglob("*.js"))),
        "css_asset_count": len(list(dist_dir.rglob("*.css"))),
        "errors": errors,
    }


def main() -> int:
    parser = argparse.ArgumentParser(description="Verify formal Macro Windows 7 client compatibility")
    parser.add_argument("--module-root", type=pathlib.Path, default=pathlib.Path(__file__).resolve().parents[1])
    parser.add_argument("--dist-dir", type=pathlib.Path, default=None, help="Built apps/web/dist directory")
    parser.add_argument("--pe", type=pathlib.Path, action="append", default=[], help="PE binary (.exe/.dll) to verify")
    parser.add_argument("--report-out", type=pathlib.Path, default=None, help="Write JSON verification report")
    args = parser.parse_args()

    module_root = args.module_root.resolve()
    mod_report = scan_module_contracts(module_root)
    dist_report = scan_built_frontend_dist(args.dist_dir.resolve()) if args.dist_dir else None
    pe_reports = [inspect_pe(p.resolve()) for p in args.pe]

    all_errors = list(mod_report["errors"])
    if dist_report:
        all_errors.extend(dist_report["errors"])
    for rep in pe_reports:
        for err in rep["errors"]:
            all_errors.append(f"{pathlib.Path(rep['path']).name}: {err}")

    report = {
        "module_root": str(module_root),
        "module_contracts": mod_report,
        "frontend_bundle": dist_report,
        "pe_binaries": pe_reports,
        "passed": len(all_errors) == 0,
        "errors": all_errors,
    }

    if args.report_out:
        args.report_out.parent.mkdir(parents=True, exist_ok=True)
        args.report_out.write_text(json.dumps(report, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")

    if all_errors:
        for err in all_errors:
            print(f"[FAIL] {err}", file=sys.stderr)
        return 1

    print(
        f"[OK] Formal Win7 SP1 x64 & WebView2 109 verification passed "
        f"(module_files={len(mod_report['checked_files'])}, "
        f"frontend_checked={dist_report is not None}, pe_binaries={len(pe_reports)})"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
