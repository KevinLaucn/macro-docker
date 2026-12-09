#!/usr/bin/env python3
"""Compute the smallest self-host build set for a Git diff.

The Rust service impact calculation is dependency-aware: a service is rebuilt
only when a changed workspace directory appears in that service package's
transitive workspace closure from .github/workspace-dep-closures.json.

The script fails closed when its hard-coded production service inventory drifts
from nix/cloud-storage.nix, so a future service addition cannot silently skip
CI rebuilds.

GitHub Actions output:
  run_services=true|false
  service_targets=["self-host-email-email-service", ...]
  run_web=true|false
  run_workers=true|false
  run_websocket=true|false
  run_sync=true|false
  run_lexical=true|false
  run_init=true|false
  run_caddy=true|false
  run_bundle=true|false
  changed_count=N
  trigger_reasons={...}
"""
from __future__ import annotations

import argparse
import json
import os
import pathlib
import re
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parents[2]
CLOSURES_PATH = ROOT / ".github/workspace-dep-closures.json"
NIX_PATH = ROOT / "nix/cloud-storage.nix"

SERVICE_ROOTS: dict[str, str] = {
    "authentication-service": "authentication_service",
    "calendar-service": "calendar_service",
    "connection-gateway": "connection_gateway",
    "contacts-service": "contacts_service",
    "document-storage-service": "document_storage_service",
    "agent-harness-service": "agent_harness_service",
    "email-service": "email_service",
    "image-proxy-service": "image_proxy_service",
    "notification-service": "notification_service",
    "static-file-service": "static_file_service",
    "unfurl-service": "unfurl_service",
    "search-processing-service": "search_processing_service",
    "upload-finalizer": "document_upload_finalizer_handler",
    "search-upload-worker": "search_upload_worker",
    "macro-db-migrator": "macro_db_migrator",
    "localstack-provisioner": "xtask_local",
}

FORK_BACKEND_PREFIX = "packages/fork/"

# Direct fork backend path -> serviceName mappings
FORK_BACKEND_DIRECT_MAP: list[tuple[str, str]] = [
    ("packages/fork/notification-smtp", "notification-service"),
    ("packages/fork/inline-cid-images/backend", "email-service"),
    ("packages/fork/read-receipts/backend/service", "email-service"),
    ("packages/fork/self-host-health/backend", "authentication-service"),
    ("packages/fork/email-translation/backend", "agent-harness-service"),
    ("packages/fork/search-upload-worker", "search-upload-worker"),
]

# Fork backend path -> workspace crate directory whose reverse-closure should be rebuilt
FORK_BACKEND_CLOSURE_MAP: list[tuple[str, str]] = [
    ("packages/fork/read-receipts/backend/db", "crates/email/email_db_client"),
    ("packages/fork/read-receipts/backend/utils", "crates/email/email_utils"),
]

# These inputs change the derivation graph/toolchain or files copied into every
# pruned Email source. They intentionally invalidate every Email service.
FULL_SERVICE_EXACT = {
    "Cargo.toml",
    "Cargo.lock",
    "rust-toolchain.toml",
    "flake.nix",
    "flake.lock",
    ".github/workspace-dep-closures.json",
    ".github/workflows/self-host-images.yml",
    "self-host/scripts/affected-services.py",
    "nix/cloud-storage.nix",
    "nix/systems.nix",
}
FULL_SERVICE_PREFIXES = (
    "nix-support/",
    ".cargo/",
    ".github/actions/setup-nix/",
    ".github/actions/teardown-nix/",
    ".sqlx/",
    "static_assets/",
    "self-host/scripts/",
)

SERVICE_IMAGE_EXACT = {
    "self-host/images/Dockerfile.services",
}
SERVICE_IMAGE_PREFIXES = (
    "self-host/images/services/",
)

WEB_EXACT = {
    "package.json",
    "bun.lock",
    "bun.lockb",
    "flake.nix",
    "flake.lock",
    "rust-toolchain.toml",
    ".github/workflows/self-host-images.yml",
    "self-host/scripts/affected-services.py",
    "self-host/images/Dockerfile.web",
    "self-host/scripts/verify-cache-wasm.mjs",
}
WEB_PREFIXES = (
    "apps/web/",
    "packages/",
    "crates/local_cache/",
    "self-host/wasm/",
    "static_assets/",
    "tooling/just/",
    ".github/actions/setup-nix/",
)

WEBSOCKET_EXACT = {
    "Cargo.toml",
    "Cargo.lock",
    "rust-toolchain.toml",
    ".github/workflows/self-host-images.yml",
    "self-host/scripts/affected-services.py",
    "docker/websocket-service.Dockerfile",
    "self-host/images/Dockerfile.workers",
}
WEBSOCKET_PREFIXES = (
    "services/websocket_service/",
    "services/websocket/",
)

SYNC_EXACT = {
    "package.json",
    "bun.lock",
    "bun.lockb",
    ".github/workflows/self-host-images.yml",
    "self-host/scripts/affected-services.py",
    "docker/sync-service.Dockerfile",
    "self-host/images/Dockerfile.workers",
}
SYNC_PREFIXES = (
    "services/sync/",
    "services/sync_service/",
)

LEXICAL_EXACT = {
    "package.json",
    "bun.lock",
    "bun.lockb",
    ".github/workflows/self-host-images.yml",
    "self-host/scripts/affected-services.py",
    "docker/lexical-service.Dockerfile",
    "self-host/images/Dockerfile.workers",
}
LEXICAL_PREFIXES = (
    "services/lexical/",
    "services/lexical_service/",
    "packages/lexical-core/",
)

CADDY_EXACT = {
    "self-host/Caddyfile",
    "self-host/images/Dockerfile.caddy",
    "self-host/docker-compose.yml",
    ".github/workflows/self-host-images.yml",
}
CADDY_PREFIXES = (
    "self-host/scripts/",
    "self-host/images/caddy/",
)

INIT_EXACT = {
    ".github/kafka-cluster-topics.json",
    ".github/workflows/self-host-images.yml",
    "self-host/images/Dockerfile.init",
    "infra/stacks/fusionauth-instance/templates/reconcile_secondary_idp_link.js",
}
INIT_PREFIXES = (
    "self-host/init/",
    "self-host/kickstart/",
    "infra/stacks/opensearch/helpers/",
)

ROOT_SHARED_SUFFIXES = {
    ".html",
    ".txt",
    ".json",
    ".jsonl",
    ".toml",
    ".canvas",
    ".sql",
    ".sh",
    ".bop",
    ".bin",
}


def matches(path: str, exact: set[str], prefixes: tuple[str, ...]) -> bool:
    return path in exact or any(path.startswith(prefix) for prefix in prefixes)


def git_changed_files(base: str, head: str) -> list[str]:
    # --no-renames is deliberate. A rename crossing service boundaries must
    # expose both the deleted old path and the added new path, otherwise the
    # service losing the file could be incorrectly treated as unaffected.
    proc = subprocess.run(
        ["git", "diff", "--no-renames", "--name-only", base, head],
        cwd=ROOT,
        check=True,
        text=True,
        capture_output=True,
    )
    return [line.strip() for line in proc.stdout.splitlines() if line.strip()]


def path_in_dir(path: str, directory: str) -> bool:
    return path == directory or path.startswith(directory + "/")


def is_shared_root_dep(path: str) -> bool:
    # Mirrors rootDepsSrc in nix/cloud-storage.nix: top-level shared asset files
    # become inputs to every pruned Email service source.
    if "/" in path or path in {"Cargo.toml", "Cargo.lock"}:
        return False
    return pathlib.PurePosixPath(path).suffix in ROOT_SHARED_SUFFIXES


def load_closures() -> dict[str, list[str]]:
    doc = json.loads(CLOSURES_PATH.read_text(encoding="utf-8"))
    closures = doc.get("closures")
    if not isinstance(closures, dict):
        raise RuntimeError(f"{CLOSURES_PATH.relative_to(ROOT)} has no closures object")
    return closures


def nix_email_definitions() -> dict[str, str]:
    """Read serviceName/packageName pairs from the Email production Nix list.

    This is intentionally only a drift guard, not a general Nix parser. Stable
    comments delimit the whole definition list so nested `binaries = [ ... ];`
    arrays cannot be mistaken for the end of the service inventory. If the Nix
    block is refactored enough that either marker disappears, CI fails closed.
    """
    text = NIX_PATH.read_text(encoding="utf-8")
    core_marker = "selfHostEmailCoreBinaryDefinitions = ["
    cognition_marker = "selfHostEmailCognitionBinaryDefinitions = ["
    combined_marker = "selfHostEmailBinaryDefinitions ="

    if any(marker not in text for marker in (core_marker, cognition_marker, combined_marker)):
        raise RuntimeError(
            "could not locate the split self-host Email binary definition blocks "
            "in nix/cloud-storage.nix"
        )

    core_tail = text.split(core_marker, 1)[1]
    core_block, core_separator, remainder = core_tail.partition(cognition_marker)
    cognition_block, cognition_separator, _ = remainder.partition(combined_marker)
    if not core_separator or not cognition_separator:
        raise RuntimeError(
            "could not locate the complete split self-host Email binary definitions "
            "in nix/cloud-storage.nix"
        )
    block = core_block + cognition_block

    pairs = re.findall(
        r'serviceName\s*=\s*"([^"]+)";\s*\n\s*packageName\s*=\s*"([^"]+)";',
        block,
    )
    if not pairs:
        raise RuntimeError(
            "could not parse any Email service definitions from nix/cloud-storage.nix"
        )

    definitions = dict(pairs)
    if len(definitions) != len(pairs):
        raise RuntimeError(
            "duplicate serviceName entries found in selfHostEmailBinaryDefinitions"
        )
    return definitions


def validate_config(closures: dict[str, list[str]]) -> None:
    nix_defs = nix_email_definitions()
    if nix_defs != SERVICE_ROOTS:
        missing = sorted(set(nix_defs) - set(SERVICE_ROOTS))
        extra = sorted(set(SERVICE_ROOTS) - set(nix_defs))
        mismatched = sorted(
            name
            for name in set(nix_defs) & set(SERVICE_ROOTS)
            if nix_defs[name] != SERVICE_ROOTS[name]
        )
        raise RuntimeError(
            "affected-services.py service inventory drifted from "
            "selfHostEmailBinaryDefinitions; "
            f"missing={missing}, extra={extra}, package_mismatch={mismatched}"
        )

    missing_closures = sorted(
        package for package in SERVICE_ROOTS.values() if package not in closures
    )
    if missing_closures:
        raise RuntimeError(
            ".github/workspace-dep-closures.json is missing production packages: "
            + ", ".join(missing_closures)
        )


def changed_path_hits_closure(
    path: str,
    package_name: str,
    closures: dict[str, list[str]],
) -> bool:
    package_closure = closures.get(package_name)
    if package_closure is None:
        return False
    return any(path_in_dir(path, directory) for directory in package_closure)


def is_fork_backend_path(path: str) -> bool:
    return bool(re.match(r"^packages/fork/[^/]+/backend(?:/|$)", path))


def first_matching_path(
    changed: list[str],
    exact: set[str],
    prefixes: tuple[str, ...],
) -> str | None:
    for path in changed:
        if matches(path, exact, prefixes):
            return path
    return None


def compute_service_targets(
    changed: list[str],
    force_all: bool,
    closures: dict[str, list[str]],
) -> tuple[list[str], dict[str, str]]:
    if force_all:
        targets = [f"self-host-email-{name}" for name in SERVICE_ROOTS]
        return targets, {t: "forced full build" for t in targets}

    for path in changed:
        if matches(path, FULL_SERVICE_EXACT, FULL_SERVICE_PREFIXES) or is_shared_root_dep(path):
            targets = [f"self-host-email-{name}" for name in SERVICE_ROOTS]
            return targets, {t: f"global input: {path}" for t in targets}

    reasons_by_service: dict[str, list[str]] = {}

    def add_reason(service_name: str, reason: str) -> None:
        bucket = reasons_by_service.setdefault(service_name, [])
        if reason not in bucket:
            bucket.append(reason)

    # 1. Fork backend direct and closure-based mappings (never short-circuit)
    for path in changed:
        for prefix, service_name in FORK_BACKEND_DIRECT_MAP:
            if path_in_dir(path, prefix):
                add_reason(service_name, f"fork direct: {path}")

        for prefix, crate_dir in FORK_BACKEND_CLOSURE_MAP:
            if path_in_dir(path, prefix):
                for service_name, package_name in SERVICE_ROOTS.items():
                    package_closure = closures.get(package_name) or []
                    if crate_dir in package_closure:
                        add_reason(service_name, f"fork closure ({crate_dir}): {path}")

    # 2. Workspace dependency closure matching for all services
    for service_name, package_name in SERVICE_ROOTS.items():
        for path in changed:
            if changed_path_hits_closure(path, package_name, closures):
                add_reason(service_name, f"workspace closure: {path}")
                break

    affected: list[str] = []
    target_reasons: dict[str, str] = {}
    for service_name in SERVICE_ROOTS:
        if service_name in reasons_by_service:
            target = f"self-host-email-{service_name}"
            affected.append(target)
            target_reasons[target] = "; ".join(reasons_by_service[service_name][:3])

    return affected, target_reasons


def websocket_trigger_reason(
    changed: list[str],
    force_all: bool,
    closures: dict[str, list[str]],
) -> str | None:
    if force_all:
        return "forced full build"
    hit = first_matching_path(changed, WEBSOCKET_EXACT, WEBSOCKET_PREFIXES)
    if hit:
        return f"matched: {hit}"

    websocket_closure = closures.get("websocket_service")
    if websocket_closure is not None:
        for path in changed:
            if any(path_in_dir(path, directory) for directory in websocket_closure):
                return f"workspace closure: {path}"
        return None

    # Fail safe if the generated closure does not expose websocket_service.
    for path in changed:
        if path.startswith("crates/") or path.startswith("services/websocket_service/"):
            return f"fallback closure: {path}"
    return None


def web_trigger_reason(changed: list[str], force_all: bool) -> str | None:
    if force_all:
        return "forced full build"
    for path in changed:
        if is_fork_backend_path(path):
            continue
        if matches(path, WEB_EXACT, WEB_PREFIXES):
            return f"matched: {path}"
    return None


def compute_impact(
    changed: list[str],
    force_all: bool,
    closures: dict[str, list[str]],
) -> dict[str, object]:
    service_targets, service_target_reasons = compute_service_targets(changed, force_all, closures)

    services_reason: str | None = None
    if force_all:
        services_reason = "forced full build"
    elif service_targets:
        services_reason = f"{len(service_targets)} affected service(s)"
    else:
        svc_img_hit = first_matching_path(changed, SERVICE_IMAGE_EXACT, SERVICE_IMAGE_PREFIXES)
        if svc_img_hit:
            services_reason = f"service image input: {svc_img_hit}"
    run_services = services_reason is not None

    web_reason = web_trigger_reason(changed, force_all)
    run_web = web_reason is not None

    ws_reason = websocket_trigger_reason(changed, force_all, closures)
    run_websocket = ws_reason is not None

    sync_reason = "forced full build" if force_all else (
        f"matched: {hit}" if (hit := first_matching_path(changed, SYNC_EXACT, SYNC_PREFIXES)) else None
    )
    run_sync = sync_reason is not None

    lexical_reason = "forced full build" if force_all else (
        f"matched: {hit}" if (hit := first_matching_path(changed, LEXICAL_EXACT, LEXICAL_PREFIXES)) else None
    )
    run_lexical = lexical_reason is not None

    run_workers = run_websocket or run_sync or run_lexical

    caddy_reason = "forced full build" if force_all else (
        f"matched: {hit}" if (hit := first_matching_path(changed, CADDY_EXACT, CADDY_PREFIXES)) else None
    )
    run_caddy = caddy_reason is not None

    init_reason: str | None = None
    if force_all:
        init_reason = "forced full build"
    elif "self-host-email-macro-db-migrator" in service_targets:
        init_reason = f"macro-db-migrator ({service_target_reasons.get('self-host-email-macro-db-migrator', 'affected')})"
    elif "self-host-email-localstack-provisioner" in service_targets:
        init_reason = f"localstack-provisioner ({service_target_reasons.get('self-host-email-localstack-provisioner', 'affected')})"
    else:
        init_hit = first_matching_path(changed, INIT_EXACT, INIT_PREFIXES)
        if init_hit:
            init_reason = f"matched: {init_hit}"
    run_init = init_reason is not None

    run_bundle = (
        force_all
        or (
            run_services
            and run_init
            and run_web
            and run_caddy
            and run_websocket
            and run_sync
            and run_lexical
        )
    )
    bundle_reason = (
        "forced full build"
        if force_all
        else ("all images built in this run" if run_bundle else "skipped")
    )

    trigger_reasons = {
        "services": services_reason or "skipped",
        "init": init_reason or "skipped",
        "web": web_reason or "skipped",
        "caddy": caddy_reason or "skipped",
        "websocket": ws_reason or "skipped",
        "sync": sync_reason or "skipped",
        "lexical": lexical_reason or "skipped",
        "bundle": bundle_reason,
        "service_targets": service_target_reasons,
    }

    return {
        "run_services": run_services,
        "service_targets": service_targets,
        "run_web": run_web,
        "run_workers": run_workers,
        "run_websocket": run_websocket,
        "run_sync": run_sync,
        "run_lexical": run_lexical,
        "run_init": run_init,
        "run_caddy": run_caddy,
        "run_bundle": run_bundle,
        "changed_count": len(changed),
        "trigger_reasons": trigger_reasons,
    }


def write_outputs(values: dict[str, object], output_path: str | None) -> None:
    rendered = {
        key: json.dumps(value, separators=(",", ":"))
        if isinstance(value, (list, dict))
        else str(value).lower()
        if isinstance(value, bool)
        else str(value)
        for key, value in values.items()
    }

    for key, value in rendered.items():
        print(f"{key}={value}")

    if output_path:
        with open(output_path, "a", encoding="utf-8") as fh:
            for key, value in rendered.items():
                fh.write(f"{key}={value}\n")


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--base")
    parser.add_argument("--head", default="HEAD")
    parser.add_argument("--all", action="store_true", dest="force_all")
    parser.add_argument("--github-output", default=os.environ.get("GITHUB_OUTPUT"))
    args = parser.parse_args()

    closures = load_closures()
    validate_config(closures)

    if args.force_all:
        changed: list[str] = []
    else:
        if not args.base:
            parser.error("--base is required unless --all is used")
        changed = git_changed_files(args.base, args.head)

    values = compute_impact(changed, args.force_all, closures)
    write_outputs(values, args.github_output)

    print("\nChanged files:")
    if changed:
        for path in changed:
            print(f"  {path}")
    else:
        print("  (forced full build)" if args.force_all else "  (none)")

    print("\nAffected Email service targets:")
    service_targets = values["service_targets"]
    if isinstance(service_targets, list) and service_targets:
        for target in service_targets:
            print(f"  .#{target}")
    else:
        print("  (none)")

    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (OSError, RuntimeError, json.JSONDecodeError, subprocess.CalledProcessError) as exc:
        print(f"affected-services: {exc}", file=sys.stderr)
        sys.exit(2)
