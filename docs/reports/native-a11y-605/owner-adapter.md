# Bounded AppKit owner protocol and reusable pilot after #801

Historical #810 evidence follows. The subsequent
[controlled notification-reentry proof](notification-reentry.md) extracts
borrow-free posting and adds pre-action invalidation; its evidence is separate.

This advances [#605](https://github.com/mikbry/ui/issues/605) with a
[proposed owner protocol](../../design/native-a11y-owner-605.md) and an
explicitly enabled reusable test pilot. Production dispatch stays off because
native query invalidation, event ownership and notification reentry require
that protocol first. No dependencies, manifests or lockfile change.

The implementation is
[`owner_adapter.rs`](../../../crates/wgpu/tests/a11y_host/owner_adapter.rs),
with actual AppKit cases in
[`owner_adapter_cases.rs`](../../../crates/wgpu/tests/a11y_host/owner_adapter_cases.rs).
It runs inside the existing process-main-thread `macos_a11y_host` executable,
reusing its `Owner`, `Mailbox`, `drain`, semantic/native projections and
same-layout geometry. Existing #791/#801 regressions continue to run.

Coverage includes default-off activation, multiple roots and reciprocal child
order, text value and button metadata, stable objects, explicit unsupported
nodes/ancestors, viewport clipping and scale, pre-mutation native query clearing,
pending request rejection, focus through the real input router, mandatory
redraw/publication, actual notification invocation and coalescing, stale batch
rejection, handler reentry with borrow-free dispatch and Superseded ack, native
window movement review, unsupported frames, source removal, disable/reactivate,
close, retained callbacks and measured native deallocation after pool drain.
The public proposal distinguishes these checks from remaining production gates.

## Reproduction

Run sequentially with one compatible scoped Cargo cache:

```sh
python3 docs/reports/native-a11y-605/host-validate.py \
  --out target/605-owner/focused-final --target-dir target/605-cargo
python3 docs/reports/native-a11y-605/validate.py \
  --out target/605-owner/workspace --target-dir target/605-cargo
```

The focused recipe audits exact SDK declarations for both Darwin ABIs, runs
real AppKit and opt-in Metal captures on arm64/Rosetta debug/release, and checks
strict all-target Clippy and bitmap builds separately. `--only NAME` selects
individual focused steps for diagnosis. The workspace recipe separates
showcases, Python and feature suites; optional Vulkan tests compile on this
Metal host and require their own Vulkan environment for execution. Both use
locked/offline Cargo, **two jobs**, no debug information and no incremental
compilation. Logs, commands and pixels stay in ignored `target/` output.

## Validation (2026-12-13)

Host: macOS **15.7.3 (24G419)**, SDK **26.2**, Apple **M4 Max** Metal, Rust
**1.100.1** (native Homebrew, existing rustup toolchain for Intel). No tools,
stdlibs, dependencies, advisory exceptions or system permissions were added.

| Check | Result |
| --- | --- |
| Focused recipe | **16/16 pass** on final source |
| Real AppKit pilot | arm64/Rosetta debug/release plus bitmap all pass; **six created, six deallocated** in each process after autorelease pool drain |
| SDK audit | **58 exact methods** on both Darwin ABIs, plus callback encodings, C entry points and static-text role constant; Intel rectangle returns retain the audited sret calls |
| Metal readback | **95 PNGs** with digests, including the pilot's focused scene and the unchanged #791/#801 geometry/focus captures |
| Workspace initial and final all-target tests | Each **3,431 passed, zero failed, five existing ignored**, plus successful main-thread custom harnesses |
| Doctests | **11 passed, zero failed, eight existing ignored** |
| Workspace debug/release builds, strict all-target Clippy and warning-denied rustdoc | Pass; final aggregate Clippy rechecked after scoping the pilot-only constant |
| Separate console/web/native showcases and Python | Tests, debug/release builds and strict all-target Clippy pass |
| Separate bitmap/Slug/backend/other feature suites and interpreter-linked Python tests | Pass |
| Optional Vulkan GPU test suite | Compiles; not executed on this Metal host |
| Optional GPU strict all-feature Clippy | **Existing failure: 29 diagnostics**, identical to exact #801; all affected source files byte-identical |
| Formatting, whitespace and protected scope | Pass; production WGPU/native/render implementation, #676 probe, manifests and lockfile unchanged |

The effective package-aware matrix passes **75/76** checks. The first aggregate
Clippy attempt found an unused binding added to the shared test FFI. Moving
that constant into its sole pilot consumer fixed it without a lint allowance;
the recorded final aggregate check passes. The remaining optional GPU failure
was independently reproduced from a source archive of exact base `9df2a51e`
using the same locked/offline command, compiler, two-job settings and compatible
scoped cache. Both emit three unused pipeline-builder diagnostics and 26
`chunks_exact_to_as_chunks` diagnostics in unchanged renderer/font/contrast
test paths. No renderer/blur fix or lint suppression is included.

The five focused pilot executions measured **318,648–616,495 µs** each. These
are whole-pilot wall times including hidden AppKit host setup, many lifecycle
transitions, assertions, pool drain and one requested Metal capture; they are
not per-frame adapter costs or a performance acceptance result. Allocation and
deallocation counters belong only to the pilot's custom native element class.
The actual hidden child view again reports backing scale **1**; additional
1×/2× render captures do not simulate a physical display-scale transition.
The Intel toolchain emits its existing `rust-objcopy`/`libLLVM.dylib` stripping
warning, while all generated Intel executables pass under Rosetta.

After both recipes finish, summarize the runs and hash the current sources,
logs and pixels. The default comparison uses `HEAD` to check local changes.
For the original #810 comparison, run on the #810 sources with
`--base 9df2a51e` (#801). The script checks protected paths against that
revision, including deletions. Optional `--review` and `--comparison` inputs
take a directory of additional results and a normalized Clippy JSON file,
respectively.

```sh
python3 docs/reports/native-a11y-605/owner-evidence.py \
  --focused target/605-owner/focused-final \
  --workspace target/605-owner/workspace
```

The summary goes to `target/605-owner/owner-evidence.json`. Use `--out` for a
different local destination. Run the source lookup regression tests with
`python3 -m unittest discover -s docs/reports/native-a11y-605`.

The exact-base diagnostic comparison uses:

```sh
cargo clippy --offline --locked -p mikui-wgpu --all-features \
  --all-targets --message-format json -- -D warnings
```

Run once in this checkout and once in a source archive of #801. Compare error
code, message and primary file/line, and verify those source files' bytes.

## Acceptance boundary

Actual AppKit queries and notification calls do not establish physical AT
navigation, delivery, announcements, cross-process traversal, visible-surface
attachment, native keyboard/IME focus or hit testing. No physical Intel,
Windows or Linux acceptance is claimed. #605 remains open. The production
renderer, #250 render paths and #676 probe remain unchanged.
