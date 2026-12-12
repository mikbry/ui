#!/usr/bin/env python3
"""Serial locked matrix. Optional compatible CARGO_TARGET_DIR; always two jobs,
no dev/test debug info or incremental compilation. Run from any directory.
Use command-name arguments to rerun selected checks; results merge by name.
"""
import json
import platform
from datetime import datetime, timezone
import os
from pathlib import Path
import subprocess
import sys
import time

ROOT = Path(__file__).resolve().parents[3]
REPORT = ROOT / "docs/reports/native-contrast-204/validation.json"
LOGS = ROOT / "target/native-contrast-validation"
LOGS.mkdir(parents=True, exist_ok=True)
env = dict(os.environ, CARGO_BUILD_JOBS="2", CARGO_INCREMENTAL="0",
           CARGO_PROFILE_DEV_DEBUG="0", CARGO_PROFILE_TEST_DEBUG="0")
env.setdefault("CARGO_TARGET_DIR", str(ROOT / "target/native-contrast-cargo"))
env["MIKUI_CONTRAST_CAPTURE_DIR"] = str(LOGS / "captures")
metadata = dict(
    base=subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip(),
    host=platform.system() + " " + platform.machine(),
    native_rust=subprocess.check_output(["rustc", "-Vv"], text=True).strip(),
    note="Latest execution per distinct command. WGPU all-features is compile-only; Metal is executed explicitly. Browser execution, Linux/Vulkan, Windows, MSRV and physical assistive technology are outside this run.",
)
checks = []

def add(name, *args):
    checks.append((name, ["cargo", *args]))

aggregate = ["--workspace", "--exclude", "console-showcase", "--exclude",
             "web-showcase", "--exclude", "native-showcase", "--exclude", "mikui-py", "--locked"]
add("format", "fmt", "--all", "--", "--check")
for verb in ["test", "build", "clippy", "doc"]:
    tail = {"test": [], "build": [], "clippy": ["--all-targets", "--", "-D", "warnings"], "doc": ["--no-deps"]}[verb]
    add("workspace-" + verb, verb, *aggregate, *tail)
for package in ["console-showcase", "web-showcase", "native-showcase", "mikui-py"]:
    for verb in ["test", "build", "clippy"]:
        add(package + "-" + verb, verb, "-p", package, "--locked", *(["--all-targets", "--", "-D", "warnings"] if verb == "clippy" else []))
for package in ["core", "runtime", "text", "web", "console", "vector2d", "vector2d-wgpu"]:
    add(package + "-features", "test", "-p", "mikui-" + package, "--all-features", "--locked")
add("wgpu-all-features-compile", "test", "-p", "mikui-wgpu", "--all-features", "--no-run", "--locked")
for verb in ["test", "build", "clippy"]:
    add("wgpu-bitmap-" + verb, verb, "-p", "mikui-wgpu", "--no-default-features", "--locked", *(["--all-targets", "--", "-D", "warnings"] if verb == "clippy" else []))
for package, features in [("mikui-c", "console"), ("mikui-c", "web"), ("mikui", ""), ("mikui", "console"), ("mikui", "web"), ("mikui", "wgpu"), ("mikui", "wgpu,slug")]:
    add(package + "-" + (features or "none"), "test", "-p", package, "--no-default-features", "--locked", *(["--features", features] if features else []))
for verb in ["test", "build", "clippy"]:
    add("showcase-bitmap-" + verb, verb, "-p", "native-showcase", "--no-default-features", "--features", "wgpu", "--locked", *(["--all-targets", "--", "-D", "warnings"] if verb == "clippy" else []))
for package, features in [("mikui-web", ""), ("mikui-web", "webgpu"), ("web-showcase", "")]:
    for verb in ["build", "clippy"]:
        add(package + "-wasm-" + (features or "dom") + "-" + verb, verb, "-p", package, "--target", "wasm32-unknown-unknown", "--locked", *(["--features", features] if features else []), *(["--lib", "--", "-D", "warnings"] if verb == "clippy" else []))
add("python-linked", "test", "-p", "mikui-py", "--no-default-features", "--features", "parity-test,console", "--locked")
add("web-wasm-all-targets-clippy", "clippy", "-p", "mikui-web", "--target", "wasm32-unknown-unknown", "--all-targets", "--locked", "--", "-D", "warnings")
add("contrast-integration", "test", "-p", "mikui-wgpu", "--locked", "--lib", "app::contrast::tests", "--", "--nocapture")
for name, feature_args in [("metal", []), ("metal-bitmap", ["--no-default-features"])]:
    add(name, "test", "-p", "mikui-wgpu", *feature_args, "--features", "offscreen", "--locked", "--lib", "app::contrast::tests::metal_readback", "--", "--ignored", "--nocapture", "--test-threads=1")
for extra in [[], ["--no-default-features"]]:
    add("demo" + ("-bitmap" if extra else ""), "build", "-p", "mikui-wgpu", *extra, "--example", "contrast", "--locked")
# The installed browser target belongs to rustup's stable toolchain. Keep its
# artifacts separate from the native compiler selected by the caller's PATH.
checks = [(name, ["rustup", "run", "stable", *command] if "--target" in command else command)
          for name, command in checks]
selected = set(sys.argv[1:])
unknown = selected - {name for name, _ in checks}
if unknown:
    raise SystemExit("Unknown checks: " + repr(unknown))
previous = json.loads(REPORT.read_text()) if REPORT.exists() else {}
results = {r["name"]: r for r in previous.get("checks", [])}
failed = []
for name, command in checks:
    if selected and name not in selected:
        continue
    print(name + ": " + " ".join(command), flush=True)
    started = time.monotonic()
    run_env = dict(env)
    if "--target" in command:
        run_env["CARGO_TARGET_DIR"] = str(Path(env["CARGO_TARGET_DIR"]) / "wasm-stable")
        stable_cargo = subprocess.check_output(["rustup", "which", "--toolchain", "stable", "cargo"], text=True).strip()
        stable_bin = Path(stable_cargo).parent
        run_env["PATH"] = str(stable_bin) + os.pathsep + run_env["PATH"]
        run_env["RUSTC"] = str(stable_bin / "rustc")
        run_env["RUSTDOC"] = str(stable_bin / "rustdoc")
    if name == "workspace-doc":
        run_env["RUSTDOCFLAGS"] = "-D warnings"
    with (LOGS / (name + ".log")).open("w") as log:
        result = subprocess.run(command, cwd=ROOT, env=run_env, stdout=log, stderr=subprocess.STDOUT)
    results[name] = dict(name=name, command=command, exit_code=result.returncode, seconds=round(time.monotonic()-started, 2))
    REPORT.write_text(json.dumps(dict(**metadata, date_utc=datetime.now(timezone.utc).isoformat(), environment={k: env[k] for k in ["CARGO_BUILD_JOBS", "CARGO_INCREMENTAL", "CARGO_PROFILE_DEV_DEBUG", "CARGO_PROFILE_TEST_DEBUG"]}, checks=list(results.values())), indent=2) + "\n")
    print(f"{name}: exit {result.returncode}", flush=True)
    if result.returncode:
        failed.append(name)
print("Failed checks: " + repr(failed), flush=True)
sys.exit(bool(failed))
