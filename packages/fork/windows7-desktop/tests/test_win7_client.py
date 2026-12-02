import json
from pathlib import Path
import shutil
import struct
import subprocess
import sys
import tempfile
import unittest

MODULE_DIR = Path(__file__).resolve().parents[1]
REPO_ROOT = MODULE_DIR.parents[2]
sys.path.insert(0, str(MODULE_DIR / "scripts"))
import check_win7_compat  # noqa: E402


def build_synthetic_pe64(os_ver=(6, 1), subsys_ver=(6, 1), imports=None) -> bytes:
    if imports is None:
        imports = [("KERNEL32.dll", ["GetSystemTimeAsFileTime", "SleepConditionVariableSRW"])]

    dos_header = bytearray(0x80)
    dos_header[0:2] = b"MZ"
    struct.pack_into("<I", dos_header, 0x3C, 0x80)

    sec_rva = 0x1000
    sec_raw = 0x200
    rdata = bytearray(0x800)
    thunk_cursor = 0x100
    str_cursor = 0x380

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
        thunk_cursor += 8

        desc_off = idx * 20
        struct.pack_into("<IIIII", rdata, desc_off, ilt_rva, 0, 0, dll_rva, ilt_rva)

    pe_sig = b"PE\x00\x00"
    coff = struct.pack("<HHIIIHH", 0x8664, 1, 0, 0, 0, 240, 0x0022)

    opt = bytearray(240)
    struct.pack_into("<H", opt, 0, 0x20B)
    struct.pack_into("<HH", opt, 40, os_ver[0], os_ver[1])
    struct.pack_into("<HH", opt, 48, subsys_ver[0], subsys_ver[1])
    struct.pack_into("<H", opt, 68, 2)
    struct.pack_into("<I", opt, 108, 16)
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
    return (bytes(dos_header) + pe_sig + coff + bytes(opt) + sec_hdr).ljust(sec_raw, b"\x00") + bytes(rdata)


class FormalWin7ClientTests(unittest.TestCase):
    def test_module_reuses_official_web_and_tauri_without_preview_branding(self):
        rep = check_win7_compat.scan_module_contracts(MODULE_DIR)
        self.assertEqual(rep["errors"], [])

        # Confirm bespoke PoC UI is gone and official apps/web + src-tauri are reused
        self.assertFalse((MODULE_DIR / "ui").exists())
        vite_cfg = (MODULE_DIR / "vite.win7.config.mts").read_text(encoding="utf-8")
        self.assertIn("apps/web/vite.base.ts", vite_cfg)
        self.assertIn("chrome109", vite_cfg)

        cargo_toml = (MODULE_DIR / "src-tauri-win7/Cargo.toml").read_text(encoding="utf-8")
        self.assertIn('path = "../../../../apps/web/tauri/src-tauri"', cargo_toml)
        self.assertIn("default-features = false", cargo_toml)

    def test_c_shims_cover_all_non_win7_imports_from_official_tauri_binary(self):
        shims_c = (MODULE_DIR / "src-tauri-win7/c_shims/win7_shims.c").read_text(encoding="utf-8")
        self.assertIn("#define _WIN32_WINNT 0x0601", shims_c)
        expected_thunks = [
            "__imp_ProcessPrng",
            "__imp_GetSystemTimePreciseAsFileTime",
            "__imp_WaitOnAddress",
            "__imp_WakeByAddressSingle",
            "__imp_WakeByAddressAll",
            "__imp_CoTaskMemAlloc",
            "__imp_CoTaskMemFree",
            "__imp_CoCreateFreeThreadedMarshaler",
            "__imp_CoIncrementMTAUsage",
            "__imp_RoGetAgileReference",
            "__imp_EventSetInformation",
            "__imp_RoGetActivationFactory",
            "__imp_WebAuthNAuthenticatorGetAssertion",
            "__imp_WebAuthNFreeAssertion",
        ]
        for sym in expected_thunks:
            self.assertIn(sym, shims_c)

    def test_pe_scanner_blocks_all_win8_win10_and_dynamic_ucrt_imports(self):
        with tempfile.TemporaryDirectory() as tmp:
            bad = Path(tmp) / "unshimmed.exe"
            bad.write_bytes(
                build_synthetic_pe64(
                    os_ver=(6, 1),
                    subsys_ver=(6, 1),
                    imports=[
                        ("kernel32.dll", ["GetSystemTimePreciseAsFileTime"]),
                        ("ole32.dll", ["CoIncrementMTAUsage"]),
                        ("advapi32.dll", ["EventSetInformation"]),
                        ("bcryptprimitives.dll", ["ProcessPrng"]),
                        ("api-ms-win-core-synch-l1-2-0.dll", ["WaitOnAddress"]),
                        ("api-ms-win-core-winrt-l1-1-0.dll", ["RoGetActivationFactory"]),
                        ("webauthn.dll", ["WebAuthNAuthenticatorGetAssertion"]),
                        ("api-ms-win-crt-runtime-l1-1-0.dll", ["_initterm"]),
                    ],
                )
            )
            rep = check_win7_compat.inspect_pe(bad)
            joined = "\n".join(rep["errors"])
            for item in (
                "GetSystemTimePreciseAsFileTime",
                "CoIncrementMTAUsage",
                "EventSetInformation",
                "ProcessPrng",
                "WaitOnAddress",
                "RoGetActivationFactory",
                "webauthn.dll",
                "api-ms-win-crt-runtime-l1-1-0.dll",
            ):
                self.assertIn(item, joined)

    @unittest.skipUnless(shutil.which("bun"), "requires bun runtime to execute JS polyfill test")
    def test_webview109_runtime_polyfill_executes_es2023_es2024_intrinsics(self):
        polyfill = str((MODULE_DIR / "polyfills/win7-webview109-init.js").resolve())
        script = f"""
        delete Array.prototype.toSorted;
        delete Array.prototype.toReversed;
        delete Array.prototype.toSpliced;
        delete Object.groupBy;
        delete Promise.withResolvers;
        delete URL.canParse;
        delete URL.parse;
        await import({json.dumps(polyfill)});
        if (JSON.stringify([3, 1, 2].toSorted()) !== "[1,2,3]") throw new Error("toSorted broken");
        if (JSON.stringify([1, 2, 3].toReversed()) !== "[3,2,1]") throw new Error("toReversed broken");
        const g = Object.groupBy(["a", "bb", "c"], (s) => s.length);
        if (g["1"].length !== 2 || g["2"][0] !== "bb") throw new Error("groupBy broken");
        const wr = Promise.withResolvers();
        wr.resolve(42);
        if ((await wr.promise) !== 42) throw new Error("withResolvers broken");
        if (!URL.canParse("https://chat.chnprints.com") || URL.canParse(":::bad")) throw new Error("canParse broken");
        if (URL.parse(":::bad") !== null) throw new Error("URL.parse broken");
        """
        proc = subprocess.run(["bun", "-e", script], capture_output=True, text=True, timeout=15)
        self.assertEqual(proc.returncode, 0, proc.stdout + proc.stderr)

    @unittest.skipUnless(shutil.which("bun"), "requires bun to exercise the OAuth adapter")
    def test_auth_adapter_uses_read_only_tauri_invoke_without_replacing_it(self):
        adapter = MODULE_DIR / "auth-tauri-core.ts"
        script = """
        import assert from "node:assert/strict";
        import { mock } from "bun:test";
        const handlers = new Map();
        const calls = [];
        let launched = true;
        mock.module("@tauri-apps/api/event", () => ({
          async listen(name, callback) {
            handlers.set(name, callback);
            return () => handlers.delete(name);
          },
          async emit(name, payload) {
            calls.push([name, payload]);
            if (name === "win7://open-auth-loopback") {
              handlers.get("win7://auth-launch-" + payload.requestId)({ payload: launched });
            }
          },
        }));
        const originalInvoke = (command, args) => {
          calls.push([command, args]);
          return Promise.resolve("original");
        };
        globalThis.window = { __TAURI_INTERNALS__: {} };
        Object.defineProperty(window.__TAURI_INTERNALS__, "invoke", { value: originalInvoke });
        const { invoke } = await import(%s);
        const url = new URL("https://app.example.test/auth/login/sso?idp_name=google_gmail");
        url.searchParams.set("original_url", "macro:///login?redirect=%%2Fmail");
        await invoke("plugin:opener|open_url", { url: url.href });
        assert.equal(calls.length, 1);
        assert.equal(calls[0][0], "win7://open-auth-loopback");
        assert.equal(calls[0][1].url, url.href);
        assert.equal(handlers.size, 0);
        assert.equal(window.__TAURI_INTERNALS__.invoke, originalInvoke);
        launched = false;
        await assert.rejects(invoke("plugin:opener|open_url", { url: url.href }));
        assert.equal(handlers.size, 0);
        assert.equal(await invoke("plugin:opener|open_url", { url: "https://example.test/" }), "original");
        await invoke("flush_launch_deep_link");
        assert.deepEqual(calls.slice(-2).map(([name]) => name),
          ["win7://flush-launch-link", "flush_launch_deep_link"]);
        """ % json.dumps(adapter.as_posix())
        proc = subprocess.run(["bun", "-e", script], cwd=MODULE_DIR, capture_output=True, text=True, timeout=15)
        self.assertEqual(proc.returncode, 0, proc.stdout + proc.stderr)

    @unittest.skipUnless(shutil.which("bun"), "requires bun to exercise session exchange")
    def test_win7_session_exchange_shares_one_request_and_distinguishes_failures(self):
        script = """
        import assert from "node:assert/strict";
        const authContextPath = %s;
        const transportPath = %s;
        const authHost = "https://app.example.test/auth";
        const exchangeCalls = [];
        let completed = 0;
        let settle;
        let response = new Response(JSON.stringify({ token: "synthetic" }));
        const wireCalls = [];
        globalThis.sessionExchangeFixture = {
          async completeLogin() {
            completed += 1;
          },
          sessionLogin(args) {
            exchangeCalls.push(args);
            return new Promise((resolve) => { settle = resolve; });
          },
          platformFetch(url, options) {
            wireCalls.push({ url, options });
            return response ? Promise.resolve(response) : new Promise(() => {});
          },
        };
        const { createAppAuthContext } = await import(authContextPath);
        const manualAuth = createAppAuthContext();
        const automaticAuth = createAppAuthContext();
        const { platformFetch } = await import(transportPath);
        const code = "A".repeat(25);
        const manual = manualAuth.redeemSessionToken(code);
        const automatic = automaticAuth.redeemSessionToken(code);
        assert.equal(manual, automatic);
        assert.deepEqual(exchangeCalls, [{ session_code: code }]);
        settle({ isOk: () => true });
        assert.equal(await manual, true);
        assert.equal(completed, 1);

        const invalid = manualAuth.redeemSessionToken(code);
        settle({ isOk: () => false, error: [
          { code: "HTTP_ERROR", message: "HTTP error! status: 400" },
        ] });
        assert.equal(await invalid, false);

        const offline = manualAuth.redeemSessionToken(code);
        settle({ isOk: () => false, error: [{ code: "NETWORK_ERROR" }] });
        await assert.rejects(offline, /Session exchange failed/);

        const sessionUrl = authHost + "/session/login/" + code;
        const exchanged = await platformFetch(sessionUrl, { credentials: "include" });
        assert.equal(exchanged.status, 200);
        assert.deepEqual(await exchanged.json(), { token: "synthetic" });
        assert.equal(wireCalls[0].options.method, "GET");
        assert.equal(wireCalls[0].options.credentials, "include");
        assert.equal(wireCalls[0].options.connectTimeout, 5000);

        const normalOptions = { method: "POST" };
        await platformFetch(authHost + "/jwt/refresh", normalOptions);
        assert.equal(wireCalls[1].options, normalOptions);

        const passwordUrl = authHost + "/login/password";
        const body = JSON.stringify({ email: "example@example.test", password: "fixture" });
        const headers = { "Content-Type": "application/json" };
        response = new Response("{}");
        await platformFetch(passwordUrl, { method: "POST", body, headers, credentials: "include" });
        assert.equal(wireCalls[2].options.method, "POST");
        assert.equal(wireCalls[2].options.body, body);
        assert.equal(wireCalls[2].options.headers, headers);
        assert.equal(wireCalls[2].options.credentials, "include");
        assert.equal(wireCalls[2].options.connectTimeout, 5000);

        response = undefined;
        const realSetTimeout = globalThis.setTimeout;
        globalThis.setTimeout = (callback) => realSetTimeout(callback, 0);
        try {
          await assert.rejects(platformFetch(sessionUrl), { name: "TimeoutError" });
          assert.equal(wireCalls[3].options.signal.aborted, true);
          let stream;
          response = new Response(new ReadableStream({
            start(controller) { stream = controller; },
          }));
          await assert.rejects(platformFetch(sessionUrl), { name: "TimeoutError" });
          assert.equal(wireCalls[4].options.signal.aborted, true);
          stream.close();
        } finally {
          globalThis.setTimeout = realSetTimeout;
        }
        """
        # Preserve the relative import layout without loading Vite-only web
        # modules. Bun's runtime mock path matching differs on Windows.
        stubs = {
            "features/auth/create-app-auth-context.ts": """
                export function createAppAuthContext() {
                  return { completeLogin: globalThis.sessionExchangeFixture.completeLogin };
                }
            """,
            "lib/service-clients/service-auth/client.ts": """
                export const authServiceClient = globalThis.sessionExchangeFixture;
            """,
            "lib/core/constant/servers.ts": """
                export const SERVER_HOSTS = { "auth-service": "https://app.example.test/auth" };
            """,
            "lib/core/util/platformFetch.ts": """
                export const platformFetch = globalThis.sessionExchangeFixture.platformFetch;
            """,
        }
        with tempfile.TemporaryDirectory() as tmp_dir:
            fixture = Path(tmp_dir)
            win7 = fixture / MODULE_DIR.relative_to(REPO_ROOT)
            win7.mkdir(parents=True)
            sources = ("auth-context.ts", "auth-session-transport.ts")
            for source in sources:
                shutil.copy2(MODULE_DIR / source, win7 / source)
            for name, contents in stubs.items():
                stub = fixture / "apps/web/src" / name
                stub.parent.mkdir(parents=True, exist_ok=True)
                stub.write_text(contents, encoding="utf-8")
            paths = tuple(json.dumps((win7 / source).as_posix()) for source in sources)
            proc = subprocess.run(
                ["bun", "-e", script % paths],
                cwd=fixture,
                capture_output=True,
                text=True,
                timeout=15,
            )
        self.assertEqual(proc.returncode, 0, proc.stdout + proc.stderr)

    def test_isolated_identity_paths_and_nsis_installer_contracts(self):
        lock = json.loads((MODULE_DIR / "deps-lock.json").read_text(encoding="utf-8"))
        self.assertEqual(lock["baseline_main_sha"], "f10f206963b6a03edfbacb2a4050d71f1720dd4c")
        self.assertEqual(lock["app"]["id"], "com.macro.app.win7")
        self.assertEqual(lock["app"]["protocol_scheme"], "macro-win7")
        self.assertEqual(lock["app"]["data_root"], r"D:\MacroData-Win7")
        self.assertEqual(lock["app"]["backend_origin"], "https://chat.chnprints.com")
        self.assertFalse(lock["app"]["auto_update_enabled"])

        nsi = (MODULE_DIR / "installer/macro-win7.nsi").read_text(encoding="utf-8")
        self.assertIn('!insertmacro MUI_LANGUAGE "SimpChinese"', nsi)
        self.assertIn("com.macro.app.win7", nsi)
        self.assertIn(r"$LOCALAPPDATA\Programs\MacroWin7", nsi)
        self.assertIn("macro-win7", nsi)
        self.assertNotIn("Preview", nsi)
        self.assertNotIn("com.macro.app.prod", nsi)
        self.assertNotIn(r'Software\Classes\macro"', nsi)


if __name__ == "__main__":
    unittest.main()
