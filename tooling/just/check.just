# Single local quality gate: format + lint + code rules, scoped to files you
# changed vs origin/main (merge-base, plus uncommitted and untracked work) so
# the output is exactly what is wrong with YOUR changes — legacy findings in
# untouched files never appear. Findings print as file:line with the rule id;
# ast-grep rule ids map to docs/development/style-guide.md (its `severity: error` rules fail
# the run, warnings/hints only print). oxlint enforces FE-12, FE-13
# (typescript/no-floating-promises, --type-aware on apps/web), and FE-78
# (vitest/* test rules on *.test.ts(x)).
#
#   just check        fast: rustfmt + cargo shear + biome + oxlint + ast-grep + checks/ + PII   (~seconds)
#   just check full   also runs tsc + clippy                      (~minutes)
#
# Override the diff base with CHECK_BASE=<ref> (useful in shallow clones,
# where no origin/main merge-base exists and the scope silently narrows to
# uncommitted work only).
private-hook-check:
    ruby .github/scripts/check-private-hooks.rb

fork-gate:
    #!/usr/bin/env bash
    set -euo pipefail
    base="${CHECK_BASE:-$(ruby -e 'require "yaml"; puts YAML.safe_load(File.read(".fork/upstream.yml"), permitted_classes: [], aliases: false).fetch("last_merged_upstream_sha")')}"
    echo "fork-gate upstream base: $base"
    ruby .github/scripts/check-private-hooks.rb
    ruby .github/scripts/check-fork-overrides.rb --check
    ruby .github/scripts/check-fork-retirements.rb --upstream "$base"
    ruby .github/scripts/check-zero-cloud.rb --base "$base" --head HEAD
    ruby .github/scripts/check-telemetry-privacy.rb --base "$base" --head HEAD
    ruby .github/scripts/check-upstream-overlap.rb --base "$base" --head HEAD
    bun run --cwd packages/fork/read-receipts test
    just test-email-attachment-recovery
    ruby .github/scripts/check-core-drift.rb --upstream "$base"
    ruby .github/scripts/check-fork-i18n.rb
    python3 self-host/scripts/check-drift.py
    python3 self-host/scripts/verify-release.py
    just --justfile apps/web/justfile build-cache-wasm
    node self-host/scripts/verify-cache-wasm.mjs apps/web/src/lib/graphql-cache/wasm
    just test-browser-runtime
    just test-mail-realtime

test-mail-realtime:
    bun run --cwd packages/fork/email-realtime test
    bunx vitest run --config packages/fork/email-realtime/vitest.integration.config.ts
    \cd apps/web && bunx vitest run --config src/lib/queries/vitest.config.ts src/lib/queries/email/graphql/thread.test.ts
    \cd apps/web && bunx vitest run --config src/lib/core/vitest.config.ts src/lib/service-clients/service-storage/graphql-soup-websocket.test.ts src/features/notifications/tests/notification-source.test.ts

test-browser-runtime:
    python3 -m unittest discover -s self-host/scripts -p 'test_web_assets.py'
    \cd apps/web && bunx vitest run --config src/lib/queries/vitest.config.ts src/lib/queries/agents/models.test.tsx src/lib/queries/agent-session/warm.test.tsx
    \cd apps/web && bunx vitest run --config src/lib/core/vitest.config.ts src/lib/core/hotkey/utils.test.ts

test-email-attachment-recovery:
    ruby .github/scripts/check-email-attachment-contract.rb

check *ARGS:
    #!/usr/bin/env bash
    set -uo pipefail
    cd {{ justfile_directory() }}

    base="${CHECK_BASE:-$(git merge-base HEAD origin/main 2>/dev/null || true)}"
    if [ -z "$base" ]; then
      echo "note: no merge-base with origin/main (shallow clone?); checking uncommitted changes only."
      echo "      Set CHECK_BASE=<ref> to widen."
    fi
    # A file moved without edits (R100) is not a change: renaming a directory
    # must not surface the legacy findings of every file in it.
    changed_since() { git diff -M --name-status "$1" | awk -F'\t' '$1 != "R100" { print $NF }'; }
    touched=$({ [ -n "$base" ] && changed_since "$base"; \
                changed_since HEAD; \
                git ls-files --others --exclude-standard; } | sort -u)
    # Deleted paths still count as a change (the repository rules can catch a
    # stale reference), but the per-file tools only see files that exist.
    if [ -z "$touched" ]; then echo "no changed files — nothing to check"; exit 0; fi
    changed=$(while IFS= read -r f; do [ -f "$f" ] && printf '%s\n' "$f"; done <<<"$touched")

    rs=$(grep -E '^(crates|services|tooling)/.*\.rs$' <<<"$changed" || true)
    manifests=$(grep -E '(^|/)Cargo\.toml$' <<<"$changed" || true)
    # Match the SDK and collaboration Biome configs: preserve generator output verbatim.
    js=$(grep -E '^(apps/(web|marketing)|packages|services/(analytics_proxy_service|ai_editing_service|lexical_service|websocket_service))/.*\.(ts|tsx)$' <<<"$changed" | grep -Ev '^packages/(sdk/generated|collaboration/src/sync-service/generated)/' || true)
    sg=$(grep -E '^(apps|crates|packages|services|tooling)/.*\.(rs|ts|tsx|plist)$' <<<"$changed" || true)

    fail=0
    if [ -n "$rs" ]; then
      echo "── cargo fmt (root workspace)"
      cargo fmt --check \
        || { echo "   fix: cargo fmt"; fail=1; }
    fi
    if [ -n "$rs$manifests" ]; then
      echo "── cargo shear (unused dependencies)"
      cargo shear \
        || { echo "   fix: cargo shear --fix, or list a side-effect dependency in [package.metadata.cargo-shear] ignored"; fail=1; }
    fi
    if [ -n "$js" ]; then
      # The SDK has its own Biome config and version. Running its files from
      # apps/web applies web formatting rules that contradict the SDK's formatter.
      # Absolute paths preserve literal path characters across both roots.
      js_paths=()
      web_paths=()
      sdk_paths=()
      while IFS= read -r f; do
        js_paths+=("$PWD/$f")
        if [[ "$f" == packages/sdk/* ]]; then
          sdk_paths+=("$PWD/$f")
        else
          web_paths+=("$PWD/$f")
        fi
      done <<<"$js"
      echo "── biome (changed JS/TS format + lint, same flags as CI)"
      if [ "${#web_paths[@]}" -gt 0 ]; then
        (\cd apps/web && bunx --bun @biomejs/biome ci --colors=off --no-errors-on-unmatched \
            --error-on-warnings "${web_paths[@]}") \
          || { echo "   fix: bun run fix, then re-check"; fail=1; }
      fi
      if [ "${#sdk_paths[@]}" -gt 0 ]; then
        if [ ! -x packages/sdk/node_modules/.bin/biome ]; then
          echo "   install SDK tooling: (\cd packages/sdk && bun install --frozen-lockfile)"
          fail=1
        else
          (\cd packages/sdk && ./node_modules/.bin/biome ci --colors=off --no-errors-on-unmatched \
              --error-on-warnings "${sdk_paths[@]}") \
            || { echo "   fix: (\cd packages/sdk && bun run format && bun run lint), then re-check"; fail=1; }
        fi
      fi
      # Only apps/web is linted --type-aware: tsgolint rejects apps/marketing's
      # tsconfig.
      ox_web_paths=()
      ox_other_paths=()
      while IFS= read -r f; do
        if [[ "$f" == apps/web/* ]]; then
          ox_web_paths+=("$PWD/$f")
        else
          ox_other_paths+=("$PWD/$f")
        fi
      done <<<"$js"
      # A generated-client-only web diff can be entirely ignored by oxlint.
      echo "── oxlint (docs/development/style-guide.md FE-12, FE-13, FE-78)"
      if [ "${#ox_web_paths[@]}" -gt 0 ]; then
        (\cd apps/web && ../../node_modules/.bin/oxlint --type-aware --no-error-on-unmatched-pattern "${ox_web_paths[@]}") \
          || { echo "   fix: resolve reported oxlint errors (FE-13 floating promises or FE-78 vitest rules)"; fail=1; }
      fi
      if [ "${#ox_other_paths[@]}" -gt 0 ]; then
        (\cd apps/web && ../../node_modules/.bin/oxlint --no-error-on-unmatched-pattern "${ox_other_paths[@]}") || fail=1
      fi
    fi
    if grep -qx 'static_assets/schema.graphql' <<<"$changed"; then
      echo "── GraphQL schema compatibility (docs/guides/add-graphql-field.md step 8)"
      cargo x graphql-schema-compat --base "${base:-origin/main}" || fail=1
    fi
    if [ -n "$sg" ]; then
      echo "── ast-grep code rules (rule ids map to docs/development/style-guide.md)"
      bunx --yes @ast-grep/cli@0.44.1 scan --report-style=short $sg || fail=1
    fi
    echo "── repository rules (checks/, whole repo)"
    python3 checks/run.py || fail=1
    echo "── PII scan (added lines vs merge-base)"
    python3 tooling/pii/scan.py --changed --skip-gitleaks || fail=1
    if grep -q '^tooling/pii/' <<<"$changed"; then
      echo "── PII scanner tests"
      ( \cd tooling/pii && python3 -m unittest test_scan.py ) || fail=1
    fi
    if [ "{{ ARGS }}" = "full" ]; then
      if [ -n "$js" ]; then
        echo "── tsc (apps/web)"
        bun run check || fail=1
      fi
      if [ -n "$rs" ]; then
        echo "── clippy (root workspace)"
        (RUSTFLAGS="-Dwarnings -Dclippy::disallowed_methods" \
            RUSTDOCFLAGS=-Dwarnings SQLX_OFFLINE=true cargo clippy --workspace --all-features \
            --exclude sync_service && \
         RUSTFLAGS="-Dwarnings -Dclippy::disallowed_methods" \
            RUSTDOCFLAGS=-Dwarnings SQLX_OFFLINE=true cargo clippy -p sync_service -- \
            -A clippy::unnecessary_map_or -A clippy::collapsible_if) || fail=1
      fi
    fi

    echo
    if [ "$fail" -ne 0 ]; then echo "FAIL"; exit 1; fi
    echo "OK"

#   just pr-privacy                                  commits since origin/main
#   PR_TITLE="fix(x): ..." just pr-privacy body.md   plus the PR title and body
#
# The same script CI's PR Privacy Check runs; the rule is the Privacy section
# of .agents/skills/git/SKILL.md.
# Scan branch commits (and a PR title and body) for personal or support details.
pr-privacy BODY="":
    @cd {{ justfile_directory() }} && PR_BODY_FILE="{{ BODY }}" \
      bash tooling/xtask/crates/xtask_workflows/src/workflows/scripts/pr_privacy_check.sh
