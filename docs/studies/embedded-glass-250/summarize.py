#!/usr/bin/env python3
"""Normalize probe logs without retaining local build paths.

python3 docs/studies/embedded-glass-250/summarize.py run1.log run2.log run3.log > measurements.json
"""

import json
import math
import statistics
import sys
from collections import defaultdict
from pathlib import Path


def summarize(paths):
    runs = []
    for path in paths:
        lines = Path(path).read_text().splitlines()
        headers = [line for line in lines if line.startswith("#250 timing adapter=")]
        if (len(headers) != 1 or "source=8px-checkerboard" not in headers[0]
                or "timing=actual-passes" not in headers[0]):
            raise ValueError("expected one actual-pass checkerboard timing run per log")
        samples = []
        groups = defaultdict(list)
        for line in lines:
            if not line.startswith("glass_sample "):
                continue
            sample = dict(item.split("=", 1) for item in line.split()[1:])
            for key in sample.keys() - {"case", "phase"}:
                sample[key] = float(sample[key]) if "." in sample[key] else int(sample[key])
            samples.append(sample)
            groups[(sample["width"], sample["height"], sample["case"])].append(sample)
        expected = {(w, h, case) for w, h in [(1920, 1080), (3840, 2160)]
                    for case in ["empty", "small", "large", "quarter"]}
        if set(groups) != expected:
            raise ValueError("incomplete case matrix")
        summaries = []
        for (width, height, case), frames in sorted(groups.items()):
            if [f["frame"] for f in frames] != list(range(31)):
                raise ValueError("expected one cold and 30 warm frames")
            if frames[0]["phase"] != "cold" or any(f["phase"] != "warm" for f in frames[1:]):
                raise ValueError("incorrect cold/warm labels")
            summary = {"width": width, "height": height, "case": case,
                       "setup_ms": frames[0]["setup_ms"],
                       "scratch_bytes": frames[0]["scratch_bytes"]}
            for metric in ["gpu_pass_ms", "cpu_encode_ms", "submit_wait_ms"]:
                values = sorted(f[metric] for f in frames[1:])
                summary[metric] = {"cold": frames[0][metric],
                                   "warm_median": statistics.median(values),
                                   "warm_p95": values[math.ceil(0.95 * len(values)) - 1]}
            summaries.append(summary)
        runs.append({"adapter_and_configuration": headers[0], "summary": summaries,
                     "samples": samples})
    return {"schema": "host-glass-250/1",
            "gpu_interval": "horizontal render-pass beginning to composite render-pass end; empty case uses two empty passes",
            "p95": "nearest rank within each run's 30 warm samples; no control subtraction",
            "runs": runs}


if __name__ == "__main__":
    if len(sys.argv) < 2:
        raise SystemExit("usage: summarize.py LOG [LOG ...]")
    print(json.dumps(summarize(sys.argv[1:]), indent=2))
