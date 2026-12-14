#!/usr/bin/env python3
"""Run the bounded #605 host proof with real Metal pixels, SDK audit and both ABIs.

Does not install tools, change AX permissions or mutate public/private refs.
Use validate.py separately for the full package-aware workspace matrix.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import time

ROOT = Path(__file__).resolve().parents[3]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, default=ROOT / "target/605-host/focused")
    parser.add_argument("--target-dir", type=Path, default=ROOT / "target")
    parser.add_argument("--only", action="append", help="Run only the named step (repeatable)")
    args = parser.parse_args()
    out = args.out.resolve()
    (out / "tmp").mkdir(parents=True, exist_ok=True)
    overrides = {
        "CARGO_TARGET_DIR": str(args.target_dir.resolve()),
        "CARGO_BUILD_JOBS": "2", "CARGO_INCREMENTAL": "0",
        "CARGO_PROFILE_DEV_DEBUG": "0", "CARGO_PROFILE_TEST_DEBUG": "0", "CARGO_PROFILE_RELEASE_DEBUG": "0",
        "CARGO_TERM_COLOR": "never", "TMPDIR": str(out / "tmp"),
        "SDKROOT": "/Library/Developer/CommandLineTools/SDKs/MacOSX.sdk",
        "DEVELOPER_DIR": "/Library/Developer/CommandLineTools",
        "CC": "/Library/Developer/CommandLineTools/usr/bin/clang",
        "CXX": "/Library/Developer/CommandLineTools/usr/bin/clang++",
        "CARGO_TARGET_AARCH64_APPLE_DARWIN_LINKER": "/Library/Developer/CommandLineTools/usr/bin/clang",
        "CARGO_TARGET_X86_64_APPLE_DARWIN_LINKER": "/Library/Developer/CommandLineTools/usr/bin/clang",
    }
    env = os.environ.copy()
    env.update(overrides)
    # Homebrew's native compiler has no cross stdlib. Use the already installed
    # rustup stable toolchain (including its Clippy driver) for Intel only.
    intel_rustc = Path(subprocess.check_output(
        ["rustup", "which", "--toolchain", "stable", "rustc"], text=True).strip())
    intel_env = {"PATH": str(intel_rustc.parent) + os.pathsep + env["PATH"],
                 "RUSTC": str(intel_rustc), "RUSTDOC": str(intel_rustc.with_name("rustdoc"))}
    # Native-default builds reuse the workspace artifacts; Intel requires its
    # own target directory within that same Cargo output. Neither is cleaned.
    steps = [
        ("host", ["sw_vers"]), ("rust", ["rustc", "-Vv"]),
        ("rosetta", ["/usr/bin/arch", "-x86_64", "/usr/sbin/sysctl", "-in", "sysctl.proc_translated"]),
        ("x86_64-rust", [str(intel_rustc), "-Vv"]),
        ("sdk", ["python3", "crates/a11y/tests/appkit_node/audit.py", "--out", str(out / "abi")]),
    ]
    callback_audit = """import json, sys
abi = json.load(open(sys.argv[1]))["methods"]
for arch, prefix in [("aarch64", "B"), ("x86_64", "c")]:
    methods = {method["name"]: method for method in abi[arch]}
    for name in ["Press", "Focused"]:
        assert methods[name]["encoding"] == prefix + "16@0:8", methods[name]
    assert methods["SetFocused"]["encoding"] == "v20@0:8" + prefix + "16", methods["SetFocused"]
    assert methods["Allowed"]["encoding"] == prefix + "24@0:8:16", methods["Allowed"]
print("Focus getter/setter, Press and selector-allowed exact callback encodings passed for both Darwin ABIs")
"""
    steps.append(("callback-abi", ["python3", "-c", callback_audit, str(out / "abi/abi.json")]))
    for arch, target in [("arm64", []), ("x86_64", ["--target", "x86_64-apple-darwin"])]:
        selection = ["--offline", "--locked", "-p", "mikui-wgpu", *target]
        for profile in [[], ["--release"]]:
            label = arch + ("-release" if profile else "-debug")
            steps.append((label, ["cargo", "test", *selection, "--features", "offscreen",
                "--test", "macos_a11y_host", "--test", "walker_snapshot", "--test", "walker_frames", *profile]))
            steps.append((label + "-owner-frame", ["cargo", "test", *selection,
                "--lib", *profile, "owner_frame_tests"]))
        steps.append((arch + "-clippy", ["cargo", "clippy", *selection, "--all-targets", "--", "-D", "warnings"]))
    steps += [
        ("bitmap", ["cargo", "test", "--offline", "--locked", "-p", "mikui-wgpu", "--no-default-features",
            "--features", "offscreen,winit", "--test", "macos_a11y_host", "--test", "walker_snapshot", "--test", "walker_frames"]),
        ("bitmap-clippy", ["cargo", "clippy", "--offline", "--locked", "-p", "mikui-wgpu", "--no-default-features",
            "--features", "winit", "--all-targets", "--", "-D", "warnings"]),
        ("bitmap-owner-frame", ["cargo", "test", "--offline", "--locked", "-p", "mikui-wgpu", "--no-default-features",
            "--features", "winit", "--lib", "owner_frame_tests"]),
        ("fmt", ["cargo", "fmt", "--all", "--check"]), ("diff", ["git", "diff", "--check"]),
    ]
    if args.only:
        known = {label for label, _ in steps}
        if set(args.only) - known:
            parser.error("unknown step: " + ", ".join(sorted(set(args.only) - known)))
        steps = [(label, cmd) for label, cmd in steps if label in args.only]
    (out / "commands.json").write_text(json.dumps({"env": overrides, "intel_env": intel_env, "steps": steps}, indent=2) + "\n")
    results = []
    for label, command in steps:
        print("START", label, flush=True)
        step_env = env.copy()
        if label.startswith("x86_64"):
            step_env.update(intel_env)
        step_env["MIKUI_A11Y_HOST_CAPTURE_DIR"] = str(out / "pixels" / label)
        start = time.monotonic()
        with (out / (label + ".log")).open("w") as log:
            result = subprocess.run(command, cwd=ROOT, env=step_env, stdout=log, stderr=subprocess.STDOUT)
        results.append({"label": label, "command": command, "exit": result.returncode,
                        "seconds": round(time.monotonic() - start, 2)})
        (out / "results.json").write_text(json.dumps(results, indent=2) + "\n")
        print("END", label, result.returncode, flush=True)
        if result.returncode:
            print((out / (label + ".log")).read_text()[-5000:], flush=True)
    sources = ["crates/wgpu/src/walker.rs", "crates/wgpu/src/app.rs", "crates/wgpu/src/app_owner_frame_tests.rs",
               "crates/wgpu/tests/a11y_host/owner_frame_cases.rs", "crates/wgpu/tests/macos_a11y_host.rs",
               "crates/wgpu/tests/a11y_host/proof.rs", "crates/wgpu/tests/walker_snapshot.rs",
               "crates/wgpu/tests/walker_frames.rs", "crates/wgpu/src/walker/frames.rs",
               "crates/wgpu/tests/a11y_host/geometry.rs", "crates/wgpu/tests/a11y_host/frames.rs",
               "crates/wgpu/tests/a11y_host/owner_adapter.rs", "crates/wgpu/tests/a11y_host/owner_adapter_cases.rs",
               "crates/wgpu/tests/a11y_host/owner_notifications.rs", "crates/wgpu/tests/a11y_host/owner_observer.rs",
               "crates/wgpu/tests/a11y_host/owner_reentry_cases.rs",
               "crates/a11y/tests/appkit_node/ffi.rs", "crates/a11y/tests/appkit_node/proof.rs",
               "crates/a11y/tests/appkit_node/audit.py", "crates/a11y/tests/appkit_node/observer_audit.h",
               "crates/a11y/tests/appkit_node/runtime_audit.m", "crates/native/tools/ffi/appkit.h",
               "crates/native/tools/ffi/generate.py",
               "docs/reports/native-a11y-605/host-validate.py", "Cargo.lock"]
    evidence = {"sources_sha256": {p: hashlib.sha256((ROOT / p).read_bytes()).hexdigest() for p in sources},
                "pixels_sha256": {str(p.relative_to(out)): hashlib.sha256(p.read_bytes()).hexdigest()
                                  for p in sorted((out / "pixels").rglob("*.png"))},
                "results": results}
    (out / "evidence.json").write_text(json.dumps(evidence, indent=2) + "\n")
    raise SystemExit(int(any(r["exit"] for r in results)))


if __name__ == "__main__":
    main()
