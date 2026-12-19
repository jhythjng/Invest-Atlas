param([switch]$SkipTests, [switch]$ChecksOnly, [switch]$SkipChecks)
$ErrorActionPreference = 'Stop'
$projectRoot = Split-Path $PSScriptRoot -Parent
Set-Location $projectRoot
. "$PSScriptRoot/env.ps1"
function Invoke-Cargo([string[]]$CargoArguments) {
    & cargo @CargoArguments
    if ($LASTEXITCODE -ne 0) { throw "cargo $CargoArguments failed: $LASTEXITCODE" }
}
# CI는 검사(-ChecksOnly)와 exe 빌드(-SkipChecks)를 서로 다른 작업에서 동시에 돌린다.
if (-not $SkipChecks) {
    Invoke-Cargo -CargoArguments @('fmt','--check')
    Invoke-Cargo -CargoArguments @('clippy','--locked','--all-targets','--','-D','warnings')
    if (-not $SkipTests) { Invoke-Cargo -CargoArguments @('test','--locked') }
}
if ($ChecksOnly) { Write-Host 'Checks passed.'; return }
Invoke-Cargo -CargoArguments @('build','--locked','--release')
New-Item -ItemType Directory -Force (Join-Path $projectRoot 'dist') | Out-Null
Copy-Item -LiteralPath (Join-Path $projectRoot 'target/release/InvestmentAtlas.exe') -Destination (Join-Path $projectRoot 'dist/InvestmentAtlas.exe') -Force
$loader = Get-ChildItem -Path (Join-Path $projectRoot 'target/release/build') -Filter 'WebView2Loader.dll' -Recurse |
    Where-Object { $_.Directory.Name -eq 'x64' } | Select-Object -First 1
if (-not $loader) { throw 'WebView2 x64 loader was not found in the Cargo build output.' }
Copy-Item -LiteralPath $loader.FullName -Destination (Join-Path $projectRoot 'dist/WebView2Loader.dll') -Force
foreach ($doc in @('README.md','CHANGELOG.md','docs/archive/DEVELOPMENT_STATUS.md')) {
    Copy-Item -LiteralPath (Join-Path $projectRoot $doc) -Destination (Join-Path $projectRoot 'dist') -Force
}
Copy-Item -LiteralPath (Join-Path $projectRoot 'docs/USER_MANUAL.md') -Destination (Join-Path $projectRoot 'dist/USER_MANUAL.md') -Force
Get-FileHash (Join-Path $projectRoot 'dist/InvestmentAtlas.exe') -Algorithm SHA256 | Format-List
Write-Host 'Release ready: dist/InvestmentAtlas.exe'

