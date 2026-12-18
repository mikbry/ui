# Retained host input and coordinates (#173)

This bounded acceptance proof follows public [#748](https://github.com/mikbry/ui/pull/748)
and its [retained resize/scale evidence](host-retained-resolution-173.md).
[#173](https://github.com/mikbry/ui/issues/173) remains open. This checks the
intersection of E2/E3/E6 on three diagnostic buttons, not full desktop-host
acceptance or the open gamepad/accessibility/mobile gates.

## Run

From the repository root, with two jobs, debug info off and incremental off:

```sh
export CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
WGPU_BACKEND=metal cargo run -p host-embed-wgpu --locked \
  --features input-coordinate-probe --example retained-input-coordinates \
  -- target/verification-173-input/slug
WGPU_BACKEND=metal cargo run -p host-embed-wgpu --locked --no-default-features \
  --features input-coordinate-probe --example retained-input-coordinates \
  -- target/verification-173-input/bitmap
```

The output directory is optional. Adapter/device/readback/assertion failures
exit nonzero, without silently skipping. Omit `WGPU_BACKEND` for normal wgpu
backend selection. The opt-in feature reuses `resolution-probe`'s existing PNG
dependency; no dependencies or lockfile versions are added.

## Contract exercised

[`retained-input-coordinates.rs`](../../examples/host-embed-wgpu/examples/retained-input-coordinates.rs)
constructs one `WgpuApp` tree and one `EmbeddedRenderer`. The host owns the
instance, adapter, device, queue, target replacement, encoder and submission.
`set_surface_size`/`set_ui_scale` followed by the normal `update_frame` update
both the retained scene and hit regions. Each changed frame must return true,
then a second clean update must return false. A small read-only
`WgpuApp::hit_test_entries` accessor exposes that same update's existing list;
there is no second layout walk or independently fabricated hit geometry.

The host renders directly into its own blue target with borrowed device/queue.
The shared `examples/support` function is #748's target allocation/readback
code, extracted without changing its clear, render or submission behavior.
One diagnostic texture-to-buffer copy follows the host/UI draws in the same
submission. There is no UI-to-host composition copy or second UI target.
Embedded Lato bytes select Slug with defaults; without defaults the same tree
uses bitmap text. No runtime asset or network reads are needed.

The fixture's host viewport has a nonzero **physical** origin inside a larger
physical target. Layout uses viewport extent / (DPR × UI scale). The host
translates the retained Quad/Text primitives into target logical coordinates,
brackets them in the existing `PushClip`/`PopClip` scope, and subtracts the
physical viewport origin before giving cursor reports to the existing
`InputRouter`. The router receives the combined DPR × UI scale. This is
fixture-local glue for two known primitive types, not a general subviewport
renderer API or a change to shared canvas/platform code.

Seven frames cover a 1280×720 target with viewport (64,48,1024,600), resize to
1536×960 with viewport (96,64,1280,800), DPR 1→2, scale-only UI settings
1→1.5→2→1 while DPR stays 2, and return to the initial target/origin/scale.
Independent expected rectangles require same-frame row/column reflow at 768
logical pixels. A/B use the existing 64px intrinsic minimum and a diagnostic
48px theme height; the long-label CLIP control must exceed the viewport width.
All three painted boxes must exactly match their corresponding hit boxes.
Intrinsic button sizing is used directly, without changing layout behavior.

For every frame:

- All three labels must have visible ink in GPU readback; pixels outside
  bounded text slots must be red on controls and blue on uncovered host areas.
  A one-physical-pixel silhouette edge guard accommodates bitmap/long-quad
  coverage fringes inside the viewport; outside-viewport checks stay exact.
  A long-label CLIP button deliberately overflows the right viewport edge. Every pixel
  outside the viewport must preserve the host, including beside that button.
  A green host sibling after `PopClip` proves the scissor resets. Slug runs
  require nonzero Slug bytes. The return image must equal the initial image.
- Physical press/release reports on each visible control must yield the
  exact `NodeId` and registered callback once, on release only. Every UI
  press/release must be `Consumed`; background/outside presses and releases
  must be `Ignored` with no click/callback. Callback invocation occurs after
  dropping the core/tree borrow.
- Negative positions include negative target coordinates, viewport background,
  positions to the left/above and the exact excluded right/bottom viewport
  edges. The right-edge case lies inside CLIP's unbounded hit rectangle, so
  removing the host viewport input gate changes the answer.
- The previous frame's B position must miss after each transition. A
  press armed before the change, released at that old physical position
  against the new frame, must stay consumed but fire no callback. A separate
  captured gesture moves/releases outside the viewport and stays consumed,
  without firing; a fresh gesture there must then be ignored.

A feature-gated CPU integration test also saves the old hit list and shows
that it can miss B or route to CLIP at B's new location after reflow; the
current retained list must deliver B's registered action at that point.
The host must update the scene/hits before routing input after a geometry
report. Neither `InputRouter` nor `EmbeddedRenderer` owns the host viewport
origin or knows its bounds; the host applies both using existing APIs.

## Limits

The GPU is real, but cursor, viewport, DPR and UI scale reports are supplied
by the fixture. No native window, surface acquisition/presentation, OS event
loop, physical mouse, monitor/DPI transition, IME, live screen reader or
controller was exercised. This does not certify every game UI screen,
subjective readability, accessibility, browser/mobile, Windows or Vulkan
execution. It adds no performance/budget acceptance for #230 and changes no
#203 HUD main, shared canvas flow, platform windowing or profile code.

## Execution evidence

2026-12-12, baseline `a11084a4`: Apple M4 Max, 36 GiB, macOS 15.7.3
arm64, Rust 1.100.1, workspace wgpu 30.0.1. Both runs reported
`backend=Metal device_type=IntegratedGpu`. All seven cases passed in each
text lane: **14 verified frames, 42 expected callbacks**, with no negative
case firing an action. Both return frames were byte-identical to their
initial images. Slug `frame-03.png` (combined 3× scale) and bitmap
`frame-04.png` (combined 4× scale) were visually inspected: A/B labels,
clipped repeating CLIP text, blue host area and green clip-reset witness
were visible. #748's 16-frame retained-resolution fixture also passed
again in both text lanes after extracting the shared readback helper.

Five temporary source mutations were run on actual Metal with bitmap text.
Each compiled successfully, reached the running fixture and exited **101**:

| Mutation | Observed rejection |
| --- | --- |
| Freeze only the router's hit-list input at its first frame | First resize's held release incorrectly returned B instead of no click. |
| Omit physical viewport-origin subtraction | A's physical click returned CLIP instead of A. |
| Pass bare DPR, omitting UI scale, to the router | The first scale-only transition incorrectly fired the held B release. |
| Remove the host input viewport gate | The excluded right-edge press returned `Consumed` instead of `Ignored`. |
| Remove the host scene's clip scope | Pixel (1088,128), outside the initial viewport, was `[255,0,1,255]` instead of blue `[0,0,255,255]`. |

Source was restored byte-for-byte after the faults. Both complete positive
Metal runs and affected host all-target tests/builds/strict Clippy were
rerun on the restored source. No fault switches or mutations remain.

Locked validation passed, always with `CARGO_BUILD_JOBS=2`,
`CARGO_INCREMENTAL=0`, `CARGO_PROFILE_DEV_DEBUG=0` and
`CARGO_PROFILE_TEST_DEBUG=0`:

- Workspace tests including doctests: **3,326 passed, zero failed, 11
  ignored**. This counts top-level test summaries once; the log also
  contains a nested subprocess test summary. Workspace all-target build
  and strict all-target Clippy passed. Aggregate arguments were
  `--workspace --exclude console-showcase --exclude web-showcase
  --exclude native-showcase --exclude mikui-py --locked`.
- `console-showcase`, `web-showcase` and `native-showcase` each separately
  passed tests, all-target builds and strict all-target Clippy, preserving
  the bridge's one-backend invariant. Web is native compilation/tests,
  not a browser run.
- `mikui-graphics --no-default-features` passed tests (1,292 passed, five
  ignored), all-target build and strict all-target Clippy.
- Host all-target tests/builds/strict Clippy passed with
  `--features input-coordinate-probe` (56 passed, one ignored),
  `--no-default-features --features input-coordinate-probe` (55 passed),
  and `--features game,input-coordinate-probe` (59 passed, one ignored).
  These include the new saved-hit-list integration test. The game lane
  supplies compilation/CPU evidence, not physical controller evidence.
- Python separately passed its 27 tests, all-target build and strict
  all-target Clippy using `--no-default-features --features
  parity-test,console`, Python 3.14.3. Extension-module packaging was not
  tested.
- `host-embed-bevy --features bevy` separately passed 49 tests, all-target
  build and strict all-target Clippy. No Bevy GPU/window session was run.
- All Clippy commands used `--all-targets -- -D warnings`. Formatting
  and `git diff --check` passed. Existing unused-manifest-dependency and
  xcrun cache-file warnings were nonfatal. These builds are debug builds
  with debug info disabled; they provide no hardware-budget measurement.

Ignored local evidence under `target/verification-173-input/` contains
`validation.json` (34 successful checks), `negative-controls.json`,
`negative-*.log`, `final-checks.json`, final host/Metal logs, and seven
PNGs each in `slug/` and `bitmap/`. The initial Clippy log records a
fixture lint fixed before the successful feature checks. Cargo.lock
and dependency versions are unchanged.
