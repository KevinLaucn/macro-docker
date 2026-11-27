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

Write-Host "=================================================" -ForegroundColor Cyan
Write-Host " Macro Windows 10 x64 Desktop Client Build" -ForegroundColor Cyan
Write-Host "=================================================" -ForegroundColor Cyan
Write-Host "Repository root: $repoRoot"
Write-Host "Isolated Target: $targetDir"
Write-Host "Output Dist:     $distDir"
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

# 3. Build frontend assets if needed
Write-Host "[2/4] Verifying frontend assets..." -ForegroundColor Yellow
$frontendDist = Join-Path $webDir "dist"
$manifestPath = Join-Path $frontendDist "bundle-manifest.json"

if (-not $SkipFrontend -and (-not (Test-Path $manifestPath))) {
    Write-Host "  Frontend dist missing or incomplete. Building web app..." -ForegroundColor Yellow
    Push-Location $webDir
    try {
        if (Get-Command "bun" -ErrorAction SilentlyContinue) {
            bun run build
        } elseif (Get-Command "pnpm" -ErrorAction SilentlyContinue) {
            pnpm run build
        } else {
            npm run build
        }
    } finally {
        Pop-Location
    }
} else {
    Write-Host "  Reusing existing frontend distribution at $frontendDist"
}

# 4. Compile Rust/Tauri native binary
Write-Host "[3/4] Compiling native Windows binary (x86_64-pc-windows-msvc)..." -ForegroundColor Yellow

$env:MACRO_TAURI_APP_ENV = $AppEnv
$env:CARGO_TARGET_DIR = $targetDir

Push-Location $tauriDir
try {
    cargo build --release --target x86_64-pc-windows-msvc --bin app
    if ($LASTEXITCODE -ne 0) {
        Write-Error "Cargo build failed with exit code $LASTEXITCODE"
    }
} finally {
    Pop-Location
}

# 5. Stage and package release output
Write-Host "[4/4] Packaging outputs into isolated directory..." -ForegroundColor Yellow
$builtExe = Join-Path $targetDir "x86_64-pc-windows-msvc\release\app.exe"
$outExe = Join-Path $distDir "Macro.exe"

if (!(Test-Path $builtExe)) {
    Write-Error "Built executable not found at $builtExe"
}

Copy-Item -Path $builtExe -Destination $outExe -Force
$sha256 = (Get-FileHash -Algorithm SHA256 -Path $outExe).Hash
"$sha256  Macro.exe" | Out-File -FilePath (Join-Path $distDir "SHA256SUMS") -Encoding utf8

$fileSizeMb = [math]::Round((Get-Item $outExe).Length / 1MB, 2)

Write-Host "=================================================" -ForegroundColor Green
Write-Host " Windows Build Succeeded!" -ForegroundColor Green
Write-Host " Executable: $outExe ($fileSizeMb MB)" -ForegroundColor Green
Write-Host " SHA256:     $sha256" -ForegroundColor Green
Write-Host "=================================================" -ForegroundColor Green
