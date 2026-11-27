<#
.SYNOPSIS
    Builds the decoupled Windows 10 x64 desktop client for Macro.
.DESCRIPTION
    Standalone build script for the Windows desktop experiment.
    All outputs and caches are strictly isolated under packages/fork/windows-desktop/.
    Official configurations and existing build artifacts are never modified.
#>

[CmdletBinding()]
param (
    [switch]$SkipFrontend = $false,
    [string]$AppEnv = "production"
)

$ErrorActionPreference = "Stop"

$scriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$repoRoot = (Resolve-Path "$scriptDir/../../..").Path
$distDir = Join-Path $scriptDir "dist"
$targetDir = Join-Path $scriptDir "target"
$webDir = Join-Path $repoRoot "apps/web"
$tauriDir = Join-Path $repoRoot "apps/web/tauri/src-tauri"
$configPath = (Resolve-Path (Join-Path $scriptDir "tauri.windows.conf.json")).Path

Write-Host "=================================================" -ForegroundColor Cyan
Write-Host " Macro Windows 10 x64 Desktop Client Build" -ForegroundColor Cyan
Write-Host "=================================================" -ForegroundColor Cyan
Write-Host "Repository root: $repoRoot"
Write-Host "Isolated Target: $targetDir"
Write-Host "Output Dist:     $distDir"
Write-Host "Config Path:     $configPath"
Write-Host "Target Server:   https://chat.chnprints.com"
Write-Host ""

# 1. Ensure target directories
if (!(Test-Path $distDir)) {
    New-Item -ItemType Directory -Path $distDir -Force | Out-Null
}
if (!(Test-Path $targetDir)) {
    New-Item -ItemType Directory -Path $targetDir -Force | Out-Null
}

# 2. Check Rust toolchain & target
Write-Host "[1/4] Checking Rust environment..." -ForegroundColor Yellow
$rustcOutput = rustc --version 2>&1
if ($LASTEXITCODE -ne 0) {
    Write-Error "rustc is not installed or not in PATH."
}
Write-Host "  Found $rustcOutput"

$installedTargets = rustup target list --installed
if ($installedTargets -notcontains "x86_64-pc-windows-msvc") {
    Write-Host "  Adding target x86_64-pc-windows-msvc via rustup..." -ForegroundColor Yellow
    rustup target add x86_64-pc-windows-msvc
}

# 3. Build frontend assets with self-host configuration
Write-Host "[2/4] Building frontend assets for self-host environment..." -ForegroundColor Yellow
$frontendDist = Join-Path $webDir "dist"
$manifestPath = Join-Path $frontendDist "bundle-manifest.json"

if (-not $SkipFrontend) {
    Write-Host "  Building web app bundle with VITE_LOCAL_BACKEND_ORIGIN=https://chat.chnprints.com..." -ForegroundColor Yellow
    Push-Location $webDir
    try {
        $env:VITE_LOCAL_BACKEND_ORIGIN = "https://chat.chnprints.com"
        $env:VITE_LOCAL_SERVERS = "ALL"
        $env:NODE_ENV = "production"
        $env:MODE = "production"

        if (Get-Command "bun" -ErrorAction SilentlyContinue) {
            bun run build
        } elseif (Get-Command "pnpm" -ErrorAction SilentlyContinue) {
            pnpm run build
        } else {
            npm run build
        }
        if ($LASTEXITCODE -ne 0) {
            Write-Error "Frontend build failed with exit code $LASTEXITCODE"
        }
    } finally {
        Pop-Location
    }
} else {
    Write-Host "  Reusing existing frontend distribution at $frontendDist"
}

if (!(Test-Path $manifestPath)) {
    Write-Error "Frontend bundle manifest not found at $manifestPath"
}

# 4. Compile Rust/Tauri native binary and NSIS bundle
Write-Host "[3/4] Compiling native Windows binary and NSIS bundle (x86_64-pc-windows-msvc)..." -ForegroundColor Yellow

$env:MACRO_TAURI_APP_ENV = $AppEnv
$env:MACRO_WEB_ORIGIN = "https://chat.chnprints.com"
$env:MACRO_BUNDLE_UPDATE_BASE_URL = "https://chat.chnprints.com/api/bundle-update-disabled"
$env:CARGO_TARGET_DIR = $targetDir

Push-Location $tauriDir
try {
    Write-Host "  Executing Tauri CLI build with config override: $configPath" -ForegroundColor Yellow
    bunx @tauri-apps/cli@2 build --target x86_64-pc-windows-msvc --config $configPath --bundles nsis
    if ($LASTEXITCODE -ne 0) {
        Write-Error "Tauri build failed with exit code $LASTEXITCODE"
    }
} finally {
    Pop-Location
}

# 5. Stage and package release output
Write-Host "[4/4] Packaging outputs into isolated directory..." -ForegroundColor Yellow

# Locate built binary
$builtExe = Join-Path $targetDir "x86_64-pc-windows-msvc\release\app.exe"
if (!(Test-Path $builtExe)) {
    # Fallback to local target directory if not using targetDir env
    $builtExe = Join-Path $tauriDir "target\x86_64-pc-windows-msvc\release\app.exe"
}

if (!(Test-Path $builtExe)) {
    Write-Error "Built executable not found at $builtExe"
}

$outExe = Join-Path $distDir "Macro.exe"
Copy-Item -Path $builtExe -Destination $outExe -Force

# Locate NSIS setup installer
$nsisDir = Join-Path $targetDir "x86_64-pc-windows-msvc\release\bundle\nsis"
if (!(Test-Path $nsisDir)) {
    $nsisDir = Join-Path $tauriDir "target\x86_64-pc-windows-msvc\release\bundle\nsis"
}

$setupFiles = Get-ChildItem -Path $nsisDir -Filter "*.exe" -ErrorAction SilentlyContinue | Where-Object { $_.Name -like "*setup*.exe" -or $_.Name -like "*x64*.exe" }
$outSetup = $null

if ($setupFiles -and $setupFiles.Count -gt 0) {
    $srcSetup = $setupFiles[0].FullName
    $outSetup = Join-Path $distDir "Macro-windows-x64-setup.exe"
    Copy-Item -Path $srcSetup -Destination $outSetup -Force
    Write-Host "  Found NSIS Installer: $srcSetup -> $outSetup"
} else {
    Write-Error "Build verification failed: No NSIS installer (*setup*.exe or *x64*.exe) found in $nsisDir"
}

# Generate SHA256 checksums
$checksums = @()
$distFiles = Get-ChildItem -Path $distDir -Filter "*.exe"
foreach ($file in $distFiles) {
    $hash = (Get-FileHash -Algorithm SHA256 -Path $file.FullName).Hash
    $checksums += "$hash  $($file.Name)"
    $sizeMb = [math]::Round($file.Length / 1MB, 2)
    Write-Host "  Artifact: $($file.Name) ($sizeMb MB, SHA256: $hash)"
}

$checksumsPath = Join-Path $distDir "SHA256SUMS.txt"
$checksums | Out-File -FilePath $checksumsPath -Encoding utf8

$gitCommit = git rev-parse HEAD 2>$null
$buildMeta = @{
    commit = "$gitCommit"
    target = "x86_64-pc-windows-msvc"
    backend = "https://chat.chnprints.com"
    app_env = "$AppEnv"
    timestamp = (Get-Date).ToUniversalTime().ToString("yyyy-MM-ddTHH:mm:ssZ")
    artifacts = $distFiles | ForEach-Object { $_.Name }
} | ConvertTo-Json -Depth 3

$metaPath = Join-Path $distDir "BUILD_METADATA.json"
$buildMeta | Out-File -FilePath $metaPath -Encoding utf8

Write-Host "=================================================" -ForegroundColor Green
Write-Host " Windows Desktop Build Succeeded!" -ForegroundColor Green
Write-Host " Artifacts isolated in: $distDir" -ForegroundColor Green
Write-Host "=================================================" -ForegroundColor Green
