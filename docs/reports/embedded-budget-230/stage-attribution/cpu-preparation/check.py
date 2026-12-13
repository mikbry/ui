#!/usr/bin/env python3
"""Check real paired captures and reject deliberately corrupted copies.

Usage: python3 check.py CAPTURE_DIRECTORY
Temporary copies contain only evidence files, never executables or build logs.
"""

import json
from pathlib import Path
import shutil
import sys
import tempfile

from summarize import summarize


def main():
    source = Path(sys.argv[1])
    summarize(source)
    with tempfile.TemporaryDirectory() as temporary:
        directory = Path(temporary)
        for path in source.iterdir():
            if path.is_file():
                shutil.copy2(path, directory / path.name)
        checked = []

        def reject(label, filename, edit):
            path = directory / filename
            original = path.read_text()
            try:
                path.write_text(edit(original))
                try:
                    summarize(directory)
                except (ValueError, KeyError):
                    checked.append(label)
                else:
                    raise AssertionError(f"accepted invalid evidence: {label}")
            finally:
                path.write_text(original)

        def sidecar_edit(source, key, value):
            lines = source.splitlines()
            index = next(i for i, line in enumerate(lines)
                         if line.startswith("hud_cpu_attribution frame=1 "))
            words = lines[index].split()
            words = [f"{key}={value}" if word.startswith(key + "=") else word
                     for word in words]
            lines[index] = " ".join(words)
            return "\n".join(lines) + "\n"

        probe = "slug-probe-1.log"
        reject("missing sidecar", probe, lambda s: "\n".join(
            line for line in s.splitlines()
            if not line.startswith("hud_cpu_attribution frame=1 ")) + "\n")
        reject("duplicate sidecar", probe, lambda s: s + next(
            line for line in s.splitlines() if line.startswith("hud_cpu_attribution ")) + "\n")
        reject("wrong sidecar phase", probe, lambda s: sidecar_edit(s, "phase", "cold"))
        for value in ("nan", "inf", "-0.1", "100000"):
            reject("invalid/disjoint stage " + value, probe,
                   lambda s, v=value: sidecar_edit(s, "expand_ms", v))
        reject("duplicate stage field", probe, lambda s: s.replace(
            "hud_cpu_attribution frame=1 ", "hud_cpu_attribution expand_ms=0 frame=1 ", 1))
        reject("control instrumented", "slug-control-1.log", lambda s: s + next(
            line for line in (source / probe).read_text().splitlines()
            if line.startswith("hud_cpu_attribution ")) + "\n")
        reject("missing frame", probe, lambda s: "\n".join(
            line for line in s.splitlines() if not line.startswith("hud_stage_frame frame=1 ")) + "\n")
        reject("wrong Metal backend", probe, lambda s: s.replace("backend=Metal", "backend=Vulkan", 1))
        reject("wrong adapter identity", probe, lambda s: s.replace("adapter=", "adapter=Other", 1))
        reject("resource scope changed", probe, lambda s: s.replace(
            "slug_cpu_path_bytes=", "slug_cpu_path_bytes=1", 1))

        def json_edit(source, edit):
            data = json.loads(source)
            edit(data)
            return json.dumps(data)

        reject("failed run", "order.json", lambda s: json_edit(
            s, lambda d: d[0].update(exit=1)))
        reject("missing repeat", "order.json", lambda s: json.dumps(json.loads(s)[:-1]))
        reject("changed run order", "order.json", lambda s: json.dumps(list(reversed(json.loads(s)))))
        reject("unoptimized build", "builds.json", lambda s: json_edit(
            s, lambda d: d["slug-probe"]["profile"].update(opt_level="0")))
        reject("wrong feature scope", "builds.json", lambda s: json_edit(
            s, lambda d: d["bitmap-probe"].update(features=["slug"])))
        reject("identical probe/control", "builds.json", lambda s: json_edit(
            s, lambda d: d["slug-probe"].update(sha256=d["slug-control"]["sha256"])))
    print(f"Complete evidence accepted; {len(checked)} corrupted variants rejected.")


if __name__ == "__main__":
    main()
