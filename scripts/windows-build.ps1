# One-command Windows builder and launcher for Mercury (by Rain).
# Usage (PowerShell 5.1+ / PowerShell 7 on Windows 10/11 x64):
#   .\scripts\windows-build.ps1                # Builds Windows desktop NSIS installer (.exe) and MSI (.msi)
#   .\scripts\windows-build.ps1 -Open          # Builds installers and launches the NSIS setup .exe
#   .\scripts\windows-build.ps1 -Quick         # Runs local-brain.exe serve + UI immediately in your browser
#
# Prerequisites on Windows:
#   - Rust (MSVC toolchain): https://rustup.rs
#   - Visual Studio Build Tools 2022 (Desktop development with C++)
#   - CMake + LLVM/Clang (for whisper-rs): winget install Kitware.CMake LLVM.LLVM
#   - Node.js 22 + pnpm: corepack enable pnpm

param(
    [switch]$Quick,
    [switch]$Open,
    [string]$Bundles = "nsis,msi"
)

$ErrorActionPreference = "Stop"

$RootDir = Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path)
$DesktopDir = Join-Path $RootDir "apps\desktop"

function Require-Command($Name, $Hint) {
    if (-not (Get-Command $Name -ErrorAction SilentlyContinue)) {
        Write-Error "$Name not found. $Hint"
        exit 1
    }
}

Require-Command "cargo" "Install Rust (MSVC) from https://rustup.rs"
Require-Command "cmake" "Install CMake (needed by the local speech engine): winget install Kitware.CMake"

if (-not (Get-Command "pnpm" -ErrorAction SilentlyContinue)) {
    if (Get-Command "corepack" -ErrorAction SilentlyContinue) {
        corepack enable pnpm | Out-Null
    } else {
        Write-Error "pnpm not found. Install Node.js 22 and run: corepack enable pnpm"
        exit 1
    }
}

if (-not $env:LIBCLANG_PATH -and (Test-Path "C:\Program Files\LLVM\bin\libclang.dll")) {
    $env:LIBCLANG_PATH = "C:\Program Files\LLVM\bin"
    Write-Host "==> Using LLVM libclang at $env:LIBCLANG_PATH"
}

Write-Host "==> Installing Mercury desktop UI dependencies..."
pnpm --dir $DesktopDir install
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

Write-Host "==> Building Mercury UI bundle..."
pnpm --dir $DesktopDir build
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

if ($Quick) {
    $Token = [guid]::NewGuid().ToString()
    $env:MERCURY_LAUNCH_TOKEN = $Token
    $UiDist = Join-Path $DesktopDir "dist"
    Write-Host "==> Launching Mercury Rust server on http://127.0.0.1:47200..."
    Start-Job -ScriptBlock {
        param($Url)
        for ($i = 0; $i -lt 60; $i++) {
            try {
                Invoke-WebRequest -Uri "http://127.0.0.1:47200/healthz" -UseBasicParsing -TimeoutSec 1 | Out-Null
                Start-Process $Url
                break
            } catch {
                Start-Sleep -Milliseconds 500
            }
        }
    } -ArgumentList "http://127.0.0.1:47200/?k=$Token" | Out-Null

    & cargo run --manifest-path (Join-Path $RootDir "Cargo.toml") --release --bin local-brain -- serve --ui-dir $UiDist
    exit $LASTEXITCODE
}

Write-Host "==> Building Windows desktop installers ($Bundles) via Tauri v2..."
pnpm --dir $DesktopDir tauri build --bundles $Bundles
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

$BundleRoot = Join-Path $DesktopDir "src-tauri\target\release\bundle"
$NsisExe = Get-ChildItem -Path (Join-Path $BundleRoot "nsis") -Filter "*.exe" -ErrorAction SilentlyContinue | Select-Object -First 1
$MsiPkg = Get-ChildItem -Path (Join-Path $BundleRoot "msi") -Filter "*.msi" -ErrorAction SilentlyContinue | Select-Object -First 1

if ($NsisExe) {
    Write-Host "==> Windows installer (.exe) ready: $($NsisExe.FullName)"
}
if ($MsiPkg) {
    Write-Host "==> Windows enterprise MSI (.msi) ready: $($MsiPkg.FullName)"
}
if (-not $NsisExe -and -not $MsiPkg) {
    Write-Error "Build succeeded but no .exe or .msi bundle was found under $BundleRoot"
    exit 1
}

if ($Open -and $NsisExe) {
    Write-Host "==> Launching $($NsisExe.Name)..."
    Start-Process $NsisExe.FullName
}
