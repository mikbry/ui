"""Run from the repository root; logs/artifacts stay under target/ by default.

Set CARGO_TARGET_DIR (native) and DATE_PICKER_WASM_TARGET_DIR to compatible
scoped caches if available. Each Cargo invocation is sequential, with two jobs.
Optional DATE_PICKER_START_AT resumes a named leg; failures remain in results.
"""
import json
import os
from pathlib import Path
import shutil
import subprocess
import time

root = Path("target/date-picker-native/validation").resolve()
root.mkdir(parents=True, exist_ok=True)
(root / "clippy.toml").write_text('msrv = "1.87"\n')
(root / "tmp").mkdir(exist_ok=True)
env = os.environ.copy()
env.update(CARGO_BUILD_JOBS="2", CARGO_INCREMENTAL="0",
           CARGO_PROFILE_DEV_DEBUG="0", CARGO_PROFILE_TEST_DEBUG="0",
           CARGO_PROFILE_RELEASE_DEBUG="0", CARGO_PROFILE_RELEASE_INCREMENTAL="false",
           CARGO_PROFILE_DEV_STRIP="none", CARGO_PROFILE_TEST_STRIP="none",
           RUST_TEST_THREADS="2", CLIPPY_CONF_DIR=str(root), TMPDIR=str(root / "tmp"))
env.setdefault("CARGO_TARGET_DIR", str(root / "cargo-native"))
env.setdefault("PYO3_PYTHON", shutil.which("python3"))
checks = []

def cargo(name, task, args):
    command = ["cargo", task, "--locked"] + args
    if task == "clippy":
        command += ["--", "-D", "warnings"]
    checks.append((name, command))

def suite(name, args):
    for task in ["test", "build", "clippy"]:
        cargo(name + "-" + task, task, args + ["--all-targets"])

workspace = ["--workspace", "--exclude", "console-showcase", "--exclude",
             "web-showcase", "--exclude", "native-showcase"]
checks.append(("format", ["cargo", "fmt", "--all", "--", "--check"]))
suite("workspace", workspace)
cargo("workspace-doctests", "test", workspace + ["--doc"])
checks.append(("workspace-doc", ["cargo", "doc", "--locked"] + workspace + ["--no-deps"]))
for package in ["console-showcase", "web-showcase", "native-showcase"]:
    suite(package, ["-p", package])
suite("native-showcase-bitmap", ["-p", "native-showcase", "--no-default-features", "--features", "wgpu"])
for package in ["mikui-core", "mikui-runtime", "mikui-text", "mikui-web", "mikui-console", "mikui-vector2d", "mikui-vector2d-wgpu"]:
    suite(package + "-all-features", ["-p", package, "--all-features"])
cargo("wgpu-all-features-compile", "test", ["-p", "mikui-wgpu", "--all-features", "--no-run"])
cargo("wgpu-all-features-build", "build", ["-p", "mikui-wgpu", "--all-features"])
cargo("wgpu-all-features-clippy", "clippy", ["-p", "mikui-wgpu", "--all-features", "--all-targets"])
suite("wgpu-bitmap", ["-p", "mikui-wgpu", "--no-default-features", "--features", "winit"])
for feature in ["console", "web"]:
    suite("c-" + feature, ["-p", "mikui-c", "--no-default-features", "--features", feature])
for feature in [None, "console", "web", "wgpu", "wgpu,slug"]:
    args = ["-p", "mikui", "--no-default-features"]
    if feature:
        args += ["--features", feature]
    suite("bridge-" + str(feature), args)
suite("python-linked", ["-p", "mikui-py", "--no-default-features", "--features", "parity-test,console"])
suite("gamepad-scroll", ["-p", "gamepad-scroll", "--features", "game"])
suite("bevy", ["-p", "host-embed-bevy", "--features", "bevy"])
for package in ["atoms-on-wgpu", "text", "vector-showcase", "host-embed-wgpu"]:
    suite(package + "-slug", ["-p", package, "--features", "slug"])
    suite(package + "-bitmap", ["-p", package, "--no-default-features"])
for mode, flags in [("slug", []), ("bitmap", ["--no-default-features"])]:
    args = ["-p", "date-picker-native"] + flags + ["--features", "acceptance"]
    suite("date-picker-" + mode, args)
    checks.append(("metal-" + mode, ["cargo", "run", "--locked"] + args + ["--bin", "date-picker-native-acceptance", "--", str(root / ("metal-" + mode))]))
    checks.append(("surface-" + mode, ["cargo", "run", "--locked", "-p", "date-picker-native"] + flags + ["--bin", "date-picker-native", "--", "--window-smoke"]))
for name, args in [
    ("wgpu-wasm-bitmap", ["-p", "mikui-wgpu", "--no-default-features"]),
    ("web-wasm-webgpu", ["-p", "mikui-web", "--features", "webgpu"]),
    ("date-picker-dom-wasm", ["-p", "date-picker-dom"]),
    ("text-shaping-wasm", ["-p", "mikui-text", "--features", "opentype-shaping"])]:
    for task in ["build", "clippy"]:
        cargo(name + "-" + task, task, args + ["--target", "wasm32-unknown-unknown", "--lib"])
checks.append(("diff-check", ["git", "diff", "--check"]))
start_at = os.environ.get("DATE_PICKER_START_AT")
if start_at:
    checks = checks[next(i for i, (name, _) in enumerate(checks) if name == start_at):]
results = []
for name, command in checks:
    if shutil.disk_usage(root).free < 8 * 1024**3:
        raise SystemExit("Disk reserve reached")
    print("RUN", name, flush=True)
    runenv = env.copy()
    if "-wasm-" in name or name.endswith("-wasm-build") or name.endswith("-wasm-clippy"):
        runenv["CARGO_TARGET_DIR"] = env.get("DATE_PICKER_WASM_TARGET_DIR", str(root / "cargo-wasm"))
    if name == "workspace-doc":
        runenv["RUSTDOCFLAGS"] = "-D warnings"
    begin = time.monotonic()
    with (root / (name + ".log")).open("w") as log:
        result = subprocess.run(command, stdout=log, stderr=subprocess.STDOUT, env=runenv)
    results.append(dict(name=name, command=command, exit_code=result.returncode, seconds=round(time.monotonic() - begin, 2)))
    (root / "results.json").write_text(json.dumps(results, indent=2))
    print("PASS" if result.returncode == 0 else "FAIL", name, flush=True)
failed = [r["name"] for r in results if r["exit_code"]]
print(f"{len(results) - len(failed)}/{len(results)} passed; failures: {failed}", flush=True)
raise SystemExit(bool(failed))
