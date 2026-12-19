"""Assemble a Windows x64 distribution with self-contained user documentation."""

import argparse
from pathlib import Path
import posixpath
import re
from urllib.parse import unquote, urlsplit
from zipfile import ZIP_DEFLATED, ZipFile

ROOT = Path(__file__).resolve().parent.parent
USER_FILES = (
    "docs/workstation/MANUAL.md",
    "docs/workstation/DECISION_WORKSPACE.md",
    "docs/telegram/MANUAL.md",
    "docs/intelligence/FORMAT.md",
    "docs/intelligence/PROMPTS.md",
    "docs/intelligence/daily-prompt.txt",
    "docs/intelligence/daily-example.md",
    "docs/intelligence/example.json",
    "docs/research/INTERACTIVE_MARKDOWN.md",
    "docs/research/interactive-report-example.md",
    "tests/fixtures/ai-daily-research.md",
    "tests/fixtures/echarts-compat.json",
    "assets/rich-report/calculator.schema.json",
)


def check_links(archive):
    files = set(archive.namelist())
    links = 0
    for name in sorted(files):
        if not name.endswith(".md") or name.startswith("licenses/"):
            continue
        markdown = archive.read(name).decode("utf-8")
        for href in re.findall(r"\]\(([^()\s]+)\)", markdown):
            url = urlsplit(href)
            if url.scheme or url.netloc or not url.path:
                continue
            target = posixpath.normpath(posixpath.join(posixpath.dirname(name), unquote(url.path)))
            if target not in files:
                raise ValueError(f"Missing document in Windows bundle: {name} -> {href}")
            links += 1
    return links


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("loader", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    contents = {
        "InvestmentAtlas.exe": args.binary,
        "WebView2Loader.dll": args.loader,
        "README.md": ROOT / "docs/workstation/WINDOWS_README.md",
        "MIGRATION.md": ROOT / "docs/workstation/WINDOWS_UPDATE.md",
    }
    contents.update((name, ROOT / name) for name in USER_FILES)
    for folder, source in (("PDFium", ROOT / "assets/pdfium"), ("rich-report", ROOT / "assets/rich-report/vendor")):
        for file in (source / "licenses").iterdir():
            if file.is_file():
                contents[f"licenses/{folder}/{file.name}"] = file
    contents["licenses/PDFium/LICENSE"] = ROOT / "assets/pdfium/LICENSE"

    args.output.parent.mkdir(parents=True, exist_ok=True)
    temporary = args.output.with_suffix(".tmp")
    try:
        with ZipFile(temporary, "w", compression=ZIP_DEFLATED, compresslevel=5) as archive:
            for name, path in sorted(contents.items()):
                archive.write(path, name)
        with ZipFile(temporary) as archive:
            broken = archive.testzip()
            if broken:
                raise ValueError(f"Corrupt ZIP entry: {broken}")
            links = check_links(archive)
        temporary.replace(args.output)
    finally:
        temporary.unlink(missing_ok=True)
    print(f"{links} local links verified across the bundled documentation")


if __name__ == "__main__":
    main()
