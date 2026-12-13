#!/usr/bin/env python3
"""Local-only controlled chrome/material proof; reuses the package-aware matrix.

Use a separate compatible --target-dir for --mode matrix --host-toolchain.
No commits, publication, global settings or external windows are modified.
"""
from pathlib import Path
import validate_text_input as shared


def proof(out, rosetta):
    tools = Path(__file__).resolve().parent
    steps = [
        ("host", ["sw_vers"]), ("rust", ["rustc", "-Vv"]),
        ("sdk", ["python3", str(tools / "audit_chrome.py"), "--out", str(out / "abi")]),
        ("sdk-repeat", ["python3", str(tools / "audit_chrome.py"), "--out", str(out / "abi-repeat")]),
        ("sdk-identical", ["diff", "-ru", str(out / "abi"), str(out / "abi-repeat")]),
    ]
    architectures = ["aarch64"]
    if rosetta:
        steps.append(("rosetta", ["/usr/bin/arch", "-x86_64", "/usr/sbin/sysctl", "-in", "sysctl.proc_translated"]))
        architectures.append("x86_64")
    entry = out / "native_only.rs"
    entry.write_text('#![allow(dead_code)]\n' + ''.join(
        f'#[path = "{shared.ROOT / "examples/appkit-surface-probe/src" / path}"] mod {module};\n'
        for module, path in [("chrome", "chrome.rs"), ("text", "text.rs"), ("appkit", "appkit.rs")]) +
        'fn main() { let _ = appkit::text_input::run as fn(); appkit::chrome::run(false); }\n')
    for arch in architectures:
        target = arch + "-apple-darwin"
        selection = ["-p", "appkit-surface-probe", "--target", target, "--locked"]
        native = out / f"libmikui_native-{arch}.rlib"
        steps += [
            (arch + "-aliases", ["rustc", "--edition", "2021", "--crate-type", "lib", "--emit", "metadata", "-D", "warnings", "--target", target, str(out / "abi/bindings.rs"), "-o", str(out / (arch + ".rmeta"))]),
            (arch + "-policy", ["cargo", "test", *selection, "--no-default-features"]),
            (arch + "-clippy", ["cargo", "clippy", *selection, "--no-default-features", "--all-targets", "--", "-D", "warnings"]),
            (arch + "-run", ["cargo", "run", *selection, "--no-default-features", "--", "--chrome-smoke"]),
            (arch + "-dependencies", ["cargo", "tree", *selection, "--no-default-features", "-e", "normal,build"]),
            (arch + "-native-std-lib", shared.native_rlib(native, target)),
            (arch + "-native-std", ["rustc", "--edition", "2021", "-D", "warnings", "-C", "debuginfo=0", "-C", "linker=/Library/Developer/CommandLineTools/usr/bin/clang", "--target", target, "--extern", f"mikui_native={native}", str(entry), "-o", str(out / (arch + "-native"))]),
            (arch + "-native-run", [str(out / (arch + "-native"))]),
            (arch + "-text-regression", ["cargo", "run", *selection, "--no-default-features", "--", "--text-smoke"]),
            (arch + "-lifecycle", ["cargo", "test", "-p", "mikui-native", "--target", target, "--all-targets", "--locked"]),
        ]
    for target in ["wasm32-unknown-unknown", "x86_64-unknown-linux-gnu"]:
        steps.append((target + "-entry", ["rustc", "--edition", "2021", "--emit", "metadata", "-D", "warnings", "--target", target, "examples/appkit-surface-probe/src/main.rs", "-o", str(out / (target + ".rmeta"))]))
    return steps

if __name__ == "__main__":
    shared.main(proof_steps=proof, default_out="target/676-chrome")
