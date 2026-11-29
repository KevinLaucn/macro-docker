#!/usr/bin/env python3
"""Static Windows 7 SP1 x64 & Chromium 109 compatibility verifier.

Enforces Gate 1 static compatibility contracts without requiring third-party packages:
1. PE64 header verification: Machine == AMD64 (0x8664), OS & Subsystem version <= 6.1 (Win7).
2. PE import table verification: rejects Windows 8/10+ DLLs (e.g. api-ms-win-core-synch-l1-2-0.dll,
   api-ms-win-shcore-*, combase.dll) and Windows 8/10+ static symbols (e.g. ProcessPrng,
   WaitOnAddress, WakeByAddressSingle, WakeByAddressAll, GetDpiForWindow, SetProcessDpiAwarenessContext,
   RoInitialize, CreateFile2).
3. VC Runtime check: flags dynamic vcruntime140*.dll / api-ms-win-crt-*.dll imports when static CRT
   is required so bare Windows 7 SP1 machines without KB2999226 do not fail at loader time.
4. Frontend Chromium 109 (WebView2 109) compatibility check: rejects Chrome 110+ JS/DOM APIs
   (toSorted, toReversed, toSpliced, Object.groupBy, Promise.withResolvers, Popover API),
   Chrome 111+ CSS features (color-mix, @property, @starting-style), and unsafe flags
   (--no-sandbox, --ignore-certificate-errors, --disable-web-security).
5. Isolation guardrails: ensures no Win7 client source references production MacroData or macro:// registration.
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

# DLLs that do not exist on clean Windows 7 SP1 x64 or require Win8+/UCRT updates when dynamically linked.
FORBIDDEN_WIN8_PLUS_DLLS = {
    "api-ms-win-core-synch-l1-2-0.dll",
    "api-ms-win-core-path-l1-1-0.dll",
    "api-ms-win-core-winrt-l1-1-0.dll",
    "api-ms-win-core-winrt-string-l1-1-0.dll",
    "api-ms-win-shcore-scaling-l1-1-1.dll",
    "combase.dll",
    "shcore.dll",
    "onedrive.dll",
}

DYNAMIC_CRT_DLL_PREFIXES = (
    "vcruntime140",
    "msvcp140",
    "api-ms-win-crt-",
    "ucrtbase.dll",
)

# Functions absent on Windows 7 SP1 (must never be statically imported; DPI helpers must use GetProcAddress).
FORBIDDEN_WIN8_PLUS_IMPORTS = {
    "ProcessPrng",
    "WaitOnAddress",
    "WakeByAddressSingle",
    "WakeByAddressAll",
    "GetDpiForWindow",
    "GetDpiForSystem",
    "SetProcessDpiAwarenessContext",
    "SetProcessDpiAwareness",
    "AdjustWindowRectExForDpi",
    "GetSystemMetricsForDpi",
    "RoInitialize",
    "RoGetActivationFactory",
    "WindowsCreateStringReference",
    "CreateFile2",
    "GetSystemTimePreciseAsFileTime",
    "PrefetchVirtualMemory",
    "DiscardVirtualMemory",
}

# Chrome 110+ JS/CSS features unsupported in WebView2 109 (Chromium 109).
CHROMIUM_110_PLUS_JS_PATTERNS = [
    (r"\.\s*toSorted\s*\(", "Array.prototype.toSorted (Chrome 110+)"),
    (r"\.\s*toReversed\s*\(", "Array.prototype.toReversed (Chrome 110+)"),
    (r"\.\s*toSpliced\s*\(", "Array.prototype.toSpliced (Chrome 110+)"),
    (r"\bObject\.groupBy\s*\(", "Object.groupBy (Chrome 117+)"),
    (r"\bMap\.groupBy\s*\(", "Map.groupBy (Chrome 117+)"),
    (r"\bPromise\.withResolvers\s*\(", "Promise.withResolvers (Chrome 119+)"),
    (r"\.\s*showPopover\s*\(", "HTMLElement.showPopover (Chrome 114+)"),
    (r"\.\s*hidePopover\s*\(", "HTMLElement.hidePopover (Chrome 114+)"),
    (r"\bIterator\.from\s*\(", "Iterator helpers (Chrome 122+)"),
]

CHROMIUM_110_PLUS_CSS_PATTERNS = [
    (r"\bcolor-mix\s*\(", "CSS color-mix() (Chrome 111+)"),
    (r"@property\b", "CSS @property rule (Tailwind v4 / Chrome 111+ convention)"),
    (r"@starting-style\b", "CSS @starting-style (Chrome 117+)"),
    (r"\btext-wrap\s*:\s*balance\b", "CSS text-wrap: balance (Chrome 114+)"),
    (r"\boklch\s*\(", "CSS oklch() color function (Chrome 111+)"),
    (r"\boklab\s*\(", "CSS oklab() color function (Chrome 111+)"),
]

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
            offset = raw_ptr + (rva - virt_addr)
            return offset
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
        import_dir_rva, import_dir_size = struct.unpack_from("<II", data, opt_offset + 112 + 8)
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
                        errors.append(f"Forbidden Win8/Win10+ DLL imported: {dll_name}")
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


def scan_ui_and_sources(module_root: pathlib.Path) -> dict[str, Any]:
    errors: list[str] = []
    ui_dir = module_root / "ui"
    src_dir = module_root / "src"
    installer_dir = module_root / "installer"

    checked_files: list[str] = []
    wasm_files = list(ui_dir.rglob("*.wasm")) if ui_dir.exists() else []
    for wasm_file in wasm_files:
        raw = wasm_file.read_bytes()
        if len(raw) < 8 or raw[:4] != b"\x00asm" or raw[4:8] != b"\x01\x00\x00\x00":
            errors.append(f"Invalid WASM binary header in {wasm_file}")

    if ui_dir.exists():
        for js_file in sorted(ui_dir.rglob("*.js")):
            text = js_file.read_text(encoding="utf-8")
            checked_files.append(str(js_file.relative_to(module_root)))
            for pat, desc in CHROMIUM_110_PLUS_JS_PATTERNS:
                if re.search(pat, text):
                    errors.append(f"{js_file.name}: uses {desc}, incompatible with WebView2 109")
        for css_file in sorted(ui_dir.rglob("*.css")):
            text = css_file.read_text(encoding="utf-8")
            checked_files.append(str(css_file.relative_to(module_root)))
            for pat, desc in CHROMIUM_110_PLUS_CSS_PATTERNS:
                if re.search(pat, text):
                    errors.append(f"{css_file.name}: uses {desc}, incompatible with WebView2 109")
        for html_file in sorted(ui_dir.rglob("*.html")):
            text = html_file.read_text(encoding="utf-8")
            checked_files.append(str(html_file.relative_to(module_root)))
            if 'lang="zh-CN"' not in text:
                errors.append(f"{html_file.name}: must declare lang=\"zh-CN\" for Simplified Chinese UI")

    # Security & isolation scan across src/, ui/, installer/
    for folder in (src_dir, ui_dir, installer_dir):
        if not folder.exists():
            continue
        for file_path in sorted(folder.rglob("*")):
            if not file_path.is_file():
                continue
            text = file_path.read_text(encoding="utf-8", errors="ignore")
            for pat, desc in FORBIDDEN_SECURITY_BYPASS_PATTERNS:
                if re.search(pat, text):
                    errors.append(f"{file_path.relative_to(module_root)}: {desc}")
            # Ensure existing macro:// scheme is never registered in installer or registry code
            if re.search(r"Software\\Classes\\macro(?![-a-zA-Z0-9])", text):
                errors.append(f"{file_path.relative_to(module_root)}: must never register existing macro:// scheme")
            if re.search(r"com\.macro\.app\.prod", text):
                errors.append(
                    f"{file_path.relative_to(module_root)}: must never reference existing client ID com.macro.app.prod"
                )

    return {
        "checked_ui_files": checked_files,
        "wasm_count": len(wasm_files),
        "errors": errors,
    }


def main() -> int:
    parser = argparse.ArgumentParser(description="Verify Windows 7 SP1 x64 & Chromium 109 compatibility")
    parser.add_argument("--module-root", type=pathlib.Path, default=pathlib.Path(__file__).resolve().parents[1])
    parser.add_argument("--pe", type=pathlib.Path, action="append", default=[], help="PE binary (.exe/.dll) to verify")
    parser.add_argument("--report-out", type=pathlib.Path, default=None, help="Write JSON verification report")
    args = parser.parse_args()

    module_root = args.module_root.resolve()
    ui_report = scan_ui_and_sources(module_root)
    pe_reports = [inspect_pe(p.resolve()) for p in args.pe]

    all_errors = list(ui_report["errors"])
    for rep in pe_reports:
        for err in rep["errors"]:
            all_errors.append(f"{pathlib.Path(rep['path']).name}: {err}")

    report = {
        "module_root": str(module_root),
        "ui_and_security": ui_report,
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
        f"[OK] Win7 SP1 x64 & Chromium 109 static verification passed "
        f"(UI files={len(ui_report['checked_ui_files'])}, PE binaries={len(pe_reports)})"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
