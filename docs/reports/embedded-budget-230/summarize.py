#!/usr/bin/env python3
"""Validate and summarize the existing host HUD profiler's three captures.

Run from any directory: python3 summarize.py [run-1.log run-2.log run-3.log]
Complete Cargo/test-runner logs are accepted as well as extracted frame rows.
By default, read logs from target/embedded-budget-230/.
Only Python's standard library is needed. Times retain the logger's 0.001 ms
precision; GPU deltas are also summarized directly from the raw ticks.
"""

import json
import math
from pathlib import Path
import statistics
import sys


CAPTURES = Path(__file__).resolve().parents[3] / "target/embedded-budget-230"
# The original Metal captures predate the separate Settings overlay.
OVERLAYS = {122: ("Open", "QuitConfirm"),
            183: ("Open", "Settings", "QuitConfirm")}
SLUG_BYTES = ("slug_draw_buffer_bytes", "slug_geometry_resident_bytes",
              "slug_geometry_upload_bytes", "slug_cache_allocated_bytes",
              "slug_cache_used_bytes", "slug_cpu_path_bytes")


def fields(line):
    pairs = [word.split("=", 1) for word in line.split() if "=" in word]
    result = dict(pairs)
    require(len(result) == len(pairs), "duplicate field")
    return result


def require(condition, message):
    if not condition:
        raise ValueError(message)


def load_run(path):
    lines = path.read_text().splitlines()
    headers = [fields(line.split("hud_profile ", 1)[1]) for line in lines
               if "hud_profile " in line]
    require(len(headers) == 1, f"{path.name}: expected one profile header")
    header = headers[0]
    expected = dict(mode="offscreen", backend="Metal", target_px="1920x1080",
                    scene_size="1920x1080", format="Bgra8UnormSrgb",
                    cold_frames="1", warm_frames="60")
    require(all(header.get(k) == v for k, v in expected.items()),
            f"{path.name}: unexpected capture configuration")
    # Before text_lane was logged, only the Slug producer existed.
    lane = header.get("text_lane", "slug")
    require(lane in ("slug", "bitmap"), "unknown text lane")
    require(header.get("schema") in (None, "3", "4"), "unsupported geometry schema")
    period = float(header["timestamp_period_ns"])
    require(math.isfinite(period) and period > 0, "invalid timestamp period")
    rows = [fields(line) for line in lines if line.startswith("frame_stats ")]
    require(len(rows) in OVERLAYS, f"{path.name}: expected 122 or 183 frames")
    for overlay in OVERLAYS[len(rows)]:
        scene = [row for row in rows if row["overlay"] == overlay]
        require([int(row["frame"]) for row in scene] == list(range(61)),
                f"{path.name}: missing/duplicate/out-of-order {overlay} frames")
        previous_end = 0
        cached = 0
        for frame, row in enumerate(scene):
            require(row["phase"] == ("cold" if frame == 0 else "warm"),
                    "incorrect cold/warm label")
            begin, end = (int(row[k]) for k in
                          ("gpu_hud_begin_tick", "gpu_hud_end_tick"))
            require(previous_end < begin < end, "stale/out-of-order GPU ticks")
            previous_end = end
            row["gpu_hud_raw_ms"] = (end - begin) * period / 1e6
            require(abs(float(row["gpu_hud_ms"]) - row["gpu_hud_raw_ms"]) <= 0.000501,
                    "GPU ticks disagree with rounded logger duration")
            require("slug_prepare_ms" in row and all(k in row for k in SLUG_BYTES),
                    "missing Slug fields")
            if lane == "slug":
                upload = int(row["slug_geometry_upload_bytes"])
                require(upload > 0 if frame == 0 else upload == 0,
                        "unexpected unchanged-scene Slug geometry upload")
            else:
                require(row["slug_prepare_ms"] == "unavailable", "bitmap Slug timing must be unavailable")
                require(all(int(row[k]) == 0 for k in SLUG_BYTES), "bitmap has Slug bytes")
            for key, value in row.items():
                if key.endswith("_bytes"):
                    require(int(value) >= 0, f"negative byte counter: {key}")
                if key.endswith("_ms") and not (key == "slug_prepare_ms" and lane == "bitmap"):
                    require(math.isfinite(float(value)) and float(value) >= 0,
                            f"invalid timing: {key}")
            transient = sum(int(row[k]) for k in
                            ("triangle_vertex_bytes", "shadow_vertex_bytes", "slug_draw_buffer_bytes"))
            allocation = transient + int(row["slug_geometry_resident_bytes"])
            if header.get("schema") in ("3", "4"):
                fresh = int(row["triangle_vertex_bytes"])
                reused = int(row["triangle_reused_bytes"])
                retained = int(row["triangle_cache_bytes"])
                if lane == "bitmap" or header["schema"] == "4":
                    if frame == 0:
                        cached = fresh
                    require(0 < cached == retained and
                            (fresh, reused) == ((cached, 0) if frame == 0 else (0, cached)),
                            f"unexpected {lane} triangle reuse")
                else:
                    require(reused == retained == 0, "Slug used bitmap cache")
                allocation += reused
                require("image_vertex_bytes" in row, "missing resource accounting")
            # Historical runs predate image and mask accounting.
            if "image_vertex_bytes" in row:
                extra = int(row["image_vertex_bytes"]) + int(row["clip_mask_bytes"])
                require(transient + extra == int(row["transient_buffer_allocation_bytes"]),
                        "transient allocation sum mismatch")
                allocation += extra + int(row["image_texture_referenced_bytes"])
                require(row["used_noop_clip_mask"] in ("true", "false"), "invalid empty mask flag")
                if row["used_noop_clip_mask"] == "true":
                    allocation += int(row["noop_clip_mask_bytes"])
            require(allocation == int(row["ui_gpu_mem_bytes"]), "UI byte sum mismatch")
            require(int(row["host_gpu_mem_bytes"]) == 1920 * 1080 * 4,
                    "unexpected host target bytes")
    return lane, rows


def main():
    paths = ([Path(p) for p in sys.argv[1:]] or
             [CAPTURES / f"run-{n}.log" for n in range(1, 4)])
    require(len(paths) == 3, "expected three independent process captures")
    lanes, runs = zip(*(load_run(path) for path in paths))
    require(len(set(lanes)) == 1, "cannot mix text lanes")
    require(len({len(run) for run in runs}) == 1, "cannot mix two- and three-scene captures")
    result = {}
    for overlay in OVERLAYS[len(runs[0])]:
        cold = [row for run in runs for row in run
                if row["overlay"] == overlay and row["phase"] == "cold"]
        warm = [row for run in runs for row in run
                if row["overlay"] == overlay and row["phase"] == "warm"]
        timing = {}
        for key in ("cpu_update_ms", "cpu_ui_ms", "ui_cpu_ms", "cpu_render_ms",
                    "slug_prepare_ms", "gpu_hud_raw_ms"):
            if key == "slug_prepare_ms" and lanes[0] == "bitmap":
                timing[key] = "unavailable"
                continue
            values = sorted(float(row[key]) for row in warm)
            timing[key] = dict(cold=[float(row[key]) for row in cold],
                               warm_median=statistics.median(values),
                               warm_p95=values[math.ceil(0.95 * len(values)) - 1],
                               warm_max=max(values))
        byte_ranges = {}
        for key in cold[0]:
            if key.endswith("_bytes"):
                byte_ranges[key] = {
                    phase: [min(int(row[key]) for row in rows),
                            max(int(row[key]) for row in rows)]
                    for phase, rows in (("cold", cold), ("warm", warm))}
        result[overlay] = dict(
            cold_frames=len(cold), warm_frames=len(warm), timing=timing,
            bytes=byte_ranges,
            cold_cpu_over_1ms=sum(float(row["ui_cpu_ms"]) > 1 for row in cold),
            warm_cpu_over_1ms=sum(float(row["ui_cpu_ms"]) > 1 for row in warm),
            gpu_over_0_5ms=sum(row["gpu_hud_raw_ms"] > 0.5 for row in cold + warm))
    print(json.dumps(result, indent=2, allow_nan=False))


if __name__ == "__main__":
    try:
        main()
    except FileNotFoundError as error:
        guide = Path(__file__).with_name("README.md")
        sys.exit(f"Missing capture {error.filename}. See {guide} for capture and replay commands.")
