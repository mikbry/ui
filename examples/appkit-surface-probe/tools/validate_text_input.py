#!/usr/bin/env python3
"""Local-only #676 proof and package-aware regression matrix. No publication.

Logs stay under target/. Reuse only a compatible, exclusively scoped target dir.
All Cargo compilations use two jobs, no debug info and no incremental output.
"""
import argparse
import json
import os
from pathlib import Path
import subprocess
import time

ROOT = Path(__file__).resolve().parents[3]
TOOLS = Path(__file__).resolve().parent


def native_rlib(output, target=None):
    command = ["rustc", "--edition", "2021", "--crate-name", "mikui_native",
               "--crate-type", "rlib", "-D", "warnings"]
    if target:
        command += ["--target", target]
    return [*command, str(ROOT / "crates/native/src/lib.rs"), "-o", str(output)]


def matrix():
    aggregate = ["--workspace", "--exclude", "console-showcase", "--exclude", "web-showcase",
                 "--exclude", "native-showcase", "--exclude", "mikui-py"]
    steps = [("fmt", ["cargo", "fmt", "--all", "--check"])]

    def suite(label, selection, release=False):
        steps.extend([
            (label + "-test", ["cargo", "test", *selection, "--all-targets", "--locked"]),
            (label + "-build", ["cargo", "build", *selection, "--all-targets", "--locked"]),
            (label + "-clippy", ["cargo", "clippy", *selection, "--all-targets", "--locked", "--", "-D", "warnings"]),
        ])
        if release:
            steps.append((label + "-release", ["cargo", "build", *selection, "--release", "--locked"]))

    suite("workspace", aggregate, True)
    steps += [
        ("workspace-doctest", ["cargo", "test", *aggregate, "--doc", "--locked"]),
        ("workspace-rustdoc", ["cargo", "doc", *aggregate, "--no-deps", "--locked"]),
    ]
    for package in ["console-showcase", "web-showcase", "native-showcase", "mikui-py"]:
        suite(package, ["-p", package], True)
    for package in ["mikui-core", "mikui-runtime", "mikui-text", "mikui-web", "mikui-console",
                    "mikui-vector2d", "mikui-vector2d-wgpu"]:
        suite(package + "-features", ["-p", package, "--all-features"])
    for package in ["atoms-on-wgpu", "text", "vector-showcase", "host-embed-wgpu"]:
        suite(package + "-bitmap", ["-p", package, "--no-default-features"])
    suite("mikui-graphics-bitmap", ["-p", "mikui-graphics", "--no-default-features", "--features", "winit"])
    suite("appkit-text-only", ["-p", "appkit-surface-probe", "--no-default-features"])
    suite("native-bitmap", ["-p", "native-showcase", "--no-default-features", "--features", "wgpu"])
    for package in ["atoms-on-wgpu", "text", "vector-showcase"]:
        suite(package + "-slug", ["-p", package, "--features", "slug"])
    for package, selection in [
        ("mikui-c", "console"), ("mikui-c", "web"), ("mikui", "web"), ("mikui", "console"),
        ("mikui", "wgpu"), ("mikui", "wgpu,slug"), ("mikui", None),
    ]:
        args = ["-p", package, "--no-default-features"]
        if selection:
            args += ["--features", selection]
        suite(package + "-" + str(selection).replace(",", "-"), args)
    # Vulkan-only GPU tests need their dedicated runner; compile them on this host.
    steps += [
        ("wgpu-all-compile", ["cargo", "test", "-p", "mikui-graphics", "--all-features", "--no-run", "--locked"]),
        ("wgpu-all-clippy", ["cargo", "clippy", "-p", "mikui-graphics", "--all-features", "--all-targets", "--locked", "--", "-D", "warnings"]),
        ("python-parity", ["cargo", "test", "-p", "mikui-py", "--no-default-features", "--features", "parity-test,console", "--locked"]),
        ("diff", ["git", "diff", "--check"]),
    ]
    return steps


def proof(out, rosetta):
    steps = [
        ("host", ["sw_vers"]), ("rust", ["rustc", "-Vv"]),
        ("sdk", ["python3", str(TOOLS / "audit_text_input.py"), "--out", str(out / "abi")]),
        ("sdk-repeat", ["python3", str(TOOLS / "audit_text_input.py"), "--out", str(out / "abi-repeat")]),
        ("sdk-identical", ["diff", "-ru", str(out / "abi"), str(out / "abi-repeat")]),
    ]
    architectures = ["aarch64"]
    if rosetta:
        steps.append(("rosetta", ["/usr/bin/arch", "-x86_64", "/usr/sbin/sysctl", "-in", "sysctl.proc_translated"]))
        architectures.append("x86_64")
    # Compile the handwritten modules with the dependency-free window owner.
    entry = out / "native_only.rs"
    entry.write_text('#![allow(dead_code)]\n' +
                     f'#[path = "{ROOT / "examples/appkit-surface-probe/src/chrome.rs"}"] mod chrome;\n' +
                     f'#[path = "{ROOT / "examples/appkit-surface-probe/src/text.rs"}"] mod text;\n' +
                     f'#[path = "{ROOT / "examples/appkit-surface-probe/src/appkit.rs"}"] mod appkit;\n' +
                     'fn main() { appkit::text_input::run(); }\n')
    for arch in architectures:
        target = arch + "-apple-darwin"
        selection = ["-p", "appkit-surface-probe", "--target", target, "--locked"]
        native = out / f"libmikui_native-{arch}.rlib"
        steps += [
            (arch + "-aliases", ["rustc", "--edition", "2021", "--crate-type", "lib", "--emit", "metadata", "-D", "warnings", "--target", target, str(out / "abi/bindings.rs"), "-o", str(out / (arch + ".rmeta"))]),
            (arch + "-model", ["cargo", "test", *selection]),
            (arch + "-build", ["cargo", "build", *selection]),
            (arch + "-standalone-run", ["cargo", "run", *selection, "--", "--text-smoke"]),
            (arch + "-clippy", ["cargo", "clippy", *selection, "--all-targets", "--", "-D", "warnings"]),
            (arch + "-native-std-lib", native_rlib(native, target)),
            (arch + "-native-std", ["rustc", "--edition", "2021", "-D", "warnings", "-C", "debuginfo=0", "-C", "linker=/Library/Developer/CommandLineTools/usr/bin/clang", "--target", target, "--extern", f"mikui_native={native}", str(entry), "-o", str(out / (arch + "-native"))]),
            (arch + "-native-run", [str(out / (arch + "-native"))]),
            (arch + "-dependencies", ["cargo", "tree", "-p", "mikui-native", "--target", target, "--locked", "-e", "normal,build"]),
            (arch + "-native-lifecycle", ["cargo", "test", "-p", "mikui-native", "--target", target, "--all-targets", "--locked"]),
            (arch + "-text-only-model", ["cargo", "test", *selection, "--no-default-features"]),
            (arch + "-text-only-clippy", ["cargo", "clippy", *selection, "--no-default-features", "--all-targets", "--", "-D", "warnings"]),
            (arch + "-text-only-run", ["cargo", "run", *selection, "--no-default-features", "--", "--text-smoke"]),
            (arch + "-text-only-dependencies", ["cargo", "tree", *selection, "--no-default-features", "-e", "normal,build"]),
        ]
    for target in ["wasm32-unknown-unknown", "x86_64-unknown-linux-gnu"]:
        steps.append((target + "-entry", ["rustc", "--edition", "2021", "--emit", "metadata", "-D", "warnings", "--target", target, "examples/appkit-surface-probe/src/main.rs", "-o", str(out / (target + ".rmeta"))]))
    return steps


def main(proof_steps=proof, default_out="target/676-text"):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--mode", choices=["proof", "matrix"], default="proof")
    parser.add_argument("--out", type=Path, default=ROOT / default_out)
    parser.add_argument("--target-dir", type=Path)
    parser.add_argument("--arm64-only", action="store_true")
    parser.add_argument("--host-toolchain", action="store_true", help="use PATH's compiler and its compatible caches")
    parser.add_argument("--only", help="run step labels containing this substring")
    args = parser.parse_args()
    out = args.out.resolve()
    (out / "tmp").mkdir(parents=True, exist_ok=True)
    overrides = {
        "CARGO_TARGET_DIR": str((args.target_dir or out / "build").resolve()),
        "CARGO_BUILD_JOBS": "2", "CARGO_INCREMENTAL": "0", "CARGO_TERM_COLOR": "never",
        "CARGO_PROFILE_DEV_DEBUG": "0", "CARGO_PROFILE_TEST_DEBUG": "0", "CARGO_PROFILE_RELEASE_DEBUG": "0",
        "TMPDIR": str(out / "tmp"), "SDKROOT": "/Library/Developer/CommandLineTools/SDKs/MacOSX.sdk",
        "DEVELOPER_DIR": "/Library/Developer/CommandLineTools",
        "CC": "/Library/Developer/CommandLineTools/usr/bin/clang", "CXX": "/Library/Developer/CommandLineTools/usr/bin/clang++",
        "CARGO_TARGET_AARCH64_APPLE_DARWIN_LINKER": "/Library/Developer/CommandLineTools/usr/bin/clang",
        "CARGO_TARGET_X86_64_APPLE_DARWIN_LINKER": "/Library/Developer/CommandLineTools/usr/bin/clang",
        # Local git global excludes can hide checked-in inputs from cbindgen.
        # This override applies only to child processes, never global config.
        "GIT_CONFIG_COUNT": "1", "GIT_CONFIG_KEY_0": "core.excludesFile", "GIT_CONFIG_VALUE_0": "/dev/null",
    }
    # Some local rustups request stripping despite unavailable rust-objcopy LLVM.
    if not args.host_toolchain:
        cargo = Path(subprocess.check_output(["rustup", "which", "--toolchain", "stable", "cargo"], text=True).strip())
        overrides["PATH"] = str(cargo.parent) + os.pathsep + os.environ["PATH"]
        for profile in ("DEV", "TEST", "RELEASE"):
            overrides[f"CARGO_PROFILE_{profile}_STRIP"] = "none"
    env = os.environ.copy()
    env.update(overrides)
    steps = matrix() if args.mode == "matrix" else proof_steps(out, not args.arm64_only)
    for _, command in steps:
        if command[0] == "cargo" and command[1] != "fmt":
            command.insert(2, "--offline")
    if args.only:
        steps = [(label, cmd) for label, cmd in steps if args.only in label]
    (out / (args.mode + "-commands.json")).write_text(json.dumps({"env": overrides, "steps": steps}, indent=2) + "\n")
    results = []
    for label, command in steps:
        print("START", label, flush=True)
        start = time.monotonic()
        step_env = env.copy()
        if label == "workspace-rustdoc":
            step_env["RUSTDOCFLAGS"] = "-D warnings"
        with (out / (label + ".log")).open("w") as log:
            try:
                result = subprocess.run(command, cwd=ROOT, env=step_env, stdout=log, stderr=subprocess.STDOUT, timeout=1800)
                code = result.returncode
            except subprocess.TimeoutExpired:
                code = 124
            except OSError as error:
                log.write(str(error) + "\n")
                code = 127
        results.append({"label": label, "command": command, "exit": code, "seconds": round(time.monotonic() - start, 2)})
        (out / (args.mode + "-results.json")).write_text(json.dumps(results, indent=2) + "\n")
        print("END", label, code, results[-1]["seconds"], flush=True)
        if code:
            print((out / (label + ".log")).read_text()[-5000:], flush=True)
    raise SystemExit(int(any(r["exit"] for r in results)))


if __name__ == "__main__":
    main()
