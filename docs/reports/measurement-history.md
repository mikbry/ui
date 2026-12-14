# Recovering historical measurements

Keep new captures and validation logs under the checkout's ignored `target/`.
The [report tree at 30677761](https://github.com/mikbry/ui/tree/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports)
contains the original records for the reports below. This revision pins the
files as published. Each report describes the source and hardware it measured.

From the repository root with that commit available locally, extract a record
by its path relative to `docs/reports/`. For example, to inspect the Date Picker
command history, including unsuccessful attempts, run

```sh
revision=3067776141fe3ffa5cae814b86946f6a5d7d3ff4
record=date-picker-583/commands.txt
mkdir -p "target/report-history/$(dirname "$record")"
git show "$revision:docs/reports/$record" > "target/report-history/$record"
```

| Report | Historical records |
| --- | --- |
| [Host gamepad](host-gamepad-203/README.md) and [Date Picker](date-picker-583/README.md) | Each directory's `commands.txt` records the validation run. Use the linked example instructions for new runs. |
| [Dialog](dialog-dom-597/README.md) | `dialog-dom-597/host-chrome.json` contains both browser runs and package hashes. |
| [DOM accessibility](dom-a11y-204/README.md) | `dom-a11y-204/` contains `browser-status.json`, `bundle.sha256`, `host-SHA256SUMS` and `validation.json`. Check a new bundle against its own generated checksums. |
| [DOM contrast](contrast-204/README.md), [native contrast](native-contrast-204/README.md), [DOM plain font](plain-font-204/README.md) and [native plain font](native-plain-font-204/README.md) | Each directory contains `source-sha256.json` and `validation.json`. DOM contrast also has `multi-mount-validation.json`. DOM plain font has `measurements.json` and six PNGs. |
| [Bidi bridge](302-bidi-retained-text-bridge-commands.md) and [line planner](302-bidi-shaped-line-planner-commands.md) | `302-bidi-retained-text-bridge-baseline.txt` and `302-bidi-shaped-line-planner-baselines.txt` list compiler diagnostics. The shaping probes use the font fixtures under `crates/text/tests/fixtures/`. |

## Replay the HUD captures

Run [the replay check](embedded-budget-230/check-history.py) from the repository
root. It exercises both current summarizers on the original 366 baseline
and 244 stage frames without requiring a GPU.
The outputs go to `target/report-history/embedded-budget-230/`, separate
from fresh captures. The check compares the baseline JSON against its
original digest and the stage JSON against the published file. It also
tests the current three-scene format with temporary synthetic Settings rows
and checks that mixed runs and duplicate frames fail.

```sh
python3 docs/reports/embedded-budget-230/check-history.py
```
