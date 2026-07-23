$ErrorActionPreference = 'Stop'

& (Join-Path $PSScriptRoot 'build-release.ps1')

$Compiler = @(
    'C:\Program Files\Inno Setup 7\ISCC.exe',
    'C:\Program Files (x86)\Inno Setup 7\ISCC.exe',
    'C:\Program Files (x86)\Inno Setup 6\ISCC.exe'
) | Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1
if (-not (Test-Path -LiteralPath $Compiler)) {
    throw '未找到 Inno Setup 7。请先安装 Inno Setup 编译器。'
}

& $Compiler (Join-Path $PSScriptRoot 'installer\CodexQuotaSetup.iss')
Get-ChildItem (Join-Path (Split-Path -Parent $PSScriptRoot) 'installer\CodexQuotaSetup-*.exe')
