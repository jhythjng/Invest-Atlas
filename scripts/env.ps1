$ErrorActionPreference = 'Stop'
$projectRoot = Split-Path $PSScriptRoot -Parent
if (Test-Path (Join-Path $projectRoot '.tools/cargo/bin/cargo.exe')) {
    $env:CARGO_HOME = Join-Path $projectRoot '.tools/cargo'
    $env:RUSTUP_HOME = Join-Path $projectRoot '.tools/rustup'
    $env:PATH = "$env:CARGO_HOME\bin;$env:PATH"
    $llvmFolder = Get-ChildItem (Join-Path $projectRoot '.tools') -Directory -Filter 'llvm-mingw-*' | Select-Object -First 1
    if ($llvmFolder) {
        $env:PATH = "$($llvmFolder.FullName)\bin;$env:PATH"
        $env:CC = Join-Path $llvmFolder.FullName 'bin/x86_64-w64-mingw32-clang.exe'
        $env:AR = Join-Path $llvmFolder.FullName 'bin/llvm-ar.exe'
        $env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER = $env:CC
    }
    if (Test-Path (Join-Path $projectRoot '.tools/mingw64/bin/gcc.exe')) {
        $mingwBin = Join-Path $projectRoot '.tools/mingw64/bin'
        $env:PATH = "$mingwBin;$env:PATH"
        $env:CC = Join-Path $mingwBin 'gcc.exe'
        $env:AR = Join-Path $mingwBin 'ar.exe'
        $env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER = $env:CC
        if ($llvmFolder) {
            $env:PATH = "$($llvmFolder.FullName)\bin;$env:PATH"
            # LLVM handles Unicode paths in Windows response files and archives.
            $env:CC = Join-Path $llvmFolder.FullName 'bin/x86_64-w64-mingw32-clang.exe'
            $env:AR = Join-Path $llvmFolder.FullName 'bin/llvm-ar.exe'
            $env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER = $env:CC
            $gccLib = Get-ChildItem (Join-Path $projectRoot '.tools/mingw64/lib/gcc/x86_64-w64-mingw32') -Directory | Select-Object -First 1
            $env:CARGO_ENCODED_RUSTFLAGS = '-L' + [char]31 + ('native=' + $gccLib.FullName)
        }
    }
}

