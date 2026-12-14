#!/usr/bin/env python3
"""Run each backend/feature leg separately; retain commands, logs and exit codes."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import time

ROOT = Path(__file__).resolve().parents[3]
parser = argparse.ArgumentParser()
parser.add_argument("--gpu", choices=["metal", "vulkan"])
parser.add_argument("--out", type=Path, default=ROOT / "target/input-toast/validation")
parser.add_argument("--target-dir", type=Path, help="reuse an existing scoped Cargo target")
parser.add_argument("--resume", action="store_true", help="skip successful recorded legs")
parser.add_argument("--only", nargs="+", help="run selected named legs")
args = parser.parse_args()
out = args.out.resolve()
out.mkdir(parents=True, exist_ok=True)
env = dict(os.environ, CARGO_BUILD_JOBS="2", CARGO_INCREMENTAL="0",
           CARGO_PROFILE_DEV_DEBUG="0", CARGO_PROFILE_TEST_DEBUG="0",
           CARGO_PROFILE_RELEASE_DEBUG="0", CARGO_TARGET_DIR=str((args.target_dir or out / "build").resolve()))
cargo = os.environ.get("CARGO", "cargo")
legs = []


def add(name, command, *flags):
    tail = ["--", "-D", "warnings"] if command == "clippy" else []
    legs.append((name, [cargo, command, *flags, "--locked", *tail]))


if args.gpu:
    env["MIKUI_INPUT_TOAST_GPU_BACKEND"] = args.gpu
    for lane, flags in [("slug", []), ("bitmap", ["--no-default-features"])]:
        name = f"{args.gpu}-{lane}"
        # Native-only lib filter excludes unrelated Vulkan-pinned GPU suites.
        legs.append((name, [cargo, "test", "-p", "mikui-wgpu", *flags,
                            "--features", "gpu-tests", "--lib", "--locked",
                            "input_toast_", "--", "--nocapture", "--test-threads=1"]))
else:
    legs.append(("fmt", [cargo, "fmt", "--all", "--", "--check"]))
    exclusions = ["--exclude", "console-showcase", "--exclude", "web-showcase",
                  "--exclude", "native-showcase"]
    for command in ["test", "build", "clippy"]:
        add(f"workspace-{command}", command, "--workspace", *exclusions,
            *(["--all-targets"] if command == "clippy" else []))
    add("workspace-release", "build", "--workspace", *exclusions, "--release")
    for package in ["mikui-core", "mikui-runtime", "mikui-text", "mikui-web",
                    "mikui-console", "mikui-vector2d", "mikui-vector2d-wgpu"]:
        add(f"{package}-features", "test", "-p", package, "--all-features")
    add("wgpu-all-features-compile", "test", "-p", "mikui-wgpu", "--all-features", "--no-run")
    for lane, flags in [("slug", []), ("bitmap", ["--no-default-features", "--features", "winit"])]:
        for command in ["test", "build", "clippy"]:
            add(f"wgpu-{lane}-{command}", command, "-p", "mikui-wgpu", *flags,
                *(["--all-targets"] if command == "clippy" else []))
    for features in ["web", "console", "wgpu", "wgpu,slug", ""]:
        flags = ["--no-default-features"] + (["--features", features] if features else [])
        add(f"bridge-{features or 'none'}", "test", "-p", "mikui", *flags)
    for features in ["web", "console"]:
        add(f"c-{features}", "test", "-p", "mikui-c", "--no-default-features", "--features", features)
    for package in ["console-showcase", "web-showcase", "native-showcase"]:
        for command in ["test", "build", "clippy"]:
            add(f"{package}-{command}", command, "-p", package,
                *(["--all-targets"] if command == "clippy" else []))
    for package in ["console-showcase", "web-showcase", "native-showcase"]:
        add(f"{package}-release", "build", "-p", package, "--release")
    for command in ["test", "build", "clippy"]:
        add(f"native-showcase-bitmap-{command}", command, "-p", "native-showcase",
            "--no-default-features", "--features", "wgpu",
            *(["--all-targets"] if command == "clippy" else []))
    for package in ["atoms-on-wgpu", "text", "vector-showcase", "host-embed-wgpu"]:
        for lane, flags in [("slug", ["--features", "slug"]), ("bitmap", ["--no-default-features"])]:
            for command in ["test", "build", "clippy"]:
                add(f"{package}-{lane}-{command}", command, "-p", package, *flags,
                    *(["--all-targets"] if command == "clippy" else []))

# Resume only results from identical compilation inputs, never a stale build.
source = hashlib.sha256()
paths = [ROOT / "Cargo.toml", ROOT / "Cargo.lock"]
for base in ["crates", "examples", ".github"]:
    for directory, dirs, names in os.walk(ROOT / base):
        dirs[:] = [d for d in dirs if d not in ("target", "node_modules", ".git")]
        paths.extend(Path(directory) / name for name in names)
for path in sorted(paths):
    source.update(str(path.relative_to(ROOT)).encode())
    source.update(path.read_bytes())
source_sha256 = source.hexdigest()
results_file = out / "results.json"
results = json.loads(results_file.read_text()) if args.resume and results_file.exists() else []
for name, command in legs:
    if args.only and name not in args.only:
        continue
    if any(r["name"] == name and r["command"] == command and r["exit_code"] == 0 and r.get("source_sha256") == source_sha256 for r in results):
        print(f"REUSE {name}", flush=True)
        continue
    results = [r for r in results if r["name"] != name]
    run_env = dict(env)
    if args.gpu:
        run_env["MIKUI_INPUT_TOAST_READBACK_DIR"] = str(out / name / "rgba")
    print(f"START {name}", flush=True)
    start = time.monotonic()
    with (out / f"{name}.log").open("w") as log:
        log.write(json.dumps(command) + "\n")
        log.flush()
        result = subprocess.run(command, cwd=ROOT, env=run_env, stdout=log, stderr=subprocess.STDOUT)
    results.append(dict(name=name, command=command, source_sha256=source_sha256, exit_code=result.returncode,
                        seconds=round(time.monotonic()-start, 2)))
    (out / "results.json").write_text(json.dumps(results, indent=2) + "\n")
    print(f"END {name}: {result.returncode}", flush=True)
raise SystemExit(any(r["exit_code"] for r in results))
