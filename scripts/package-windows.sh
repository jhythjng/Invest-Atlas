#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/.."
destination=${1:?Pass the destination directory}
screens=${2:-docs/workstation/screens}
mkdir -p "$destination"
destination=$(realpath "$destination")

test -s dist/InvestmentAtlas.exe
cp dist/InvestmentAtlas.exe "$destination/InvestmentAtlas.exe"
cp dist/WebView2Loader.dll "$destination/WebView2Loader.dll"
cp README.md MIGRATION.md CHANGELOG.md "$destination/"
cp docs/workstation/MANUAL.md "$destination/"
if [[ -d docs/intelligence ]]; then
    mkdir -p "$destination/docs/intelligence"
    cp docs/intelligence/{FORMAT,PROMPTS,PLAN,REQUIREMENTS,USABILITY_PLAN,daily-example}.md \
        docs/intelligence/{example.json,daily-prompt.txt} "$destination/docs/intelligence/"
fi

stage=$(mktemp -d)
trap 'rm -rf -- "$stage"' EXIT
zip -q -r "$stage/InvestmentAtlas-Studio-source.zip" \
    Cargo.toml Cargo.lock build.rs .gitignore src tests examples scripts assets docs \
    README.md MIGRATION.md CHANGELOG.md \
    AGENTS.md CLAUDE.md PROJECT.md DESIGN.md ARCHITECTURE.md ROADMAP.md PLANS.md
zip -q -r "$stage/InvestmentAtlas-Studio-screenshots.zip" "$screens"
python3 scripts/windows-bundle.py dist/InvestmentAtlas.exe dist/WebView2Loader.dll \
    "$stage/InvestmentAtlas-Studio-Windows-x64.zip"
(
    cd assets/pdfium
    zip -q -r "$stage/PDFium-licenses.zip" LICENSE licenses
)
(
    cd assets/rich-report/vendor
    zip -q -r "$stage/Rich-Report-licenses.zip" README.md licenses
)
for archive in "$stage"/*.zip; do
    unzip -tq "$archive"
    mv "$archive" "$destination"
done
(
    cd "$destination"
    sha256sum InvestmentAtlas.exe WebView2Loader.dll InvestmentAtlas-Studio-Windows-x64.zip InvestmentAtlas-Studio-source.zip \
        InvestmentAtlas-Studio-screenshots.zip PDFium-licenses.zip Rich-Report-licenses.zip > SHA256SUMS.txt
    sha256sum -c SHA256SUMS.txt
)
