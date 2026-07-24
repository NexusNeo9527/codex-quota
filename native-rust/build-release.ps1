$ErrorActionPreference = 'Stop'
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
$RustToolchainBin = Join-Path $env:USERPROFILE '.rustup\toolchains\stable-x86_64-pc-windows-gnu\lib\rustlib\x86_64-pc-windows-gnu\bin\self-contained'
if (Test-Path -LiteralPath $RustToolchainBin) {
    $env:PATH = "$RustToolchainBin;$env:PATH"
}
$MingwBin = 'C:\msys64\mingw64\bin'
if (Test-Path -LiteralPath $MingwBin) {
    $env:PATH = "$MingwBin;$env:PATH"
    $MingwSystemLibs = Join-Path $PSScriptRoot 'target\mingw-system-libs'
    New-Item -ItemType Directory -Force $MingwSystemLibs | Out-Null
    Copy-Item 'C:\msys64\mingw64\lib\libshlwapi.a' $MingwSystemLibs -Force
    Copy-Item 'C:\msys64\mingw64\lib\libopengl32.a' $MingwSystemLibs -Force
    $env:RUSTFLAGS = "-L native=$MingwSystemLibs $env:RUSTFLAGS"
}

$ProjectRoot = Split-Path -Parent $PSScriptRoot
$Python = 'C:\Users\30360\.cache\codex-runtimes\codex-primary-runtime\dependencies\python\python.exe'
$Rcedit = Join-Path $ProjectRoot 'node_modules\electron-winstaller\vendor\rcedit.exe'
$Icon = Join-Path $PSScriptRoot 'assets\app-icon.ico'
$BuiltExe = Join-Path $PSScriptRoot 'target\release\codex-quota-native.exe'
$ReleaseDir = Join-Path $ProjectRoot 'release-native'
$ReleaseExe = Join-Path $ReleaseDir 'Codex Quota Native 2.0.2.exe'
$ExtensionSource = Join-Path $PSScriptRoot 'chrome-extension'
$ExtensionRelease = Join-Path $ReleaseDir 'chrome-extension'

& $Python (Join-Path $PSScriptRoot 'tools\make_icon.py')
cargo build --release --manifest-path (Join-Path $PSScriptRoot 'Cargo.toml')
& $Rcedit $BuiltExe --set-icon $Icon

New-Item -ItemType Directory -Force $ReleaseDir | Out-Null
Copy-Item $BuiltExe $ReleaseExe -Force
New-Item -ItemType Directory -Force $ExtensionRelease | Out-Null
Copy-Item (Join-Path $ExtensionSource '*') $ExtensionRelease -Recurse -Force
Get-Item $ReleaseExe
