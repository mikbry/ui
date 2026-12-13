#!/usr/bin/env python3
"""Serial native policy diagnosis against an unchanged public chrome baseline.

Needs the installed Apple SDK and a Rust compiler with both Darwin std targets.
Exit 3 means the native foreground qualification was unavailable. Observation
mode preserves every child failure and never counts a blocked run as a pass.
No external dependencies, policy repair, retries or desktop setting changes.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import time
from validate_text_input import native_rlib

ROOT = Path(__file__).resolve().parents[3]
TOOLS = Path(__file__).resolve().parent
SOURCE = Path("examples/appkit-surface-probe/src")
SDK = "/Library/Developer/CommandLineTools/SDKs/MacOSX.sdk"
CLANG = "/Library/Developer/CommandLineTools/usr/bin/clang"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, default=ROOT / "target/676-policy-review")
    parser.add_argument("--baseline", default="cdbfcb3a", help="public #802 revision")
    parser.add_argument("--iterations", type=int, default=5)
    parser.add_argument("--observe-unavailable-session", action="store_true")
    parser.add_argument("--trace", action="store_true", help="additional, instrumented runs")
    args = parser.parse_args()
    if args.iterations < 1:
        parser.error("--iterations must be positive")
    out = args.out.resolve()
    out.mkdir(parents=True, exist_ok=True)
    (out / "tmp").mkdir(exist_ok=True)
    env = os.environ.copy()
    env.update(TMPDIR=str(out / "tmp"), SDKROOT=SDK, DEVELOPER_DIR="/Library/Developer/CommandLineTools")
    # A caller's diagnostic injection must never contaminate the untouched controls.
    env.pop("DYLD_INSERT_LIBRARIES", None)
    results = []

    def run(label, command, extra=None):
        start = time.monotonic()
        with (out / (label + ".log")).open("w") as log:
            try:
                result = subprocess.run(list(map(str, command)), cwd=ROOT, env=env | (extra or {}),
                                        stdout=log, stderr=subprocess.STDOUT, timeout=120)
                code = result.returncode
            except subprocess.TimeoutExpired:
                code = 124
        row = dict(label=label, command=list(map(str, command)), exit=code,
                   seconds=round(time.monotonic() - start, 2))
        text = (out / (label + ".log")).read_text()
        if label.endswith(("-isolated", "-observation")):
            native = [json.loads(line.removeprefix("native_session ")) for line in text.splitlines()
                      if line.startswith("native_session ")]
            child = next((v for v in native if v["kind"] == "child-result"), None)
            observations = re.findall(r"chrome .* active=(true|false) key=(true|false)", text)
            row["child"] = child
            row["chrome_observations"] = len(observations)
            row["qualified"] = bool(code == 0 and child and child["foreground_verified"]
                                    and len(observations) == 54
                                    and all(v == ("true", "true") for v in observations))
        results.append(row)
        (out / "results.json").write_text(json.dumps(results, indent=2) + "\n")
        print(label, code, flush=True)
        return code

    # Export only public tracked source, without switching or modifying a checkout.
    baseline = subprocess.check_output(["git", "rev-parse", args.baseline + "^{commit}"], cwd=ROOT, text=True).strip()
    names = subprocess.check_output(["git", "ls-tree", "-r", "--name-only", baseline, "--", str(SOURCE)], cwd=ROOT, text=True).splitlines()
    hashes = {}
    for name in names:
        data = subprocess.check_output(["git", "show", f"{baseline}:{name}"], cwd=ROOT)
        path = out / "baseline" / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data)
        hashes["baseline/" + name] = hashlib.sha256(data).hexdigest()
    for source in [ROOT / SOURCE, ROOT / "crates/native/src"]:
        for path in sorted(source.rglob("*.rs")):
            hashes["current/" + str(path.relative_to(ROOT))] = hashlib.sha256(path.read_bytes()).hexdigest()
    for path in [TOOLS / "policy_session.m", TOOLS / "policy_observer.m", Path(__file__)]:
        hashes[str(path.relative_to(ROOT))] = hashlib.sha256(path.read_bytes()).hexdigest()
    (out / "sources.json").write_text(json.dumps(dict(baseline=baseline, sha256=hashes), indent=2) + "\n")

    binaries = {}
    for cpu, rust in [("arm64", "aarch64"), ("x86_64", "x86_64")]:
        directory = out / cpu
        directory.mkdir(exist_ok=True)
        native = [CLANG, "-arch", cpu, "-isysroot", SDK, "-Wall", "-Wextra", "-Werror", "-g0"]
        driver = directory / "policy-session"
        if run(cpu + "-sdk-driver", [*native, "-fobjc-arc", "-framework", "AppKit", TOOLS / "policy_session.m", "-o", driver]):
            raise SystemExit(1)
        if args.trace:
            if run(cpu + "-sdk-observer", [*native, "-Wno-deprecated-declarations", "-dynamiclib",
                    "-framework", "AppKit", "-framework", "Carbon", TOOLS / "policy_observer.m",
                    "-o", directory / "observer.dylib"]):
                raise SystemExit(1)
        run(cpu + "-native-status", [driver, "--status"])
        target = rust + "-apple-darwin"
        library = directory / "libmikui_native.rlib"
        if run(cpu + "-current-std-lib", native_rlib(library, target)):
            raise SystemExit(1)
        for variant, source in [("baseline", out / "baseline" / SOURCE), ("current", ROOT / SOURCE)]:
            binary = directory / variant / "appkit-surface-probe"
            binary.parent.mkdir(exist_ok=True)
            extern = ["--extern", f"mikui_native={library}"] if variant == "current" else []
            if run(cpu + "-" + variant + "-std-build", ["rustc", "--edition", "2021", "-D", "warnings",
                    "-C", "debuginfo=0", "-C", "linker=" + CLANG, "--target", target,
                    *extern, source / "main.rs", "-o", binary]):
                raise SystemExit(1)
            run(cpu + "-" + variant + "-slices", ["/usr/bin/lipo", "-archs", binary])
            binaries[cpu, variant] = binary

    # Fresh processes, no overlap, alternating order. No successful-run substitution.
    for i in range(args.iterations):
        for cpu in (["arm64", "x86_64"] if i % 2 == 0 else ["x86_64", "arm64"]):
            driver = out / cpu / "policy-session"
            for variant in (["baseline", "current"] if i % 2 == 0 else ["current", "baseline"]):
                label = f"{cpu}-{variant}-{i}"
                run(label + "-isolated", [driver, "--run", binaries[cpu, variant], "--chrome-smoke"])
                if args.observe_unavailable_session:
                    run(label + "-observation", [driver, "--observe", binaries[cpu, variant], "--chrome-smoke"])
                    run(label + "-direct", [binaries[cpu, variant], "--chrome-smoke"])
            run(f"{cpu}-idle-{i}", [driver, "--idle"])
            run(f"{cpu}-windowless-{i}", [driver, "--idle-windowless"])
            if args.trace:
                injection = {"DYLD_INSERT_LIBRARIES": str(out / cpu / "observer.dylib")}
                # Direct exec: /usr/bin/arch strips diagnostic DYLD variables.
                run(f"{cpu}-trace-chrome-{i}", [binaries[cpu, "current"], "--chrome-smoke"], injection)
                run(f"{cpu}-trace-idle-{i}", [driver, "--idle"], injection)
                run(f"{cpu}-trace-windowless-{i}", [driver, "--idle-windowless"], injection)
    isolated = [r for r in results if r["label"].endswith("-isolated")]
    failures = [r for r in results if r["exit"] not in (0, 3)]
    blocked = any(not r["qualified"] for r in isolated)
    raise SystemExit(1 if failures else 3 if blocked else 0)


if __name__ == "__main__":
    main()
