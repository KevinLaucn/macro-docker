import json
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import unittest

MODULE_DIR = Path(__file__).resolve().parents[1]
REPO_ROOT = MODULE_DIR.parents[2]
sys.path.insert(0, str(MODULE_DIR / "scripts"))
import check_win7_compat  # noqa: E402


def build_synthetic_pe64(
    os_ver=(6, 1),
    subsys_ver=(6, 1),
    imports=None,
) -> bytes:
    """Constructs a minimal valid 64-bit PE32+ image with a single .rdata section and import table."""
    if imports is None:
        imports = [("KERNEL32.dll", ["GetLastError", "ExitProcess"])]

    dos_header = bytearray(0x80)
    dos_header[0:2] = b"MZ"
    struct.pack_into("<I", dos_header, 0x3C, 0x80)

    # Build .rdata at RVA 0x1000, raw file offset 0x200
    sec_rva = 0x1000
    sec_raw = 0x200
    rdata = bytearray(0x600)

    # Layout inside .rdata:
    # 0x000..0x0FF: IMAGE_IMPORT_DESCRIPTOR array ((len(imports) + 1) * 20 bytes)
    # 0x100..0x2FF: ILT/IAT 64-bit thunk arrays
    # 0x300..0x5FF: DLL name strings and Hint/Name entries
    thunk_cursor = 0x100
    str_cursor = 0x300

    for idx, (dll_name, funcs) in enumerate(imports):
        dll_rva = sec_rva + str_cursor
        dll_bytes = dll_name.encode("ascii") + b"\x00"
        rdata[str_cursor : str_cursor + len(dll_bytes)] = dll_bytes
        str_cursor += len(dll_bytes)
        if str_cursor % 2:
            str_cursor += 1

        ilt_rva = sec_rva + thunk_cursor
        for fn in funcs:
            hn_rva = sec_rva + str_cursor
            fn_bytes = b"\x00\x00" + fn.encode("ascii") + b"\x00"
            rdata[str_cursor : str_cursor + len(fn_bytes)] = fn_bytes
            str_cursor += len(fn_bytes)
            if str_cursor % 2:
                str_cursor += 1
            struct.pack_into("<Q", rdata, thunk_cursor, hn_rva)
            thunk_cursor += 8
        # Null terminator thunk
        thunk_cursor += 8

        desc_off = idx * 20
        struct.pack_into("<IIIII", rdata, desc_off, ilt_rva, 0, 0, dll_rva, ilt_rva)

    pe_sig = b"PE\x00\x00"
    coff = struct.pack("<HHIIIHH", 0x8664, 1, 0, 0, 0, 240, 0x0022)

    opt = bytearray(240)
    struct.pack_into("<H", opt, 0, 0x20B)  # PE32+
    struct.pack_into("<HH", opt, 40, os_ver[0], os_ver[1])
    struct.pack_into("<HH", opt, 48, subsys_ver[0], subsys_ver[1])
    struct.pack_into("<H", opt, 68, 2)  # WINDOWS_GUI
    struct.pack_into("<I", opt, 108, 16)  # NumberOfRvaAndSizes
    # DataDirectory[1] = Import Table (offset 112 + 8)
    struct.pack_into("<II", opt, 120, sec_rva, (len(imports) + 1) * 20)

    sec_hdr = struct.pack(
        "<8sIIIIIIHHI",
        b".rdata\x00\x00",
        len(rdata),
        sec_rva,
        len(rdata),
        sec_raw,
        0,
        0,
        0,
        0,
        0x40000040,
    )

    headers = bytes(dos_header) + pe_sig + coff + bytes(opt) + sec_hdr
    padded_headers = headers.ljust(sec_raw, b"\x00")
    return padded_headers + bytes(rdata)


class Win7PocIsolationAndCompatTests(unittest.TestCase):
    def test_module_ui_and_sources_pass_chromium_109_and_security_gates(self):
        report = check_win7_compat.scan_ui_and_sources(MODULE_DIR)
        self.assertEqual(report["errors"], [])
        self.assertGreaterEqual(len(report["checked_ui_files"]), 3)

    def test_pe_scanner_accepts_clean_win7_static_binary(self):
        with tempfile.TemporaryDirectory() as tmp:
            exe = Path(tmp) / "clean.exe"
            exe.write_bytes(
                build_synthetic_pe64(
                    os_ver=(6, 1),
                    subsys_ver=(6, 1),
                    imports=[
                        ("KERNEL32.dll", ["CreateMutexW", "OpenProcessToken"]),
                        ("ADVAPI32.dll", ["SetNamedSecurityInfoW"]),
                        ("CRYPT32.dll", ["CryptProtectData"]),
                    ],
                )
            )
            rep = check_win7_compat.inspect_pe(exe)
            self.assertTrue(rep["valid_pe"])
            self.assertEqual(rep["errors"], [])

    def test_pe_scanner_rejects_win10_apis_os_version_and_dynamic_vcruntime(self):
        with tempfile.TemporaryDirectory() as tmp:
            bad = Path(tmp) / "win10_bad.exe"
            bad.write_bytes(
                build_synthetic_pe64(
                    os_ver=(10, 0),
                    subsys_ver=(10, 0),
                    imports=[
                        ("bcryptprimitives.dll", ["ProcessPrng"]),
                        ("api-ms-win-core-synch-l1-2-0.dll", ["WaitOnAddress"]),
                        ("VCRUNTIME140.dll", ["memcpy"]),
                    ],
                )
            )
            rep = check_win7_compat.inspect_pe(bad)
            joined = "\n".join(rep["errors"])
            self.assertIn("exceeds Windows 7 SP1", joined)
            self.assertIn("ProcessPrng", joined)
            self.assertIn("api-ms-win-core-synch-l1-2-0.dll", joined)
            self.assertIn("Dynamic VC/UCRT dependency", joined)

    def test_chromium_109_scanner_catches_modern_js_css_and_sandbox_bypass(self):
        with tempfile.TemporaryDirectory() as tmp:
            mod = Path(tmp)
            (mod / "ui").mkdir()
            (mod / "ui/index.html").write_text("<html></html>", encoding="utf-8")
            (mod / "ui/app.js").write_text("const x = [3,1].toSorted();", encoding="utf-8")
            (mod / "ui/styles.css").write_text(".a { color: color-mix(in oklab, red, blue); }", encoding="utf-8")
            (mod / "src").mkdir()
            (mod / "src/bad.rs").write_text('let args = "--no-sandbox";', encoding="utf-8")
            rep = check_win7_compat.scan_ui_and_sources(mod)
            joined = "\n".join(rep["errors"])
            self.assertIn("lang=\"zh-CN\"", joined)
            self.assertIn("toSorted", joined)
            self.assertIn("color-mix", joined)
            self.assertIn("sandbox", joined)

    def test_isolation_contracts_in_deps_lock_installer_and_workflow(self):
        lock = json.loads((MODULE_DIR / "deps-lock.json").read_text(encoding="utf-8"))
        self.assertEqual(lock["app"]["name"], "Macro Win7 Preview")
        self.assertEqual(lock["app"]["id"], "com.macro.app.win7.preview")
        self.assertEqual(lock["app"]["protocol_scheme"], "macro-win7-preview")
        self.assertEqual(lock["app"]["data_root"], r"D:\MacroData-Win7")
        self.assertEqual(len(lock["webview2_sdk"]["nupkg_sha256"]), 64)
        self.assertEqual(len(lock["webview2_sdk"]["loader_dll_sha256"]), 64)

        nsi = (MODULE_DIR / "installer/macro-win7-preview.nsi").read_text(encoding="utf-8")
        self.assertIn('!insertmacro MUI_LANGUAGE "SimpChinese"', nsi)
        self.assertIn("MacroWin7Preview", nsi)
        self.assertIn("com.macro.app.win7.preview", nsi)
        self.assertIn("macro-win7-preview", nsi)
        self.assertNotIn("com.macro.app.prod", nsi)
        self.assertNotIn(r"Software\Classes\macro\"", nsi)
        self.assertNotIn(r"D:\MacroData\"", nsi)

        wf_path = REPO_ROOT / ".github/workflows/windows7-desktop-poc.yml"
        if wf_path.exists():
            wf = wf_path.read_text(encoding="utf-8")
            self.assertIn("contents: read", wf)
            self.assertNotIn("gh release upload", wf)
            self.assertNotIn("contents: write", wf)


if __name__ == "__main__":
    unittest.main()
