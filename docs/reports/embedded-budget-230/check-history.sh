#!/bin/sh
# Replay the published #230 captures with the current parsers from the repo root.
set -eu
revision=3067776141fe3ffa5cae814b86946f6a5d7d3ff4
report=docs/reports/embedded-budget-230
out=target/report-history/embedded-budget-230
mkdir -p "$out/stage-attribution"
for file in run-1.log run-2.log run-3.log stage-attribution/slug.log \
  stage-attribution/bitmap.log stage-attribution/summary.json; do
  git show "$revision:$report/$file" > "$out/$file"
done

python3 "$report/summarize.py" "$out/run-1.log" "$out/run-2.log" "$out/run-3.log" > "$out/summary.json"
echo "9eea6df59ddb79e42d7e56793481c3e834c70fbd55bfe9607f6c5f53ac94a7ba  $out/summary.json" | shasum -a 256 -c -

python3 "$report/stage-attribution/summarize.py" \
  "$out/stage-attribution/slug.log" "$out/stage-attribution/bitmap.log" > "$out/replay.json"
cmp "$out/replay.json" "$out/stage-attribution/summary.json"
