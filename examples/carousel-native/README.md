# Native Carousel recipe

This contained WGPU projection advances public [#583](https://github.com/mikbry/ui/issues/583)
after the headless model in [#714](https://github.com/mikbry/ui/pull/714) and
the DOM projection in [#735](https://github.com/mikbry/ui/pull/735).
It is a normal interactive example, with separate opt-in GPU acceptance:

```sh
cargo run -p carousel-native --locked
HEADLESS=1 cargo run -p carousel-native --locked
cargo run -p carousel-native --locked -- --window-smoke
cargo run -p carousel-native --features acceptance --bin carousel-native-acceptance --locked
cargo run -p carousel-native --no-default-features --features acceptance --bin carousel-native-acceptance --locked
```

The first command opens the recipe. Tab/Shift+Tab traverse the surrounding host
buttons, each navigation surface, previous/next, and the selected slide's host
button. Enter/Space activate buttons on release. Horizontal navigation uses
Left/Right; vertical uses Up/Down; both use Home/End. The horizontal model clamps
and the vertical model loops. The other axis, modified keys, and keys from slide
descendants stay host-owned. Navigation surfaces do not activate on Enter/Space.
Host buttons demonstrate disabled navigation, empty/restored slides, host
selection, and independent actions. Previous/next retain focus at boundaries
and while disabled; their unavailable actions go through the headless guards.

`mikui_graphics::components::carousel` borrows the existing headless `Carousel`.
It paints the current selection and returns logical navigation, previous/next
and viewport regions. The callback runs for exactly one selected slide, or
none when empty, with paint clipped to the content rect. No selection state or
navigation algorithm is copied into the projection. Hosts must keep their
slide data aligned with the model's count and register hits/focus only for
the selected slide and within its content rect. Disabled button regions retain
their visual bounds for focus placement while exposing no actionable hit rect.
The recipe deliberately uses those visual bounds to focus controls before
delegating activation to the model, like the DOM recipe's `aria-disabled` policy.

The recipe registers its composition through the existing `WgpuRenderable`
and `WgpuRendererRegistry` extension seam. The ordinary `WgpuApp` handles window
creation and rendering; the thin winit host owns input and focus. It converts
physical pointer positions using the actual surface/logical viewport ratio,
rebuilds regions after resize, cancels incomplete activation on focus loss,
and returns focus to navigation when host selection or removal replaces a
focused slide. Pointer release outside the pressed control cancels activation.
Leaving the window cancels the pointer press while retaining keyboard focus.
The host reconciles the associated node and ancestor visibility at the current
logical viewport before input and after rebuilding. Hiding or removing that
mount clears its hits, focus, and pending keyboard/pointer activation. Showing
it again needs fresh paint regions and a new press. This is a singleton bound
to the original generational node ID: additional matching nodes paint nothing
and cannot replace its hits or inherit its state after removal.
The example suppresses its controls below 700×700 logical pixels; the scene
helper itself documents smaller supported bounds and rejects invalid geometry.

The default enables existing Slug chrome, with the existing bitmap text system.
`--no-default-features` exercises the triangulated chrome fallback. This adds
no font dependency, renderer format/geometry change, walker branch, shared
Carousel node schema, global key handler, theme change, timer, motion, gesture,
MenuList keyboard work or Checkbox parity work. Native accessibility-tree and
screen-reader integration remain open; the navigation labels are painted
English text. This is a bounded scene/host recipe, not three-backend parity.

## Acceptance and validation

Ordinary workspace tests remain displayless. `--window-smoke` opens the normal
window and exits after three redraw callbacks through its renderer; it does
not inject OS input. The separate `acceptance` binary requests Metal on macOS
(Vulkan elsewhere), fails if no adapter is available, renders the registered
scene, reads back PNGs, and checks selected-slide pixel changes. It exercises
the normal recipe's host adapter for keyboard and pointer actions, retained
focus, disabled/empty/single states, descendant isolation, host controls,
structural focus recovery, and logical resize/scale handling. These are adapter
calls, not trusted OS input injection or assistive-technology acceptance.
The same acceptance also checks duplicate suppression, hide/remount and removal
with no stale activation. Evidence is written locally under `target/carousel-native-acceptance/`.

Workspace tests/build/strict Clippy must separate `console-showcase`,
`web-showcase`, and `native-showcase` because their bridge backend features
conflict when unified. macOS aggregate checks also separate `mikui-py`, as in
CI. Run each excluded package independently. Feature checks should separately
cover `mikui-graphics --no-default-features`, `carousel-native
--no-default-features`, and `carousel-native --features acceptance`.

Local macOS validation passed the full locked workspace tests, build and
strict all-target Clippy, with the three showcases and Python excluded from
aggregate commands and independently passing each check. WGPU and the recipe
also passed no-default-feature tests/build/strict Clippy. The acceptance feature
passed tests/build and strict all-target Clippy on Rust 1.97.1. On installed
Rust 1.100.1, that feature's strict Clippy is blocked by the pre-existing
`chunks_exact_to_as_chunks` lint at `crates/graphics/src/render/capture.rs:375`;
renderer internals remain untouched. Aggregate strict Clippy also passed on
1.97.1. No lint allowances were added.

All-feature tests passed for core, runtime, web, console, text, vector2d and
vector2d-wgpu; WGPU's all-feature GPU suite compiled with `--no-run` because
its runtime contract requires Vulkan/CPU. Separate bridge web, console, WGPU
and WGPU+Slug feature tests and C web-feature tests passed. Python ran its
default configuration, not the embedded-interpreter parity/smoke features.
Strict WGPU/recipe rustdoc, formatting and whitespace checks passed.

Actual Metal acceptance passed on Apple M4 Max for both Slug and triangulated
chrome, including GPU readback of twelve states per lane. PNGs and JSON traces
are under `target/carousel-native-acceptance/{slug,triangles}/`. The normal
window smoke also passed three redraws in both lanes. GPU adapter checks use the normal
host routing methods; no trusted OS input injection or screen-reader check
is claimed. The P2 fix round reran the full matrix with dedicated
`target/pr749-fix` build artifacts, two Cargo jobs, and incremental compilation
disabled. Local command logs and the final per-check summary are under
`target/pr749-validation/` (`latest-results.json`).
