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

  # Self-host feature flag overrides (aligning with self-host env-config)
  export VITE_ENABLE_INBOX_RESYNC="true"
  export VITE_ENABLE_INBOX_SYNC_STATUS="true"
  export VITE_ENABLE_EMAIL_SIGNATURES="true"
  export VITE_ENABLE_MULTI_INBOX="true"
  export VITE_ENABLE_EMAIL_SCHEDULED_SEND="true"
  export VITE_ENABLE_SIDEBAR_NEXT="true"
  export VITE_ENABLE_NEW_APP_VIEWS="true"
  export VITE_ENABLE_CALENDAR_UI="true"
  export VITE_ENABLE_CALENDAR_SEARCH_UI="true"
  export VITE_ENABLE_CALENDAR_TEAM_OOO="true"
  export VITE_ENABLE_REMINDERS="true"
  export VITE_ENABLE_HOME_VIEW="true"
  export VITE_ENABLE_HOME_RECOMMENDATIONS="true"
  export VITE_ENABLE_ACTIVITY_FEED="true"
  export VITE_ENABLE_RECENT_VIEW="true"
  export VITE_ENABLE_TAG_TEAM_SHARING="true"
  export VITE_ENABLE_AGENTS="true"
  export VITE_ENABLE_CODEX_AGENTS="true"
  export VITE_ENABLE_DOCS_COLLAB="true"
  export VITE_ENABLE_CRM="true"
  export VITE_ENABLE_SNIPPETS="true"
  export VITE_ENABLE_NOTIFICATION_SETTINGS="true"
  export VITE_ENABLE_SOUP_FILTER_PERSISTENCE="true"
  export VITE_ENABLE_MARKDOWN_LIVE_COLLABORATION="true"
  export VITE_ENABLE_PROJECT_SHARING="true"
  export VITE_ENABLE_MARKDOWN_AI_GENERATE="true"
  export VITE_ENABLE_DOCUMENT_MENTION_NOTIFICATIONS="true"
  export VITE_ENABLE_HISTORY_COMPONENT="true"
  export VITE_ENABLE_GIT_BLAME="true"
  export VITE_ENABLE_DIRECT_ATTACHMENT_DOWNLOAD="true"
  export VITE_ENABLE_ENTITY_ACTIVITY_SECTION="true"
  export VITE_ENABLE_SOUP_GROUP_BY="true"
  export VITE_ENABLE_TASK_DUPLICATES="true"
  export VITE_ENABLE_MARKDOWN_COMMENTS="true"
  export VITE_ENABLE_REFERENCES_MODAL="true"
  export VITE_ENABLE_MENTION_TRACKING="true"
  export VITE_ENABLE_MARKDOWN_DIFF="true"
  export VITE_ENABLE_MARKDOWN_SIDE_PANEL="true"
  export VITE_ENABLE_UNIFIED_LIST_AI_INPUT="true"
  export VITE_ENABLE_CHAT_CHANNEL_ATTACHMENT="true"
  export VITE_ENABLE_CURSOR_AGENTS="true"
  export VITE_ENABLE_PR_DISCUSSION_INPUT="true"
  export VITE_ENABLE_CALENDAR_PROMPT_WEB="true"
  export VITE_ENABLE_MARKDOWN_SEARCH_TEXT="true"
  export VITE_ENABLE_NEW_PRICING="true"
  export VITE_ENABLE_ONBOARDING_V4="true"
  export VITE_ENABLE_COGNITION="true"
  export VITE_ENABLE_SCHEDULED_ACTIONS="true"
  export VITE_ENABLE_CAROUSEL_CREATE_MENU="true"
  export VITE_ENABLE_GANTT="true"
  export VITE_ENABLE_CRM_ACTIVITY="true"
  export VITE_ENABLE_DATABASES="true"
  export VITE_ENABLE_FORMS="true"
  export VITE_ENABLE_SPREADSHEETS="true"
  export VITE_ENABLE_CHANNEL_TAGS="true"

  bun run build

  # Record provenance metadata
  cat <<EOF > "$WEB_DIR/dist/selfhost-build-meta.json"
{
  "backendOrigin": "https://chat.chnprints.com",
  "timestamp": "$(date -u +%Y-%m-%dT%H:%M:%SZ)",
  "features": "selfhost"
}
EOF
)

export MACRO_TAURI_APP_ENV="production"
export MACRO_WEB_ORIGIN="https://chat.chnprints.com"
export MACRO_BUNDLE_UPDATE_BASE_URL="https://chat.chnprints.com/api/bundle-update-disabled"
export CARGO_TARGET_DIR="$TARGET_DIR"

# Prioritize cargo-xwin for cross-compilation on macOS/Linux
if command -v cargo-xwin >/dev/null 2>&1; then
  if command -v bunx >/dev/null 2>&1; then
    echo "Compiling via Tauri CLI with cargo-xwin runner..."
    (cd "$TAURI_DIR" && bunx @tauri-apps/cli@2 build --runner cargo-xwin --target x86_64-pc-windows-msvc --config "$CONFIG_PATH" --bundles nsis) || {
      echo "Tauri CLI bundle failed, falling back to direct cargo-xwin..."
      (cd "$TAURI_DIR" && cargo xwin build --release --target x86_64-pc-windows-msvc --bin app)
    }
  else
    echo "Compiling via cargo-xwin..."
    (cd "$TAURI_DIR" && cargo xwin build --release --target x86_64-pc-windows-msvc --bin app)
  fi
elif command -v bunx >/dev/null 2>&1; then
  echo "Compiling via Tauri CLI..."
  (cd "$TAURI_DIR" && bunx @tauri-apps/cli@2 build --target x86_64-pc-windows-msvc --config "$CONFIG_PATH" --bundles nsis)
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
