#!/usr/bin/env python3
"""Refresh the offline option-path catalog from Apache ECharts' published option docs."""
import concurrent.futures
import json
import re
import urllib.request
from pathlib import Path
from urllib.error import HTTPError

DOCS = "https://echarts.apache.org/en/documents/option-parts/"
OUTPUT = Path(__file__).resolve().parents[1] / "assets/rich-report/chart.schema.json"
COMPONENTS = {
    "aria", "axisPointer", "brush", "calendar", "dataset", "geo", "graphic",
    "grid", "legend", "matrix", "parallel", "parallelAxis", "polar", "radar",
    "radiusAxis", "angleAxis", "singleAxis", "thumbnail", "timeline", "title",
    "toolbox", "tooltip", "xAxis", "yAxis", "visualMap", "dataZoom",
}


def read_part(part):
    filename = f"option.{part}.json" if part else "option.json"
    try:
        with urllib.request.urlopen(DOCS + filename, timeout=30) as response:
            return json.load(response)
    except HTTPError as error:
        if part and error.code == 404:
            print(f"No standalone documentation for {part}")
            return {}
        raise


def group(part):
    return part.split("-", 1)[0]


def path_key(path):
    def segment(value):
        if re.fullmatch(r"<[^<>]+>", value):
            return "*"
        return value.split("-", 1)[0]
    segments = [segment(key) for key in path.split(".")]
    if any(not re.fullmatch(r"[A-Za-z0-9_$]+|\*", key) for key in segments):
        return None
    # The docs enumerate graphic shape families under elements-group, elements-text, etc.
    return ".".join(segments)


index = read_part("")
parts = [part for part in index if group(part) in COMPONENTS | {"series"}]
paths = {group(part): set() for part in parts}
with concurrent.futures.ThreadPoolExecutor(max_workers=12) as pool:
    for part, option in zip(parts, pool.map(read_part, parts)):
        paths[group(part)].update(key for path in option if (key := path_key(path)))

# The docs identify each series by its component name rather than a nested type row.
paths["series"].add("type")
paths["dataZoom"].add("type")

schema = {
    "$schema": "https://json-schema.org/draft/2020-12/schema",
    "$id": "urn:investment-atlas:chart",
    "title": "Investment Atlas · ECharts JSON",
    "description": "Root structure and offline catalog of documented Apache ECharts option paths.",
    "type": "object",
    "properties": {
        "series": {"type": ["array", "object"]},
        "baseOption": {"type": "object"},
        "media": {"type": "array"},
        "options": {"type": "array"},
        "height": {"type": "number", "minimum": 120, "maximum": 1400},
    },
    "x-atlas-source": DOCS,
    "x-atlas-root": sorted({group(x) for x in index} | {"baseOption", "height"}),
    "x-atlas-series": sorted({x.removeprefix("series-") for x in index if x.startswith("series-")} | {"waterfall"}),
    "x-atlas-paths": {key: sorted(paths[key]) for key in sorted(paths)},
}
OUTPUT.write_text(json.dumps(schema, ensure_ascii=False, separators=(",", ":")) + "\n")
print(f"{len(parts)} official components, {sum(map(len, paths.values()))} option paths")
