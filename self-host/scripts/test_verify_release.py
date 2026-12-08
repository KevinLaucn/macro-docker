from pathlib import Path
import os
import shutil
import subprocess
import sys
import tempfile
import unittest


class StandaloneReleaseTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.release = Path(temporary.name) / "releases" / "example"
        (self.release / "scripts").mkdir(parents=True)
        source = Path(__file__).parents[1]
        for name in [".env.example", "Caddyfile", "docker-compose.yml", "scripts/verify-release.py", "scripts/web_assets.py"]:
            shutil.copy2(source / name, self.release / name)

    def verify(self):
        return subprocess.run(
            [sys.executable, str(self.release / "scripts/verify-release.py")],
            cwd=self.release,
            capture_output=True,
            text=True,
        )

    def test_release_verifies_without_repository_checkout(self):
        result = self.verify()
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_release_requires_agent_runtime_configuration(self):
        path = self.release / ".env.example"
        original = path.read_text()
        for key in ("TEAMMATES_OPERATOR_KEY", "TEAMMATE_RUNTIME_BUCKET"):
            with self.subTest(key=key):
                path.write_text("\n".join(line for line in original.splitlines() if not line.startswith(key + "=")))
                result = self.verify()
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(key, result.stderr)

    def test_operator_key_backfill_preserves_existing_credentials(self):
        script = self.release / "macroctl"
        shutil.copy2(Path(__file__).parents[1] / "macroctl", script)
        env_file = self.release / "deployment.env"
        env_file.write_text("INTERNAL_API_KEY=existing-internal-key\n")
        command = [
            "bash", str(script), "generate-secrets",
            "--domain", "macro.example.test",
            "--acme-email", "admin@example.com",
            "--smtp-host", "smtp.example.test",
            "--macro-version", "test",
        ]
        env = {**os.environ, "ENV_FILE": str(env_file)}
        result = subprocess.run(command, env=env, capture_output=True, text=True)
        self.assertEqual(result.returncode, 0, result.stderr)
        values = dict(line.split("=", 1) for line in env_file.read_text().splitlines() if line and not line.startswith("#") and "=" in line)
        self.assertEqual(values["INTERNAL_API_KEY"], "existing-internal-key")
        self.assertNotIn(values["TEAMMATES_OPERATOR_KEY"], ("", "REPLACE_ME", values["INTERNAL_API_KEY"]))
        self.assertEqual(values["TEAMMATE_RUNTIME_BUCKET"], "local-teammate-runtime")

        result = subprocess.run(command, env=env, capture_output=True, text=True)
        self.assertEqual(result.returncode, 0, result.stderr)
        preserved = dict(line.split("=", 1) for line in env_file.read_text().splitlines() if line and not line.startswith("#") and "=" in line)
        self.assertEqual(preserved["TEAMMATES_OPERATOR_KEY"], values["TEAMMATES_OPERATOR_KEY"])
        self.assertEqual(preserved["INTERNAL_API_KEY"], "existing-internal-key")

    def test_release_checks_its_own_environment_template(self):
        path = self.release / ".env.example"
        path.write_text(path.read_text().replace("DEV_DANGEROUS_LOCAL_CONTAINERS=false", "DEV_DANGEROUS_LOCAL_CONTAINERS=true"))
        result = self.verify()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("must keep DEV_DANGEROUS_LOCAL_CONTAINERS=false", result.stderr)

    def test_default_compose_sender_is_injected_into_runtime(self):
        path = self.release / "docker-compose.yml"
        path.write_text(path.read_text().replace('          DEFAULT_COMPOSE_SENDER: "$${DEFAULT_COMPOSE_SENDER:-}",\n', ''))
        result = self.verify()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("DEFAULT_COMPOSE_SENDER missing", result.stderr)

    def test_release_checks_caddyfile_wasm_routes(self):
        path = self.release / "Caddyfile"
        original = path.read_text()

        path.write_text(original.replace("handle /wasm/*", "handle /disabled_wasm/*"))
        result = self.verify()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("missing canonical handle /wasm/* route", result.stderr)

        path.write_text(original.replace("@static_assets path *.js *.mjs *.wasm", "@static_assets path *.js *.mjs"))
        result = self.verify()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("missing @static_assets handler", result.stderr)

    def test_cache_recovery_preserves_draft_storage(self):
        path = self.release / "Caddyfile"
        path.write_text(path.read_text().replace('header Clear-Site-Data "\\"cache\\""', 'header Clear-Site-Data "\\"storage\\""'))
        result = self.verify()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("clear only HTTP cache", result.stderr)

    def test_cache_recovery_does_not_start_application_workers(self):
        path = self.release / "Caddyfile"
        path.write_text(path.read_text().replace('redir * /app/ 303', 'file_server'))
        result = self.verify()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("redirect before loading application code", result.stderr)

    def test_release_requires_runtime_suggestion_flags(self):
        caddy_path = self.release / "Caddyfile"
        original_caddy = caddy_path.read_text()
        caddy_path.write_text(original_caddy.replace("http://:8089 {", "http://:8099 {"))
        result = self.verify()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("http://:8089 /flags endpoint", result.stderr)
        caddy_path.write_text(original_caddy)

        compose_path = self.release / "docker-compose.yml"
        original_compose = compose_path.read_text()
        compose_path.write_text(original_compose.replace('          ENABLE_SUGGESTIONS: "$${ENABLE_SUGGESTIONS:-true}",\n', ''))
        result = self.verify()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("ENABLE_SUGGESTIONS", result.stderr)
        compose_path.write_text(original_compose)


if __name__ == "__main__":
    unittest.main()
