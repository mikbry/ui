# MenuList slice after #725

This advances #601 with shared core state/navigation and a used native WGPU
integration. Run `cargo run -p native-showcase --release`: the scrollable page
ends with a ten-item menu in a 128px (`h-32 shrink-0`) ScrollArea, from New game
through Quit, with Continue disabled. Tab into the menu: New game must stay
visible. Up wraps to Quit, Down wraps back, and continued Up/Down navigation
keeps the enabled selection visible in both the short viewport and the outer
page. Enter/Space reports the activated index on release. #601 remains open
for canvas keyboard integration.

## Contract implemented

- The existing `items: [string]` and `item_actions` representation stays intact.
  `item_disabled: [bool]` and whole-control `disabled` are explicit, additive
  props; omitted flags in older trees mean enabled. The builder exposes
  `item_disabled(label)` and `disabled(bool)`. Disabled rows remain visible.
- Identity is the item's **index in the ordered array**, not its label.
  Duplicate labels are distinct slots. This slice does not introduce keyed
  reconciliation for insertions/reordering: hosts editing the array must also
  supply the intended `selected_index` and index-aligned flags/actions.
- Native selection lives in `selected_index`, surviving redraws, cache hits,
  and focus leaving/returning. An invalid, absent or disabled selection resolves
  to the first enabled slot; navigation/activation writes the effective value
  back. Empty/all-disabled/whole-disabled lists have no effective selection.
  Selection belongs to the live node generation: a windowed row remount seeds
  its builder again. Hosts needing persistence across eviction retain the
  selection in their row model, following the existing row lifecycle.
- Core `menu_list::navigate` reconstructs the existing headless `MenuList` and
  uses its `NavigationDelegate`. Up/Down wrap and skip disabled slots, including
  held navigation keys. Tab and dismissal remain host-owned. Direct headless
  `handle_key_down`, `confirm` and `navigate(Activate)` retain immediate timing;
  key-up remains inert for those callers.
- Native has **one composite Tab stop** when an enabled slot exists, including
  handlerless menus. Empty/all-disabled/disabled/hidden menus are skipped. The
  renderer paints the live selection and keyboard focus ring using shared menu
  primitives, reserves natural row height, and honors explicit width.
- Native Tab/Shift+Tab focus and Up/Down navigation (including repeats and
  wrapping) scroll the **effective enabled selected row**, rather than the
  composite's full box, into every ancestor ScrollArea. Row geometry uses the
  unclipped tree layout and the renderer's theme padding/row height; scrolling
  reuses the existing innermost-first, border-inset focus-scroll loop. Missing,
  invalid or disabled raw selections use the same first-enabled fallback as
  rendering and activation. Empty/all-disabled/whole-disabled menus have no
  row target. Navigation refreshes layout/content limits before scrolling and
  leaves the next frame dirty to project the resulting offsets. Navigation
  still cancels a held activation; a fresh press/release confirms the visible
  selected slot after re-layout.
- Enter/Space/NumpadEnter arm on the first real non-repeat down and activate
  once on matching physical release using #725's `KeyboardActivation` and the
  headless Button release state machine. The selected index and entire ordered
  item array are captured. Navigation cancels immediately. An observed item
  edit, selection change, selected-item disable, whole disable, hide, detach,
  removal/generation replacement, kind change, or focus/modal change cancels.
  Tab, Escape, pointer input and window blur retain the existing cancellation
  paths. Eligibility is checked again on release without requiring a redraw.
  As in #725, raw mutations restored before any observation are not a recorded
  history of transitions. Handlers remain live until release.
- Row hit entries use the painted row rectangles, with disabled blockers and
  a whole-content `value_rect` for release-position lookup. Pointer activation
  selects and confirms the enabled release row inside the same composite;
  release on disabled rows/outside cancels. This shares the existing composite
  pointer convention used by RadioGroup. Handlerless activation still stores
  selection and requests redraw. Callbacks run outside the tree borrow.
- Console honors the new flags by rendering disabled entries as muted inert
  rows. Its existing global cursor and immediate confirm timing are retained.
  Button/Toggle timing and modal/windowed-row lifecycle are reused unchanged.

## Exact remaining backend path

1. **WebGPU canvas keyboard** (`crates/web/src/canvas.rs`): add eligible
   `menu_list` nodes to `is_keyboard_focusable_custom` (shared by `focus_order`
   and `clicked_keyboard_focus`). The renderer, pointer dispatch, row geometry,
   release snapshot and eligibility checks already come from `mikui-wgpu`.
   In `CanvasApp::on_key_down`, route Up/Down before scroll-area input through
   `core::components::menu_list::navigate`, clearing `key_pressed_button`
   before navigation and preventing the browser default for consumed input.
   Preserve ConfirmDialog/AlertDialog priority, modifier/composition filters,
   canvas Tab exit, pointer cancellation and blur. Verify the existing shared
   Enter/Space release path after focus becomes reachable. Test trusted keys,
   repeat, cancellation/prop transitions, handlerless/empty/all-disabled menus,
   reverse traversal and eviction/reuse across 80 windowed rows.
2. **DOM**: `crates/web/src/render.rs`/`WebRendererRegistry::with_defaults`
   still have no MenuList renderer. Implement its composite focus/selection
   and disabled semantics, then update `crates/web/src/measure.rs`'s current
   zero-size fallback. This slice does not claim DOM MenuList support.
3. **Console**: any future move from its existing global item cursor to a
   composite cursor and tree-backed live selection belongs in
   `crates/console/src/high_level.rs` and `components.rs`; no such timing/focus
   migration is included here. C/Python builders remain separate API work.

## Validation

Native regression coverage includes immediate headless compatibility, shared
tree navigation, duplicate-label identity, disabled/handlerless/empty menus,
matching release/repeat/synthetic-event rules, live handlers, cancellation and
recovery, modal priority, row hit geometry, cached highlight/focus paint, and
80-row traversal with stale-release rejection. Five focus-scroll regressions
cover the ten-item `h-32` Tab/Shift+Tab repro with first/last initial selection,
Up/Down and both wrap directions in single/nested ScrollAreas, refocus and
release after re-layout, effective enabled selection/disabled skipping, item
growth before projection, and menus without an effective selection. Four of
these tests failed against the pre-fix implementation. The native showcase
asserts the actual ten-item short-viewport demo is present. This follow-up
changes native focus/keyboard scrolling only; shared canvas render/pointer
behavior and the remaining canvas keyboard scope are unchanged.

| Check | Result |
| --- | --- |
| Workspace tests, including doctests; three backend showcases excluded | Passed; 1,302 WGPU unit tests |
| Workspace release build, all-target strict Clippy and rustdoc (`-D warnings`) | Passed |
| Console, native and web showcases: separate tests, release build, all-target strict Clippy | Passed |
| Web showcase: additional Wasm release build and all-target strict Clippy | Passed |
| `mikui-web --features webgpu`: Wasm all-target strict Clippy | Passed |
| MenuList bitmap fallback | All 14 native integration tests passed; bitmap all-target strict Clippy passed |
| Package feature checks | Core/runtime/text/web/console/vector crates' all-feature tests passed; WGPU all-feature tests compiled; bridge backends and C web/console checked separately; native showcase bitmap checked |
| Wasm unit tests under Node | All 147 passed |
| Real WebGPU MenuList and Toggle browser fixtures | Passed in headless Chrome with WebGPU |
| Formatting and diff whitespace | Passed |

The new browser test is `crates/web/tests/menu_list_canvas.rs`. It mounts a
real WebGPU canvas and drives pointer events through disabled and duplicate
rows, including release onto a disabled row. Run it in an environment with
Chrome/WebGPU and matching wasm-bindgen tools:

```sh
wasm-pack test --headless --chrome crates/web --features webgpu --test menu_list_canvas --locked
wasm-pack test --headless --chrome crates/web --features webgpu --test toggle_keyboard --locked
```

For this focus-scroll follow-up, both browser fixtures compiled, but the
current execution environment blocks ChromeDriver before test execution:
`session not created: cannot create temp dir for unpacking extensions`.
The MenuList fixture covers shared row rendering/pointer dispatch, not native
keyboard scrolling. Canvas MenuList keyboard support remains the next step.
All 147 Wasm unit tests passed under Node. Native validation uses Homebrew Rust;
Wasm validation uses Rustup in a separate target directory.
