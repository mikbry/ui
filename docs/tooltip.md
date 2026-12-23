# Shared Tooltip (#597)

This is the Tooltip slice of [#597](https://github.com/mikbry/ui/issues/597).
Dialog, Toast, and Menubar/Dropdown Menu remain open work in that tracker.

The existing WGPU `"tooltip"` custom-node schema remains a controlled,
display-only description. `mikui_core::components::Tooltip` now constructs
that schema for DOM, console, and WGPU. No new runtime node kind is needed.
`visible` defaults to false. Anchor coordinates, content size (default 80×22),
placement (top), gap (6), and content retain the WGPU meanings.

`mikui_core::headless::TooltipState` is the original WGPU state machine,
including its zero-delay default, configurable pointer show/hide delays,
immediate focus/blur, focus holding the tooltip after pointer leave, and
disabled suppression. `mikui_graphics::tooltip::TooltipState` re-exports it, so
the host HUD example keeps its existing API and frame scheduling.
`advance` takes elapsed time; call it before delivering a new input change.
`pending_delay` exposes the next wakeup. `dismiss` cancels a pending show or
an open tooltip and suppresses reopening until both input sources leave.
Interaction delays do not depend on reduced motion.

[#271](https://github.com/mikbry/ui/issues/271) keeps visibility timing
separate from placement and dismissal. DOM placement uses its `place_anchored`
flip/clamp primitive, as WGPU's `tooltip_rect` already does. The optional DOM
binding uses the caller's `OverlayStack` for topmost Escape/outside-press
decisions and removes entries by identity when the row disappears. It does not
trap or restore focus, and the tooltip itself never takes pointer input.

| Backend | Projection and input owner |
| --- | --- |
| WGPU | Existing floating paint atom; host publishes visibility and anchor each frame. Keep the tooltip last in paint order. |
| DOM | Fixed, noninteractive `role="tooltip"` bubble; explicit visibility/anchor props work without a binding. |
| Console | Visible descriptions become muted text rows with no selectable entry. Pixel placement has no terminal representation. The host maps selected-row focus into shared state and publishes it with `tooltip::update`. |

To attach a description to a button, build
`Tooltip::new("Description").trigger(button)`. It adds the button and its
description to the tree, and the DOM renderer opens the description on hover
and on focus without a binding from the host. With a disabled button it stays
closed. A `Tooltip` placed next to a button without `trigger` is not tied to
that button and never opens by itself: it is the controlled form below.

For controlled hosts, build `Tooltip::new("Description").anchor(rect)` and
publish the row's shared state through
`components::tooltip::update(tree, tooltip_id, &state, rect)`. Rebuild the DOM
projection or terminal layout after tree changes, using the host's normal
render cycle. Without `trigger` the builder does not create an anchor control
or poll input.

For live DOM input on a controlled tooltip, retain
`mikui_web::tooltip::TooltipBinding` in the owning row alongside its DOM elements. Construct it with the real anchor element,
rendered tooltip element, tooltip props, configured shared state, the enclosing
tree's overlay stack, and tooltip node ID. The adapter measures the anchor on
input, scroll, and resize; publishes visibility directly to the DOM; and adds
an `aria-describedby` token without replacing existing descriptions. It owns
its own shared state rather than mutating the AppTree. Focus opens immediately;
pointer uses browser timers for the configured delays.

Drop the binding **before** removing/replacing the row, including when a
windowed collection evicts it. Drop cancels pending timers, removes every
listener and its own ARIA token, hides the bubble, and removes only its own
stack entry. Callbacks retain only weak references to interaction state; no
callback retains the AppTree. Detached elements cannot be reopened by a late
timer. Creating a replacement row creates fresh state and a fresh description
ID, even if a runtime slot is reused. Keep stacks scoped to their owning tree.

No decorative motion is introduced. Pointer delays and focus semantics are
identical when reduced motion is enabled. Content is inserted as text, never
HTML. The DOM bubble uses foreground/background theme variables and a fixed
overlay z-index; hosts composing other DOM overlay surfaces must coordinate
their CSS stacking order as well as sharing the dismissal stack.

## Verification

The shared tests retain the WGPU timing cases and add dismissal suppression,
deadline countdown, schema/placement, and stale-node coverage. Console tests
check focus publication and absence of a selectable. `tooltip_dom` exercises
actual DOM rendering, pointer timers, focus/blur, Escape, reduced motion,
row-drop cancellation, and covered-entry cleanup in a browser. `tree_tooltip_opens`
covers which tree tooltips open by themselves.

Use the repository's package exclusions for mutually exclusive showcase
backends (plus `mikui-py` on macOS, matching CI). For low disk usage, set
`CARGO_INCREMENTAL=0`, `CARGO_PROFILE_DEV_DEBUG=0`, and
`CARGO_PROFILE_TEST_DEBUG=0` consistently for tests, build, and Clippy.

```sh
cargo fmt --all -- --check
cargo test --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase --exclude mikui-py --locked
cargo build --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase --exclude mikui-py --locked
cargo clippy --workspace --exclude console-showcase --exclude web-showcase --exclude native-showcase --exclude mikui-py --all-targets --locked -- -D warnings
wasm-pack test --headless --chrome crates/web --test tooltip_dom
```

No canvas or WGPU walker changes are needed for this slice.
