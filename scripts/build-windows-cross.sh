#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/.."
target=x86_64-pc-windows-gnullvm
export CC_x86_64_pc_windows_gnullvm=x86_64-w64-mingw32-clang
export AR_x86_64_pc_windows_gnullvm=x86_64-w64-mingw32-ar
export CARGO_TARGET_X86_64_PC_WINDOWS_GNULLVM_LINKER=x86_64-w64-mingw32-clang
export WINDRES=x86_64-w64-mingw32-windres

command -v "$CC_x86_64_pc_windows_gnullvm"
command -v "$WINDRES"
cargo build --locked --release --target "$target"
mkdir -p dist
cp "${CARGO_TARGET_DIR:-target}/$target/release/InvestmentAtlas.exe" dist/InvestmentAtlas.exe
loader=$(find "${CARGO_TARGET_DIR:-target}/$target/release/build" -path '*/x64/WebView2Loader.dll' -type f -print -quit)
test -n "$loader"
cp "$loader" dist/WebView2Loader.dll
