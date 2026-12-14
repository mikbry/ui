# #461 focus-ring recapture at 1d0d296d

Captured locally on 2026-12-12 after #677, #687 and #692. This covers the
unblocked screenshot/timing item of [public #461](https://github.com/mikbry/ui/issues/461).
The canvas visibly fades in, with timing compatible with its nominal 150 ms
duration. **Exact temporal or pixel parity is not established.** Interpolation
and reduced-motion behavior differ. Storage/chaining and library defaults
remain untouched.

The reference is the actual `shadcn.html` DOM fixture using the pinned
`shadcn-ui/ui@0e5b2e621a9ee4cf6a604bbe6c5c0d5b70561eb4` Input class string,
locked Tailwind 4.1.12 and shared `tokens.css`, including its deliberate Lato
override. The WebGPU pane uses opt-in `?focusCapture=1`: the existing
`inputs(true)` row inside a padded View, with the usual canvas mount, themes,
fonts, focus handlers and renderer. It omits unrelated showcase rows. The
default full parity fixture is unchanged. This measures Input focus chrome,
not whole-page layout or Button hover states.

[`measurements.json`](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/focus-ring-461/measurements.json) contains all 48 screenshot samples,
RGBA pixels, timing brackets, browser/preference/font diagnostics, and one live
DOM rAF computed-style/WAAPI trace per condition. Each PNG shows idle followed
by independently refocused trials at requested delays 0, 50, 100, 150 and
250 ms, in reading order. Idle uses the `-1` sentinel. Labels show the observed
capture-request interval, not the requested delay. The script reuses
`measure-input-text.mjs`'s real-time HTTP/CDP harness. It does not use
`?computed=1` (which disables transitions), virtual time, a transition override,
or live WebGPU pixel readback. Analysis decodes captured PNGs.

Environment: Chromium 156.0.8078.149, Debian bookworm ARM64, existing container
image, SwiftShader Vulkan. Requested window 1280×800; actual captured viewport
1280×657; DPR 1. DOM field rect is `(24,449,320,36)`; compact canvas field
center is `(184,210)`. Canvas crop size assumes the DOM's 320×36 field size;
its exported layout center supplies the position. Contact sheets were visually
checked for alignment. Pixels are sampled at the straight top edge's center X:
ring at `floor(top)-2`, border at `floor(top)`, background at `floor(top)-5`,
away from text, corners and caret.

All sampled colors below are neutral gray: `n` means `rgb(n,n,n)`, alpha 255.
“Settled” uses the requested 250 ms trial. Equal requested delays across panes
are not synchronized frames.

| Theme / motion | Pane | First focus capture bracket (ms) | First ring | Settled ring / border | Contact sheet |
| --- | --- | ---: | ---: | ---: | --- |
| Light / normal | DOM | 2.4–61.0 | 247 | 207 / 161 | [PNG](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/focus-ring-461/shadcn-light-normal.png) |
| Light / normal | WebGPU | 4.4–75.0 | 237 | 208 / 161 | [PNG](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/focus-ring-461/webgpu-light-normal.png) |
| Dark / normal | DOM | 1.6–101.0 | 47 | 63 / 115 | [PNG](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/focus-ring-461/shadcn-dark-normal.png) |
| Dark / normal | WebGPU | 4.0–86.6 | 35 | 63 / 115 | [PNG](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/focus-ring-461/webgpu-dark-normal.png) |
| Light / reduced | DOM | 2.0–55.0 | 247 | 207 / 161 | [PNG](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/focus-ring-461/shadcn-light-reduced.png) |
| Light / reduced | WebGPU | 4.4–40.9 | 208 | 208 / 161 | [PNG](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/focus-ring-461/webgpu-light-reduced.png) |
| Dark / reduced | DOM | 2.2–56.7 | 19 | 63 / 115 | [PNG](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/focus-ring-461/shadcn-dark-reduced.png) |
| Dark / reduced | WebGPU | 6.3–39.8 | 63 | 63 / 115 | [PNG](https://github.com/mikbry/ui/blob/3067776141fe3ffa5cae814b86946f6a5d7d3ff4/docs/reports/focus-ring-461/webgpu-dark-reduced.png) |

Idle ring/background is 255 in light and 10 in dark; idle border is 229 and
56 respectively, on both panes. In light normal motion, later canvas captures
read ring/border 220/178 at 60.6–192.1 ms, then 208/161 at 150.1–186.7 ms
and 154.5–206.9 ms. These are separate trials with overlapping capture brackets:
they show intermediate and settled output, not exact presentation times or a
measured 150.0 ms endpoint. The light endpoint's one-level ring difference is
retained without assigning a cause. Equal dark samples do not establish
whole-ring or whole-image pixel parity.

The DOM reports `transition-property: color, box-shadow`, duration `0.15s`,
and `cubic-bezier(0.4,0,0.2,1)`. Its light normal WAAPI trace samples progress
0.45725 at animation currentTime 50.0 ms and 0.92115 at 100.1 ms. That trace
has no active transition at page elapsed 147.5 ms; the animation clock and
page-clock observation are recorded separately. Its border is already
`oklch(0.708 0 0)` in the first callback. CSS interpolates both ring spread
(0→3 px) and alpha (0→0.5). The runtime's `focus_ring_fade()` specifies a
**linear** 150 ms tween; the canvas walker lerps the border and scales the
alpha of a full-width ring. This source audit explains why matching nominal
durations does not imply matching visual curves.

Reduced-motion media emulation reads back true in both reduced cases. The
fixture explicitly calls the shared runtime setter for canvas and reads back
true; it does not infer a runtime setting from the CSS media query. Canvas's
first reduced screenshot already has settled ring/border in both themes.
The pinned DOM Input has no reduced-motion override: it still reports 150 ms
and produces intermediate ring colors under `reduce`. This compares the
pinned reference with #677's explicit runtime behavior. It does not test
automatic OS preference synchronization, a mid-fade preference toggle, or
every DOM component.

Font choice is controlled by the existing fixture. The reference loads Lato
at 14 px / 20 px. All three regular, medium and bold DOM font files hash
identically to their embedded canvas SFNT counterparts. Regular SHA-256:
`d636e4683231f931eda222d588e944d082bfd3bdba02f928bee461c0f185b251`.
Canvas reports `hasSlugFont=true` and 5664 last-frame Slug bytes. Its DOM
`document.fonts.check` is false: that page does not load the CSS face for
canvas-rendered glyphs. The recorded canvas element CSS `font` (14 px / 21 px)
describes the host element, not Slug's glyph layout. These diagnostics and
matching font bytes do not prove glyph rasterization parity.
The reused input-text survey also completed against the full fixture: both
themes have a 142 px ink width and identical horizontal ink start for
`disabled@example.com`; canvas ink starts 3 px higher in this Chromium run
(DOM y=14, canvas y=11 relative to the field). Text raster/baseline parity
is therefore not claimed or adjusted by this capture.

Native macOS headless Chrome could not start because its Mach rendezvous
registration was denied. Container Chromium started, but ANGLE SwiftShader
alone failed on focus redraw: `GPUDevice.createBuffer` rejected even a
1584-byte mapped-at-creation vertex buffer in the compact fixture. The full
fixture also failed earlier in its shadow-buffer path. Adding explicit
SwiftShader Vulkan flags allowed all eight captures; Chromium has an existing
[headless WebGPU report describing this flag combination](https://issues.chromium.org/issues/575926500).
This is software-browser evidence, not native hardware-GPU timing.
Screencast returned no frames here, so screenshots use before/after page-clock
observations instead. Capture latency, skipped render opportunities, and an
older submitted compositor frame remain possible. There is one run per
condition, programmatic DOM focus and dispatched canvas Tab, no trusted
keyboard input, no fade-out/invalid-focus capture, and no all-GPU/browser claim.

The storage/chaining audit found no new consumer. `caret_blink()` and
`focus_ring_fade()` remain the runtime's production animation constructors.
Native `WgpuApp` and browser `CanvasApp` keep scalar caret/focus anchors for
the single focused TextField. #687's actionable Button and hover colors add
no timed per-button anchor; #692 exposes sizing/color tokens without an
animation consumer. `Scene::animations` is an existing
`Vec<DotAnimationInstance>` of named shader motions, with no `NodeId` or runtime
sequence index; it does not consume keyed runtime tween state. There is no
production `AnimationState`/`animation_ix` chain. Caret plus ring on one focused
field does not require independent per-node concurrent storage. Both gated
scopes in #461 remain deferred and untouched.

## Reproduce

Follow the [parity build instructions](../../../examples/shadcn-parity/README.md#build)
to build the WebGPU pane, CSS and reference bundle. Run from the
repository root. This captures the current painter. To compare it with
the original pre-fix samples or replay the historical comparison, see
[focused-border verification](../focus-border-461/README.md#reproduce-and-verify).

```sh
CHROME_BIN=/path/to/chromium \
CHROME_EXTRA_ARGS='--no-sandbox --enable-unsafe-webgpu --use-angle=swiftshader --enable-unsafe-swiftshader --use-vulkan=swiftshader --enable-features=Vulkan' \
node examples/shadcn-parity/measure-focus-ring.mjs
```

Use Node with global `WebSocket` (the existing harness requirement). The local
container had Node 18 and an installed `ws`; its launcher supplied
`globalThis.WebSocket` without adding a dependency. The script writes
`measurements.json` and the contact sheets to ignored `target/focus-ring-461/`.
Set `FOCUS_CAPTURE_OUT` to change the output directory. `FOCUS_CAPTURE_COMMIT`
supplies the source revision in a mount without Git metadata. The script
records partial failures and exits
nonzero rather than treating missing samples as parity.

Validation passed on the final fixture change: full workspace format check,
strict Clippy with all targets, tests and build, using the repository's
backend-example/macOS Python exclusions; each backend example was separately
linted, tested and built. Python passed strict Clippy and embedded parity tests
with `--no-default-features --features parity-test,console`, plus its default
build. The Wasm canvas fixture passed strict Clippy. The full existing
`webgpu-smoke.mjs` suite passed with the Vulkan flags, the reused
`measure-input-text.mjs` survey completed, and all 18 existing compare-library
Node tests passed. Native linker/strip environment warnings occurred, without
a failing test/build; there is no native GPU pixel-test claim. Builds reused
one checkout-local target, with debug info and incremental compilation off
(about 2.5 GiB at completion). No commits or public writes were made.
