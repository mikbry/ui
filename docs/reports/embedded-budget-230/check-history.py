#!/usr/bin/env python3
"""Replay the published #230 captures and check the current three-scene layout."""

import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile

from summarize import fields, require


ROOT = Path(__file__).resolve().parents[3]
REPORT = Path(__file__).resolve().parent
OUT = ROOT / "target/report-history/embedded-budget-230"
REVISION = "3067776141fe3ffa5cae814b86946f6a5d7d3ff4"
BASELINE_SHA256 = "9eea6df59ddb79e42d7e56793481c3e834c70fbd55bfe9607f6c5f53ac94a7ba"


def extract(name):
    source = REPORT.relative_to(ROOT) / name
    data = subprocess.check_output(["git", "show", f"{REVISION}:{source.as_posix()}"], cwd=ROOT)
    path = OUT / name
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(data)
    return path


def profile_fixture(slug, lane="bitmap", schema=None):
    """Keep the original timings and triangle/shadow bytes for parser tests only."""
    header, *frames = slug.splitlines()
    lines = [header + f" text_lane={lane}" + (f" schema={schema}" if schema else "")]
    for line in frames:
        row = fields(line)
        transient = int(row["triangle_vertex_bytes"]) + int(row["shadow_vertex_bytes"])
        if lane == "bitmap":
            row["slug_prepare_ms"] = "unavailable"
            for key in row:
                if key.startswith("slug_") and key.endswith("_bytes"):
                    row[key] = 0
        transient += int(row["slug_draw_buffer_bytes"])
        total = transient + int(row["slug_geometry_resident_bytes"]) + 48
        row.update(transient_buffer_allocation_bytes=transient, image_vertex_bytes=0,
                   clip_mask_bytes=0, image_texture_referenced_bytes=0,
                   noop_clip_mask_bytes=48, used_noop_clip_mask="true", ui_gpu_mem_bytes=total)
        if schema:
            row["triangle_cache_bytes"] = row["triangle_vertex_bytes"]
            row["triangle_reused_bytes"] = 0
            if row["phase"] == "warm":
                row["triangle_reused_bytes"] = row["triangle_vertex_bytes"]
                row["transient_buffer_allocation_bytes"] -= int(row["triangle_vertex_bytes"])
                row["triangle_vertex_bytes"] = 0
        lines.append("frame_stats " + " ".join(f"{k}={v}" for k, v in row.items()))
    return "\n".join(lines)


def main():
    command = [sys.executable, REPORT / "summarize.py"]
    runs = [extract(f"run-{n}.log") for n in range(1, 4)]
    baseline = subprocess.check_output([*command, *runs])
    require(hashlib.sha256(baseline).hexdigest() == BASELINE_SHA256, "baseline changed")
    (OUT / "summary.json").write_bytes(baseline)

    lanes = [extract(f"stage-attribution/{lane}.log") for lane in ("slug", "bitmap")]
    stages = subprocess.check_output([sys.executable, REPORT / "stage-attribution/summarize.py", *lanes])
    require(stages == extract("stage-attribution/summary.json").read_bytes(), "stage summary changed")
    (OUT / "replay.json").write_bytes(stages)

    # Reuse Open rows as synthetic Settings inputs, separate from the archive.
    with tempfile.TemporaryDirectory(dir=OUT) as tmp:
        current = Path(tmp) / "current.log"
        rows = runs[0].read_text()
        settings = "".join(line for line in rows.splitlines(keepends=True) if "overlay=Open " in line)
        current.write_text(rows + settings.replace("overlay=Open", "overlay=Settings"))
        summary = json.loads(subprocess.check_output([*command, current, current, current]))
        require(summary["Settings"]["cold_frames"] == 3 and summary["Settings"]["warm_frames"] == 180,
                "incomplete Settings summary")
        slug = current.read_text()
        bitmap = profile_fixture(slug)
        other = Path(tmp) / "bitmap.log"
        other.write_text(bitmap)
        summary = json.loads(subprocess.check_output([*command, other, other, other]))
        require(summary["Settings"]["timing"]["slug_prepare_ms"] == "unavailable",
                "bitmap must not report a Slug measurement")

        def reject(contents, message):
            invalid = Path(tmp) / "invalid.log"
            invalid.write_text(contents)
            result = subprocess.run([*command, current, current, invalid], capture_output=True)
            require(result.returncode and message in result.stderr, f"expected {message!r}")

        reject(rows, b"cannot mix two- and three-scene captures")
        reject(slug.replace("overlay=Settings frame=1 ", "overlay=Settings frame=0 "),
               b"out-of-order Settings")
        reject(bitmap, b"cannot mix text lanes")
        reject(slug.replace("hud_profile ", "hud_profile text_lane=bitmap "), b"bitmap Slug timing")
        reject(bitmap.replace("text_lane=bitmap", "text_lane=slug"), b"unexpected unchanged-scene")
        reject(bitmap.replace("text_lane=bitmap", "text_lane=unknown"), b"unknown text lane")
        reject(bitmap.replace("text_lane=bitmap", "text_lane=slug text_lane=bitmap"), b"duplicate field")
        reject(bitmap.replace("slug_geometry_upload_bytes=0", "slug_geometry_upload_bytes=1", 1),
               b"bitmap has Slug bytes")
        reject(bitmap.replace("clip_mask_bytes=0", "clip_mask_bytes=-1", 1), b"negative byte counter")
        reject(bitmap.replace("clip_mask_bytes=0", "clip_mask_bytes=1", 1), b"transient allocation sum")
        reject(bitmap.replace("ui_gpu_mem_bytes=", "ui_gpu_mem_bytes=1", 1), b"UI byte sum mismatch")
        cached = profile_fixture(slug, schema=3)
        other.write_text(cached)
        summary = json.loads(subprocess.check_output([*command, other, other, other]))
        memory = summary["Open"]["bytes"]
        require(memory["triangle_vertex_bytes"]["warm"] == [0, 0] and
                memory["ui_gpu_mem_bytes"]["cold"] == memory["ui_gpu_mem_bytes"]["warm"],
                "warm cache must retain frame bytes without allocating")
        reject(cached.replace("triangle_cache_bytes=", "triangle_cache_bytes=1", 1),
               b"unexpected bitmap triangle reuse")
        reject(cached.replace("triangle_reused_bytes=0", "triangle_reused_bytes=1", 1),
               b"unexpected bitmap triangle reuse")
        reject(cached.replace("triangle_vertex_bytes=0", "triangle_vertex_bytes=1", 1),
               b"unexpected bitmap triangle reuse")
        slug_cached = profile_fixture(slug, lane="slug", schema=4)
        other.write_text(slug_cached)
        subprocess.check_output([*command, other, other, other])
        reject(slug_cached.replace("schema=4", "schema=3"), b"Slug used bitmap cache")
        reject(slug_cached.replace("triangle_vertex_bytes=0", "triangle_vertex_bytes=1", 1),
               b"unexpected slug triangle reuse")
        cold = fields(slug.splitlines()[1])["slug_geometry_upload_bytes"]
        upload = "slug_geometry_upload_bytes="
        reject(slug.replace(upload + cold, upload + "0", 1), b"unexpected unchanged-scene")
        reject(slug.replace(upload + "0", upload + "1", 1), b"unexpected unchanged-scene")
    print("Both historical summaries matched. Three-scene and negative checks passed.")


if __name__ == "__main__":
    main()
