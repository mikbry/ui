#!/usr/bin/env python3
"""Run the package-aware #605 macOS host matrix; logs stay under target/."""

import argparse
import json
import os
from pathlib import Path
import subprocess
import time

ROOT = Path(__file__).resolve().parents[3]
OUT = ROOT / "target/605-validation"


def matrix():
    # Cargo unifies incompatible primary backends if these showcases/Python
    # are included together. Exercise all four separately below, like CI.
    aggregate = ["--workspace", "--exclude", "console-showcase", "--exclude",
                 "web-showcase", "--exclude", "native-showcase", "--exclude", "mikui-py"]
    steps = [
        ("fmt", ["cargo", "fmt", "--all", "--check"]),
        ("workspace-test", ["cargo", "test", *aggregate, "--all-targets", "--locked"]),
        ("workspace-doc-test", ["cargo", "test", *aggregate, "--doc", "--locked"]),
        ("workspace-build", ["cargo", "build", *aggregate, "--all-targets", "--locked"]),
        ("workspace-release", ["cargo", "build", *aggregate, "--release", "--locked"]),
        ("workspace-clippy", ["cargo", "clippy", *aggregate, "--all-targets", "--locked",
                              "--", "-D", "warnings"]),
        ("workspace-rustdoc", ["cargo", "doc", *aggregate, "--no-deps", "--locked"]),
    ]
    for package in ["console-showcase", "web-showcase", "native-showcase", "mikui-py"]:
        for label, operation, tail in [
            ("test", "test", ["--all-targets"]),
            ("build", "build", ["--all-targets"]),
            ("build-release", "build", ["--release"]),
            ("clippy", "clippy", ["--all-targets", "--", "-D", "warnings"]),
        ]:
            steps.append((package + "-" + label,
                          ["cargo", operation, "-p", package, "--locked", *tail]))
    features = [
        ("wgpu-no-default", ["-p", "mikui-wgpu", "--no-default-features", "--features", "winit"]),
        ("native-no-slug", ["-p", "native-showcase", "--no-default-features", "--features", "wgpu"]),
    ]
    for package in ["mikui-core", "mikui-runtime", "mikui-text", "mikui-web", "mikui-console",
                    "mikui-vector2d", "mikui-vector2d-wgpu"]:
        features.append((package + "-all", ["-p", package, "--all-features"]))
    for package in ["atoms-on-wgpu", "text", "vector-showcase", "host-embed-wgpu"]:
        features.append((package + "-bitmap", ["-p", package, "--no-default-features"]))
    for package in ["atoms-on-wgpu", "text", "vector-showcase"]:
        features.append((package + "-slug", ["-p", package, "--features", "slug"]))
    for package, selection in [
        ("mikui-c", "console"), ("mikui-c", "web"), ("mikui", "web"), ("mikui", "console"),
        ("mikui", "wgpu"), ("mikui", "wgpu,slug"), ("mikui", None),
    ]:
        args = ["-p", package, "--no-default-features"]
        if selection:
            args += ["--features", selection]
        features.append((package + "-" + str(selection).replace(",", "-"), args))
    for label, args in features:
        steps.append((label + "-test", ["cargo", "test", *args, "--locked"]))
        steps.append((label + "-clippy", ["cargo", "clippy", *args, "--all-targets", "--locked",
                                         "--", "-D", "warnings"]))
    # gpu-tests require the dedicated Vulkan/Lavapipe environment for execution.
    steps.append(("wgpu-all-compile", ["cargo", "test", "-p", "mikui-wgpu", "--all-features",
                                       "--no-run", "--locked"]))
    steps.append(("wgpu-all-clippy", ["cargo", "clippy", "-p", "mikui-wgpu", "--all-features",
                                     "--all-targets", "--locked", "--", "-D", "warnings"]))
    steps.append(("python-parity", ["cargo", "test", "-p", "mikui-py", "--no-default-features",
                                     "--features", "parity-test,console", "--locked"]))
    steps += [
        ("workspace-final-test", ["cargo", "test", *aggregate, "--all-targets", "--locked"]),
        ("workspace-final-build", ["cargo", "build", *aggregate, "--all-targets", "--locked"]),
        ("final-fmt", ["cargo", "fmt", "--all", "--check"]),
        ("final-diff", ["git", "diff", "--check"]),
    ]
    for label, cmd in steps:
        if cmd[0] == "cargo" and cmd[1] != "fmt":
            cmd.insert(2, "--offline")
    return steps


def main():
    global OUT
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, default=OUT)
    parser.add_argument("--target-dir", type=Path)
    args = parser.parse_args()
    OUT = args.out.resolve()
    (OUT / "tmp").mkdir(parents=True, exist_ok=True)
    overrides = {
        "CARGO_BUILD_JOBS": "2",
        "CARGO_PROFILE_DEV_DEBUG": "0",
        "CARGO_PROFILE_TEST_DEBUG": "0",
        "CARGO_PROFILE_RELEASE_DEBUG": "0",
        "CARGO_INCREMENTAL": "0",
        "CARGO_TERM_COLOR": "never",
        "TMPDIR": str(OUT / "tmp"),
        "SDKROOT": "/Library/Developer/CommandLineTools/SDKs/MacOSX.sdk",
        "CC": "/Library/Developer/CommandLineTools/usr/bin/clang",
        "CXX": "/Library/Developer/CommandLineTools/usr/bin/clang++",
        "CARGO_TARGET_AARCH64_APPLE_DARWIN_LINKER": "/Library/Developer/CommandLineTools/usr/bin/clang",
        "CARGO_TARGET_X86_64_APPLE_DARWIN_LINKER": "/Library/Developer/CommandLineTools/usr/bin/clang",
        "DEVELOPER_DIR": "/Library/Developer/CommandLineTools",
    }
    if args.target_dir:
        overrides["CARGO_TARGET_DIR"] = str(args.target_dir.resolve())
    env = os.environ.copy()
    env.update(overrides)
    steps = matrix()
    (OUT / "commands.json").write_text(json.dumps({"env": overrides, "steps": steps}, indent=2) + "\n")
    results = []
    for label, cmd in steps:
        print("START", label, flush=True)
        start = time.monotonic()
        step_env = env.copy()
        if label == "workspace-rustdoc":
            step_env["RUSTDOCFLAGS"] = "-D warnings"
        with (OUT / (label + ".log")).open("w") as log:
            result = subprocess.run(cmd, cwd=ROOT, env=step_env, stdout=log, stderr=subprocess.STDOUT)
        results.append({"label": label, "command": cmd, "exit": result.returncode,
                        "seconds": round(time.monotonic() - start, 2)})
        (OUT / "results.json").write_text(json.dumps(results, indent=2) + "\n")
        print("END", label, result.returncode, results[-1]["seconds"], flush=True)
        if result.returncode:
            print((OUT / (label + ".log")).read_text()[-4500:], flush=True)
    raise SystemExit(1 if any(r["exit"] for r in results) else 0)


if __name__ == "__main__":
    main()
