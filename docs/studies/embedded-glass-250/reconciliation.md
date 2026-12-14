# PR #807 reconciliation with main 241ac4a2

This study integrates main `241ac4a29217ed47994e880737e8a8bc232be4e0`,
including #806, with original #807 head
`22d95593d9cc8952dbf08642836dfabbf71fa4c8`. The region experiment remains
test-only.

## Combined source scope

The adjacent `embedded_backdrop` and `embedded_layers` module declarations,
their exports, and the test-only `StudyPassTiming` struct all survive.
`embedded_backdrop.rs` retains #250's test-only region/timing registration
and #806's final `None` layer-target argument to `render_into_internal`.
The backdrop snapshot seam therefore keeps its immutable source contract;
native opacity continues through its separate explicit texture seam.

The #806 opacity implementation, original embedded precision fixture, added
opacity fixture, native group compositor and backdrop shader match integrated
main byte-for-byte. The opacity fixture is registered as
`render::precision_embedded_gpu::layers::`; filtering by its source filename
would execute zero tests. The runner uses the registered path and rejects
zero-test GPU invocations. Region selection and actual-pass instrumentation
remain under `cfg(all(test, feature = "gpu-tests"))`, with the candidate off
by default. The execution results below cover the integrated source.

## Reconciled validation

The complete locked workspace and feature matrix passed all 64 normal gates.
Twenty-four GPU scopes passed. They include 23 focused backdrop tests,
four opacity-scope tests and seven embedded precision tests in each adapter
and text lane, plus complete Lavapipe GPU library suites. Lavapipe passed
1,536 Slug tests with 12 ignored and 1,403 bitmap tests with 10 ignored.

The reconciled regional comparison produced all 668 byte-exact quality
cases across Metal and Lavapipe with Slug and bitmap text. Six independent
Metal release processes produced 39,996 paired timing intervals. The
median and p95 gate passed 114 of 156 eligible comparisons. The candidate
therefore remains an experiment. The required threshold stays at least
20 percent improvement in both statistics for every eligible case and run.

The software timing attempt was stopped as an additional measurement.
Lavapipe still verifies the actual regional draw, opacity path and exact
quality. The production promotion decision uses hardware timings. The
partial software timings are excluded from the reconciled artifacts.

The [validation manifest](reconciliation-validation.json) records the
commands, outcomes, test totals and current source hashes. Two optional
GPU strict-Clippy runs retain baseline diagnostics outside the diff. The
historical, selective and downsample raw/summary pairs reproduce byte for
byte. The reconciled raw and summary files also reproduce byte for byte,
and their normalizer rejects all 18 corruption checks.

## Reproduction

Use a detached worktree at the reconciled PR #807 head for the original source
and archived inputs consumed by the `artifacts` phase. Use compatible local
Cargo caches and the existing shared heavy-validation gate for compilation.
Compiler logs are written under `target/region-evidence/reconciled/`.

```sh
git fetch origin refs/pull/807/head
git worktree add --detach ../embedded-glass-250-reconciliation b3389ff5703be6d0ea20b82a0b2c198db215c86d
cd ../embedded-glass-250-reconciliation
python3 docs/studies/embedded-glass-250/validate-reconciled.py heavy \
  --gate "$REGION_HEAVY_GATE" \
  --native-cache "$REGION_NATIVE_CACHE" \
  --linux-cache "$REGION_LINUX_CACHE"
python3 docs/studies/embedded-glass-250/validate-reconciled.py artifacts
python3 docs/studies/embedded-glass-250/summarize-host-region.py \
  --reconciled --self-test --output target/region-evidence/reconciled/reproduced \
  target/region-evidence/reconciled/heavy-metal-quality-*.log \
  target/region-evidence/reconciled/heavy-metal-timing-*.log \
  target/region-evidence/reconciled/heavy-lavapipe-quality-*.log
```

The [reconciled raw timings](https://github.com/mikbry/ui/blob/cd9ddd6554d6740b3c62f0cbc31a16ed6bf583bc/docs/studies/embedded-glass-250/reconciled/host-region-raw.json.gz)
retain the hardware samples, actual pass ticks, paired order and all adapter
quality cases. The [archived summary](https://github.com/mikbry/ui/blob/cd9ddd6554d6740b3c62f0cbc31a16ed6bf583bc/docs/studies/embedded-glass-250/reconciled/host-region-summary.json) records the
per-case statistics and gate results. The
[historical archive](historical-22d95593/README.md) preserves the initial
59 of 78 result and its 19,998 intervals with their original provenance.
