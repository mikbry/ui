#!/usr/bin/env python3
"""Validate complete #250 production-seam runs; preserve every sample and tail."""
import argparse
import copy
import gzip
import hashlib
import json
import math
import statistics
from collections import Counter
from pathlib import Path

ID = "host-local-exact-region-feasibility-v1"
MEMORY = (
    "scratch_logical_bytes", "host_source_output_logical_bytes",
    "triangle_allocation_bytes", "shadow_allocation_bytes",
    "slug_draw_allocation_bytes", "slug_geometry_resident_bytes",
    "blur_transient_buffer_bytes",
)


def require(condition, message):
    if not condition:
        raise ValueError(message)


def timing_cases():
    cases = []
    for size in [(1920, 1080), (3840, 2160)]:
        for dpr in [1, 4]:
            cases.extend((*size, dpr, 64, "scene", layout)
                         for layout in ["quarter", "grouped", "mixed", "full"])
            cases.extend((*size, dpr, 128, "alpha", layout)
                         for layout in ["quarter", "grouped", "mixed"])
    return cases + [(640, 360, 1, 64, "scene", "quarter"),
                    (1921, 1081, 1, 64, "scene", "mixed"),
                    (1921, 1081, 4, 64, "scene", "mixed"),
                    (1920, 1080, 1, 64, "scene", "empty"),
                    (1920, 1080, 1, 64, "scene", "solid")]


def quality_cases():
    cases = []
    for size in [(1920, 1080), (1921, 1081), (640, 360), (3841, 2161), (1920, 1080)]:
        for dpr in [1, 4]:
            for kind in ["scene", "alpha"]:
                cases.extend((*size, dpr, kind, layout, False, False) for layout in
                             ["quarter", "grouped", "mixed", "full", "solid", "empty", "edge", "adjacent"])
    cases.extend([(1920, 1080, 1.5, "scene", "mixed", False, False),
                  (1920, 1079, 1, "scene", "mixed", False, False),
                  (3842, 2162, 1, "scene", "mixed", False, False)])
    for dpr in [1, 1.5]:
        cases.extend([(1920, 1080, dpr, "scene", "mixed", True, False),
                      (1920, 1080, dpr, "scene", "mixed", False, True)])
    return cases


def selected(width, layout, dpr, mismatch=False, nonuniform=False, height=1080):
    if not 1920 <= width <= 3841 or not 1080 <= height <= 2161 or mismatch or nonuniform or dpr not in (1, 4):
        return 0
    return {"quarter": 1, "grouped": 3, "mixed": 2, "edge": 1, "adjacent": 2}.get(layout, 0)


def finite_number(value):
    return type(value) in (float, int) and math.isfinite(value) and value >= 0


def check_memory(record, timing=False):
    memory = record["memory"]
    require(set(memory) == set(MEMORY), "memory scope changed")
    require(all(type(v) is int and v >= 0 for v in memory.values()), "invalid memory")
    pixels = record["width"] * record["height"]
    scratch = 0 if timing and record["layout"] in ("empty", "solid") else pixels * 4
    require(memory["scratch_logical_bytes"] == scratch, "scratch is full resolution")
    require(memory["host_source_output_logical_bytes"] == pixels * 8, "host bytes")


def validate(raw):
    reconciled = raw["schema"] == "host-region-250/2"
    require(raw["schema"] in ("host-region-250/1", "host-region-250/2") and raw["candidate"] == ID, "identity")
    expected_timings = Counter({("Metal", True): 3})
    if reconciled:
        expected_timings[("Metal", False)] = 3
    require(len(raw["quality_runs"]) == 4 and len(raw["timing_runs"]) == sum(expected_timings.values()), "complete runs")
    lanes = []
    for run in raw["quality_runs"]:
        header, records = run["header"], run["records"]
        require(header["type"] == "quality_header" and header["candidate"] == ID, "quality header")
        backend = "Metal" if "Metal" in header["adapter"] else "Vulkan"
        require(backend in header["adapter"], "adapter")
        lanes.append((backend, header["slug"]))
        require(len(records) == len(quality_cases()), "complete quality matrix")
        for record, expected in zip(records, quality_cases()):
            key = tuple(record[k] for k in ("width", "height", "dpr", "content", "layout", "source_mismatch", "nonuniform"))
            require(record["type"] == "quality" and key == expected, "quality order/axes")
            require(record["mismatched_bytes"] == record["max_error"] == 0, "exact quality")
            require(record["selected_draws"] == selected(key[0], key[4], key[2], key[5], key[6], key[1]), "quality dispatch")
            check_memory(record)
    require(set(lanes) == {(b, s) for b in ("Metal", "Vulkan") for s in (False, True)}, "adapter/feature lanes")
    timing_lanes = []
    for run in raw["timing_runs"]:
        header, records = run["header"], run["records"]
        require(header["type"] == "timing_header" and header["candidate"] == ID, "timing identity")
        backend = "Metal" if "Metal" in header["adapter"] else "Vulkan"
        require(backend in header["adapter"] and type(header["slug"]) is bool, "timing adapter/feature")
        timing_lanes.append((backend, header["slug"]))
        require(header["interval"] == "min actual pass beginning to max actual pass end; empty uses markers", "actual-pass interval required")
        require(header["cold"] == 1 and header["warm"] == 100, "sample count")
        require(finite_number(header["period_ns"]) and header["period_ns"] > 0, "timestamp period")
        require(len(records) == len(timing_cases()) * 202, "complete timing matrix")
        cursor = 0
        for case, expected in enumerate(timing_cases()):
            for frame in range(101):
                pair = records[cursor:cursor + 2]
                cursor += 2
                for order, record in enumerate(pair):
                    key = tuple(record[k] for k in ("width", "height", "dpr", "radius", "content", "layout"))
                    require(key == expected and record["case"] == case and record["type"] == "timing", "timing order/axes")
                    algorithm = "region" if (frame + order) % 2 else "full"
                    require(record["frame"] == frame and record["order"] == order and record["algorithm"] == algorithm, "paired order")
                    require(record["phase"] == ("cold" if frame == 0 else "warm"), "phase")
                    require(record["end_tick"] > record["begin_tick"] >= 0, "timestamp order")
                    count = {"quarter": 4, "grouped": 10, "mixed": 10, "full": 4, "solid": 1, "empty": 0}[record["layout"]]
                    require(record["actual_pass_count"] == count, "actual pass count")
                    ticks = record["pass_ticks"]
                    require(len(ticks) == max(count, 1) and all(len(t) == 2 and t[1] > t[0] >= 0 for t in ticks), "pass ticks")
                    require(record["begin_tick"] == min(t[0] for t in ticks) and record["end_tick"] == max(t[1] for t in ticks), "GPU envelope")
                    gpu = (record["end_tick"] - record["begin_tick"]) * header["period_ns"] / 1e6
                    require(math.isclose(record["gpu_ms"], gpu, rel_tol=1e-6), "GPU clock")
                    require(all(finite_number(record[k]) for k in ("cpu_encode_ms", "submit_wait_ms", "setup_ms", "scene_build_ms", "gpu_ms")), "CPU/GPU clock")
                    require(record["selected_draws"] == (selected(key[0], key[5], key[2]) if algorithm == "region" else 0), "timing dispatch")
                    check_memory(record, timing=True)
                require(pair[0]["memory"] == pair[1]["memory"], "no memory savings claimed")
    require(Counter(timing_lanes) == expected_timings, "complete timing adapter/feature lanes")


def stats(values):
    values = sorted(values)
    return {"median": statistics.median(values), "p95": values[math.ceil(len(values) * .95) - 1], "max": values[-1]}


def summarize(raw):
    rows = []
    for index, run in enumerate(raw["timing_runs"], 1):
        for case, axes in enumerate(timing_cases()):
            row = dict(zip(("width", "height", "dpr", "radius", "content", "layout"), axes))
            row.update(run=index, case=case, eligible=bool(selected(axes[0], axes[5], axes[2])))
            if raw["schema"] == "host-region-250/2":
                row.update(backend="Metal" if "Metal" in run["header"]["adapter"] else "Vulkan", slug=run["header"]["slug"])
            for algorithm in ("full", "region"):
                records = [r for r in run["records"] if r["case"] == case and r["algorithm"] == algorithm]
                warm = records[1:]
                row[algorithm] = {clock: stats([r[clock] for r in warm]) for clock in ("gpu_ms", "cpu_encode_ms", "submit_wait_ms")}
                # Pass order follows the production planner. Pass durations
                # may overlap; never add these to the measured GPU envelope.
                if axes[5] not in ("empty", "solid"):
                    labels = (["ui", "horizontal", "composite"] *
                              (3 if axes[5] in ("grouped", "mixed") else 1)) + ["ui"]
                else:
                    labels = ["empty_markers" if axes[5] == "empty" else "ui"]
                row[algorithm]["pass_gpu_ms"] = [
                    {"index": i, "stage": stage, **stats([
                        (r["pass_ticks"][i][1] - r["pass_ticks"][i][0]) *
                        run["header"]["period_ns"] / 1e6 for r in warm])}
                    for i, stage in enumerate(labels)]
                row[algorithm].update(first_use=records[0], memory=warm[0]["memory"], setup_ms=records[0]["setup_ms"])
            row["gpu_ratio"] = {s: row["region"]["gpu_ms"][s] / row["full"]["gpu_ms"][s] for s in ("median", "p95")}
            row["passes_20_percent_gate"] = all(r <= .8 for r in row["gpu_ratio"].values())
            rows.append(row)
    eligible = [r for r in rows if r["eligible"] and r.get("backend", "Metal") == "Metal"]
    failure_keys = ("run", "case", "width", "height", "dpr", "radius", "content", "layout", "gpu_ratio")
    if raw["schema"] == "host-region-250/2":
        failure_keys += ("backend", "slug")
    failures = [{k: row[k] for k in failure_keys} for row in eligible if not row["passes_20_percent_gate"]]
    return {"schema": "host-region-summary-250/2" if raw["schema"] == "host-region-250/2" else "host-region-summary-250/1", "candidate": ID,
            "quality_cases": sum(len(r["records"]) for r in raw["quality_runs"]),
            "timing_intervals": sum(len(r["records"]) for r in raw["timing_runs"]),
            "gate": {"required_gpu_median_and_p95_ratio_max": .8, "eligible_comparisons": len(eligible), "passing": len(eligible) - len(failures), "failures": failures, "promote": not failures}, "timings": rows}


def read_logs(paths):
    raw = {"schema": "host-region-250/1", "candidate": ID, "quality_runs": [], "timing_runs": []}
    for path in paths:
        current = None
        for line in Path(path).read_text().splitlines():
            if "region_json " not in line:
                continue
            record = json.loads(line.split("region_json ", 1)[1])
            if record["type"].endswith("_header"):
                current = {"header": record, "records": []}
                raw["quality_runs" if record["type"] == "quality_header" else "timing_runs"].append(current)
            else:
                require(current is not None, "record without header")
                current["records"].append(record)
    return raw


def self_test(raw):
    def quality(data):
        return data["quality_runs"][0]["records"][0]

    def timing(data):
        return data["timing_runs"][0]["records"][0]

    corruptions = [
        lambda d: d.update(candidate="other"),
        lambda d: d["quality_runs"].pop(),
        lambda d: d["quality_runs"][0]["records"].pop(),
        lambda d: d["quality_runs"][0]["records"].__setitem__(1, quality(d)),
        lambda d: quality(d).update(max_error=1),
        lambda d: quality(d).update(selected_draws=0),
        lambda d: quality(d)["memory"].update(scratch_logical_bytes=4),
        lambda d: d["timing_runs"].pop(),
        lambda d: d["timing_runs"][0]["records"].pop(),
        lambda d: timing(d).update(algorithm="region"),
        lambda d: timing(d).update(frame=1),
        lambda d: timing(d).update(phase="warm"),
        lambda d: timing(d).update(end_tick=0),
        lambda d: timing(d).update(gpu_ms=0),
        lambda d: timing(d).update(actual_pass_count=0),
        lambda d: timing(d)["pass_ticks"][0].__setitem__(1, 0),
        lambda d: timing(d).update(cpu_encode_ms=float("nan")),
        lambda d: d["timing_runs"][0]["header"].update(interval="markers only"),
    ]
    for mutate in corruptions:
        changed = copy.deepcopy(raw)
        mutate(changed)
        try:
            validate(changed)
        except ValueError:
            continue
        raise AssertionError("corrupt artifact accepted")
    print(f"Rejected {len(corruptions)} corruptions")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("logs", nargs="*")
    parser.add_argument("--from-raw", type=Path)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--self-test", action="store_true")
    parser.add_argument("--reconciled", action="store_true", help="Require three Metal timing runs per text lane and both quality lanes on each backend")
    args = parser.parse_args()
    require(bool(args.logs) != bool(args.from_raw), "choose logs or raw")
    raw = json.loads(gzip.decompress(args.from_raw.read_bytes())) if args.from_raw else read_logs(args.logs)
    if args.reconciled:
        raw["schema"] = "host-region-250/2"
    validate(raw)
    if args.self_test:
        self_test(raw)
    payload = (json.dumps(raw, sort_keys=True, separators=(",", ":")) + "\n").encode()
    summary = summarize(raw)
    summary["raw_sha256"] = hashlib.sha256(payload).hexdigest()
    args.output.mkdir(parents=True, exist_ok=True)
    (args.output / "host-region-raw.json.gz").write_bytes(gzip.compress(payload, mtime=0))
    (args.output / "host-region-summary.json").write_text(json.dumps(summary, indent=2, sort_keys=True) + "\n")
    print(json.dumps({
        "quality_cases": summary["quality_cases"],
        "timing_intervals": summary["timing_intervals"],
        "passing": summary["gate"]["passing"],
        "eligible_comparisons": summary["gate"]["eligible_comparisons"],
        "promote": summary["gate"]["promote"],
    }))


if __name__ == "__main__":
    main()
