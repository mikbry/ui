# Host embedding acceptance audit (#173)

Audit date: 2026-12-12. Tested baseline: public main at audit start,
[`fde729e3aeb4de428e3e931301e7a6e66dcc73e3`](https://github.com/mikbry/ui/commit/fde729e3aeb4de428e3e931301e7a6e66dcc73e3),
also the checkout HEAD. GitHub's main branch and all 33 original child issue
states (#174–#206) were read during this audit.

Public main advanced during validation to
[`e488dc95757fb0d38cb16c79957cff6323de682e`](https://github.com/mikbry/ui/commit/e488dc95757fb0d38cb16c79957cff6323de682e).
The [complete intervening delta](https://github.com/mikbry/ui/compare/fde729e3aeb4de428e3e931301e7a6e66dcc73e3...e488dc95757fb0d38cb16c79957cff6323de682e)
was reviewed: #712 adds an isolated SFNT ligature prototype, #713 adds
accessibility projection tests/documentation, and #714 adds a headless
Carousel and console example. None changes EmbeddedRenderer, either
embedding host, the workflow edited here, or the outstanding acceptance
below. #713 expressly does not implement native attachment or prove live
VoiceOver. Local execution results below apply to the tested baseline plus
this patch; the newer main delta was reviewed, not rebuilt in this checkout.

**Keep [#173](https://github.com/mikbry/ui/issues/173) open.** Thirty original
children are closed; #180, #203 and #204 are open. Closed does not always
mean original acceptance shipped: #177's hardware budget moved to #230,
and #197–#200 include explicit host-composition/scope dispositions.
The November 30 tracker comment only reviews #174–#191 and is no longer a
complete inventory. Browser/mobile remains an independent adoption gate,
not a prerequisite for desktop embedding.

## Existing implementation and public evidence

| Original scope | Evidence on main and disposition |
| --- | --- |
| E1 #174: shared wgpu types/version policy | [PR #221](https://github.com/mikbry/ui/pull/221), [ADR 0009](../architecture/0009-wgpu-version-skew-policy.md): workspace `wgpu ^30.0.1`, no cross-major compatibility shim. The ADR's historical statement that injection does not yet exist predates E2; it is not the current API. |
| E2 #175: borrowed GPU/frame | [PR #237](https://github.com/mikbry/ui/pull/237), [ADR 0012](../architecture/0012-host-owned-gpu-embedding.md), [EmbeddedRenderer](../../crates/wgpu/src/render/embedded.rs): host device, queue, encoder and target; no renderer-owned instance/surface/window or submission. `LoadOp::Load` preserves host pixels. The standalone `Renderer`/`WgpuApp` remains separate. |
| E3 #176: input ownership | [PR #232](https://github.com/mikbry/ui/pull/232), [ADR 0011](../architecture/0011-input-routing-contract.md): consumed/ignored, overlay/focus/IME routing. This does not certify every screen with a physical controller. |
| E4 #177: retained update and budget | Allocation-counted unchanged updates: [PR #231](https://github.com/mikbry/ui/pull/231), [test](../../crates/wgpu/tests/alloc_free_frame.rs). Subtree revisions/cache: [PR #254](https://github.com/mikbry/ui/pull/254). [Closure disposition](https://github.com/mikbry/ui/issues/177#issuecomment-7581596902) moves remaining hardware acceptance to open [#230](https://github.com/mikbry/ui/issues/230). |
| E5 #178: projected world anchors | [PR #686](https://github.com/mikbry/ui/pull/686): placement, viewport clamping, behind-camera hiding, ordered de-overlap and subpixel preservation; host example projects labels alongside its cube. PR records a macOS window run and the revision limits of that evidence. |
| E6 #179: resolution/scale/resize | [PR #252](https://github.com/mikbry/ui/pull/252), [ADR 0006](../architecture/0006-wgpu-declarative-bridge.md): physical/logical viewport and user scale. Bevy's event-order and initial-window geometry regressions are separately covered in PR #666. |
| E7 #180: WASM/mobile | Still open. [PR #711](https://github.com/mikbry/ui/pull/711) supplies DOM trusted-touch/viewport prerequisites, explicitly leaving physical iPhone Safari/WebGPU, Android Chrome, multi-screen flow and virtual-keyboard acceptance pending. Desktop emulation cannot close this gate. |
| T1/T2/T4/T5 #181/#182/#184/#185 | Font loading [#226](https://github.com/mikbry/ui/pull/226), text layout [#236](https://github.com/mikbry/ui/pull/236), Latin/French/fallback [#224](https://github.com/mikbry/ui/pull/224), editing [#228](https://github.com/mikbry/ui/pull/228), shared Input [#319](https://github.com/mikbry/ui/pull/319), host clipboard [#451](https://github.com/mikbry/ui/pull/451). |
| T3 #183: sanitized inline markup | [PR #689](https://github.com/mikbry/ui/pull/689): safe inline subset and DOM/embedded rendering. No arbitrary HTML or host code execution. |
| C1–C9 #186–#194 | Button [#248](https://github.com/mikbry/ui/pull/248), glass [#251](https://github.com/mikbry/ui/pull/251), dialog [#243](https://github.com/mikbry/ui/pull/243), menu [#239](https://github.com/mikbry/ui/pull/239), settings controls [#244](https://github.com/mikbry/ui/pull/244), progress/counter [#247](https://github.com/mikbry/ui/pull/247), tooltip/badge/dot [#249](https://github.com/mikbry/ui/pull/249), toasts [#246](https://github.com/mikbry/ui/pull/246), scrolling [#241](https://github.com/mikbry/ui/pull/241). These original WGPU deliveries are not an assertion of complete three-backend promotion or all-screen controller integration. |
| C10/C11 #195/#196: collection grid/images | [PR #685](https://github.com/mikbry/ui/pull/685) adds responsive found/locked collection cards; [#322](https://github.com/mikbry/ui/pull/322) adds images and [#655](https://github.com/mikbry/ui/pull/655) wires their embedded lane. Locked placeholders need no loaded texture. |
| C12 #197: compass | [Public disposition](https://github.com/mikbry/ui/issues/197#issuecomment-6923919918): host heading semantics, compose using generic transforms, subsequently shipped in [#626](https://github.com/mikbry/ui/pull/626). No dedicated compass widget is owed. |
| C13 #198: speech bubbles | [Public disposition](https://github.com/mikbry/ui/issues/198#issuecomment-6923921004): host skin/tail, compose anchoring and rich text (#178/#183). |
| C14 #199: full-screen effects | [Public disposition](https://github.com/mikbry/ui/issues/199#issuecomment-6923922066): dialog backdrop shipped in #188; fade/vignette belong to the host frame loop. |
| C15 #200: QR | [Public disposition](https://github.com/mikbry/ui/issues/200#issuecomment-6923922815): host computes matrix/image, existing Image renders it. No QR-specific implementation needed. |
| V1 #201: sanitized SVG | [PR #327](https://github.com/mikbry/ui/pull/327), expanded subset [#644](https://github.com/mikbry/ui/pull/644). Embedded Slug/vector lanes shipped in [#258](https://github.com/mikbry/ui/pull/258); ADR 0012's original triangle-only phase is historical. |
| A1 #202: animation/reduced motion | Shared animation [#458](https://github.com/mikbry/ui/pull/458), transforms [#626](https://github.com/mikbry/ui/pull/626), global reduced motion [#677](https://github.com/mikbry/ui/pull/677), [runtime implementation](../../crates/runtime/src/animation.rs). Hosts must apply that preference to their own decorative effects. |
| P1 #203: controller navigation | Still open. [PR #705](https://github.com/mikbry/ui/pull/705) adds shared navigation intents and pause/quit menu routing. [Navigation scope](../../examples/host-embed-wgpu/NAVIGATION.md) explicitly leaves settings/collections/all P0 screens, platform keyboard and physical controller/readability checks pending. |
| P1 #204: accessibility | Still open. [PR #606](https://github.com/mikbry/ui/pull/606) supplies semantics substrate; [PR #707](https://github.com/mikbry/ui/pull/707) and [acceptance audit](accessibility-204-status.md) record native adapter, live screen-reader, plain-font and selectable high-contrast gaps. A semantics tree or Bevy's transitive AccessKit dependency cannot close it. |
| P1 #205/#206: theme/platform services | [PR #238](https://github.com/mikbry/ui/pull/238), [PR #222](https://github.com/mikbry/ui/pull/222), [ADR 0010](../architecture/0010-platform-host-trait-for-clipboard-and-share.md). Host supplies native service implementations. |

Apply [ADR 0013](../architecture/0013-mkui-goal-and-three-backend-bar.md):
generic mechanisms belong in shared contracts/backends, reusable embedding
plumbing can belong in HUD, and a particular game's semantics belong to its
host. Do not revive closed host-specific widgets or duplicate existing APIs.
This tracker does not require the separate native AppKit windowing migration
in ADR 0017; an engine can keep owning its existing window.

## Existing executable hosts

The [standalone wgpu host](../../examples/host-embed-wgpu/src/main.rs) owns
its window, GPU and lit cube pass. [PR #256](https://github.com/mikbry/ui/pull/256)
expanded the HUD/pause/settings/dialog scene; its default Slug path uses an
embedded Lato font, with an explicit bitmap opt-out. It records cube then
UI into one host encoder/view and submits once. `HEADLESS=1` exits before
GPU/window creation and is not rendering acceptance evidence.

[PR #666](https://github.com/mikbry/ui/pull/666), merged as `bfbd2f6d`,
already delivered [host-embed-bevy](../../examples/host-embed-bevy/src/main.rs)
for issue #665. Bevy 0.20.1 shares wgpu 30.0.1 types with mikui. A render
system after upscaling writes the HUD into Bevy's final camera output using
Bevy's encoder/device/queue. This is a real second engine integration;
do not add another Bevy shell. Its public PR records Metal offscreen
capture, positive/negative scene/HUD checks, event ordering, resize/scale
tests, and the unperformed interactive-window input check. Optional Bevy
requires a newer compiler than the base workspace MSRV. Its bitmap HUD is
not a substitute for the standalone host's real-font check.

Both asset paths use host-supplied/embedded bytes. The new probe supplies
only geometry and uses no runtime filesystem assets or network. Borrowed
wgpu handles impose no Metal-only implementation and do not structurally
exclude Vulkan or WASM; local Metal success alone does not validate those
backends. Keep the existing Vulkan and WASM CI coverage.

## Bounded addition: MSAA resolve compatibility executable

The original lit scene and Bevy integration exist. What was missing from
those examples was a small, runnable public-API proof of the host's
**resolve-then-overlay** sequence across all three color-store contracts
and recreated targets. Existing standalone MSAA tests exercise its linear
intermediate/present pipeline; embedded unit tests test color paths. This
probe exercises their host-owned combination without either internal
harness or a new renderer API.

Run from the repository root:

```sh
cargo run -p host-embed-wgpu --example resolve-compat --locked
cargo run -p host-embed-wgpu --example resolve-compat --no-default-features --locked
```

[resolve-compat.rs](../../examples/host-embed-wgpu/examples/resolve-compat.rs)
creates the host device and a 4x MSAA color target, resolves to a matching
single-sampled output, then calls `EmbeddedRenderer::render_into` on that
output. The UI renderer requires a single-sampled attachment; passing the
multisampled view directly is not demonstrated or supported by this probe.
Host resolve and HUD share one encoder and one submission. A diagnostic
texture-to-buffer copy follows rendering solely for verification; there is
no embedding texture-copy bridge or UI intermediate/present blit.

For each format, one renderer survives target replacement through
64×32 physical at 2×, 80×48 at 1×, and 64×32 at 2×. A half-opacity blue UI
quad covers exactly the left half of a red host clear. Every texel and
channel is checked, including the scale-dependent coverage boundary and
unchanged host half. Expected RGB on the covered half:

| Output | Explicit color space | Expected stored RGB |
| --- | --- | --- |
| Rgba8UnormSrgb | Linear | (188, 0, 92), tolerance 1 byte |
| Rgba8Unorm | EncodedUnorm | (128, 0, 64), tolerance 1 byte; documented gamma-space blend |
| Rgba16Float | Linear | (0.5, 0, ~0.10702057), exact half-float bits (0x3800, 0, 0x2ed9) |

The source blue channel is authored sRGB 0.5. Its linear value is
`((0.5 + 0.055) / 1.055)^2.4`, multiplied by 0.5 alpha. Checking this
non-endpoint value catches an erroneous manual encode into the float target;
primary-color endpoints alone would not. Alpha is one. Uncovered host pixels
are exact red/opaque. Adapter, device,
format capability, mapping or pixel failures exit nonzero; no silent skip.
The probe prints the actual adapter/backend. The host clear deliberately
isolates resolve/color/viewport compatibility; it does not add another 3D
scene, test glyph/image lanes, certify HDR display output, measure budgets
or exercise native surface acquisition/presentation/input.

[#250](https://github.com/mikbry/ui/issues/250) explicitly declares embedded
blur/large-radius optimization nonblocking for the original tracker.
`Primitive::Backdrop` still degrades to the panel's tint in embedded mode.
This probe neither samples a backdrop nor changes that contract. It also
does not touch #180, #203, #204, #230, native windowing, or shared app-state
workstreams. It narrows an executable compatibility gap without claiming
that the broader tracker is complete.

## Validation in this audit

Host: Apple M4 Max, macOS 15.7.3 arm64, Rust 1.100.1, wgpu 30.0.1, locked
dependencies, debug profile. The new executable printed Metal / IntegratedGpu.
No release-performance claim is made.

- All nine format/size/scale cases passed with default features and again
  with `--no-default-features`, checking every pixel. A temporary negative
  control changed only the float target's color-space declaration to
  `EncodedUnorm`. It exited 101 at the first float blue-channel assertion:
  actual half bits 13312 (0x3400, 0.25), expected 11993 (0x2ed9). Restoring
  `Linear` passed all nine cases again. No mutation remains in the source.
- `cargo tree -p host-embed-bevy --features bevy --locked -i wgpu --depth 2`
  showed one `wgpu v30.0.1`, shared by `bevy_render v0.20.1` and `mikui-wgpu`.
- `cargo test -p host-embed-bevy --features bevy --locked`: 49 passed.
  Opt-in Bevy built via `cargo run` and passed strict all-target Clippy.
  `WGPU_BACKEND=metal MIKUI_BEVY_SCREENSHOT=target/audit-173-bevy.png cargo
  run -p host-embed-bevy --features bevy --locked` exited zero and saved a
  1280×720 PNG (621,227 bytes). Visual inspection confirmed the lit cube,
  sphere, torus, shadows, health/score/LIVE and menu/toggle overlay.
  The existing smoke's scene/HUD checks also passed. This is GPU rendering
  evidence, not interactive window/surface presentation or input evidence.
- Workspace tests including doctests: 3,217 passed, zero failed, nine
  ignored (including documented ignored examples and the opt-in profile).
  Workspace build and strict all-target Clippy passed. Aggregate commands
  used `--workspace --exclude console-showcase --exclude web-showcase
  --exclude native-showcase --exclude mikui-py --locked`.
- Tests/build/strict all-target Clippy separately passed for each of
  `console-showcase`, `web-showcase` and `native-showcase`. The web row is
  native compilation, not a browser run. Python separately passed the same
  checks with `--no-default-features --features parity-test,console`, using
  Python 3.14.3 (27 tests passed); extension-module packaging was not tested.
- Host tests/build/strict all-target Clippy also passed separately with
  `--no-default-features` (52 tests) and `--features game` (55 passed, one
  ignored profile). No physical controller was used.
- Clippy used `--all-targets -- -D warnings`; Cargo commands used `--locked`.
  Formatting and `git diff --check` passed. `actionlint -shellcheck=''`
  passed the changed workflow. Full actionlint reports the same five
  pre-existing ShellCheck findings as the baseline (SC2086/SC2012), outside
  the added step. Existing Cargo unused-dependency manifest warnings and a
  Bevy debug-linker unwind-size warning remain; strict Clippy passed.

The existing Vulkan GPU CI job now runs both probe feature configurations.
That job was not run locally; no Windows, Vulkan, WASM/browser, physical
phone, screen-reader, MSRV or live surface result is claimed here. The
physical gates in #180/#203/#204 and representative macOS/Windows budgets
in #230 remain open. The existing [profiling report](../../examples/host-embed-wgpu/PROFILING.md)
already records warm CPU p95 above the 1 ms goal on a larger-than-target
machine; neither that report nor this small compatibility probe closes it.

Validation used two build jobs, disabled incremental compilation and debug
information for disk economy. The environment's selected Xcode and home
Git-exclude lookup were inaccessible, including a retry. Checks succeeded
using the installed command-line developer tools, checkout-local temporary
and XDG-config directories, and an empty global Git config. These are local
test environment settings; no project dependency, compiler requirement or
host runtime behavior was changed. No commits, pushes, comments or other
public writes were made.

### Linux Vulkan verification

Both documented Cargo runs passed on Linux ARM64 Lavapipe, with nine
readback cases in each feature configuration. The verification covered
offscreen GPU rendering; no physical surface or platform input was exercised.
