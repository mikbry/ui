#!/usr/bin/env python3
"""Reproduce #605 dependency evidence; never changes the workspace lock/policy.

Python 3.11+ standard library only. Run from any directory. Cargo resolves
only the two nested, independent fixture workspaces with checked-in locks.
Outputs (including full Cargo metadata and trees) go under target/ by default.
Policy failures are recorded, not suppressed or converted into approvals.
"""

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import tomllib

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
TARGETS = [
    "aarch64-apple-darwin",
    "x86_64-apple-darwin",
    "x86_64-pc-windows-msvc",
    "x86_64-unknown-linux-gnu",
    "aarch64-apple-ios",
    "aarch64-linux-android",
    "wasm32-unknown-unknown",
]


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, default=ROOT / "target/605-vetting")
    parser.add_argument("--offline", action="store_true", help="Use already fetched crates/DB")
    args = parser.parse_args()
    out = args.output.resolve()
    out.mkdir(parents=True, exist_ok=True)
    env = os.environ.copy()
    env.update(CARGO_BUILD_JOBS="2", CARGO_PROFILE_DEV_DEBUG="0",
               CARGO_PROFILE_TEST_DEBUG="0", CARGO_PROFILE_RELEASE_DEBUG="0",
               CARGO_INCREMENTAL="0", CARGO_TERM_COLOR="never")
    commands = []

    def run(label, cmd, required=True):
        print(label, flush=True)
        p = subprocess.run(cmd, cwd=ROOT, env=env, capture_output=True, text=True)
        (out / (label + ".out")).write_text(p.stdout)
        (out / (label + ".err")).write_text(p.stderr)
        commands.append({"label": label, "command": [str(x) for x in cmd], "exit": p.returncode})
        (out / "commands.json").write_text(json.dumps(commands, indent=2) + "\n")
        if required and p.returncode:
            raise RuntimeError(f"{label}: exit {p.returncode}; see {out}")
        return p

    protected = [ROOT / "Cargo.lock", ROOT / "deny.toml", ROOT / ".cargo/audit.toml"]
    before = {str(p.relative_to(ROOT)): sha(p) for p in protected}
    workspace = tomllib.loads((ROOT / "Cargo.lock").read_text())
    locked = {(p["name"], p["version"]) for p in workspace["package"]}
    summary = {"workspace_sha": run("head", ["git", "rev-parse", "HEAD"]).stdout.strip(),
               "protected_sha256": before, "families": {}, "workspace_graphs": []}
    workspace_selections = [
        ("mikui-wgpu", target, []) for target in TARGETS[:2]
    ] + [("mikui-native", target, []) for target in TARGETS[:2]] + [
        ("mikui-a11y", "wasm32-unknown-unknown", []),
        ("mikui-web", "wasm32-unknown-unknown", []),
        ("host-embed-bevy", "x86_64-unknown-linux-gnu", ["--features", "bevy"]),
    ]
    registry = {(p["name"], p["version"]) for p in workspace["package"] if p.get("source")}
    for package, target, features in workspace_selections:
        p = run(f"workspace-{package}-{target}", ["cargo", "tree", "--locked",
                *(["--offline"] if args.offline else []), "-p", package, "--target", target,
                *features, "-e", "normal,build", "--prefix", "none", "--format", "{p}"])
        selected = set(re.findall(r"^([\w-]+) v([\w.+-]+)", p.stdout, re.M)) & registry
        summary["workspace_graphs"].append({"package": package, "target": target,
                                            "features": features,
                                            "packages": [f"{n}@{v}" for n, v in sorted(selected)]})
    if not args.offline:
        run("deny-fetch", ["cargo", "deny", "fetch"])
    for family in ["locked", "current"]:
        manifest = HERE / "fixtures" / family / "Cargo.toml"
        lockpath = manifest.with_name("Cargo.lock")
        protected.append(lockpath)
        before[str(lockpath.relative_to(ROOT))] = sha(lockpath)
        cargo = ["--locked"] + (["--offline"] if args.offline else [])
        # All features here is resolution only, never compilation of the
        # mutually exclusive Unix executors. Each actual graph selects one.
        p = run(family + "-metadata-all", ["cargo", "metadata", "--manifest-path", str(manifest),
                                         *cargo, "--format-version", "1", "--all-features"])
        full = json.loads(p.stdout)
        packages = {p["id"]: p for p in full["packages"]}
        info = {"lock_sha256": sha(lockpath), "graphs": [], "provenance": [], "target_policy": []}
        for pkg in sorted(packages.values(), key=lambda p: p["name"]):
            if not pkg["name"].startswith("accesskit"):
                continue
            manifest_dir = Path(pkg["manifest_path"]).parent
            vcs_file = manifest_dir / ".cargo_vcs_info.json"
            vcs = json.loads(vcs_file.read_text()) if vcs_file.exists() else None
            entry = {k: pkg[k] for k in ["name", "version", "license", "rust_version", "source"]}
            entry.update(vcs=vcs, features=pkg["features"],
                         custom_build=any(t["kind"] == ["custom-build"] for t in pkg["targets"]))
            # Confirm the registry archive against the independent fixture lock.
            lock_pkg = next(p for p in tomllib.loads(lockpath.read_text())["package"]
                            if p["name"] == pkg["name"] and p["version"] == pkg["version"])
            archive = manifest_dir.parents[2] / "cache" / manifest_dir.parent.name / (manifest_dir.name + ".crate")
            entry["checksum"] = lock_pkg["checksum"]
            entry["archive_verified"] = archive.exists() and sha(archive) == lock_pkg["checksum"]
            if not entry["archive_verified"]:
                raise RuntimeError(f"Registry archive absent or checksum mismatch: {archive}")
            info["provenance"].append(entry)
        for target in TARGETS:
            selections = ["off", "common", "winit", "wrapper-defaults"]
            if target.endswith("darwin"):
                selections.append("macos-direct")
            if "linux" in target:
                if target.endswith("gnu"):
                    selections += ["unix-async", "unix-tokio"]
            if target.endswith("android"):
                selections.append("android-game")
            for selection in selections:
                label = f"{family}-{target}-{selection}"
                features = ["--no-default-features"]
                if selection != "off":
                    features += ["--features", selection]
                base = ["--manifest-path", str(manifest), *cargo, *features]
                tree = run(label + "-tree", ["cargo", "tree", *base, "--target", target,
                                             "-e", "normal,build", "--prefix", "none", "--format", "{p}"])
                run(label + "-features", ["cargo", "tree", *base, "--target", target, "-e", "features"])
                meta = run(label + "-metadata", ["cargo", "metadata", *base, "--filter-platform", target,
                                                "--format-version", "1"])
                data = json.loads(meta.stdout)
                # Metadata.packages includes packages not reachable from root.
                # Traverse resolve edges explicitly, then compare with tree.
                # metadata can over-unify features across targets/build contexts
                # even with --filter-platform. Do not equate that superset with
                # the selected normal/build compilation graph from cargo tree.
                nodes = {n["id"]: n for n in data["resolve"]["nodes"]}
                reached = set()
                def visit(id_):
                    if id_ in reached:
                        return
                    reached.add(id_)
                    for dep in nodes[id_]["deps"]:
                        visit(dep["pkg"])
                visit(data["resolve"]["root"])
                ids = sorted({(packages[i]["name"], packages[i]["version"]) for i in reached
                              if packages[i]["source"] is not None})
                from_tree = set(re.findall(r"^([\w-]+) v([\w.+-]+)", tree.stdout, re.M))
                from_tree = {p for p in from_tree if not p[0].startswith("a11y-vet-")}
                if not from_tree <= set(ids):
                    raise RuntimeError(f"{label}: tree packages absent from metadata: {from_tree - set(ids)}")
                info["graphs"].append({"target": target, "selection": selection,
                                       "packages": [f"{n}@{v}" for n, v in sorted(from_tree)],
                                       "metadata_only": [f"{n}@{v}" for n, v in ids if (n, v) not in from_tree],
                                       "new_to_workspace": [f"{n}@{v}" for n, v in sorted(from_tree) if (n, v) not in locked],
                                       "metadata_accesskit_features": {packages[i]["name"]: nodes[i]["features"]
                                                              for i in sorted(reached)
                                                              if packages[i]["name"].startswith("accesskit")}})
                if selection in {"macos-direct", "unix-async", "unix-tokio", "android-game"} or (
                    selection == "winit" and ("windows" in target or "ios" in target)) or (
                    selection == "common" and target.startswith("wasm")):
                    policy = ["cargo", "deny", "--manifest-path", str(manifest),
                              "--target", target, *cargo, *features, "check", "--config", str(ROOT / "deny.toml"),
                              "licenses", "advisories", "sources", "bans"]
                    p = run(label + "-deny", policy, required=False)
                    info["target_policy"].append({"target": target, "selection": selection,
                                                  "exit": p.returncode,
                                                  "errors": sorted(set(re.findall(r"error\[([^]]+)\]", p.stderr)))})
        policy = ["cargo", "deny", "--manifest-path", str(manifest), "--all-features", "--locked"]
        if args.offline:
            policy.append("--offline")
        p = run(family + "-deny", [*policy, "check", "--config", str(ROOT / "deny.toml"),
                                   "licenses", "advisories", "sources", "bans"], required=False)
        info["deny_exit"] = p.returncode
        audit = ["cargo", "audit", "--file", str(lockpath), "--json"]
        if args.offline:
            audit.append("--no-fetch")
        p = run(family + "-audit", audit, required=False)
        report = json.loads(p.stdout)
        info["audit"] = {"exit": p.returncode, "database": report["database"],
                         "vulnerability_count": report["vulnerabilities"]["count"],
                         "warnings": {k: [{"package": w["package"]["name"],
                                           "version": w["package"]["version"],
                                           "advisory": (w.get("advisory") or {}).get("id")}
                                          for w in ws] for k, ws in report["warnings"].items()}}
        summary["families"][family] = info
    after = {str(p.relative_to(ROOT)): sha(p) for p in protected}
    if before != after:
        raise RuntimeError("A protected lock/policy changed")
    (out / "summary.json").write_text(json.dumps(summary, indent=2, sort_keys=True) + "\n")
    print(f"Evidence written to {out}; no platform compilation or AT acceptance implied.")


if __name__ == "__main__":
    main()
