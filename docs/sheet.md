# Sheet under #583

Sheet is a bounded, edge-aligned modal Dialog. It reuses `PopoverState`,
`OverlayStack`, `DismissOn::modal`, `NodeId` and the existing Dialog scene
chrome/InputRouter. It has ordinary opaque panel paint and a dimming scrim.
Aspect Ratio shipped in #701 and is unchanged by this work.

The public API starts with `mikui_core::headless::Sheet` (`HeadlessSheet` in the prelude):

```rust
use mikui_core::prelude::{HeadlessSheet, Side};
let sheet = HeadlessSheet::new().side(Side::Right).extent(320.0);
```

`side` is a physical `Top`, `Right` (default), `Bottom` or `Left` edge.
`extent` is the panel thickness in host units; the other dimension spans the
viewport. Invalid extents use 320. Invalid/empty viewports have no panel.
Oversized panels clamp to the viewport, including offset visible viewports.
There are no snap points, resizing, swipe gestures, animation or Drawer API.
The optional change callback uses the existing `Arc`/`Send + Sync` convention;
only actual open/close transitions notify it. Disabled state gates trigger
activation; programmatic opening and dismissal remain available.

## Entry points and ownership

| Backend | Public entry | Host responsibilities |
| --- | --- | --- |
| Normal DOM | `mikui_web::sheet::WebSheet` | Supply document, accessible name, content Element and optional host trigger; retain the owner. |
| Native / WebGPU scene | `mikui_graphics::sheet::WgpuSheet` | Supply a unique node, shared InputRouter, visible viewport, optional return identity and mounted controls. Route primary input first; sync dismissal immediately after every route. |
| Console | `mikui_console::sheet::ConsoleSheet` | Supply cell dimensions and ordered enabled control IDs; route fresh key presses before background controls, dispatch returned activations and redraw the background on close. |

These are public owned/manual projections, following the existing Carousel
recipe boundary. They do not add a `NodeKind`, shared-tree component factory,
bridge builder, native AX projection or canvas focus machinery.

DOM mounts an actual `<dialog>` in the supplied document's body. `showModal`
provides top-layer placement, background inertness and browser focus recovery.
The named dialog includes a native Close button. Sheet cycles Tab/Shift+Tab
through current visible enabled native HTML controls, including disclosure
summaries and contenteditable editing hosts, respecting positive tabindex
order (ties retain DOM order). Nested editable descendants need an explicit
nonnegative tabindex for an independent stop; inherited non-editable content,
negative tabindex, disabled, hidden and inert targets are skipped;
Chrome's native dialog alone can send boundary Tab to browser chrome. Escape
and a primary outside press use the shared overlay policy. Interior press does
not dismiss. Modified/composition keyboard events and content editing keys
retain browser behavior. One open Sheet per document is supported and opening
a second is rejected. Content may change, but hosts must keep the owned Close
button, dialog mount and Sheet attributes intact while open.

DOM restoration uses the supplied trigger, or previously active element when
there is no usable trigger. Detached, disabled, inert or invisible destinations
are rejected at close time. Dropping the owner closes the modal, restores valid
focus, removes all listeners/style nodes, detaches its transferred content and
restores the trigger's previous ARIA attributes. Queued native close events
cannot close a newly reopened life. Close/drop before removing an open mount.
Construct `WebSheet` only in a live browser after `document.head`/`body` exist.
SSR can build the headless configuration, but performs no DOM work or hydration.

The scene adapter paints existing Dialog tokens with a square panel. The host
clips descendant paint and hits to the returned body rect. It passes only
mounted, enabled focus targets, refreshes the same entry on resize and validates
returned identities before restoring focus. It must call `close(&mut router)`
before unmount/drop; the binding cannot borrow the host router in `Drop`.
The native example owns both objects and does this automatically. Existing
router helpers retain key-release and pointer-gesture ownership across dismissal
and cancel an armed control when the Sheet closes. Browser WebGPU hosts may use
the identical scene/router API; this change adds no canvas-specific listeners.

Console uses terminal cells, a clipped panel, cursor-owned controls and
Tab/BackTab/Escape. There is deliberately **no Console pointer dismissal**,
mouse capture, pixel scrim, terminal editor or background mouse dispatch API.
The host supplies any editor and content/focus labels. Console paints neither
controls nor actions after closing, and `close` clears its cursor and stack.
Refreshing with zero columns or rows closes and clears the entry, returns
false and emits no focus-return request. No stale activation or painting
survives that refresh. After a valid resize the host explicitly calls `open`
with current dimensions, controls and trigger; focus starts at the first
control. The host owns background redraw and any validated focus restoration.

## Responsive horizontal DOM recipe (#276)

The standalone DOM recipe also offers `/?presentation=responsive`, compared
against #787's pinned shadcn fixture. Left/right width is 75% of the layout
viewport, capped at 384px above the 640px breakpoint. The host updates the
owned adapter with `WebSheet::set_extent` on resize. That method reuses
`Sheet::extent` validation and bounded geometry and updates the open overlay
bounds; it does not open/close, move focus, or change body scrolling.
Invalid thickness requests retain the existing extent, as chained
`Sheet::extent` calls do.

The host presentation uses an icon on the same owned native Close button,
with a hidden accessible “Close” name, reference geometry and a themed keyboard
focus ring. It keeps Close first in DOM order, the existing initial focus and
focus restoration, panel scrolling and host body overflow. Public `Sheet` and
`WebSheet::new` defaults, top/bottom and other backends stay unchanged.
See the [measured follow-up](reports/sheet-276/responsive/README.md) for paired
geometry/pixels, full Chrome delivery limits and the remaining scroll,
typography, padding, focus-order and motion differences.

## Shared router API addition

`InputRouter::push_modal_with_trigger(node, panel_rect, owned, Option<NodeId>)`
exposes the optional return identity already stored by the shared overlay
contract. `push_modal` delegates with `None`. It calls the existing private
entry helper with the same modal policy, replacement, focus retention,
ownership invalidation and cleanup; routing decisions are unchanged. The existing `RouteDismissal` result moves
to `input_router` so the same type is available to WebGPU; the original
`components::RouteDismissal` re-export remains intact on native targets.
The focused regression
`modal_with_optional_trigger_preserves_dialog_policy_and_invalidates_removed_trigger`
checks absent returns, removed-parent trigger invalidation, refresh, Escape
and held-key release ownership. The Sheet tests additionally exercise actual
router Tab cycles, retained focus, disabled/absent triggers, outside press and
armed-pointer cleanup. No #276 parity scripts or #601 canvas focus internals
are edited.

## Acceptance and parity boundary

The reference is the same pinned shadcn revision used by the existing parity
fixture: [sheet.tsx at 0e5b2e6](https://github.com/shadcn-ui/ui/blob/0e5b2e621a9ee4cf6a604bbe6c5c0d5b70561eb4/apps/v4/registry/new-york-v4/ui/sheet.tsx).
It extends Dialog and supports four physical edges, as described in the
[public Sheet documentation](https://ui.shadcn.com/docs/components/radix/sheet).
The dedicated native fixture reuses `mikui_conformance::Oracle`, `CaseResult`
and `Report` for its measured geometry/pixels/input acceptance. The dedicated
DOM fixture uses trusted CDP input and Chrome's accessibility tree. Their
fixed extent is the default fixture choice; the optional responsive DOM
presentation above measures shadcn's responsive 3/4 left/right width.
Top/bottom remain fixed rather than content sized. This is bounded parity,
not an assertion of pixel-identical React/Radix rendering or motion parity.

| Acceptance | Shared/headless | DOM browser | Native scene | Console |
| --- | --- | --- | --- | --- |
| Four edges, bounded viewport | Geometry tests | Live rects, resize, scroll | Geometry + GPU panel/scrim pixels | Cell-bound painting tests |
| Modal focus and traversal | Existing overlay policy | Initial focus, Tab/Shift+Tab, inert background | Actual InputRouter, identity ownership, refresh | Cursor cycle, refresh, empty controls |
| Escape, close, restore | Idempotent transitions | Trusted keys/Close, valid restoration | Router return identity and explicit close | Escape/close return identity |
| Outside primary press | Existing overlay predicate | Trusted outside press, no click-through | Actual router press/release | Unsupported: no pointer API |
| Disabled/absent trigger | Trigger vs host open tests | Disabled/model gate, absent/removed return | Gate/host opening tests | Gate/host opening tests |
| Cleanup | Shared stack removal | Drop, retained DOM, ARIA/style/listener cleanup | Armed pointer cancellation, explicit unmount | No stale cursor/paint/activation |

Actual browser WebGPU rendering, native OS input injection, native screen-reader
output, DOM assistive-technology speech and terminal assistive-technology output
are outside this fixture's measured coverage. WASM scene/WebGPU compilation is
checked separately. Interactive native and Console examples are supplied for
manual use.

## Reproduction

All Cargo validation uses `--locked`, two jobs, no incremental compilation and
no debug information. Set these before the commands below:

```sh
export CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_RELEASE_DEBUG=0
cargo run -p mikui-graphics --example sheet --locked
cargo run -p mikui-console --example sheet --locked -- right
cargo run -p mikui-graphics --example sheet --features offscreen --locked -- --capture
cargo run -p mikui-graphics --example sheet --no-default-features --features offscreen,winit --locked -- --capture
wasm-pack build examples/sheet-dom --target web --dev --out-dir ../../target/sheet-dom-pkg -- --locked
node examples/sheet-dom/check.mjs
```

Native capture requires Metal on macOS (asserted) or Vulkan elsewhere; adapter
failure is an error. It writes four screenshots and a conformance report to
`target/sheet-native/slug/` or `bitmap/`. Scene text uses the bitmap text system
in both captures; the feature split checks the two component paint lanes.
Chrome's fixture writes `target/sheet-dom-browser/report.json` and `sheet.png`.
`CHROME_BIN` selects an installed Chrome executable, and `--serve` prints a
loopback URL for manual use. No package manager or external web service is
needed by the browser checker.

## Local verification

The final tree passed 42 locked validation steps with Rust/Clippy 1.100.1:
workspace tests/build/strict all-target Clippy; each backend showcase checked
separately; compatible feature suites and binding parity; WGPU all-feature test
compilation; no-default WGPU tests/Clippy; scene/WebGPU WASM builds and strict
Clippy; fixture WASM builds/Clippy; formatting and strict rustdoc. The aggregate
workspace tests passed 3,334 tests with 10 ignored; the separately checked native
showcase passed one additional test. Clippy used the declared Rust 1.87 MSRV
through its `msrv` setting, with no lint allow-list. The all-feature GPU test
binaries require Vulkan/Lavapipe to execute; the dedicated Sheet captures instead
ran on the actual Apple M4 Max Metal adapter in both feature modes.
A separate Rust 1.87.0 locked compile check passed for the modified Web and
Console crates in the P2 round.

The final browser fixture passed in Chrome headless shell 159.0.8154.59 with
trusted CDP input and accessibility-tree evidence. macOS blocked normal browser
process startup, including an elevated retry; this run used
`CHROME_EXTRA_ARGS='--no-sandbox --single-process --in-process-gpu'`. It is actual
DOM/browser evidence in single-process mode. It is not a normal multiprocess
Chrome, browser WebGPU rendering or screen-reader acceptance result.

The P2 fix round repeated all 42 steps and the trusted Chrome fixture. A plain
native dialog supplies the comparison for forward/backward traversal through
summaries, editing hosts and nested/inherited editable and non-editable content.
Sheet additionally wraps the cycle and re-reads live content changes. Exclusions
cover disabled fieldsets (including the first-legend exception), hidden/inert
content, closed-details descendants and negative tabindex; positive order,
ties and tabindex 32767 are checked. Console regression covers zero-width,
zero-height and empty refreshes on every edge, no stale paint/input, and fresh
ownership after a valid reopen.

The Console adapter's tests and example compilation passed. A macOS terminal
session exercised all four edges with real pseudo-terminal input: open, Tab,
save, BackTab, resize, Escape, disabled trigger, host reopen, focus
restoration and exit. The native capture drives the example's real host adapter
and router without injecting OS input.
The same four-edge terminal tour passed on a fresh build after the fix.
