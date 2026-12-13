#!/usr/bin/env python3
"""Execute the four backend/Slug gate blocks directly from the CI workflow."""
import argparse
import json
import os
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[3]
p = argparse.ArgumentParser()
p.add_argument("--out", type=Path, required=True)
p.add_argument("--target-dir", type=Path, required=True)
args = p.parse_args()
out = args.out.resolve()
out.mkdir(parents=True, exist_ok=True)
env = dict(os.environ, CARGO_BUILD_JOBS="2", CARGO_INCREMENTAL="0",
           CARGO_PROFILE_DEV_DEBUG="0", CARGO_PROFILE_TEST_DEBUG="0",
           CARGO_TARGET_DIR=str(args.target_dir.resolve()))
names = {
    "Valid single-backend (and no-backend) builds must succeed": "valid-backends",
    "Conflicting-backend builds must fail with the intended message": "conflicting-backends",
    "Assert native-showcase default resolves the Slug lane ON": "native-slug-on",
    "Assert native-showcase --no-default-features resolves the Slug lane OFF": "native-slug-off",
}
lines = (ROOT / ".github/workflows/ci.yml").read_text().splitlines()
results = []
for i, line in enumerate(lines):
    title = line.removeprefix("      - name: ")
    if title not in names:
        continue
    assert lines[i + 1] == "        run: |", title
    block = []
    for following in lines[i + 2:]:
        if following and not following.startswith("          "):
            break
        block.append(following[10:])
    name = names[title]
    script = out / f"{name}.sh"
    script.write_text("\n".join(block) + "\n")
    with (out / f"{name}.log").open("w") as log:
        result = subprocess.run(["bash", str(script)], cwd=ROOT, env=env,
                                stdout=log, stderr=subprocess.STDOUT)
    results.append(dict(name=name, exit_code=result.returncode))
    print(name, result.returncode, flush=True)
assert len(results) == 4, results
(out / "results.json").write_text(json.dumps(results, indent=2) + "\n")
raise SystemExit(any(r["exit_code"] for r in results))
