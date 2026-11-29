<#
.SYNOPSIS
    Builds and verifies the isolated Windows 7 SP1 x64 Macro mail client PoC.
.DESCRIPTION
    1. Downloads and SHA256-verifies Microsoft.Web.WebView2 1.0.1518.46 (Chromium 109).
    2. Runs unit tests and compiles MacroWin7Preview.exe with Rust 1.77.2 (+crt-static, Subsystem 6.01).
    3. Runs check_win7_compat.py on the compiled .exe, WebView2Loader.dll, and UI sources.
    4. Packages the Simplified Chinese NSIS installer (Macro-Win7-Preview-<ver>-x64-setup.exe).
    5. Emits SHA256SUMS.txt, build-manifest.json, and verification-summary.json under dist/.
#>

[CmdletBinding()]
param ()

$ErrorActionPreference = "Stop"

$scriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$moduleDir = (Resolve-Path (Join-Path $scriptDir "..")).Path
$distDir = Join-Path $moduleDir "dist"
$vendorDir = Join-Path $moduleDir "vendor"
$targetDir = Join-Path $moduleDir "target"
$lockFile = Join-Path $moduleDir "deps-lock.json"

$depsLock = Get-Content -Raw -Path $lockFile -Encoding UTF8 | ConvertFrom-Json
$rustChannel = $depsLock.rust_toolchain.channel
$rustTarget = $depsLock.rust_toolchain.target
$appVersion = "0.1.0"

if (Test-Path $distDir) {
    Remove-Item -Recurse -Force $distDir
}
New-Item -ItemType Directory -Path $distDir -Force | Out-Null
New-Item -ItemType Directory -Path $vendorDir -Force | Out-Null

Write-Host "=========================================================" -ForegroundColor Cyan
Write-Host " Macro Win7 Preview (Windows 7 SP1 x64 PoC) Build" -ForegroundColor Cyan
Write-Host "=========================================================" -ForegroundColor Cyan
Write-Host "Module Root:  $moduleDir"
Write-Host "Rust Channel: $rustChannel ($rustTarget)"
Write-Host ""

# 1. Fetch & verify locked WebView2 109 NuGet SDK
Write-Host "[1/5] Fetching and verifying locked WebView2 109 SDK..." -ForegroundColor Yellow
$nupkgPath = Join-Path $vendorDir "microsoft.web.webview2.$($depsLock.webview2_sdk.version).nupkg"
if (!(Test-Path $nupkgPath)) {
    Invoke-WebRequest -Uri $depsLock.webview2_sdk.nuget_url -OutFile $nupkgPath -UseBasicParsing
}
$actualNupkgSha = (Get-FileHash -Path $nupkgPath -Algorithm SHA256).Hash.ToLowerInvariant()
if ($actualNupkgSha -ne $depsLock.webview2_sdk.nupkg_sha256) {
    throw "SHA256 mismatch for WebView2 NuGet package: expected $($depsLock.webview2_sdk.nupkg_sha256), got $actualNupkgSha"
}

$extractDir = Join-Path $vendorDir "webview2-extracted"
if (Test-Path $extractDir) {
    Remove-Item -Recurse -Force $extractDir
}
$zipCopy = Join-Path $vendorDir "webview2-sdk.zip"
Copy-Item -Path $nupkgPath -Destination $zipCopy -Force
Expand-Archive -Path $zipCopy -DestinationPath $extractDir -Force

$loaderDllSrc = Join-Path $extractDir ($depsLock.webview2_sdk.loader_dll_relpath -replace '/', '\')
if (!(Test-Path $loaderDllSrc)) {
    throw "Missing WebView2Loader.dll at $loaderDllSrc"
}
$actualLoaderSha = (Get-FileHash -Path $loaderDllSrc -Algorithm SHA256).Hash.ToLowerInvariant()
if ($actualLoaderSha -ne $depsLock.webview2_sdk.loader_dll_sha256) {
    throw "SHA256 mismatch for WebView2Loader.dll: expected $($depsLock.webview2_sdk.loader_dll_sha256), got $actualLoaderSha"
}
Write-Host "  Verified WebView2Loader.dll ($($depsLock.webview2_sdk.version)) SHA256: $actualLoaderSha" -ForegroundColor Green

# 2. Ensure Rust 1.77.2 toolchain (isolated via rustup, never mutating repo root toolchain)
Write-Host "[2/5] Ensuring Rust $rustChannel toolchain & running unit tests..." -ForegroundColor Yellow
rustup toolchain install $rustChannel --profile minimal --target $rustTarget
if ($LASTEXITCODE -ne 0) {
    throw "Failed to install Rust $rustChannel toolchain."
}

Push-Location $moduleDir
try {
    $gitSha = (git rev-parse HEAD 2>$null)
    if (-not $gitSha) { $gitSha = "unknown" }
    $env:MACRO_WIN7_BUILD_SHA = $gitSha.Trim()
    $env:CARGO_TARGET_DIR = $targetDir

    rustup run $rustChannel cargo test --locked
    if ($LASTEXITCODE -ne 0) {
        throw "Unit tests failed under Rust $rustChannel."
    }

    Write-Host "[3/5] Building MacroWin7Preview.exe (Win7 SP1 x64, +crt-static, Subsystem 6.01)..." -ForegroundColor Yellow
    rustup run $rustChannel cargo build --release --target $rustTarget --locked
    if ($LASTEXITCODE -ne 0) {
        throw "Release build failed."
    }
} finally {
    Pop-Location
}

$exeBuilt = Join-Path $targetDir "$rustTarget\release\MacroWin7Preview.exe"
if (!(Test-Path $exeBuilt)) {
    throw "Expected binary not found at $exeBuilt"
}

$stageDir = Join-Path $vendorDir "stage"
if (Test-Path $stageDir) { Remove-Item -Recurse -Force $stageDir }
New-Item -ItemType Directory -Path $stageDir -Force | Out-Null
Copy-Item -Path $exeBuilt -Destination (Join-Path $stageDir "MacroWin7Preview.exe") -Force
Copy-Item -Path $loaderDllSrc -Destination (Join-Path $stageDir "WebView2Loader.dll") -Force
Copy-Item -Path $lockFile -Destination (Join-Path $stageDir "deps-lock.json") -Force

# 4. Run static PE import, OS/Subsystem version, VC Runtime & Chromium 109 verification
Write-Host "[4/5] Running Win7 PE & Chromium 109 compatibility gate..." -ForegroundColor Yellow
$compatReport = Join-Path $distDir "win7-static-compat-report.json"
python "$scriptDir\check_win7_compat.py" `
    --module-root $moduleDir `
    --pe (Join-Path $stageDir "MacroWin7Preview.exe") `
    --pe (Join-Path $stageDir "WebView2Loader.dll") `
    --report-out $compatReport
if ($LASTEXITCODE -ne 0) {
    throw "Win7 static compatibility verification FAILED."
}

python -m unittest discover -s (Join-Path $moduleDir "tests") -p "test_*.py" -v
if ($LASTEXITCODE -ne 0) {
    throw "Python contract & isolation test suite FAILED."
}

# 5. Build Simplified Chinese NSIS installer
Write-Host "[5/5] Building NSIS installer & manifest artifacts..." -ForegroundColor Yellow
$makensis = Get-Command makensis.exe -ErrorAction SilentlyContinue
if (-not $makensis) {
    $defaultNsis = "${env:ProgramFiles(x86)}\NSIS\makensis.exe"
    if (Test-Path $defaultNsis) {
        $makensisPath = $defaultNsis
    } else {
        throw "makensis.exe not found on runner."
    }
} else {
    $makensisPath = $makensis.Source
}

$setupName = "Macro-Win7-Preview-$appVersion-x64-setup.exe"
$setupOut = Join-Path $distDir $setupName
$nsiScript = Join-Path $moduleDir "installer\macro-win7-preview.nsi"

& $makensisPath "/INPUTCHARSET" "UTF8" "/DAPP_VERSION=$appVersion" "/DSTAGE_DIR=$stageDir" "/DOUT_SETUP_PATH=$setupOut" $nsiScript
if ($LASTEXITCODE -ne 0 -or !(Test-Path $setupOut)) {
    throw "NSIS installer build failed."
}

Copy-Item -Path (Join-Path $stageDir "MacroWin7Preview.exe") -Destination (Join-Path $distDir "MacroWin7Preview.exe") -Force
Copy-Item -Path (Join-Path $stageDir "WebView2Loader.dll") -Destination (Join-Path $distDir "WebView2Loader.dll") -Force

$rustcVer = (& rustup run $rustChannel rustc --version) -join ""
$nsisVer = (& $makensisPath /VERSION) -join ""
$exeSha = (Get-FileHash -Path (Join-Path $distDir "MacroWin7Preview.exe") -Algorithm SHA256).Hash.ToLowerInvariant()
$setupSha = (Get-FileHash -Path $setupOut -Algorithm SHA256).Hash.ToLowerInvariant()

$manifest = [ordered]@{
    app_name = $depsLock.app.name
    app_id = $depsLock.app.id
    version = $appVersion
    git_commit = $env:MACRO_WIN7_BUILD_SHA
    target_os = $depsLock.target_os
    rust_compiler = $rustcVer
    nsis_version = $nsisVer
    crt_linkage = "static (+crt-static)"
    pe_subsystem = "WINDOWS,6.01"
    webview2_sdk_version = $depsLock.webview2_sdk.version
    webview2_loader_sha256 = $actualLoaderSha
    exe_sha256 = $exeSha
    installer_filename = $setupName
    installer_sha256 = $setupSha
    auto_update_enabled = $false
    tls_strict_verification = $true
    sandbox_enabled = $true
}
$manifest | ConvertTo-Json -Depth 6 | Set-Content -Path (Join-Path $distDir "build-manifest.json") -Encoding UTF8

$verificationSummary = [ordered]@{
    build_status = "built_and_statically_verified"
    win7_vm_runtime_status = "已构建，Win7 运行未验收（CI 运行于 GitHub Windows Server 构建器，需在独立 Windows 7 SP1 x64 VM 执行关口 1 与关口 2 实机验收）"
    gates = [ordered]@{
        static_pe_and_crt_check = "passed"
        chromium_109_js_css_check = "passed"
        rust_unit_and_idempotency_tests = "passed"
        isolation_and_nsis_contract_tests = "passed"
        win7_sp1_vm_gate1_manual = "pending_win7_vm"
        win7_sp1_vm_gate2_manual = "pending_win7_vm"
    }
}
$verificationSummary | ConvertTo-Json -Depth 6 | Set-Content -Path (Join-Path $distDir "verification-summary.json") -Encoding UTF8

$checksumLines = @()
Get-ChildItem -Path $distDir -File | Sort-Object Name | ForEach-Object {
    if ($_.Name -ne "SHA256SUMS.txt") {
        $h = (Get-FileHash -Path $_.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
        $checksumLines += "$h  $($_.Name)"
    }
}
$checksumLines | Set-Content -Path (Join-Path $distDir "SHA256SUMS.txt") -Encoding UTF8

Write-Host ""
Write-Host "Build & Static Verification Succeeded! Artifacts in $distDir" -ForegroundColor Green
