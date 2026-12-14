#!/usr/bin/env python3
"""Summarize local #605 owner-pilot runs without copying machine paths.

Run after host-validate.py and validate.py. Logs/commands stay under target/;
the output contains relative source names, hashes, counts and measured results.
"""
import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess

ROOT = Path(__file__).resolve().parents[3]


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--focused", required=True, type=Path)
    parser.add_argument("--workspace", required=True, type=Path)
    parser.add_argument("--review", type=Path, help="Additional final checks with results.json")
    parser.add_argument("--comparison", type=Path, help="Normalized exact-base Clippy comparison")
    parser.add_argument("--out", type=Path, default=ROOT / "target/605-owner/owner-evidence.json")
    parser.add_argument("--base", default="HEAD", help="Revision for source and protected-path checks")
    args = parser.parse_args()
    evidence = {"base": subprocess.check_output(
        ["git", "rev-parse", "--verify", args.base + "^{commit}"], cwd=ROOT, text=True).strip(),
        "scope": {"production_dispatch": False, "physical_at": False,
                  "physical_intel": False, "windows_linux_acceptance": False,
                  "controlled_native_observer": True, "ax_delivery_proven": False},
        "runs": {}}
    abi = json.loads((args.focused / "abi/abi.json").read_text())
    signatures = {"methods": abi["methods"], "observer": abi.get("observer", {})}
    evidence["sdk_audit"] = {
        "version": abi["sdk_settings"],
        "methods_per_abi": {arch: len(methods) for arch, methods in abi["methods"].items()},
        "observer": signatures["observer"],
        "headers_sha256": abi["headers_sha256"],
        "signatures_sha256": hashlib.sha256(json.dumps(signatures, sort_keys=True).encode()).hexdigest(),
    }
    runs = [("focused", args.focused), ("workspace", args.workspace)]
    if args.review:
        runs.append(("review", args.review))
    for label, directory in runs:
        results = json.loads((directory / "results.json").read_text())
        rows = []
        for result in results:
            log = directory / (result["label"] + ".log")
            text = log.read_text()
            row = {k: result[k] for k in ("label", "exit", "seconds")}
            row["log_sha256"] = sha(log)
            totals = re.findall(r"test result: ok\. (\d+) passed; (\d+) failed; (\d+) ignored", text)
            if totals:
                row["libtest_totals"] = dict(zip(("passed", "failed", "ignored"),
                    [sum(int(t[i]) for t in totals) for i in range(3)]))
            measurements = re.findall(r"macos_a11y_owner_pilot: all protocol checks passed; created=(\d+), deallocated=(\d+), elapsed_us=(\d+)", text)
            if measurements:
                row["pilot"] = [dict(zip(("created", "deallocated", "elapsed_us"), map(int, m))) for m in measurements]
            reentry = re.findall(r"macos_a11y_notification_reentry: (\d+) controlled native cases passed; created=(\d+), deallocated=(\d+)", text)
            if reentry:
                row["controlled_native_reentry"] = [dict(zip(("cases", "created", "deallocated"), map(int, m))) for m in reentry]
            rows.append(row)
        evidence["runs"][label] = rows
    if args.comparison:
        evidence["optional_gpu_clippy_comparison"] = json.loads(args.comparison.read_text())
    evidence["pixels_sha256"] = {str(p.relative_to(args.focused)): sha(p)
        for p in sorted((args.focused / "pixels").rglob("*.png"))}
    # Hash only current inputs. Deletions still count in the protected diff below.
    changed = subprocess.check_output(
        ["git", "diff", "--name-only", "-z", "--diff-filter=d", evidence["base"], "--"], cwd=ROOT, text=True)
    added = subprocess.check_output(
        ["git", "ls-files", "-z", "--others", "--exclude-standard"], cwd=ROOT, text=True)
    # The focused validator also exercises unchanged files. Use its names,
    # restricted to repository inputs, and hash the checkout again below.
    focused = json.loads((args.focused / "evidence.json").read_text())["sources_sha256"]
    tracked = subprocess.check_output(["git", "ls-files", "-z"], cwd=ROOT, text=True)
    sources = focused.keys() & set(tracked.split("\0"))
    sources.update((changed + added).split("\0"))
    sources.update(["Cargo.lock", "crates/wgpu/tests/a11y_host/geometry.rs", "crates/a11y/src/native.rs",
                    "crates/a11y/tests/appkit_node/ffi.rs", "crates/wgpu/src/walker/frames.rs"])
    out = args.out.resolve()
    evidence["sources_sha256"] = {p: sha(ROOT / p) for p in sorted(sources)
                                  if ROOT / p != out and (ROOT / p).is_file()}
    protected = ["Cargo.toml", "Cargo.lock", "crates/native/src", "examples/appkit-surface-probe",
                 "crates/wgpu/src", "docs/design/native-windowing-676.md"]
    evidence["protected_diff"] = subprocess.check_output(
        ["git", "diff", "--name-only", evidence["base"], "--", *protected], cwd=ROOT, text=True).splitlines()
    assert not evidence["protected_diff"], evidence["protected_diff"]
    output = json.dumps(evidence, indent=2) + "\n"
    assert "/Users/" not in output and "/private/" not in output
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(output)
    print("Recorded source/pixel/log hashes, actual pilot measurements and matrix results")


if __name__ == "__main__":
    main()
