#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
MODULE_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"

echo "==> Running Win7 SP1 x64 & Chromium 109 static checks..."
python3 "$SCRIPT_DIR/check_win7_compat.py" --module-root "$MODULE_DIR"

echo "==> Running Python isolation & compatibility contract tests..."
python3 -m unittest discover -s "$MODULE_DIR/tests" -p 'test_*.py' -v

echo "==> Running Rust 1.77.2 unit tests..."
(
  \cd "$MODULE_DIR"
  CARGO_TARGET_DIR="$MODULE_DIR/target" rustup run 1.77.2 cargo test --locked
  if command -v cargo-xwin >/dev/null 2>&1; then
    echo "==> Cross-compiling Win7 SP1 x64 release binary via cargo-xwin + Rust 1.77.2..."
    CARGO_TARGET_DIR="$MODULE_DIR/target" rustup run 1.77.2 cargo xwin build --release --target x86_64-pc-windows-msvc --locked
    python3 "$SCRIPT_DIR/check_win7_compat.py" \
      --module-root "$MODULE_DIR" \
      --pe "$MODULE_DIR/target/x86_64-pc-windows-msvc/release/MacroWin7Preview.exe"
  fi
)

echo "==> Local verification passed."
