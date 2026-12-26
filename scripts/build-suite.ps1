# Builds the unified Arke Desktop Suite v2.0.0 single-file Windows x64 executable.
# Usage:
#   powershell -ExecutionPolicy Bypass -File scripts\build-suite.ps1
$ErrorActionPreference = 'Stop'

$root = Split-Path $PSScriptRoot
$argusDir = Join-Path $root 'argus'
$winrustDir = Join-Path $root 'winrust'

$env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER = 'link.exe'

Write-Host '==> Building Argus helpers (argus-service --bins)...'
Push-Location $argusDir
try {
    cargo build --locked --release -p argus-service --bins
    if ($LASTEXITCODE) { throw 'argus-service build failed' }

    Write-Host '==> Building Argus GUI (argus --bin argus)...'
    cargo build --locked --release -p argus --bin argus
    if ($LASTEXITCODE) { throw 'argus build failed' }
} finally {
    Pop-Location
}

Write-Host '==> Building WinRust plugins and unified launcher...'
& (Join-Path $winrustDir 'scripts\build-all.ps1')
if ($LASTEXITCODE) { throw 'winrust build-all.ps1 failed' }

$suiteOut = Join-Path $root 'Arke-Desktop-Suite-win-x64.exe'
$argusOut = Join-Path $root 'argus.exe'
Copy-Item -LiteralPath (Join-Path $winrustDir 'target\release\plugin-launcher.exe') -Destination $suiteOut -Force
Copy-Item -LiteralPath (Join-Path $argusDir 'target\release\argus.exe') -Destination $argusOut -Force

foreach ($path in @($suiteOut, $argusOut)) {
    $item = Get-Item -LiteralPath $path
    Write-Host ("Built {0}: {1:N2} MB ({2} bytes)" -f $item.Name, ($item.Length / 1MB), $item.Length)
}
