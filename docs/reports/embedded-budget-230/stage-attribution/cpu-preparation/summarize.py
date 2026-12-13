#!/usr/bin/env python3
"""Validate complete paired captures, including matching resources and sidecars.

Usage: python3 summarize.py [CAPTURE_DIRECTORY]
The legacy parser checks every normal fixture row before probe data is joined.
"""

import importlib.util
import json
import math
from pathlib import Path
import statistics
import sys

from prepare import STAGES

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("legacy_stage_summary", HERE.parent / "summarize.py")
legacy = importlib.util.module_from_spec(spec)
spec.loader.exec_module(legacy)
require = legacy.require


def distribution(values):
    values = sorted(values)
    return dict(median=statistics.median(values),
                p95=values[math.ceil(0.95 * len(values)) - 1], max=max(values))


def load_capture(path, mode):
    header, rows = legacy.load_capture(path)
    sidecars = [legacy.fields(line) for line in path.read_text().splitlines()
                if line.startswith("hud_cpu_attribution ")]
    if mode == "control":
        require(not sidecars, "control contains probe instrumentation")
        return header, rows
    require([int(row["frame"]) for row in sidecars] == list(range(122)),
            "expected one ordered probe sidecar for each frame")
    for row, sidecar in zip(rows, sidecars):
        require(sidecar["phase"] == row["phase"], "sidecar phase mismatch")
        for stage in STAGES:
            value = float(sidecar[stage + "_ms"])
            require(math.isfinite(value) and value >= 0, "invalid probe duration")
            row[stage + "_ms"] = value
        slug = float(row["slug_prepare_ms"]) if header["text_lane"] == "slug" else 0
        residual = float(row["cpu_encode_ms"]) - slug - sum(row[s + "_ms"] for s in STAGES)
        require(residual >= -0.000005, "disjoint probe durations exceed inclusive encode")
        # Rounding tolerance only; do not silently clamp unexplained large negatives.
        row["residual_ms"] = residual
    return header, rows


def run_summary(header, rows, mode):
    result = legacy.summarize(header, rows)
    warm = [row for row in rows if row["phase"].startswith("warm_")]
    result["warm"] = dict(frames=len(warm),
                          cpu=distribution([float(r["ui_cpu_ms"]) for r in warm]),
                          encode=distribution([float(r["cpu_encode_ms"]) for r in warm]),
                          gpu=distribution([float(r["gpu_hud_ms"]) for r in warm]),
                          over_1ms=sum(float(r["ui_cpu_ms"]) > 1 for r in warm))
    tail = sorted(warm, key=lambda row: float(row["ui_cpu_ms"]), reverse=True)[:6]
    # Keep full same-frame evidence for the six largest warm CPU samples.
    result["warm"]["largest_six_frames"] = tail
    if mode == "probe":
        timings = tuple(s + "_ms" for s in STAGES) + ("residual_ms",)
        if header["text_lane"] == "slug":
            timings += ("slug_prepare_ms",)
        result["warm"]["stages"] = {key: distribution([float(r[key]) for r in warm]) for key in timings}
        total = sum(float(r["cpu_encode_ms"]) for r in warm)
        result["warm"]["encode_time_fraction"] = {
            key: sum(float(r[key]) for r in warm) / total for key in timings}
        result["warm"]["largest_six_stage_means_ms"] = {
            key: statistics.mean(float(r[key]) for r in tail) for key in timings}
        tail_ids = {r["frame"] for r in tail}
        rest = [r for r in warm if r["frame"] not in tail_ids]
        result["warm"]["other_114_stage_means_ms"] = {
            key: statistics.mean(float(r[key]) for r in rest) for key in timings}
    return result


def summarize(directory):
    builds = json.loads((directory / "builds.json").read_text())
    require(set(builds) == {f"{lane}-{mode}" for lane in ("slug", "bitmap")
                            for mode in ("control", "probe")}, "incomplete build identities")
    for name, build in builds.items():
        profile = build["profile"]
        require(profile["opt_level"] == "3" and profile["debuginfo"] == 0
                and profile["debug_assertions"] is False and profile["test"] is True,
                "expected optimized test executable without debug info/assertions")
        require(build["features"] == (["default", "slug"] if name.startswith("slug-") else []),
                "unexpected host feature scope")
        require(len(build["sha256"]) == 64 and all(c in "0123456789abcdef" for c in build["sha256"]),
                "invalid executable hash")
    for lane in ("slug", "bitmap"):
        require(builds[f"{lane}-control"]["sha256"] != builds[f"{lane}-probe"]["sha256"],
                "control and probe executables are identical")
    order = json.loads((directory / "order.json").read_text())
    require([entry["sequence"] for entry in order] == list(range(1, 21)), "capture order incomplete")
    expected_order = []
    for repeat in range(1, 6):
        lanes = ("slug", "bitmap") if repeat % 2 else ("bitmap", "slug")
        modes = ("control", "probe") if repeat % 2 else ("probe", "control")
        expected_order.extend((lane, mode, repeat) for lane in lanes for mode in modes)
    require([(e["lane"], e["mode"], e["repeat"]) for e in order] == expected_order,
            "capture sequence does not match alternating paired protocol")
    result = dict(schema=1, runs=[], pairs=[])
    identity = None
    resources = {}
    captures = {}
    for entry in order:
        require(entry["exit"] == 0, "failed capture")
        lane, mode, repeat = (entry[key] for key in ("lane", "mode", "repeat"))
        require(entry["log"] == f"{lane}-{mode}-{repeat}.log", "capture filename mismatch")
        header, rows = load_capture(directory / entry["log"], mode)
        require(header["text_lane"] == lane, "wrong lane")
        current_identity = {key: header[key] for key in
                            ("adapter", "backend", "target_px", "scene_size", "format", "timestamp_period_ns")}
        if identity is None:
            identity = current_identity
        require(current_identity == identity, "adapter/target/timestamp scope changed")
        byte_rows = [{key: value for key, value in row.items() if key.endswith("_bytes")} for row in rows]
        if lane not in resources:
            resources[lane] = byte_rows
        require(byte_rows == resources[lane], "frame resource scope changed between runs/modes")
        summary = run_summary(header, rows, mode)
        captures[lane, mode, repeat] = summary
        result["runs"].append(dict(**entry, summary=summary))
    for lane in ("slug", "bitmap"):
        for repeat in range(1, 6):
            control = captures[lane, "control", repeat]["warm"]["cpu"]
            probe = captures[lane, "probe", repeat]["warm"]["cpu"]
            result["pairs"].append(dict(lane=lane, repeat=repeat,
                                         probe_minus_control_median_ms=probe["median"] - control["median"],
                                         probe_minus_control_p95_ms=probe["p95"] - control["p95"]))
    result["identity"] = identity
    return result


def main():
    if len(sys.argv) != 2:
        raise SystemExit("usage: summarize.py CAPTURE_DIRECTORY")
    directory = Path(sys.argv[1])
    print(json.dumps(summarize(directory), indent=2, allow_nan=False))


if __name__ == "__main__":
    main()
