#!/usr/bin/env bash
set -euo pipefail

# Standalone build wrapper for Windows 10 x64 desktop client experiment.
# Can be run on Linux/macOS with cargo-xwin or in MSYS2/Git-Bash on Windows.

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/../../.." && pwd)"
DIST_DIR="$SCRIPT_DIR/dist"
TARGET_DIR="$SCRIPT_DIR/target"
WEB_DIR="$REPO_ROOT/apps/web"
TAURI_DIR="$REPO_ROOT/apps/web/tauri/src-tauri"

mkdir -p "$DIST_DIR" "$TARGET_DIR"

echo "================================================="
echo " Macro Windows 10 x64 Client Build Wrapper"
echo " Target:     x86_64-pc-windows-msvc"
echo " Isolated:   $TARGET_DIR"
echo " Output:     $DIST_DIR"
echo "================================================="

# Ensure frontend assets exist
if [[ ! -f "$WEB_DIR/dist/bundle-manifest.json" ]]; then
  echo "Building web frontend dist..."
  (cd "$WEB_DIR" && bun run build)
else
  echo "Reusing existing frontend dist at $WEB_DIR/dist"
fi

export MACRO_TAURI_APP_ENV="production"
export CARGO_TARGET_DIR="$TARGET_DIR"

if command -v cargo-xwin >/dev/null 2>&1; then
  echo "Compiling via cargo-xwin..."
  (cd "$TAURI_DIR" && cargo xwin build --release --target x86_64-pc-windows-msvc --bin app)
else
  echo "Compiling via standard cargo..."
  (cd "$TAURI_DIR" && cargo build --release --target x86_64-pc-windows-msvc --bin app)
fi

BUILT_EXE="$TARGET_DIR/x86_64-pc-windows-msvc/release/app.exe"
OUT_EXE="$DIST_DIR/Macro.exe"

if [[ -f "$BUILT_EXE" ]]; then
  cp "$BUILT_EXE" "$OUT_EXE"
  shasum -a 256 "$OUT_EXE" > "$DIST_DIR/SHA256SUMS"
  echo "Build successful: $OUT_EXE"
  cat "$DIST_DIR/SHA256SUMS"
else
  echo "Error: $BUILT_EXE not found" >&2
  exit 1
fi
