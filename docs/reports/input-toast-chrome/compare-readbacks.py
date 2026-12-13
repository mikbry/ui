#!/usr/bin/env python3
"""Compare full RGBA frames; retain the strict raw 2/255 adapter gate."""
import argparse
import json
from pathlib import Path

p = argparse.ArgumentParser()
p.add_argument("metal", type=Path, help="run-validation.py --gpu metal output directory")
p.add_argument("vulkan", type=Path, help="run-validation.py --gpu vulkan output directory")
p.add_argument("--qualify-preserved-text", action="store_true",
               help="also qualify inherited SFNT drift, requiring exact legacy pixels on both adapters")
args = p.parse_args()
results = []
for lane in ["slug", "bitmap"]:
    a = args.metal / f"metal-{lane}" / "rgba"
    b = args.vulkan / f"vulkan-{lane}" / "rgba"
    names = {f.name for f in a.glob("*.rgba")}
    assert names and names == {f.name for f in b.glob("*.rgba")}, f"missing readbacks: {lane}"
    assert len(names) == (1272 if lane == "slug" else 652), f"incomplete matrix: {lane}"
    exact_pairs = 0
    maximum = 0
    inherited = []
    raw_failures = []
    for name in sorted(names):
        metal, vulkan = (a / name).read_bytes(), (b / name).read_bytes()
        assert len(metal) == len(vulkan) == 192 * 192 * 4, name
        delta = max(abs(x-y) for x, y in zip(metal, vulkan))
        if delta > 2:
            raw_failures.append(dict(name=name, max_channel_delta=delta))
            if args.qualify_preserved_text:
                assert lane == "slug" and name.startswith("sfnt-"), name
                current_name = name.replace(".legacy.rgba", ".rgba")
                legacy_name = current_name.replace(".rgba", ".legacy.rgba")
                current = [(directory / current_name).read_bytes() for directory in [a, b]]
                legacy = [(directory / legacy_name).read_bytes() for directory in [a, b]]
                # No additional tolerance: every drifting pixel must be unchanged
                # by this port on BOTH adapters, including all four channels.
                count = 0
                for i in range(0, len(metal), 4):
                    if max(abs(x-y) for x, y in zip(metal[i:i+4], vulkan[i:i+4])) <= 2:
                        continue
                    assert all(x[i:i+4] == y[i:i+4] for x, y in zip(current, legacy)), (name, i // 4)
                    count += 1
                inherited.append(dict(name=name, unchanged_pixels=count))
        maximum = max(maximum, delta)
        if lane == "bitmap" and not name.endswith(".legacy.rgba"):
            assert metal == (a / name.replace(".rgba", ".legacy.rgba")).read_bytes(), name
            assert vulkan == (b / name.replace(".rgba", ".legacy.rgba")).read_bytes(), name
            exact_pairs += 2
    results.append(dict(lane=lane, adapter_comparisons=len(names),
                        exact_legacy_pairs=exact_pairs, max_channel_delta=maximum,
                        raw_adapter_gate_passed=not raw_failures,
                        raw_adapter_failures=raw_failures, inherited_text_drift=inherited))
print(json.dumps(results, indent=2))
raise SystemExit(not args.qualify_preserved_text and any(r["raw_adapter_failures"] for r in results))
