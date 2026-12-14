#!/usr/bin/env python3
"""Run the locked host-stage validation matrix sequentially, outside captures.

Usage: python3 validate.py NEW_LOG_DIRECTORY
Includes the prior stage report's separated 62-command matrix and current host
input-coordinate/text showcase feature lanes. Does not suppress diagnostics.
"""

import json
import argparse
import fcntl
import os
from pathlib import Path
import re
import shlex
import subprocess
import time

from prepare import ROOT


def commands():
    prior = (Path(__file__).resolve().parent.parent / "validation.md").read_text()
    matrix = [shlex.split(command) for command in re.findall(r"\| (?:0|101) \| `(cargo [^`]+)` \|", prior)]
    if len(matrix) != 62:
        raise ValueError("prior validation matrix changed; review commands before running")
    # Replay the ordinary bitmap suite with its original WgpuApp coverage.
    for command in matrix:
        if command[3:7] == ["-p", "mikui-wgpu", "--all-targets", "--no-default-features"]:
            command[7:7] = ["--features", "winit"]
    for package in ("atoms-on-wgpu", "text", "vector-showcase"):
        for features in (("--features", "slug"), ("--no-default-features",)):
            for operation in ("test", "build", "clippy"):
                command = ["cargo", operation, "--locked", "-p", package, "--all-targets", *features]
                if operation == "clippy":
                    command += ["--", "-D", "warnings"]
                matrix.append(command)
    for operation in ("test", "build", "clippy"):
        command = ["cargo", operation, "--locked", "-p", "host-embed-wgpu", "--all-targets",
                   "--features", "game,input-coordinate-probe"]
        if operation == "clippy":
            command += ["--", "-D", "warnings"]
        matrix.append(command)
    matrix.append(["cargo", "clippy", "--locked", "-p", "mikui-text", "--all-targets",
                   "--features", "opentype-shaping", "--", "-D", "warnings"])
    return matrix


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--gate", type=Path,
                        help="shared advisory lock used by cooperating host workloads")
    args = parser.parse_args()
    gate = args.gate.open("a+") if args.gate else None
    if gate:
        fcntl.flock(gate, fcntl.LOCK_EX | fcntl.LOCK_NB)
    output = args.output.resolve()
    output.mkdir(parents=True, exist_ok=False)
    (output / "tmp").mkdir()
    env = os.environ.copy()
    env.update(CARGO_BUILD_JOBS="2", CARGO_INCREMENTAL="0",
               CARGO_PROFILE_DEV_DEBUG="0", CARGO_PROFILE_TEST_DEBUG="0", CARGO_PROFILE_RELEASE_DEBUG="0",
               CARGO_TARGET_DIR=str(ROOT / "target/cpu-attribution/target-control"),
               TMPDIR=str(output / "tmp"), WGPU_BACKEND="metal")
    results = []
    for index, command in enumerate(commands(), 1):
        print(f"[{index}] {shlex.join(command)}", flush=True)
        started = time.monotonic()
        with (output / f"{index:02}.log").open("w") as log:
            result = subprocess.run(command, cwd=ROOT, env=env, stdout=log, stderr=subprocess.STDOUT)
        results.append(dict(index=index, command=command, exit=result.returncode,
                            elapsed_seconds=round(time.monotonic() - started, 3), log=f"{index:02}.log"))
        (output / "results.json").write_text(json.dumps(results, indent=2) + "\n")
        print(f"    exit={result.returncode}", flush=True)
    failures = [r["index"] for r in results if r["exit"]]
    print(f"Completed {len(results)} commands; failed indices: {failures}", flush=True)
    if gate:
        gate.close()
    raise SystemExit(bool(failures))


if __name__ == "__main__":
    main()
