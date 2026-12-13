#!/usr/bin/env python3
"""Build first, then collect five alternating control/probe pairs per text lane.

Usage: python3 capture.py NEW_OUTPUT_DIRECTORY DISPOSABLE_WORKSPACE
The normal source and fixture are unmodified. No compilation overlaps captures.
Use --build-only, then --capture-only with the same paths to separate phases.
Cooperating host workloads may use --gate PATH for an exclusive advisory lock.
"""

import json
import hashlib
import argparse
import fcntl
import os
from pathlib import Path
import shutil
import subprocess

from prepare import ROOT


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("workspace", type=Path)
    phases = parser.add_mutually_exclusive_group()
    phases.add_argument("--build-only", action="store_true")
    phases.add_argument("--capture-only", action="store_true")
    parser.add_argument("--gate", type=Path,
                        help="shared advisory lock used by cooperating host workloads during capture")
    args = parser.parse_args()
    # Every cooperating build/test/capture must use the same path. Hold it
    # during builds too, so another process cannot build over a live capture.
    gate = args.gate.open("a+") if args.gate else None
    if gate:
        fcntl.flock(gate, fcntl.LOCK_EX | fcntl.LOCK_NB)
    output = args.output.resolve()
    probe = args.workspace.resolve()
    output.mkdir(parents=True, exist_ok=args.capture_only)
    local = output / "local"
    local.mkdir(exist_ok=args.capture_only)
    (local / "tmp").mkdir(exist_ok=args.capture_only)
    env = os.environ.copy()
    env.update(CARGO_BUILD_JOBS="2", CARGO_INCREMENTAL="0",
               CARGO_PROFILE_DEV_DEBUG="0", CARGO_PROFILE_TEST_DEBUG="0",
               CARGO_PROFILE_RELEASE_DEBUG="0",
               TMPDIR=str(local / "tmp"), WGPU_BACKEND="metal")
    for key in ("RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "MIKUI_HUD_PROFILE_HANDHELD"):
        if env.get(key):
            raise ValueError(f"unset {key} for normal locked fixture")
    binaries = {}
    builds = json.loads((output / "builds.json").read_text()) if args.capture_only else {}
    for lane in ("slug", "bitmap"):
        for mode, cwd in (("control", ROOT), ("probe", probe)):
            binary = local / f"{lane}-{mode}"
            if args.capture_only:
                expected = builds[f"{lane}-{mode}"]["sha256"]
                if hashlib.sha256(binary.read_bytes()).hexdigest() != expected:
                    raise ValueError("capture executable hash changed")
                binaries[lane, mode] = binary
                continue
            # Cargo's path-package artifact names can collide across source
            # copies. Never share a target directory between these two roots.
            env["CARGO_TARGET_DIR"] = str(ROOT / f".cpu-attribution-local/target-{mode}")
            command = ["cargo", "test", "--release", "--locked", "-p", "host-embed-wgpu"]
            if lane == "bitmap":
                command.append("--no-default-features")
            command += ["profile_embedded_hud_stages", "--no-run", "--message-format=json"]
            print(f"Building {lane}/{mode}", flush=True)
            result = subprocess.run(command, cwd=cwd, env=env, capture_output=True, text=True)
            (local / f"build-{lane}-{mode}.log").write_text(result.stdout + result.stderr)
            result.check_returncode()
            artifacts = [json.loads(line) for line in result.stdout.splitlines() if line.startswith("{")]
            host = [item for item in artifacts if item.get("reason") == "compiler-artifact"
                    and item.get("executable") and item.get("profile", {}).get("test")]
            executables = [item["executable"] for item in artifacts
                           if item.get("reason") == "compiler-artifact" and item.get("executable")
                           and item.get("profile", {}).get("test")]
            if len(executables) != 1:
                raise ValueError("expected one host test executable")
            shutil.copy2(executables[0], binary)
            binaries[lane, mode] = binary
            builds[f"{lane}-{mode}"] = dict(sha256=hashlib.sha256(binary.read_bytes()).hexdigest(),
                                            profile=host[0]["profile"], features=host[0]["features"])
    if not args.capture_only:
        (output / "builds.json").write_text(json.dumps(builds, indent=2) + "\n")
        for name in ("cpu-attribution.patch", "cpu-attribution-source.json"):
            shutil.copy2(probe / name, output / name)
    if args.build_only:
        print("Four binaries prepared; no measured intervals run.", flush=True)
        if gate:
            gate.close()
        return
    # Fail closed if sources changed since the disposable copy was prepared.
    sources = json.loads((output / "cpu-attribution-source.json").read_text())
    for relative, hashes in sources.items():
        for root, expected in ((ROOT, hashes["source_sha256"]),
                               (probe, hashes.get("instrumented_sha256", hashes["source_sha256"]))):
            if hashlib.sha256((root / relative).read_bytes()).hexdigest() != expected:
                raise ValueError(f"capture source hash changed: {relative}")
    if any(output.glob("*-*.log")) or (output / "order.json").exists():
        raise ValueError("refusing to overwrite existing capture rows")
    manifest = []
    for repeat in range(1, 6):
        lanes = ("slug", "bitmap") if repeat % 2 else ("bitmap", "slug")
        modes = ("control", "probe") if repeat % 2 else ("probe", "control")
        for lane in lanes:
            for mode in modes:
                name = f"{lane}-{mode}-{repeat}.log"
                print(f"Capturing {name}", flush=True)
                command = [str(binaries[lane, mode]), "profile::profile_embedded_hud_stages",
                           "--exact", "--ignored", "--nocapture", "--test-threads=1"]
                result = subprocess.run(command, cwd=ROOT, env=env, capture_output=True, text=True)
                (local / name).write_text(result.stdout + result.stderr)
                result.check_returncode()
                if "1 passed; 0 failed" not in result.stdout:
                    raise ValueError("fixture did not pass")
                rows = []
                for line in result.stdout.splitlines():
                    if "hud_stage_profile " in line:
                        rows.append(line[line.index("hud_stage_profile "):])
                    elif line.startswith(("hud_stage_frame ", "hud_cpu_attribution ")):
                        rows.append(line)
                (output / name).write_text("\n".join(rows) + "\n")
                sidecars = sum(row.startswith("hud_cpu_attribution ") for row in rows)
                if sidecars != (122 if mode == "probe" else 0):
                    raise ValueError("wrong binary instrumentation identity")
                manifest.append(dict(sequence=len(manifest) + 1, lane=lane, mode=mode,
                                     repeat=repeat, log=name, exit=result.returncode))
    (output / "order.json").write_text(json.dumps(manifest, indent=2) + "\n")
    if gate:
        fcntl.flock(gate, fcntl.LOCK_UN)
        gate.close()
    print("All 20 captures passed; no builds overlapped measured intervals.", flush=True)


if __name__ == "__main__":
    main()
