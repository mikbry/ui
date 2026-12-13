#!/usr/bin/env python3
"""Local-only host-owned NSView proof and the existing package-aware matrix.

Surface phases retain exit 2 for unavailable presentation. No occlusion is
counted as a present; native teardown checks continue before that exit.
"""
from pathlib import Path
import validate_chrome as chrome
import validate_text_input as shared


def proof(out, rosetta):
    tools = Path(__file__).resolve().parent
    steps = chrome.proof(out, rosetta)
    # The original chrome proof's std-only fixture already imports these modules.
    entry = out / "native_only.rs"
    entry.write_text(entry.read_text().replace('appkit::chrome::run(false);', 'assert!(appkit::attachment::run(false));'))
    steps.append(("lease-lifetimes", ["python3", str(tools / "check_attachment_lifetimes.py"), "--out", str(out / "lifetimes")]))
    for name in ["text_input", "attachment"]:
        steps += [(name + "-sdk", ["python3", str(tools / ("audit_" + name + ".py")), "--out", str(out / (name + "-abi"))])]
    steps += [
        ("attachment-sdk-repeat", ["python3", str(tools / "audit_attachment.py"), "--out", str(out / "attachment-abi-repeat")]),
        ("attachment-sdk-identical", ["diff", "-ru", str(out / "attachment-abi"), str(out / "attachment-abi-repeat")]),
    ]
    for arch in (["aarch64", "x86_64"] if rosetta else ["aarch64"]):
        target = arch + "-apple-darwin"
        selection = ["-p", "appkit-surface-probe", "--target", target, "--locked"]
        steps += [
            (arch + "-host-aliases", ["rustc", "--edition", "2021", "--crate-type", "lib", "--emit", "metadata", "-D", "warnings", "--target", target, str(out / "attachment-abi/bindings.rs"), "-o", str(out / (arch + "-host.rmeta"))]),
            (arch + "-host-run", ["cargo", "run", *selection, "--no-default-features", "--", "--host-smoke"]),
            (arch + "-surface-build", ["cargo", "build", *selection]),
            (arch + "-surface-clippy", ["cargo", "clippy", *selection, "--all-targets", "--", "-D", "warnings"]),
            (arch + "-host-surface", ["cargo", "run", *selection, "--", "--host-surface"]),
        ]
    return steps

if __name__ == "__main__":
    shared.main(proof_steps=proof, default_out="target/676-host")
