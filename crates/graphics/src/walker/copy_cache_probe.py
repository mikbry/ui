#!/usr/bin/env python3
"""Sequential, locked #253 reproduction. One target, two jobs, no debug/incremental.

Usage: python3 crates/graphics/src/walker/copy_cache_probe.py {focused,profile,validate}
Run modes sequentially. Profile builds both lanes before six fresh processes;
never run other validation concurrently with profile collection.
"""
import json
import os
from pathlib import Path
import subprocess
import sys
import time

ROOT = Path(__file__).resolve().parents[4]
OUT = ROOT / "target" / "issue253-copy"
ENV = dict(os.environ, CARGO_TARGET_DIR=str(ROOT / "target"), CARGO_BUILD_JOBS="2",
           CARGO_INCREMENTAL="0", CARGO_PROFILE_DEV_DEBUG="0",
           CARGO_PROFILE_TEST_DEBUG="0", CARGO_PROFILE_RELEASE_DEBUG="0")
FOCUS = "walker::copy_cache_probe"
EXCLUDE = ["--workspace"] + [arg for package in (
    "console-showcase", "web-showcase", "native-showcase", "mikui-py")
    for arg in ("--exclude", package)]


def commands(mode):
    if mode == "focused":
        for features in ([], ["--no-default-features"]):
            yield ["cargo", "test", "--locked", "-p", "mikui-graphics", *features,
                   "--lib", FOCUS, "--", "--nocapture", "--test-threads=1"]
    elif mode == "profile":
        for features in ([], ["--no-default-features"]):
            yield ["cargo", "test", "--locked", "--release", "-p", "mikui-graphics",
                   *features, "--lib", FOCUS, "--no-run"]
        for features in ([], ["--no-default-features"]):
            for _ in range(3):
                yield ["cargo", "test", "--locked", "--release", "-p", "mikui-graphics",
                       *features, "--lib", FOCUS + "::profile_copy_component", "--",
                       "--ignored", "--nocapture", "--test-threads=1"]
    elif mode == "validate":
        yield ["cargo", "fmt", "--all", "--", "--check"]
        for action in ("test", "build", "clippy"):
            yield ["cargo", action, "--locked", *EXCLUDE,
                   *([] if action == "test" else ["--all-targets"]),
                   *(["--", "-D", "warnings"] if action == "clippy" else [])]
        variants = [["-p", p] for p in ("console-showcase", "web-showcase", "native-showcase", "mikui-py")]
        variants += [["-p", "mikui-graphics", "--no-default-features", "--features", "winit"]]
        variants += [["-p", p, *features] for p, features in (
            ("atoms-on-wgpu", ["--features", "slug"]),
            ("atoms-on-wgpu", ["--no-default-features"]),
            ("text", ["--features", "slug"]), ("text", ["--no-default-features"]),
            ("vector-showcase", ["--features", "slug"]),
            ("vector-showcase", ["--no-default-features"]),
            ("native-showcase", ["--no-default-features", "--features", "wgpu"]),
            ("host-embed-wgpu", ["--no-default-features"]),
            ("gamepad-scroll", ["--features", "game"]),
            ("host-embed-bevy", ["--features", "bevy"]))]
        for args in variants:
            for action in ("test", "build", "clippy"):
                yield ["cargo", action, "--locked", *args, "--all-targets",
                       *(["--", "-D", "warnings"] if action == "clippy" else [])]
        for package in ("mikui-core", "mikui-runtime", "mikui-text", "mikui-web",
                        "mikui-console", "mikui-vector2d", "mikui-vector2d-wgpu"):
            yield ["cargo", "test", "--locked", "-p", package, "--all-features"]
        yield ["cargo", "test", "--locked", "-p", "mikui-graphics", "--all-features", "--no-run"]
        for features in (None, "web", "console", "wgpu", "wgpu,slug"):
            yield ["cargo", "test", "--locked", "-p", "mikui", "--no-default-features",
                   *(["--features", features] if features else [])]
        for features in ("web", "console"):
            yield ["cargo", "test", "--locked", "-p", "mikui-c", "--no-default-features", "--features", features]
        yield ["cargo", "test", "--locked", "-p", "mikui-py", "--no-default-features", "--features", "parity-test,console"]
        # Supplemental GPU-feature lint; retain known renderer diagnostics verbatim.
        yield ["cargo", "clippy", "--locked", "-p", "mikui-graphics", "--all-features", "--all-targets", "--", "-D", "warnings"]
    else:
        raise SystemExit("expected focused, profile or validate")


def main():
    mode, = sys.argv[1:]
    OUT.mkdir(parents=True, exist_ok=True)
    results = []
    for index, command in enumerate(commands(mode), 1):
        name = f"{mode}-{index:02}.log"
        print(f"{mode}-{index:02}: {' '.join(command)}", flush=True)
        start = time.monotonic()
        with (OUT / name).open("w") as log:
            code = subprocess.run(command, cwd=ROOT, env=ENV, stdout=log, stderr=subprocess.STDOUT).returncode
        results.append(dict(command=command, exit=code, seconds=round(time.monotonic()-start, 3), log=name))
        (OUT / f"{mode}-results.json").write_text(json.dumps(results, indent=2) + "\n")
        print(f"  exit={code} seconds={results[-1]['seconds']}", flush=True)
        if code and mode != "validate":
            raise SystemExit(code)
    if mode == "profile":
        lines = []
        for index, result in enumerate(results[2:]):
            lane = "default" if index < 3 else "bitmap"
            lines.append(f"lane={lane} run={index % 3 + 1}")
            for line in (OUT / result["log"]).read_text().splitlines():
                # libtest may prepend "test <name> ... " to the first print.
                if "element_bytes " in line:
                    lines.append(line[line.index("element_bytes "):])
                elif line.startswith("rows="):
                    lines.append(line)
        (ROOT / "crates/graphics/src/walker/copy_cache_probe-results.txt").write_text("\n".join(lines) + "\n")
    raise SystemExit(int(any(r["exit"] for r in results)))


if __name__ == "__main__":
    main()
