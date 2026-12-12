#!/usr/bin/env python3
"""Reproduce the isolated actual-AppKit and SDK ABI proof; never installs tools."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import time

ROOT = Path(__file__).resolve().parents[3]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, default=ROOT / "target/605-appkit-node/proof-validation")
    parser.add_argument("--arm64-only", action="store_true", help="explicitly omit unavailable Rosetta/Intel support")
    args = parser.parse_args()
    out = args.out.resolve()
    (out / "tmp").mkdir(parents=True, exist_ok=True)
    cargo = Path(subprocess.check_output(["rustup", "which", "--toolchain", "stable", "cargo"], text=True).strip())
    overrides = {
        "PATH": str(cargo.parent) + os.pathsep + os.environ["PATH"],
        "CARGO_TARGET_DIR": str(out / "target"), "CARGO_BUILD_JOBS": "2", "CARGO_INCREMENTAL": "0",
        "CARGO_PROFILE_DEV_DEBUG": "0", "CARGO_PROFILE_TEST_DEBUG": "0", "CARGO_PROFILE_RELEASE_DEBUG": "0",
        # This local rustup's rust-objcopy cannot find libLLVM; stripping is not
        # part of the proof and no installed toolchain files are modified.
        "CARGO_PROFILE_DEV_STRIP": "none", "CARGO_PROFILE_TEST_STRIP": "none", "CARGO_PROFILE_RELEASE_STRIP": "none",
        "TMPDIR": str(out / "tmp"), "SDKROOT": "/Library/Developer/CommandLineTools/SDKs/MacOSX.sdk",
        "DEVELOPER_DIR": "/Library/Developer/CommandLineTools",
        "CC": "/Library/Developer/CommandLineTools/usr/bin/clang",
        "CXX": "/Library/Developer/CommandLineTools/usr/bin/clang++",
        "CARGO_TARGET_AARCH64_APPLE_DARWIN_LINKER": "/Library/Developer/CommandLineTools/usr/bin/clang",
        "CARGO_TARGET_X86_64_APPLE_DARWIN_LINKER": "/Library/Developer/CommandLineTools/usr/bin/clang",
        "CARGO_TERM_COLOR": "never",
    }
    env = os.environ.copy()
    env.update(overrides)
    steps = [
        ("host", ["sw_vers"]), ("rust", ["rustc", "-Vv"]),
        ("ffi-fixtures", ["python3", "-m", "unittest", "discover", "-s", "crates/native/tools/ffi/tests", "-v"]),
        ("prior-sdk", ["python3", "crates/native/tools/ffi/tests/check_sdk.py"]),
        ("sdk", ["python3", "crates/a11y/tests/appkit_node/audit.py", "--out", str(out / "abi")]),
        ("sdk-repeat", ["python3", "crates/a11y/tests/appkit_node/audit.py", "--out", str(out / "abi-again")]),
        ("sdk-identical", ["diff", "-ru", str(out / "abi"), str(out / "abi-again")]),
    ]
    architectures = ["aarch64"]
    if not args.arm64_only:
        steps.append(("rosetta-available", ["/usr/bin/arch", "-x86_64", "/usr/bin/true"]))
        steps.append(("rosetta-identification", ["/usr/bin/arch", "-x86_64", "/usr/sbin/sysctl", "-in", "sysctl.proc_translated"]))
        architectures.append("x86_64")
    for arch in architectures:
        target = arch + "-apple-darwin"
        steps.append((arch + "-aliases", ["rustc", "--edition", "2021", "--crate-type", "lib",
            "--emit", "metadata", "-D", "warnings", "--target", target, str(out / "abi/bindings.rs"),
            "-o", str(out / (arch + ".rmeta"))]))
        selection = ["--offline", "--locked", "-p", "mikui-a11y", "--target", target]
        for profile in [[], ["--release"]]:
            label = arch + ("-release" if profile else "-debug")
            steps.append((label, ["cargo", "test", *selection, "--test", "macos_appkit_node", *profile]))
        steps.append((arch + "-clippy", ["cargo", "clippy", *selection, "--all-targets", "--", "-D", "warnings"]))
    steps += [
        ("msrv", ["rustup", "run", "1.87.0", "cargo", "test", "--offline", "--locked", "-p", "mikui-a11y"]),
        ("wasm", ["cargo", "check", "--offline", "--locked", "-p", "mikui-a11y", "--target", "wasm32-unknown-unknown"]),
        ("unsupported-wasm-entry", ["rustc", "--edition", "2021", "--emit", "metadata", "-D", "warnings",
            "--target", "wasm32-unknown-unknown", "crates/a11y/tests/macos_appkit_node.rs",
            "-o", str(out / "wasm-entry.rmeta")]),
        ("unsupported-linux-entry", ["rustc", "--edition", "2021", "--emit", "metadata", "-D", "warnings",
            "--target", "x86_64-unknown-linux-gnu", "crates/a11y/tests/macos_appkit_node.rs",
            "-o", str(out / "linux-entry.rmeta")]),
        ("fmt", ["cargo", "fmt", "--all", "--check"]),
        ("diff", ["git", "diff", "--check"]),
    ]
    (out / "commands.json").write_text(json.dumps({"env": overrides, "steps": steps}, indent=2) + "\n")
    results = []
    for label, command in steps:
        print("START", label, flush=True)
        start = time.monotonic()
        step_env = env.copy()
        if label == "msrv":
            # Keep rustc and rustdoc on the same installed MSRV toolchain even
            # though the ordinary steps pin stable's bin directory on PATH.
            for name in ("rustc", "rustdoc"):
                step_env[name.upper()] = subprocess.check_output(
                    ["rustup", "which", "--toolchain", "1.87.0", name], text=True).strip()
        with (out / (label + ".log")).open("w") as log:
            result = subprocess.run(command, cwd=ROOT, env=step_env, stdout=log, stderr=subprocess.STDOUT)
        results.append({"label": label, "command": command, "exit": result.returncode,
                        "seconds": round(time.monotonic() - start, 2)})
        (out / "results.json").write_text(json.dumps(results, indent=2) + "\n")
        print("END", label, result.returncode, flush=True)
        if result.returncode:
            print((out / (label + ".log")).read_text()[-5000:], flush=True)
    raise SystemExit(int(any(r["exit"] for r in results)))


if __name__ == "__main__":
    main()
