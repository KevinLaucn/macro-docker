#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
MODULE_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"

echo "==> Running formal Win7 SP1 x64 & WebView2 109 module contract checks (no local build)..."
python3 "$SCRIPT_DIR/check_win7_compat.py" --module-root "$MODULE_DIR"

echo "==> Running Python compatibility, polyfill, and isolation tests..."
python3 -m unittest discover -s "$MODULE_DIR/tests" -p 'test_*.py' -v

echo "==> Static checks passed. Native & frontend builds run on GitHub Actions Windows runner."
