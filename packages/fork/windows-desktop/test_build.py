import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest


class WindowsBuildTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.module = self.root / "packages/fork/windows-desktop"
        self.module.mkdir(parents=True)
        shutil.copyfile(Path(__file__).with_name("build.sh"), self.module / "build.sh")
        (self.root / "apps/web/tauri/src-tauri").mkdir(parents=True)
        self.tools = self.root / "tools"
        self.tools.mkdir()
        self.tool("bun", 'mkdir -p dist; echo manifest > dist/bundle-manifest.json')
        self.tool("cargo-xwin", 'exit 0')
        self.tool("cargo", 'echo unexpected-cargo > "$TEST_ROOT/fallback"; exit 0')
        self.tool("uname", 'echo Linux')
        self.tool("bunx", '''
printf '%s\n' "$@" > "$TEST_ROOT/cli-args"
[ "$SCENARIO" != failed ] || exit 23
release="$CARGO_TARGET_DIR/x86_64-pc-windows-msvc/release"
mkdir -p "$release/bundle/nsis"
if [ "$SCENARIO" != missing-exe ]; then
  echo NEW_BINARY > "$release/app.exe"
fi
if [ "$SCENARIO" != missing-installer ]; then
  echo NEW_INSTALLER > "$release/bundle/nsis/Macro-setup.exe"
fi
if [ "$SCENARIO" = multiple-installers ]; then
  echo OTHER_INSTALLER > "$release/bundle/nsis/other-setup.exe"
fi
''')
        self.dist = self.module / "dist"
        self.dist.mkdir()
        (self.dist / "Macro.exe").write_text("STALE_BINARY")
        (self.dist / "Macro-windows-x64-setup.exe").write_text("STALE_INSTALLER")
        (self.dist / "SHA256SUMS.txt").write_text("STALE_CHECKSUM")
        self.release = self.module / "target/x86_64-pc-windows-msvc/release"
        (self.release / "bundle/nsis").mkdir(parents=True)
        (self.release / "app.exe").write_text("STALE_BINARY")
        (self.release / "bundle/nsis/old-setup.exe").write_text("STALE_INSTALLER")

    def tool(self, name, body):
        path = self.tools / name
        path.write_text("#!/bin/sh\nset -eu\n" + body + "\n")
        path.chmod(0o755)

    def build(self, scenario):
        return subprocess.run(
            ["bash", str(self.module / "build.sh")],
            env={**os.environ, "PATH": f"{self.tools}:{os.defpath}",
                 "TEST_ROOT": str(self.root), "SCENARIO": scenario},
            capture_output=True, text=True, timeout=20,
        )

    def test_bundle_failure_cannot_fall_back_or_publish_old_artifacts(self):
        result = self.build("failed")
        self.assertEqual(result.returncode, 23, result.stdout + result.stderr)
        self.assertFalse((self.root / "fallback").exists())
        self.assertEqual(list(self.dist.iterdir()), [])

    def test_success_requires_both_fresh_artifacts(self):
        result = self.build("success")
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertEqual((self.dist / "Macro.exe").read_text().strip(), "NEW_BINARY")
        self.assertEqual((self.dist / "Macro-windows-x64-setup.exe").read_text().strip(), "NEW_INSTALLER")
        checksums = (self.dist / "SHA256SUMS.txt").read_text()
        self.assertIn("Macro.exe", checksums)
        self.assertIn("Macro-windows-x64-setup.exe", checksums)
        args = (self.root / "cli-args").read_text().splitlines()
        self.assertEqual(args[args.index("--runner") + 1], "cargo-xwin")
        self.assertIn("--config", args)
        self.assertEqual(args[args.index("--bundles") + 1], "nsis")

    def test_incomplete_or_ambiguous_bundle_cannot_reuse_old_outputs(self):
        for scenario in ("missing-exe", "missing-installer", "multiple-installers"):
            with self.subTest(scenario=scenario):
                result = self.build(scenario)
                self.assertNotEqual(result.returncode, 0, result.stdout)
                self.assertEqual(list(self.dist.iterdir()), [])

    def test_native_windows_keeps_tauri_packaging_without_xwin(self):
        (self.tools / "cargo-xwin").unlink()
        self.tool("uname", 'echo MINGW64_NT')
        result = self.build("success")
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertNotIn("--runner", (self.root / "cli-args").read_text())
        self.assertTrue((self.dist / "Macro-windows-x64-setup.exe").exists())

    @unittest.skipUnless(shutil.which("pwsh"), "requires PowerShell parser")
    def test_powershell_entrypoint_parses(self):
        result = subprocess.run(
            ["pwsh", "-NoProfile", "-Command", '''
$tokens = $null
$errors = $null
[System.Management.Automation.Language.Parser]::ParseFile(
  $env:WINDOWS_BUILD_SCRIPT, [ref]$tokens, [ref]$errors
) | Out-Null
if ($errors.Count) { $errors | Out-String | Write-Error; exit 1 }
'''],
            env={**os.environ, "WINDOWS_BUILD_SCRIPT": str(Path(__file__).with_name("build.ps1").resolve())},
            capture_output=True, text=True, timeout=20,
        )
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)


if __name__ == "__main__":
    unittest.main()
