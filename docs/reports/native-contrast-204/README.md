# Opt-in native semantic contrast — #204

This slice adds selectable contrast colors to a declarative native `WgpuApp`.
It reuses the shipped [DOM palette](../../../crates/web/high-contrast.css),
now exposed as semantic sRGB bytes in
[`mikui-style`](../../../crates/style/src/contrast.rs), with a bidirectional
CSS drift test. No palette value, ordinary light/dark constructor, dependency
or default setting changed. #204 remains open for its broader screen and
assistive-technology acceptance. This setting neither depends on nor enables
#605's accessibility adapter, and changes no #281 component chrome renderer.

## Integration and ownership

```rust,ignore
use mikui_wgpu::app::{ContrastMode, ContrastPreference};
let preference = ContrastPreference::default();
app.enable_contrast(preference.clone())?;
// Clone into an existing Button callback or owner-thread settings handler:
preference.select(ContrastMode::High);
// Later, restore the latest light/dark/custom theme:
preference.select(ContrastMode::Standard);
```

Like the [native plain-font preference](../native-plain-font-204/README.md),
the handle is local to the app and consumed on the next update/rebuild or
owned event-loop tick. It does not wake a sleeping host event loop. There is
no persistence, global HUD policy or automatic OS contrast detection.
`enable_contrast` accepts a declarative app once, rejects scene-only apps,
and respects a preselected handle. Bitmap builds support the same API.
The plain-font preference and this preference have separate state.

`theme()` returns the effective theme. `set_theme`, `toggle_theme` and System
light/dark resolution continue to update the underlying authored theme while
High is selected. Standard restores the latest authored theme exactly,
including custom colors. High retains its spacing, radii, typography, shadows
and unsupported material tokens. Unchanged selection leaves a clean tree
idle. A changed selection marks the existing tree dirty and schedules redraw;
it does not remount nodes or change focus, selection or event ownership.

For hosts that already own theme resolution, `WgpuTheme::with_high_contrast()`
applies the same color overlay without installing an app preference.

## Color and state scope

The overlay maps shared background/foreground, card, primary, secondary,
muted, accent, destructive, border, input and ring semantics into WGPU tokens,
including the existing derived Button fills, selected Card fill, body/caption
colors and input selection/focus tokens. Input backgrounds become transparent
over the opaque application/card surface; Outline hover resolves accent with
its matching foreground. Geometry and render lanes are unchanged.

Native state compositing remains native: primary hover/pressed opacity,
Button disabled dimming, TextField disabled alpha, ordinary half-alpha focus
rings and destructive idle alpha remain in force. The exception is High's
invalid input focus halo: the ordinary light 20% alpha would yield only about
2.86:1 against black. High makes that existing token opaque (the DOM recipe
also uses opaque focus). This changes no palette value or default policy.

The fixture checks title/muted text, primary idle/hover/pressed/disabled,
Outline idle, destructive idle, typed/placeholder/disabled TextFields,
invalid border, ordinary input border, Button focus, invalid input focus and
selected input text. The overlay also reaches other consumers of these
semantic tokens; those controls have not acquired a new visual acceptance
claim from this fixture. Success/warning colors, glass, arbitrary authored
node colors, custom renderers, descendant opacity/transforms and translucent
host backdrops remain application validation work. This is an opaque native
application proof, not a general WCAG or P0-screen certification.

## Reproduction

```sh
cargo run -p mikui-wgpu --locked --example contrast
cargo run -p mikui-wgpu --locked --example contrast -- --scale=2
python3 docs/reports/native-contrast-204/run_checks.py
```

The visible demo has actual toolkit Buttons for High/Standard, usable by
pointer or Tab + Enter/Space. It deliberately works with the bitmap fallback.
The Metal tests additionally install the checked-in Lato SFNT fixture. No
system font download or platform-font assumption is involved.

On macOS, the narrowly selected real-GPU checks can be rerun alone:

```sh
python3 docs/reports/native-contrast-204/run_checks.py metal metal-bitmap
```

The tests require `Backends::METAL` and assert a real non-CPU Metal adapter;
they do not silently substitute Vulkan or a software adapter. They render
actual `WgpuApp` scenes through a warm `EmbeddedRenderer` into an
800×1200 RGBA8Unorm linear target at UI scales 1 and 2, read the texture back,
and measure the actual quantized linear pixel luminance. PNGs encode those
linear values to sRGB for display. Dark 8-bit quantization and glyph coverage
are therefore included in the reported ratios. Text measurements compare
fullest available ink with the real local fill inside that text's rectangle;
they do not demand that antialiased edge pixels meet the nominal text ratio.
Border and ring probes use actual interior pixels against a separate page
sample. Captures and raw command logs are written under
`target/native-contrast-validation`; the runner accepts an optional compatible
`CARGO_TARGET_DIR`, always uses two jobs, disables incremental compilation and
dev/test debug information, and runs its matrix serially.

## Measured output and verification

Real hardware: Apple M4 Max / Metal, macOS arm64, 800×1200 target,
OS scale 1, UI scale 1 and 2. The two default-feature Metal tests execute
bitmap fallback and registered Lato respectively; the no-default-feature
Metal test executes bitmap again without Slug. All three pass.

The following ranges cover both scales and text lanes. These are actual
readback ratios against local fills, not catalog-only calculations:

| Affected pair/state | Measured ratio |
| --- | ---: |
| Body text / black page | 19.43–19.67:1 |
| Muted text or placeholder / black | 15.43:1 |
| Primary idle label / yellow fill | 19.56:1 |
| Primary hover/pressed label / composited yellow | 16.28:1 |
| Disabled primary label / dimmed yellow | 5.00:1 |
| Destructive idle label / composited pink | 6.58:1 |
| Outline idle or entered value / black | 21.00:1 |
| Disabled input value / black | 10.02–10.80:1 |
| Input border / page | 9.08:1 |
| Invalid border or opaque invalid-focus halo / page | 10.32:1 |
| Half-alpha Button focus halo / page | 10.31:1 |
| Selected input text / yellow selection | 19.56:1 |

Disabled primary and destructive idle are intentionally below 7:1 under the
preserved native state recipes. The selected fixture enforces at least 4.5:1
for those labels, 7:1 for its other text pairs, and 3:1 for borders/focus.
Disabled SFNT ink peaks differ from bitmap peaks because of actual coverage.
The report does not turn these fixture thresholds into an all-widget promise.

[Standard at scale 1](sfnt-true-1-standard.png),
[High at scale 1](sfnt-true-1-high.png), and
[High at scale 2](sfnt-true-2-high.png) are direct Metal readbacks.
The scale-2 invalid focus and selection capture is shown below:

![Real Metal scale-2 invalid focus and selection](sfnt-true-2-selected-high.png)

Exact readings are in [measurements.json](measurements.json). Final command
results are in [validation.json](validation.json), and changed-source input
hashes are in [source-sha256.json](source-sha256.json).
The tests assert actual selected colors and ratios, exact pixel restoration
for default and custom themes, input-state preservation, unchanged hit
rectangles and keyboard focus, and geometry equality after removing only
colors from the standard/selected scene. Pointer dispatch uses physically
scaled coordinates at both UI scales. The no-default-feature Metal run
executes the bitmap renderer independently of Slug.

Workspace aggregation excludes the three backend-pinned showcases to avoid
mutually exclusive bridge feature unification and excludes Python for the
macOS aggregate scope. Each showcase and Python is checked separately.
Feature suites, Wasm builds/lints and Metal are separate invocations. The
WGPU all-features GPU-test suite is compile-only: Linux/Lavapipe execution is
not claimed. Native tests that compile to zero browser tests do not count as
a browser run. No browser interaction, Windows/Linux GPU, MSRV or physical
assistive-technology validation is claimed by this slice.

All **51 distinct checks passed** with locked dependencies. Final-source
workspace tests/build/strict all-target Clippy and strict no-dependency rustdoc
were replayed, along with formatting, WGPU all-features compilation, bitmap
Clippy, the four integration tests and both explicit Metal invocations.
The default-feature Metal invocation runs two tests; bitmap runs one.
The interpreter-linked Python suite executed 27 tests (2 console dispatch,
21 parity, 4 import/smoke), separately from the default Python checks.
Existing ignored doctests remain ignored.

Native checks used Rust 1.100.1 from the host PATH; Wasm checks used the
installed rustup stable 1.100.1 compiler and target in a separate cache
subdirectory. The runner explicitly selects that compiler for Wasm, so a
host compiler without the browser standard library cannot accidentally
supply it. Compiler details and exact command arguments are in the record.
Existing manifest unused-dependency warnings and host xcrun cache diagnostics
appear in raw logs; no lint allowance was added.

No AGENTS.md was present in the checkout or inspected ancestor locations.
No commit, push, public tracker change or private filesystem path is included
in this tracking material.
