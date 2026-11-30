<#
.SYNOPSIS
    Builds and verifies the formal Macro Windows 7 SP1 x64 desktop client.
.DESCRIPTION
    1. Builds the shared official `apps/web` frontend via `vite.win7.config.ts` targeting
       WebView2 109 (`chrome109`) with injected ES2023+/CSS `oklch`/`color-mix` compatibility
       and self-host feature parity (`https://chat.chnprints.com`).
    2. Compiles and unit-tests the isolated `src-tauri-win7` wrapper around official `src-tauri`
       (`MacroWin7.exe`, static VC/UCRT `+crt-static`, PE Subsystem `6.01`, COFF `win7_shims.lib`).
    3. Verifies the built frontend bundle and `MacroWin7.exe` PE64 import table via `check_win7_compat.py`.
    4. Packages the Simplified Chinese NSIS installer (`Macro-windows7-x64-setup.exe`) and
       outputs `SHA256SUMS.txt`, `BUILD_REPORT.json`, and `win7-compat-report.json`.
#>

[CmdletBinding()]
param (
    [string]$AppEnv = "production"
)

$ErrorActionPreference = "Stop"

$scriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$moduleDir = (Resolve-Path (Join-Path $scriptDir "..")).Path
$repoRoot = (Resolve-Path (Join-Path $moduleDir "..\..\..")).Path
$webDir = Join-Path $repoRoot "apps\web"
$wrapperDir = Join-Path $moduleDir "src-tauri-win7"
$distDir = Join-Path $moduleDir "dist"
$vendorDir = Join-Path $moduleDir "vendor"
$targetDir = Join-Path $moduleDir "target"
$lockPath = Join-Path $moduleDir "deps-lock.json"

$depsLock = Get-Content -Raw -Path $lockPath -Encoding UTF8 | ConvertFrom-Json
$pkgJson = Get-Content -Raw -Path (Join-Path $webDir "package.json") -Encoding UTF8 | ConvertFrom-Json
$appVersion = $pkgJson.version
$backendOrigin = $depsLock.app.backend_origin

if (Test-Path $distDir) { Remove-Item -Recurse -Force $distDir }
New-Item -ItemType Directory -Path $distDir -Force | Out-Null
New-Item -ItemType Directory -Path $vendorDir -Force | Out-Null
New-Item -ItemType Directory -Path $targetDir -Force | Out-Null

Write-Host "=========================================================" -ForegroundColor Cyan
Write-Host " Macro (Windows 7 SP1 x64) Formal Client Build" -ForegroundColor Cyan
Write-Host "=========================================================" -ForegroundColor Cyan
Write-Host "Repository Root: $repoRoot"
Write-Host "Module Root:     $moduleDir"
Write-Host "App Identifier:  $($depsLock.app.id)"
Write-Host "Backend Origin:  $backendOrigin"
Write-Host ""

# 1. Build shared official `apps/web` frontend with WebView2 109 configuration
Write-Host "[1/5] Building shared official apps/web bundle for WebView2 109..." -ForegroundColor Yellow
Push-Location $webDir
try {
    $env:VITE_LOCAL_BACKEND_ORIGIN = $backendOrigin
    $env:VITE_LOCAL_SERVERS = "ALL"
    $env:NODE_ENV = "production"
    $env:MODE = "production"

    # Full self-host feature parity matching official Windows client (`packages/fork/windows-desktop/build.ps1`)
    $env:VITE_ENABLE_INBOX_RESYNC = "true"
    $env:VITE_ENABLE_INBOX_SYNC_STATUS = "true"
    $env:VITE_ENABLE_EMAIL_SIGNATURES = "true"
    $env:VITE_ENABLE_MULTI_INBOX = "true"
    $env:VITE_ENABLE_EMAIL_SCHEDULED_SEND = "true"
    $env:VITE_ENABLE_SIDEBAR_NEXT = "true"
    $env:VITE_ENABLE_NEW_APP_VIEWS = "true"
    $env:VITE_ENABLE_CALENDAR_UI = "true"
    $env:VITE_ENABLE_CALENDAR_SEARCH_UI = "true"
    $env:VITE_ENABLE_CALENDAR_TEAM_OOO = "true"
    $env:VITE_ENABLE_REMINDERS = "true"
    $env:VITE_ENABLE_HOME_VIEW = "true"
    $env:VITE_ENABLE_HOME_RECOMMENDATIONS = "true"
    $env:VITE_ENABLE_ACTIVITY_FEED = "true"
    $env:VITE_ENABLE_RECENT_VIEW = "true"
    $env:VITE_ENABLE_TAG_TEAM_SHARING = "true"
    $env:VITE_ENABLE_AGENTS = "true"
    $env:VITE_ENABLE_CODEX_AGENTS = "true"
    $env:VITE_ENABLE_DOCS_COLLAB = "true"
    $env:VITE_ENABLE_CRM = "true"
    $env:VITE_ENABLE_SNIPPETS = "true"
    $env:VITE_ENABLE_NOTIFICATION_SETTINGS = "true"
    $env:VITE_ENABLE_SOUP_FILTER_PERSISTENCE = "true"
    $env:VITE_ENABLE_MARKDOWN_LIVE_COLLABORATION = "true"
    $env:VITE_ENABLE_PROJECT_SHARING = "true"
    $env:VITE_ENABLE_MARKDOWN_AI_GENERATE = "true"
    $env:VITE_ENABLE_DOCUMENT_MENTION_NOTIFICATIONS = "true"
    $env:VITE_ENABLE_HISTORY_COMPONENT = "true"
    $env:VITE_ENABLE_GIT_BLAME = "true"
    $env:VITE_ENABLE_DIRECT_ATTACHMENT_DOWNLOAD = "true"
    $env:VITE_ENABLE_ENTITY_ACTIVITY_SECTION = "true"
    $env:VITE_ENABLE_SOUP_GROUP_BY = "true"
    $env:VITE_ENABLE_TASK_DUPLICATES = "true"
    $env:VITE_ENABLE_MARKDOWN_COMMENTS = "true"
    $env:VITE_ENABLE_REFERENCES_MODAL = "true"
    $env:VITE_ENABLE_MENTION_TRACKING = "true"
    $env:VITE_ENABLE_MARKDOWN_DIFF = "true"
    $env:VITE_ENABLE_MARKDOWN_SIDE_PANEL = "true"
    $env:VITE_ENABLE_UNIFIED_LIST_AI_INPUT = "true"
    $env:VITE_ENABLE_CHAT_CHANNEL_ATTACHMENT = "true"
    $env:VITE_ENABLE_CURSOR_AGENTS = "true"
    $env:VITE_ENABLE_PR_DISCUSSION_INPUT = "true"
    $env:VITE_ENABLE_CALENDAR_PROMPT_WEB = "true"
    $env:VITE_ENABLE_MARKDOWN_SEARCH_TEXT = "true"
    $env:VITE_ENABLE_NEW_PRICING = "true"
    $env:VITE_ENABLE_ONBOARDING_V4 = "true"
    $env:VITE_ENABLE_COGNITION = "true"
    $env:VITE_ENABLE_SCHEDULED_ACTIONS = "true"
    $env:VITE_ENABLE_CAROUSEL_CREATE_MENU = "true"
    $env:VITE_ENABLE_GANTT = "true"
    $env:VITE_ENABLE_CRM_ACTIVITY = "true"
    $env:VITE_ENABLE_DATABASES = "true"
    $env:VITE_ENABLE_FORMS = "true"
    $env:VITE_ENABLE_SPREADSHEETS = "true"
    $env:VITE_ENABLE_CHANNEL_TAGS = "true"

    $env:NODE_OPTIONS = "--max-old-space-size=8192"
    $win7ViteConfig = Join-Path $moduleDir "vite.win7.config.mts"
    bunx vite build -c $win7ViteConfig
    if ($LASTEXITCODE -ne 0) {
        throw "Frontend build for WebView2 109 failed with exit code $LASTEXITCODE"
    }
    bun run postbuild:semver
    if ($LASTEXITCODE -ne 0) { throw "postbuild:semver failed" }
    bun run postbuild:bundle-manifest
    if ($LASTEXITCODE -ne 0) { throw "postbuild:bundle-manifest failed" }

    # Match official `build-tauri`: strip source maps and web-hosted tutorial videos from native bundle
    Get-ChildItem -Path (Join-Path $webDir "dist") -Recurse -File -Filter "*.map" -ErrorAction SilentlyContinue | Remove-Item -Force
    $webHostedDir = Join-Path $webDir "dist\web-hosted"
    if (Test-Path $webHostedDir) {
        Remove-Item -Recurse -Force $webHostedDir
    }
} finally {
    Pop-Location
}

$frontendDist = Join-Path $webDir "dist"

# 2. Run Rust unit tests & build isolated Tauri Win7 host (`MacroWin7.exe`)
Write-Host "[2/5] Running Rust unit tests & compiling MacroWin7.exe (static CRT + Win7 shims)..." -ForegroundColor Yellow
$env:MACRO_TAURI_APP_ENV = $AppEnv
$env:MACRO_WEB_ORIGIN = $backendOrigin
$env:MACRO_BUNDLE_UPDATE_BASE_URL = "$backendOrigin/api/bundle-update-disabled"
$env:TAURI_CONFIG = Get-Content -Raw -Path (Join-Path $moduleDir "tauri.win7.conf.json") -Encoding UTF8
$env:CARGO_TARGET_DIR = $targetDir
$env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS = "-C target-feature=+crt-static"
$env:AWS_LC_SYS_STATIC = "1"

Push-Location $wrapperDir
try {
    cargo update -w
    if ($LASTEXITCODE -ne 0) {
        throw "Failed to sync workspace lockfile for macro-desktop-win7"
    }

    cargo test --bin MacroWin7 --target x86_64-pc-windows-msvc
    if ($LASTEXITCODE -ne 0) {
        throw "Rust Win7 host unit tests failed"
    }

    cargo build --release --bin MacroWin7 --features custom-protocol --target x86_64-pc-windows-msvc
    if ($LASTEXITCODE -ne 0) {
        throw "Cargo release build for MacroWin7.exe failed"
    }
} finally {
    Pop-Location
}

$builtExe = Join-Path $targetDir "x86_64-pc-windows-msvc\release\MacroWin7.exe"
if (!(Test-Path $builtExe)) {
    throw "Expected compiled executable not found at $builtExe"
}

$stageDir = Join-Path $vendorDir "stage"
if (Test-Path $stageDir) { Remove-Item -Recurse -Force $stageDir }
New-Item -ItemType Directory -Path $stageDir -Force | Out-Null
Copy-Item -Path $builtExe -Destination (Join-Path $stageDir "MacroWin7.exe") -Force
Copy-Item -Path $lockPath -Destination (Join-Path $stageDir "deps-lock.json") -Force

# 3. Verify PE64 import table, static CRT, Subsystem 6.01, and WebView2 109 frontend bundle
Write-Host "[3/5] Running strict PE64 & WebView2 109 compatibility verification..." -ForegroundColor Yellow
$compatReportPath = Join-Path $distDir "win7-compat-report.json"
python "$scriptDir\check_win7_compat.py" `
    --module-root $moduleDir `
    --dist-dir $frontendDist `
    --pe (Join-Path $stageDir "MacroWin7.exe") `
    --report-out $compatReportPath
if ($LASTEXITCODE -ne 0) {
    throw "Win7 static PE64 / WebView2 109 compatibility check FAILED"
}

Write-Host "[4/5] Running Python contract & isolation tests..." -ForegroundColor Yellow
python -m unittest discover -s (Join-Path $moduleDir "tests") -p "test_*.py" -v
if ($LASTEXITCODE -ne 0) {
    throw "Python isolation & compatibility test suite FAILED"
}

# 4. Package formal Simplified Chinese NSIS installer
Write-Host "[5/5] Building Simplified Chinese NSIS installer & reports..." -ForegroundColor Yellow
$makensis = Get-Command makensis.exe -ErrorAction SilentlyContinue
if ($makensis) {
    $makensisPath = $makensis.Source
} else {
    $fallbackNsis = "${env:ProgramFiles(x86)}\NSIS\makensis.exe"
    if (Test-Path $fallbackNsis) {
        $makensisPath = $fallbackNsis
    } else {
        throw "makensis.exe not found"
    }
}

$setupName = "Macro-windows7-x64-setup.exe"
$setupOut = Join-Path $distDir $setupName
$iconPath = Join-Path $repoRoot "apps\web\tauri\src-tauri\icons\icon.ico"
$nsiScript = Join-Path $moduleDir "installer\macro-win7.nsi"

& $makensisPath "/INPUTCHARSET" "UTF8" "/DAPP_VERSION=$appVersion" "/DSTAGE_DIR=$stageDir" "/DOUT_SETUP_PATH=$setupOut" "/DICON_PATH=$iconPath" $nsiScript
if ($LASTEXITCODE -ne 0 -or !(Test-Path $setupOut)) {
    throw "NSIS installer packaging failed"
}

Copy-Item -Path (Join-Path $stageDir "MacroWin7.exe") -Destination (Join-Path $distDir "MacroWin7.exe") -Force

$gitSha = (git rev-parse HEAD 2>$null)
if ($gitSha) { $gitSha = $gitSha.Trim() } else { $gitSha = "unknown" }
$rustcVer = (rustc --version) -join ""
$bunVer = (bun --version) -join ""
$nsisVer = (& $makensisPath /VERSION) -join ""

$exeSha = (Get-FileHash -Path (Join-Path $distDir "MacroWin7.exe") -Algorithm SHA256).Hash.ToLowerInvariant()
$setupSha = (Get-FileHash -Path $setupOut -Algorithm SHA256).Hash.ToLowerInvariant()
$compatReportObj = Get-Content -Raw -Path $compatReportPath -Encoding UTF8 | ConvertFrom-Json

$buildReport = [ordered]@{
    product = "Macro (Windows 7)"
    app_id = $depsLock.app.id
    version = $appVersion
    git_commit = $gitSha
    baseline_main_sha = $depsLock.baseline_main_sha
    poc_reference_sha = $depsLock.poc_reference_sha
    target_platform = $depsLock.target_os
    backend_origin = $backendOrigin
    isolated_protocol = "$($depsLock.app.protocol_scheme)://"
    isolated_install_dir = $depsLock.app.install_dir
    isolated_data_dir = "$($depsLock.app.data_root)\<Windows User SID>"
    auto_update_enabled = $false
    tls_strict_verification = $true
    toolchain = [ordered]@{
        rustc = $rustcVer
        bun = $bunVer
        nsis = $nsisVer
        crt_linkage = "static (+crt-static, /NODEFAULTLIB:msvcrt.lib)"
        pe_subsystem = "WINDOWS,6.01"
    }
    artifacts = [ordered]@{
        installer = [ordered]@{
            filename = $setupName
            sha256 = $setupSha
            size_bytes = (Get-Item $setupOut).Length
        }
        executable = [ordered]@{
            filename = "MacroWin7.exe"
            sha256 = $exeSha
            size_bytes = (Get-Item (Join-Path $distDir "MacroWin7.exe")).Length
            imported_dlls = $compatReportObj.pe_binaries[0].imported_dlls
            os_version = $compatReportObj.pe_binaries[0].os_version
            subsystem_version = $compatReportObj.pe_binaries[0].subsystem_version
        }
    }
    win7_sp1_vm_acceptance_status = "pending_clean_win7_sp1_vm_verification"
}
$buildReport | ConvertTo-Json -Depth 8 | Set-Content -Path (Join-Path $distDir "BUILD_REPORT.json") -Encoding UTF8

$checksums = @()
Get-ChildItem -Path $distDir -File | Sort-Object Name | ForEach-Object {
    if ($_.Name -ne "SHA256SUMS.txt") {
        $h = (Get-FileHash -Path $_.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
        $checksums += "$h  $($_.Name)"
    }
}
$checksums | Set-Content -Path (Join-Path $distDir "SHA256SUMS.txt") -Encoding UTF8

Write-Host ""
Write-Host "Formal Windows 7 Client Build & Static Verification Succeeded!" -ForegroundColor Green
