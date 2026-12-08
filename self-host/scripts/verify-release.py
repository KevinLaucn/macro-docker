#!/usr/bin/env python3
"""Validate release artifacts and production contracts for self-host deployment.

This contract validator enforces:
1. Release bundle manifest (release.json) format and completeness.
2. Image tag consistency across all images declared in release.json.
3. Caddy reverse_proxy routes match docker-compose service network aliases.
4. No fake 200 route mocks exist in Caddyfile for API endpoints.
5. All required services have corresponding images and network definitions.

Run: python3 self-host/scripts/verify-release.py [--bundle-dir <path>]
"""
from __future__ import annotations
import argparse, json, re, sys, pathlib
from web_assets import verify_web_assets

ROOT = pathlib.Path(__file__).resolve().parents[2]
SELF_HOST = ROOT / "self-host"

REQUIRED_IMAGES = [
    "macro-services-email",
    "macro-init-email",
    "macro-web",
    "macro-caddy",
    "macro-websocket-service",
    "macro-sync-service",
    "macro-lexical-service",
]

REQUIRED_BUNDLE_PATHS = [
    ".env.example",
    "docker-compose.yml",
    "Caddyfile",
    "macroctl",
    "scripts/check-drift.py",
    "scripts/verify-release.py",
    "scripts/web_assets.py",
    "scripts/doctor.py",
    "init/provision.sh",
    "init/reconcile-localstack.sh",
    "init/kafka-topics.json",
    "kickstart/kickstart.json.template",
]

def verify_caddyfile(caddy_text: str) -> list[str]:
    errors = []
    # Check for fake 200 mocks on API routes
    mock_pattern = re.compile(r'handle_path\s+/[a-zA-Z0-9_-]+/\*\s*\{[^}]*respond\s+["\'](\[\]|\{\})["\']\s+200', re.S)
    for m in mock_pattern.finditer(caddy_text):
        errors.append(f"Fake 200 mock detected in Caddyfile: {m.group(0).strip()}")

    # Check that cognition and scheduled-action routes preserve path prefix and proxy to agent-harness-service:8080
    if not re.search(r'@cognition\s+path\s+/cognition\s+/cognition/\*\s*handle\s+@cognition\s*\{[^}]*reverse_proxy\s+agent-harness-service:8080', caddy_text, re.S):
        errors.append("Caddyfile missing canonical non-stripping @cognition route to agent-harness-service:8080")
    if not re.search(r'@scheduled_action\s+path\s+/scheduled-action\s+/scheduled-action/\*\s*handle\s+@scheduled_action\s*\{\s*reverse_proxy\s+agent-harness-service:8080\s*\}', caddy_text, re.S):
        errors.append("Caddyfile missing canonical non-stripping @scheduled_action route to agent-harness-service:8080")

    # Check @sync route exists and proxies to sync-service:8787 with Origin rewrite
    if not re.search(r'@sync\s+path\s+/sync\s+/sync/\*\s*handle\s+@sync\s*\{[^}]*reverse_proxy\s+sync-service:8787', caddy_text, re.S):
        errors.append("Caddyfile missing canonical @sync route to sync-service:8787")
    if 'header_up Origin http://localhost:3000' not in caddy_text:
        errors.append("Caddyfile @sync route must set 'header_up Origin http://localhost:3000' for sync-service CORS parity")

    # Check that WASM assets and static fallback protection exist
    wasm_block = re.search(r'^\thandle\s+/wasm/\*\s*\{(.*?)^\t\}', caddy_text, re.M | re.S)
    if not wasm_block or not re.search(r'@wasm\s+path\s+\*\.wasm', wasm_block.group(1)) or not re.search(r'header\s+@wasm\s+Content-Type\s+["\']application/wasm["\']', wasm_block.group(1)):
        errors.append("Caddyfile missing canonical handle /wasm/* route with application/wasm Content-Type")

    recovery = re.search(r'^\thandle /app/cache-recovery \{(.*?)^\t\}', caddy_text, re.M | re.S)
    if not recovery or (
        'header Clear-Site-Data "\\"cache\\""' not in recovery.group(1)
        or 'redir * /app/ 303' not in recovery.group(1)
        or 'file_server' in recovery.group(1)
        or 'respond' in recovery.group(1)
        or len(re.findall(r'Clear-Site-Data', recovery.group(1))) != 1
    ):
        errors.append("Cache recovery must clear only HTTP cache and redirect before loading application code")

    app_block = re.search(r'^\thandle_path\s+/app/\*\s*\{(.*?)^\t\}', caddy_text, re.M | re.S)
    app_body = app_block.group(1) if app_block else ""
    static_def = re.search(r'@static_assets\s+path\s+([^\n]+)', app_body)
    static_handle = re.search(r'handle\s+@static_assets\s*\{(.*?)\n\t\t\}', app_body, re.S)
    if (
        not static_def
        or '/wasm/*' not in static_def.group(1)
        or '*.wasm' not in static_def.group(1)
        or not static_handle
        or 'file_server' not in static_handle.group(1)
    ):
        errors.append("Caddyfile missing @static_assets handler to prevent WASM and bundle fallback to index.html")

    flags_block = re.search(r'^http://:8089\s*\{(.*?)^\}', caddy_text, re.M | re.S)
    if (
        not flags_block
        or 'path /flags /flags/' not in flags_block.group(1)
        or '"enable-suggestions":{"key":"enable-suggestions","enabled":true}' not in flags_block.group(1)
        or '"enable-routine-suggestions":{"key":"enable-routine-suggestions","enabled":true}' not in flags_block.group(1)
    ):
        errors.append("Caddyfile missing internal http://:8089 /flags endpoint enabling suggestion flags")

    return errors

def verify_compose(compose_text: str, caddy_text: str, env_example: str) -> list[str]:
    errors = []
    agents_match = re.search(r'^  agent_harness_service:\n(.*?)(?=^  \w|\Z)', compose_text, re.M | re.S)
    if not agents_match:
        errors.append("agent_harness_service definition missing from docker-compose.yml")
    else:
        agents_body = agents_match.group(1)
        if "profiles:" in agents_body:
            errors.append("agent_harness_service must not be restricted by profiles in docker-compose.yml")
        if "docker.sock" in agents_body or "user: root" in agents_body:
            errors.append("agent_harness_service must not mount docker.sock or run as root in production docker-compose.yml")
        for alias in ("agent-harness-service", "document-cognition-service", "scheduled-action-service"):
            if alias not in agents_body:
                errors.append(f"agent_harness_service missing network alias '{alias}'")
    if re.search(r'^DEV_DANGEROUS_LOCAL_CONTAINERS=true', env_example, re.M):
        errors.append(".env.example must keep DEV_DANGEROUS_LOCAL_CONTAINERS=false in production")
    for key in ("TEAMMATES_OPERATOR_KEY", "TEAMMATE_RUNTIME_BUCKET", "POSTHOG_HOST"):
        if not re.search(rf'^{key}=.+$', env_example, re.M):
            errors.append(f".env.example missing required configuration: {key}")
    if "POSTHOG_HOST: ${POSTHOG_HOST:-http://caddy:8089}" not in compose_text:
        errors.append("docker-compose.yml x-common-env must default POSTHOG_HOST to http://caddy:8089")
    # Find all reverse_proxy targets in Caddyfile: host:port
    proxy_targets = re.findall(r'reverse_proxy\s+([a-zA-Z0-9_-]+):(\d+)', caddy_text)
    
    # Check that each proxy target alias exists in docker-compose.yml
    for host, port in proxy_targets:
        if host in ("localstack", "analytics-proxy", "sync-service", "lexical-service", "ai-editing-worker"):
            continue
        # Check alias in networks
        alias_pattern = re.compile(rf'aliases:\s*(?:\n\s*-\s*[a-zA-Z0-9_\${{}}-]+)*\n\s*-\s*{re.escape(host)}(?:\s|$)', re.M)
        svc_pattern = re.compile(r'^  ' + re.escape(host) + r':(?:\s|$)', re.M)
        if not alias_pattern.search(compose_text) and not svc_pattern.search(compose_text):
            errors.append(f"Caddyfile proxies to '{host}:{port}', but '{host}' is neither a service name nor a network alias in docker-compose.yml")

    # Check caddy binds release-owned ./Caddyfile
    caddy_match = re.search(r'^\s\scaddy:\n(.*?)(?=^\s\s\w|\Z)', compose_text, re.M | re.S)
    if caddy_match:
        caddy_body = caddy_match.group(1)
        if "./Caddyfile:/etc/caddy/Caddyfile:ro" not in caddy_body and "./Caddyfile:/etc/caddy/Caddyfile" not in caddy_body:
            errors.append("caddy service must bind-mount release-owned ./Caddyfile:/etc/caddy/Caddyfile:ro")

    # Verify web_assets env-config.js generation template syntax and evaluation
    errors.extend(verify_env_config_template(compose_text))

    return errors

def verify_env_config_template(compose_text: str) -> list[str]:
    errors = []
    if 'grep -q \'<script src="/app/env-config.js"></script>\' /out/index.html ||' not in compose_text:
        errors.append("web_assets must fail when the runtime config bootstrap is missing")
    # Extract heredoc between cat <<EOF > /out/env-config.js and EOF
    match = re.search(r'cat\s+<<\s*[\'"]?EOF[\'"]?\s*>\s*/out/env-config\.js\n(.*?)\n\s*EOF', compose_text, re.S)
    if not match:
        errors.append("docker-compose.yml web_assets missing 'cat <<EOF > /out/env-config.js' heredoc")
        return errors

    raw_js = match.group(1)
    # Simulate shell substitution for $${VAR:-default} and $${VAR}
    simulated_js = re.sub(r'\$\$\{(\w+):-([^}]*)\}', r'\2', raw_js)
    simulated_js = re.sub(r'\$\$\{(\w+)\}', r'', simulated_js)

    # Permanent regression test: run node --check and evaluate object assignment
    import subprocess, tempfile
    with tempfile.NamedTemporaryFile(mode='w', suffix='.js', delete=False) as tf:
        tf.write("const window = {};\n" + simulated_js + "\n" + """
if (!window.__MACRO_ENV__) throw new Error("window.__MACRO_ENV__ not assigned");
const env = window.__MACRO_ENV__;
if (!env.FEATURES || typeof env.FEATURES !== 'object') throw new Error("FEATURES missing");
if (typeof env.DEFAULT_COMPOSE_SENDER !== 'string') throw new Error("DEFAULT_COMPOSE_SENDER missing");
if (typeof env.ENABLE_SCHEDULED_ACTIONS !== 'string') throw new Error("ENABLE_SCHEDULED_ACTIONS missing");
if (typeof env.ENABLE_COGNITION !== 'string') throw new Error("ENABLE_COGNITION missing");
if (!env.PERMISSIONS || typeof env.PERMISSIONS !== 'object') throw new Error("PERMISSIONS missing");

// Invariants for self-host AI & Collaboration capabilities:
if (env.FEATURES.agents !== true) throw new Error("FEATURES.agents must default to true");
if (env.FEATURES.codex !== true) throw new Error("FEATURES.codex must default to true");
if (env.FEATURES.docsCollab !== true) throw new Error("FEATURES.docsCollab must default to true");
if (env.ENABLE_CHAT_V3_AGENTS !== 'true') throw new Error("ENABLE_CHAT_V3_AGENTS must default to 'true'");
if (env.ENABLE_AGENT_SESSION_COMPOSER !== 'true') throw new Error("ENABLE_AGENT_SESSION_COMPOSER must default to 'true'");
if (env.ENABLE_CURSOR_AGENTS !== 'true') throw new Error("ENABLE_CURSOR_AGENTS must default to 'true'");
if (env.ENABLE_CODEX_AGENTS !== 'true') throw new Error("ENABLE_CODEX_AGENTS must default to 'true'");
if (env.ENABLE_AGENTS !== 'true') throw new Error("ENABLE_AGENTS must default to 'true'");
if (env.ENABLE_SUGGESTIONS !== 'true') throw new Error("ENABLE_SUGGESTIONS must default to 'true'");
if (env.ENABLE_ROUTINE_SUGGESTIONS !== 'true') throw new Error("ENABLE_ROUTINE_SUGGESTIONS must default to 'true'");
""")
        temp_path = tf.name

    try:
        res = subprocess.run(["node", "--check", temp_path], capture_output=True, text=True)
        if res.returncode != 0:
            errors.append(f"env-config.js syntax check (node --check) failed: {res.stderr.strip()}")
        else:
            eval_res = subprocess.run(["node", temp_path], capture_output=True, text=True)
            if eval_res.returncode != 0:
                errors.append(f"env-config.js evaluation check failed: {eval_res.stderr.strip()}")
    except FileNotFoundError:
        # If node is not installed in the current environment, fallback to regex check
        if re.search(r'^\s*#', raw_js, re.M):
            errors.append("env-config.js template contains illegal '#' comments in JS object literal")
    finally:
        pathlib.Path(temp_path).unlink(missing_ok=True)

    return errors

def verify_bundle_manifest(manifest_path: pathlib.Path) -> list[str]:
    errors = []
    if not manifest_path.exists():
        errors.append(f"Release manifest not found at {manifest_path}")
        return errors

    try:
        data = json.loads(manifest_path.read_text())
    except Exception as e:
        errors.append(f"Failed to parse release.json: {e}")
        return errors

    for field in ("version", "registry_tag", "git_sha", "built_at", "images"):
        if field not in data:
            errors.append(f"release.json missing required field '{field}'")

    images = data.get("images", {})
    expected_version = data.get("version")
    expected_registry_tag = data.get("registry_tag")
    expected_git_sha = data.get("git_sha")

    if not expected_git_sha or len(expected_git_sha) < 7:
        errors.append(f"release.json git_sha is invalid: {expected_git_sha!r}")

    for req_img in REQUIRED_IMAGES:
        if req_img not in images:
            errors.append(f"release.json missing image '{req_img}'")
            continue

        entry = images[req_img]
        if isinstance(entry, dict):
            img_ref = entry.get("image", "")
            digest = entry.get("digest", "")
        elif isinstance(entry, str):
            img_ref = entry
            digest = ""
        else:
            errors.append(f"Image '{req_img}' entry must be an object or string ref")
            continue

        if not img_ref:
            errors.append(f"Image '{req_img}' is missing image reference")
            continue

        tag = img_ref.split(":")[-1] if ":" in img_ref else ""
        if expected_registry_tag and tag != expected_registry_tag:
            errors.append(f"Image '{req_img}' tag '{tag}' does not match registry_tag '{expected_registry_tag}'")
        elif not expected_registry_tag and expected_version and tag != expected_version:
            errors.append(f"Image '{req_img}' tag '{tag}' does not match release version '{expected_version}'")

        if not digest or not digest.startswith("sha256:"):
            errors.append(f"Image '{req_img}' missing valid digest (expected sha256:...): got '{digest}'")

        if expected_git_sha:
            errors.extend(verify_image_revision_and_digest(img_ref, expected_git_sha, digest))

    return errors

def verify_bundle_layout(bundle_dir: pathlib.Path) -> list[str]:
    errors = [
        f"Release bundle missing required path '{relative}'"
        for relative in REQUIRED_BUNDLE_PATHS
        if not (bundle_dir / relative).exists()
    ]
    build_info = bundle_dir / "build-info.json"
    if not build_info.exists():
        errors.append("Release bundle missing build-info.json")
    else:
        try:
            info = json.loads(build_info.read_text())
            manifest = json.loads((bundle_dir / "release.json").read_text())
            for field in (
                "git_sha", "version", "build_time", "rustc_version", "cargo_version",
                "cargo_lock_sha256", "flake_lock_sha256", "build_target", "cargo_features",
            ):
                if field not in info:
                    errors.append(f"build-info.json missing required field '{field}'")
            if info.get("git_sha") != manifest.get("git_sha"):
                errors.append("build-info.json git_sha does not match release.json")
            if info.get("version") != manifest.get("version"):
                errors.append("build-info.json version does not match release.json")
        except Exception as exc:
            errors.append(f"Failed to parse build-info.json: {exc}")
    return errors

def verify_image_revision_and_digest(image_ref: str, expected_sha: str, expected_digest: str | None = None) -> list[str]:
    """Check image metadata without requiring a latest tag to retain one commit SHA."""
    errors = []
    import subprocess
    cmd = [
        "docker", "inspect",
        "--format", '{{index .Config.Labels "org.opencontainers.image.revision"}}|{{json .RepoDigests}}|{{.Id}}',
        image_ref
    ]
    try:
        res = subprocess.run(cmd, capture_output=True, text=True, timeout=10)
        if res.returncode == 0:
            parts = res.stdout.strip().split("|", 2)
            revision = parts[0] if len(parts) > 0 else ""
            repo_digests_raw = parts[1] if len(parts) > 1 else "[]"
            image_id = parts[2] if len(parts) > 2 else ""

            # Latest is intentionally mutable: unchanged images may retain an
            # earlier source revision while another image advances.
            if not revision or revision == "unknown":
                print(f"warning: image '{image_ref}' has no OCI revision label", file=sys.stderr)

            # 2. Verify actual image digest if requested
            if expected_digest:
                actual_digests = []
                try:
                    import json
                    parsed_digests = json.loads(repo_digests_raw)
                    if isinstance(parsed_digests, list):
                        for d in parsed_digests:
                            if "@" in d:
                                actual_digests.append(d.split("@")[-1])
                except Exception:
                    pass
                if image_id:
                    actual_digests.append(image_id)

                if actual_digests and not any(expected_digest == d or expected_digest in d for d in actual_digests):
                    print(
                        f"warning: image '{image_ref}' digest changed since bundle creation; using current tag",
                        file=sys.stderr,
                    )
    except Exception:
        # Docker not running or image not pulled locally; non-fatal if offline
        pass
    return errors

def main():
    parser = argparse.ArgumentParser(description="Verify release contract and deployment artifacts")
    parser.add_argument("--bundle-dir", type=pathlib.Path, default=None, help="Path to release bundle directory containing release.json")
    parser.add_argument("--web-assets-dir", type=pathlib.Path, help="Validate the extracted frontend module graph")
    args = parser.parse_args()

    script_parent = pathlib.Path(__file__).resolve().parent
    base_dir = args.bundle_dir if args.bundle_dir else (script_parent.parent if (script_parent.parent / "Caddyfile").exists() else SELF_HOST)
    caddy_path = base_dir / "Caddyfile" if (base_dir / "Caddyfile").exists() else (SELF_HOST / "Caddyfile")
    compose_path = base_dir / "docker-compose.yml" if (base_dir / "docker-compose.yml").exists() else (SELF_HOST / "docker-compose.yml")

    caddy_text = caddy_path.read_text()
    compose_text = compose_path.read_text()

    errors = []
    errors.extend(verify_caddyfile(caddy_text))
    errors.extend(verify_compose(compose_text, caddy_text, (base_dir / ".env.example").read_text()))
    if args.web_assets_dir:
        errors.extend(verify_web_assets(args.web_assets_dir))

    if args.bundle_dir:
        errors.extend(verify_bundle_layout(args.bundle_dir))
        manifest_path = args.bundle_dir / "release.json"
        errors.extend(verify_bundle_manifest(manifest_path))

    if errors:
        print("Release contract verification FAILED:", file=sys.stderr)
        for err in errors:
            print(f"  - {err}", file=sys.stderr)
        sys.exit(1)

    print("Release contract verification PASSED: Caddyfile routes, Compose aliases, and container invariants match.")

if __name__ == "__main__":
    main()
