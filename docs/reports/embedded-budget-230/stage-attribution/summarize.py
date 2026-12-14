#!/usr/bin/env python3
"""Validate complete #230 stage captures and summarize each lane/phase.

Usage: python3 summarize.py [slug.log bitmap.log]
By default, read logs from target/embedded-budget-230/stage-attribution/.
Accepts extracted evidence or full Cargo logs. No third-party dependencies.
"""

import json
import math
from pathlib import Path
import shlex
import statistics
import sys


CAPTURES = Path(__file__).resolve().parents[4] / "target/embedded-budget-230/stage-attribution"
PHASES = ("cold", "warm_before", "mutation", "warm_after")
UNAVAILABLE = ("cpu_tessellate_ms", "cpu_pack_ms", "cpu_buffer_create_ms",
               "cpu_pass_encode_ms", "gpu_cube_ms", "gpu_frame_ms")
TIMINGS = ("cpu_update_ms", "cpu_build_ms", "cpu_encode_ms", "ui_cpu_ms",
           "cpu_render_ms", "slug_prepare_ms", "cpu_encode_other_ms", "gpu_hud_ms")


def require(condition, message):
    if not condition:
        raise ValueError(message)


def fields(line):
    words = shlex.split(line)
    pairs = [word.split("=", 1) for word in words if "=" in word]
    result = dict(pairs)
    require(len(result) == len(pairs), "duplicate field")
    return result


def load_capture(path):
    lines = path.read_text().splitlines()
    headers = [fields(line.split("hud_stage_profile ", 1)[1]) for line in lines
               if "hud_stage_profile " in line]
    require(len(headers) == 1, f"{path.name}: expected one stage profile header")
    header = headers[0]
    require(header.get("schema") in ("1", "2", "3", "4"), "unsupported stage schema")
    expected = dict(mode="offscreen", backend="Metal",
                    target_px="1920x1080", scene_size="1920x1080",
                    format="Bgra8UnormSrgb", cold_frames="1", warm_before_frames="60",
                    mutation_frames="1", warm_after_frames="60",
                    mutation="quit_selection_cancel_to_quit")
    expected.update({key: "unavailable" for key in UNAVAILABLE})
    require(all(header.get(k) == v for k, v in expected.items()),
            "unexpected configuration/availability")
    lane = header["text_lane"]
    require(lane in ("slug", "bitmap"), "unknown text lane")
    period = float(header["timestamp_period_ns"])
    require(math.isfinite(period) and period > 0, "invalid timestamp period")
    rows = [fields(line) for line in lines if line.startswith("hud_stage_frame ")]
    require([int(row["frame"]) for row in rows] == list(range(122)),
            "expected 122 ordered, unique frames")
    previous_end = 0
    cached = 0
    for frame, row in enumerate(rows):
        expected_phase = ("cold" if frame == 0 else "warm_before" if frame <= 60
                          else "mutation" if frame == 61 else "warm_after")
        require(row["phase"] == expected_phase, "incorrect phase")
        for key in TIMINGS:
            if lane == "bitmap" and key == "slug_prepare_ms":
                require(row[key] == "unavailable", "bitmap Slug timing must be unavailable")
            else:
                value = float(row[key])
                require(math.isfinite(value) and value >= 0, f"invalid timing: {key}")
        for key, value in row.items():
            if key.endswith("_bytes"):
                require(int(value) >= 0, f"negative byte counter: {key}")
        total = sum(float(row[key]) for key in
                    ("cpu_update_ms", "cpu_build_ms", "cpu_encode_ms"))
        require(abs(total - float(row["ui_cpu_ms"])) <= 0.0000021,
                "CPU stage sum mismatch")
        slug_ms = float(row["slug_prepare_ms"]) if lane == "slug" else 0
        require(abs(float(row["cpu_encode_ms"]) - slug_ms -
                    float(row["cpu_encode_other_ms"])) <= 0.0000016,
                "nested Slug/residual sum mismatch")
        require(float(row["cpu_render_ms"]) >= float(row["cpu_encode_ms"]),
                "encode exceeds enclosing render interval")
        begin, end = (int(row[key]) for key in
                      ("gpu_hud_begin_tick", "gpu_hud_end_tick"))
        require(previous_end < begin < end, "stale/out-of-order GPU ticks")
        previous_end = end
        gpu_ms = (end - begin) * period / 1e6
        require(abs(gpu_ms - float(row["gpu_hud_ms"])) <= 0.00000051,
                "GPU ticks disagree with logger duration")
        row["gpu_hud_ms"] = gpu_ms  # Summarize raw ticks, without logger rounding.
        triangle = int(row["triangle_buffer_allocation_bytes"])
        shadow = int(row["shadow_buffer_allocation_bytes"])
        draw = int(row["slug_draw_buffer_allocation_bytes"])
        transient = int(row["transient_buffer_allocation_bytes"])
        resident = int(row["slug_geometry_resident_bytes"])
        upload = int(row["slug_geometry_upload_bytes"])
        image = masks = textures = shared_mask = 0
        reused = 0
        if header["schema"] in ("3", "4"):
            reused = int(row["triangle_reused_bytes"])
            retained = int(row["triangle_cache_bytes"])
            if lane == "bitmap" or header["schema"] == "4":
                rebuild = expected_phase in ("cold", "mutation")
                if rebuild:
                    cached = triangle
                require(0 < cached == retained and
                        (triangle, reused) == ((cached, 0) if rebuild else (0, cached)),
                        f"unexpected {lane} triangle reuse")
            else:
                require(reused == retained == 0, "Slug used bitmap cache")
        if header["schema"] != "1":
            image = int(row["image_vertex_bytes"])
            masks = int(row["clip_mask_bytes"])
            textures = int(row["image_texture_referenced_bytes"])
            require(int(row["image_texture_allocated_bytes"]) <= textures,
                    "new texture missing from frame references")
            require(int(row["image_geometry_init_bytes"]) == image, "image init mismatch")
            require(row["used_noop_clip_mask"] in ("true", "false"), "invalid empty mask flag")
            if row["used_noop_clip_mask"] == "true":
                shared_mask = int(row["noop_clip_mask_bytes"])
        require(transient == triangle + shadow + draw + image + masks,
                "transient allocation sum mismatch")
        require(int(row["ui_gpu_mem_bytes"]) == transient + reused + resident + textures + shared_mask,
                "UI memory sum mismatch")
        require(int(row["host_gpu_mem_bytes"]) == 1920 * 1080 * 4, "host target byte mismatch")
        require(triangle == int(row["triangle_geometry_init_bytes"]), "triangle init mismatch")
        require(shadow == int(row["shadow_geometry_init_bytes"]), "shadow init mismatch")
        require(int(row["geometry_upload_bytes"]) == triangle + shadow + image + upload,
                "geometry upload sum mismatch")
        if lane == "slug":
            require((upload > 0) == (frame == 0), "unexpected Slug geometry upload")
            require(0 < int(row["slug_cache_used_bytes"]) <=
                    int(row["slug_cache_allocated_bytes"]), "invalid Slug cache accounting")
            require(resident <= int(row["slug_cache_allocated_bytes"]),
                    "referenced arenas exceed cache allocation")
        else:
            require(all(int(row[key]) == 0 for key in (
                "slug_draw_buffer_allocation_bytes", "slug_geometry_resident_bytes",
                "slug_geometry_upload_bytes", "slug_cache_allocated_bytes",
                "slug_cache_used_bytes", "slug_cpu_path_bytes")), "bitmap has Slug bytes")
    return header, rows


def summarize(header, rows):
    result = {"header": header, "phases": {}}
    for phase in PHASES:
        samples = [row for row in rows if row["phase"] == phase]
        timing = {}
        for key in TIMINGS:
            if samples[0][key] == "unavailable":
                timing[key] = "unavailable"
                continue
            values = sorted(float(row[key]) for row in samples)
            timing[key] = dict(median=statistics.median(values),
                               p95=values[math.ceil(0.95 * len(values)) - 1],
                               max=max(values))
        byte_ranges = {key: [min(int(row[key]) for row in samples),
                             max(int(row[key]) for row in samples)]
                       for key in samples[0] if key.endswith("_bytes")}
        result["phases"][phase] = dict(
            frames=len(samples), timing=timing, bytes=byte_ranges,
            cpu_over_1ms=sum(float(row["ui_cpu_ms"]) > 1 for row in samples),
            gpu_over_0_5ms=sum(row["gpu_hud_ms"] > 0.5 for row in samples))
    return result


def main():
    paths = ([Path(p) for p in sys.argv[1:]] or
             [CAPTURES / f"{lane}.log" for lane in ("slug", "bitmap")])
    require(len(paths) == 2, "expected one capture per text lane")
    result = {}
    for path in paths:
        header, rows = load_capture(path)
        lane = header["text_lane"]
        require(lane not in result, "duplicate text lane")
        result[lane] = summarize(header, rows)
    print(json.dumps(result, indent=2, allow_nan=False))


if __name__ == "__main__":
    try:
        main()
    except FileNotFoundError as error:
        guide = Path(__file__).with_name("README.md")
        sys.exit(f"Missing capture {error.filename}. See {guide} for capture and replay commands.")
