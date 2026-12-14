#!/usr/bin/env python3
"""Replay the published #230 captures and check the current three-scene layout."""

import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile

from summarize import require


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
        mixed = subprocess.run([*command, current, current, runs[0]], capture_output=True)
        require(mixed.returncode and b"cannot mix" in mixed.stderr, "expected mixed runs to fail")
        current.write_text(current.read_text().replace("overlay=Settings frame=1 ", "overlay=Settings frame=0 "))
        invalid = subprocess.run([*command, current, current, current], capture_output=True)
        require(invalid.returncode and b"out-of-order Settings" in invalid.stderr,
                "expected duplicate Settings frame to fail")
    print("Both historical summaries matched. Three-scene and negative checks passed.")


if __name__ == "__main__":
    main()
