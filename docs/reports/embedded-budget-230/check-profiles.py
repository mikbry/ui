#!/usr/bin/env python3
"""Exercise both release HUD profiles on Metal and replay their full Cargo logs."""

import os
from pathlib import Path
import subprocess
import sys

from summarize import CAPTURES, require


REPORT = Path(__file__).resolve().parent
ROOT = REPORT.parents[2]
OUT = CAPTURES / "profiles"
LANES = {"slug": [], "bitmap": ["--no-default-features"]}


def capture(lane, test, name):
    path = OUT / f"{lane}-{name}.log"
    command = ["cargo", "test", "--release", "--locked", "-p", "host-embed-wgpu",
               *LANES[lane], test, "--", "--exact", "--ignored", "--nocapture", "--test-threads=1"]
    with path.open("w") as log:
        subprocess.run(command, cwd=ROOT, stdout=log, stderr=subprocess.STDOUT, check=True)
    output = path.read_text()
    require("test result: ok. 1 passed; 0 failed;" in output,
            f"{path}: expected exactly one passing {test}")
    require("schema=3 " in output, f"{path}: missing triangle cache accounting")
    require(f"text_lane={lane} " in output, f"{path}: expected {lane} header")
    # The geometry parser also accepts the archived two-scene layout.
    if test == "tests::profile_embedded_hud_geometry":
        require(output.count("\nframe_stats ") == 183, f"{path}: expected 183 geometry frames")
    return path


def main():
    os.environ.update(CARGO_BUILD_JOBS="2", WGPU_BACKEND="metal")
    os.environ.pop("MIKUI_HUD_PROFILE_HANDHELD", None)
    OUT.mkdir(parents=True, exist_ok=True)
    for flags in LANES.values():
        subprocess.run(["cargo", "test", "--release", "--locked", "-p", "host-embed-wgpu",
                        *flags, "--no-run"], cwd=ROOT, check=True)

    stages = []
    for lane in LANES:
        runs = [capture(lane, "tests::profile_embedded_hud_geometry", n) for n in range(1, 4)]
        summary = subprocess.check_output([sys.executable, REPORT / "summarize.py", *runs])
        (OUT / f"{lane}.json").write_bytes(summary)
        stages.append(capture(lane, "profile::profile_embedded_hud_stages", "stages"))
        print(f"{lane}: 3 × 183 geometry frames passed")

    summary = subprocess.check_output([sys.executable, REPORT / "stage-attribution/summarize.py",
                                       *stages])
    (OUT / "stages.json").write_bytes(summary)
    print(f"Both 122-frame stage profiles passed. Logs and summaries in {OUT}")


if __name__ == "__main__":
    main()
