# Retained host resolution verification (#173)

Audit: 2026-12-12, checkout `a2c25d39` (public PR #741). Read-only GitHub
inspection rechecked [#173](https://github.com/mikbry/ui/issues/173), its
comment, every original child #174–#206, and the original #176/#179
acceptance. Thirty children are closed; #180, #203 and #204 remain open.
This supplements the [earlier host audit](host-embedding-173-audit.md),
whose baseline and execution evidence remain historical.

## Acceptance audit and choice

| Original acceptance | Shipped seams and remaining limits |
| --- | --- |
| E1/E2: borrowed host GPU/frame, viable Vulkan, no second submission/copy bridge | Workspace wgpu 30.0.1, `EmbeddedRenderer`, standalone lit-scene host and Bevy integration exist. `resolve-compat` already verifies MSAA resolve and color stores on replaced targets. Public [#734](https://github.com/mikbry/ui/pull/734) adds the opt-in `render_into_with_backdrop` host-snapshot seam. This fixture uses the existing `render_into` path and no snapshot; repeating or modifying those deliveries would add little. |
| E3: consumed input, capture, focus and IME | [ADR 0011](../architecture/0011-input-routing-contract.md), shared input routing and host-owned event/state paths exist. Worker ingress was subsequently added in public [#737](https://github.com/mikbry/ui/pull/737). A new input/focus fixture is separable from the resolution check chosen here. |
| E4: retained update and hardware budget | Retained tree/update/cache mechanisms ship. Original hardware budget remains in [#230](https://github.com/mikbry/ui/issues/230). This fixture makes no timing/memory acceptance claim and changes no performance or cache code. |
| E5/E6: anchors, DPI, resize and UI scale | Projection/anchors ship. `WgpuApp::set_surface_size`, `set_ui_scale`, `update_frame` and `scene` supply the host-driven declarative seam. Existing CPU tests check dirty signaling, viewport and hit testing; the earlier resolve probe uses a newly authored raw quad per case. The bounded gap selected here is actual GPU evidence for one retained declarative tree after resize/scale reports. |
| Text, C1–C15, vectors/animation, theme/platform services | Existing font/markup/editing, component and embedded text/image/vector lanes cover the original deliveries; see the earlier audit's issue-by-issue links. #197–#200 have explicit host-composition dispositions. This work does not reopen those or change shared renderer/backdrop behavior. |
| #180 browser/mobile adoption gate | Public [#742](https://github.com/mikbry/ui/pull/742) now adds a representative DOM/WebGPU flow to the prior trusted-touch prerequisites. Its [execution record](../../examples/web-recipe-smoke/phone-flow-evidence.md) expressly leaves physical iPhone Safari/WebGPU, Android Chrome and platform virtual keyboards untested. No browser/mobile execution was performed here. |
| #203 controller-only P0 screens | Public [#736](https://github.com/mikbry/ui/pull/736) extends Settings beyond the earlier pause/quit work. [Current host navigation limits](../../examples/host-embed-wgpu/NAVIGATION.md#acceptance-still-pending) still include all-screen access, platform keyboard, physical controller and handheld readability checks. No Settings/navigation changes or controller acceptance here. |
| #204 accessibility | Public [#741](https://github.com/mikbry/ui/pull/741) adds backend-neutral native accessibility projection. Native attachment/live screen reader, plain-font and selectable high-contrast acceptance remain separate; this fixture proves none of them. |

Keep #173 open. No AppKit/windowing migration is necessary for this check.
Original #179 asks for readable menus/HUD/settings at all listed sizes,
live window reflow without a stale frame, and end-to-end UI scale. The fixture
below verifies the host's retained resize/scale mechanism on GPU. Its two
diagnostic panels do **not** certify all those application screens or real
window presentation. Phone portrait remains under #180.

## Isolated opt-in fixture

From the repository root:

```sh
WGPU_BACKEND=metal cargo run -p host-embed-wgpu --locked \
  --features resolution-probe --example retained-resolution -- target/verification-173/slug
WGPU_BACKEND=metal cargo run -p host-embed-wgpu --locked --no-default-features \
  --features resolution-probe --example retained-resolution -- target/verification-173/bitmap
```

Omit the final output-directory argument to avoid writing screenshots. Omit
`WGPU_BACKEND=metal` to use wgpu's environment/default backend selection.
Adapter/device/map/assertion failures exit nonzero; there is no silent skip.
The opt-in feature only enables this example and its PNG writer, with no
new dependency versions. The existing host executable remains separate.

[`retained-resolution.rs`](../../examples/host-embed-wgpu/examples/retained-resolution.rs)
builds the tree once, retains the same `WgpuApp` and `EmbeddedRenderer`, and
uses only public APIs. The host owns the instance/device/queue, recreates
each physical target, clears it blue, overlays the UI and submits once.
A texture-to-buffer copy in that submission is solely diagnostic readback;
there is no UI intermediate or embedding copy bridge. No surface/window is
created. Default features select embedded Lato Regular bytes through Slug;
without defaults the same tree uses bitmap text. No runtime asset reads or
network requests occur. PNG output is host-owned diagnostic file writing.

The 16-frame sequence covers physical 1280×720, 1280×800 and 3440×1440 at
each of 1×/2×/3× DPI; UI scale 1→1.5→2→1 with no intervening size report;
combined DPI 2× and UI scale 1.5×; scale-only restoration while retaining
DPI 2×; and a return to the first size. Zero-width and zero-height reports
after every frame must preserve the viewport and leave the tree clean.

Each valid change must make the very next `update_frame()` return true,
then false on the second call. The scene's logical viewport must equal
physical size / (DPI × user scale). Independently authored rectangle
expectations check the same-frame switch between column and row at 768
logical pixels, including the right-aligned second panel. Text content,
origin and 14px logical font size must remain correct. GPU readback checks
every pixel outside three fixed text slots for exact red/green panel or
blue host fill. Text slots require visible white ink and opaque alpha;
a one-physical-pixel guard permits bitmap coverage fringes. The default
feature run also requires a nonempty Slug draw. The final image must equal
the first byte-for-byte. This checks geometry, text presence and host
preservation, not exact glyph-shape goldens or subjective readability.

## Execution evidence

Host: Apple M4 Max, 36 GiB, macOS 15.7.3 arm64, Rust 1.100.1, wgpu 30.0.1.
Both final runs printed `backend=Metal device_type=IntegratedGpu` and passed
all 16 cases (32 verified frames total), including byte-identical return
frames. The DPI/resize values are fixture-supplied host reports; no physical
monitor/DPI transition was performed. Slug captures `frame-02.png` (3×
column) and `frame-10.png` (1.5× row) were visually inspected for complete
HOST/MENU/READY text, panel placement and preserved blue host area.

Two temporary source mutations provided actual GPU negative controls:

- Freezing only the scene viewport passed to `render_into` at 1280×720
  failed on the second frame: pixel (17,21), scale 2, actual
  `[47,47,255,255]`, expected blue `[0,0,255,255]`.
- Removing only the text primitives from the bitmap render input failed
  on the first frame with `missing text in slot 0: 0`.

Both exited 101. The source was restored, and both complete positive runs
and affected host tests/builds/strict Clippy were rerun successfully.
Neither fault mode remains in the source.

Locked local validation:

- Workspace tests including doctests: **3,283 passed, zero failed, ten
  ignored**. Workspace build and strict all-target Clippy passed.
  Commands used `--workspace --exclude console-showcase --exclude
  web-showcase --exclude native-showcase --exclude mikui-py --locked`.
- Each of `console-showcase`, `web-showcase` and `native-showcase`
  separately passed tests/build/strict all-target Clippy, preserving the
  bridge's one-backend invariant. Web is native compilation here, not a
  browser run.
- Python separately passed tests (27), build and strict all-target Clippy
  with `--no-default-features --features parity-test,console`, Python
  3.14.3. Extension-module packaging was not tested.
- `mikui-graphics --no-default-features` passed tests (1,273 passed, four
  ignored), build and strict all-target Clippy.
- Host tests, all-target builds and strict all-target Clippy passed with
  `--features resolution-probe`, with `--no-default-features --features
  resolution-probe`, and with `--features game,resolution-probe`. Feature
  testing is compilation/CPU execution, not physical controller evidence.
- Opt-in `host-embed-bevy --features bevy` separately passed its 49 tests,
  build and strict all-target Clippy. No Bevy GPU/window session was rerun.
- Clippy used `--all-targets -- -D warnings`. Formatting and
  `git diff --check` passed. Builds used `CARGO_PROFILE_DEV_DEBUG=0` and
  `CARGO_PROFILE_TEST_DEBUG=0`; these are debug, not budget measurements.
  Existing unused-workspace-dependency and toolchain cache warnings were
  nonfatal. An initial needless-borrow finding in this fixture was fixed;
  the final feature Clippy runs pass.

Ignored local outputs under `target/verification-173/` include
`validation.json` and individual broad-check logs, `final-validation.json`
and `final-*.log` for the final host feature checks and Metal runs,
`negative-controls.json` and `negative-*.log`, and `slug/` / `bitmap/`
with 16 PNGs each. The initial result log retains the two pre-fix Clippy
failures; the final log records successful reruns on the restored source.

No physical phone, Windows, Intel Mac, controller, live screen reader,
browser, surface acquisition/presentation, or full application-screen
readability acceptance is claimed. No changes were made to AppKit FFI,
shared renderer/backdrop, gamepad Settings, performance/cache code or
their existing reports.
