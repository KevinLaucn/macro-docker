#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
MODULE_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"

echo "==> Running Win7 SP1 x64 & Chromium 109 static checks (no local build)..."
python3 "$SCRIPT_DIR/check_win7_compat.py" --module-root "$MODULE_DIR"

echo "==> Running Python isolation & compatibility contract tests..."
python3 -m unittest discover -s "$MODULE_DIR/tests" -p 'test_*.py' -v

echo "==> Static checks passed. Build runs exclusively on GitHub Actions Windows runner."
