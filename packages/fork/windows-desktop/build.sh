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
CONFIG_PATH="$SCRIPT_DIR/tauri.windows.conf.json"

mkdir -p "$DIST_DIR" "$TARGET_DIR"

echo "================================================="
echo " Macro Windows 10 x64 Client Build Wrapper"
echo " Target:     x86_64-pc-windows-msvc"
echo " Isolated:   $TARGET_DIR"
echo " Output:     $DIST_DIR"
echo " Config:     $CONFIG_PATH"
echo " Backend:    https://chat.chnprints.com"
echo "================================================="

# Build web frontend dist with self-host configuration
echo "Building web frontend dist for self-host..."
(
  cd "$WEB_DIR"
  export VITE_LOCAL_BACKEND_ORIGIN="https://chat.chnprints.com"
  export VITE_LOCAL_SERVERS="ALL"
  export NODE_ENV="production"
  export MODE="production"
  bun run build
)

export MACRO_TAURI_APP_ENV="production"
export MACRO_WEB_ORIGIN="https://chat.chnprints.com"
export MACRO_BUNDLE_UPDATE_BASE_URL="https://chat.chnprints.com/api/bundle-update-disabled"
export CARGO_TARGET_DIR="$TARGET_DIR"

if command -v bunx >/dev/null 2>&1; then
  echo "Compiling via Tauri CLI..."
  (cd "$TAURI_DIR" && bunx @tauri-apps/cli@2 build --target x86_64-pc-windows-msvc --config "$CONFIG_PATH" --bundles nsis)
elif command -v cargo-xwin >/dev/null 2>&1; then
  echo "Compiling via cargo-xwin..."
  (cd "$TAURI_DIR" && cargo xwin build --release --target x86_64-pc-windows-msvc --bin app)
else
  echo "Compiling via standard cargo..."
  (cd "$TAURI_DIR" && cargo build --release --target x86_64-pc-windows-msvc --bin app)
fi

BUILT_EXE="$TARGET_DIR/x86_64-pc-windows-msvc/release/app.exe"
if [[ ! -f "$BUILT_EXE" && -f "$TAURI_DIR/target/x86_64-pc-windows-msvc/release/app.exe" ]]; then
  BUILT_EXE="$TAURI_DIR/target/x86_64-pc-windows-msvc/release/app.exe"
fi

OUT_EXE="$DIST_DIR/Macro.exe"

if [[ -f "$BUILT_EXE" ]]; then
  cp "$BUILT_EXE" "$OUT_EXE"
fi

# Locate NSIS setup installer if present
NSIS_DIR="$TARGET_DIR/x86_64-pc-windows-msvc/release/bundle/nsis"
if [[ ! -d "$NSIS_DIR" && -d "$TAURI_DIR/target/x86_64-pc-windows-msvc/release/bundle/nsis" ]]; then
  NSIS_DIR="$TAURI_DIR/target/x86_64-pc-windows-msvc/release/bundle/nsis"
fi

if [[ -d "$NSIS_DIR" ]]; then
  for setup in "$NSIS_DIR"/*.exe; do
    if [[ -f "$setup" ]]; then
      cp "$setup" "$DIST_DIR/Macro-windows-x64-setup.exe"
      echo "Staged NSIS setup installer: $DIST_DIR/Macro-windows-x64-setup.exe"
      break
    fi
  done
fi

(
  cd "$DIST_DIR"
  shasum -a 256 *.exe > SHA256SUMS.txt
)

echo "================================================="
echo " Windows Desktop Build Succeeded!"
echo " Artifacts in: $DIST_DIR"
cat "$DIST_DIR/SHA256SUMS.txt"
echo "================================================="
