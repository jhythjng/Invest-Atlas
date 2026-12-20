# CI용: Visual Studio 개발자 환경(rc.exe, link.exe)을 다음 단계들에 넘긴다.
# ilammy/msvc-dev-cmd가 Node.js 20에 묶여 있어 같은 일을 직접 한다.
# vcvars64.bat 실행 전후 환경을 비교해 새로 생기거나 바뀐 변수만 GITHUB_ENV에 쓴다.
$ErrorActionPreference = 'Stop'
if (-not $env:GITHUB_ENV) { throw 'GITHUB_ENV가 없습니다. GitHub Actions에서만 쓰는 스크립트입니다.' }

$vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
if (-not (Test-Path $vswhere)) { throw 'vswhere.exe를 찾지 못했습니다.' }
$vs = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
if (-not $vs) { throw 'C++ 빌드 도구가 있는 Visual Studio를 찾지 못했습니다.' }
$vcvars = Join-Path $vs 'VC\Auxiliary\Build\vcvars64.bat'
if (-not (Test-Path $vcvars)) { throw 'vcvars64.bat을 찾지 못했습니다.' }

$before = @{}
Get-ChildItem env: | ForEach-Object { $before[$_.Name] = $_.Value }
$lines = cmd /c "`"$vcvars`" >nul && set"
if ($LASTEXITCODE -ne 0) { throw "vcvars64.bat 실패(코드 $LASTEXITCODE)" }

$count = 0
foreach ($line in $lines) {
    if ($line -notmatch '^([^=]+)=(.*)$') { continue }
    $name = $Matches[1]; $value = $Matches[2]
    if ($name -like 'GITHUB_*' -or $name -like 'RUNNER_*') { continue }
    if ($before.ContainsKey($name) -and $before[$name] -ceq $value) { continue }
    Add-Content -Path $env:GITHUB_ENV -Value "$name=$value" -Encoding utf8
    $count++
}
Write-Host "MSVC 개발자 환경 변수 ${count}개를 설정했습니다."
foreach ($tool in 'cl.exe', 'link.exe', 'rc.exe') {
    $found = cmd /c "`"$vcvars`" >nul && where $tool" 2>$null | Select-Object -First 1
    if (-not $found) { throw "${tool}을 찾지 못했습니다." }
    Write-Host "${tool} 확인"
}
