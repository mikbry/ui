# ADR 0016 — A backend-neutral accessibility tree over `AppTree`

## Status

Accepted (2026-12-10, issue #68).

Amended by [ADR 0023](0023-component-ownership.md) and [ADR
0024](0024-design-adapters.md) (proposed, 2026-12-22): this derivation and
`mikui-a11y` stay as they are, whichever design system or adapter is selected.
Changing one keeps names, focus, reading order and action targets. When an
alternate presentation replaces nodes, focus moves by record, field and action,
and only the active presentation is in the tree. A native view that only draws
an effect adds no accessible element.

## Context

mkui renders custom UI through wgpu/vector/text, through a web DOM
projection, and through a console textual projection — none of these give
accessibility for free the way a native-widget toolkit would. The runtime
already has the one substrate every binding agrees on (`AppTree` +
`NodeId`, ADR 0005) and, since #63/ADR 0014, a shared computed-layout pass
(`mikui-layout`) that already knows which nodes are actually visible at a
given viewport. Accessibility needs exactly those two things — "what is
this node" and "where is it" — plus a derived notion of focus order; it
should not need a third, parallel tree.

## Decision

Split the work across the two existing crate boundaries rather than
inventing a new one for semantics:

- **`mikui_runtime::semantics`** (new module, no new crate) owns the
  *vocabulary*: [`AccessRole`], [`AccessAction`], and the single
  derivation function `access_semantics(&Node) -> AccessSemantics`
  (role, accessible name, description, disabled, focusable, actions).
  This is the "runtime/core API [that] expose[s] a way for built-in and
  custom components to provide role/name/action metadata" the issue's
  acceptance criteria name — it lives in `mikui-runtime`, not a leaf
  crate, specifically so it qualifies as that API, and so `mikui-core`'s
  Rust-ergonomic builder and the C/Python bindings can all reach it
  through the one crate they already depend on. It takes no layout input
  at all: `mikui-runtime` cannot depend on `mikui-layout` (the dependency
  only runs the other way, same as ADR 0014 established for
  `mikui-runtime`/`mikui-layout` itself), so role/name/action derivation
  is necessarily geometry-free.
- **`mikui-a11y`** (new crate, sibling to `mikui-layout`) owns the
  *tree*: `compute_accessibility_tree(&AppTree, &LayoutResult) ->
  AccessTree`. It pairs each node's `access_semantics` with its computed
  `mikui_layout::Rect`, and derives one thing neither input has on its
  own — **focus order** — by numbering focusable nodes in tree
  (pre-)order. Dependency direction: `mikui-runtime` → `mikui-layout` →
  `mikui-a11y`, one-way, the same shape `mikui-layout` itself sits in.
  `mikui-a11y` owns no renderer/device/surface type, same "no renderer
  types" rule `mikui-layout`'s own crate docs enforce (`grep -rn
  "wgpu::\|web_sys::\|crossterm::" crates/a11y/src` stays empty).
- **Omission reuses `mikui-layout`'s own rule, verbatim.** A node is in
  the accessibility tree iff `LayoutResult::get(id)` returns `Some` —
  nothing is independently re-derived. Per ADR 0014 that already covers
  both `hidden`/`sm:`-style responsive hiding *and* a
  `LeafMeasure::is_overlay` subtree. This satisfies the issue's "hidden
  nodes are omitted" acceptance criterion directly, and it means the walk
  does not see an overlay that layout omits. The host that painted it adds
  it to the tree. See Consequences.
- **Focus order is reading order.** Pre-order tree walk (root's children,
  depth-first, source sibling order — the same walk
  `mikui_runtime::snapshot` and `mikui_layout::compute_layout` already
  use, never the arena's own slot order, which free-list reuse can
  reshuffle after a remove/reuse cycle, #83), counting only nodes
  `access_semantics` marks `focusable`. No per-node tab-index override
  exists in `AppTree` today, so none is modeled — adding one is a
  `mikui-runtime` data change, not a change to this derivation.
- **`NodeId` is reused as the accessibility id directly** (`AccessNode::id:
  NodeId`) rather than minting a parallel id space. "Keep accessibility
  IDs tied to `NodeId` stability" falls out of this for free: the same
  generation-counter staleness guard `AppTree` already provides is the
  only id-stability guarantee the accessibility tree needs or makes.
- **Buttons**: `role = Button`, `name = label` (`None` if empty),
  `focusable = !disabled && on_press.is_some()`, `actions = [Press]` iff
  focusable. The handler check matters as much as the disabled check: a
  button with no `on_press` has nothing a Press action could fire —
  `mikui_runtime::interact::press` itself rejects it
  (`InteractError::NoAction`), and both `mikui-graphics`'s and `mikui-web`'s
  canvas backend's own `is_focusable` already require
  `!disabled && on_press.is_some()` before giving a button keyboard focus
  (same precedent the `ScrollArea` rule below copies). Checking only
  `!disabled` would make the accessibility tree advertise a phantom focus
  stop and an action that can never actually fire. A disabled (or
  handlerless) button is still visible/in the tree (bounds and name are
  not visibility), just not reachable by focus and not actionable —
  matching real `<button disabled>`/`AXButton` semantics, not merely
  omitted.
- **A non-empty `ScrollArea` is focusable too**, matching an existing
  rule rather than inventing one: both `mikui-graphics` (#390) and
  `mikui-web` (#495) already make a non-empty `ScrollArea` itself a Tab
  stop — `WgpuApp::focus_order`'s own `is_focusable` arm is exactly
  `!node.children.is_empty()`. `access_semantics` copies that rule
  verbatim (`focusable: !node.children.is_empty()`), so the
  accessibility tree's derived focus order agrees with the keyboard
  behavior both backends already ship, instead of silently dropping a
  Tab stop that already exists. No `AccessAction` is attached — neither
  backend fires a "press"-shaped action when Tab lands on a
  `ScrollArea`, it just becomes the arrow-key/page target.
- **Custom components** provide metadata through one reserved JSON key on
  the `NodeKind::Custom` props payload every binding already passes as
  JSON: `{"a11y": {"role": "button", "name": "...", "focusable": true,
  "actions": ["press"]}}`. Every field is optional; a missing/malformed
  `"a11y"` object falls back to `AccessRole::Generic`/no name/not
  focusable — the same "still participates, no special treatment by
  default" posture `NodeKind::Custom`'s own docs already describe for
  layout sizing. This needed no new binding surface: `mikui_c`/`mikui_py`
  already hand a `Custom` node's `props` across the FFI boundary as a
  JSON string.
- **The `mikui-web` DOM adapter ships in this PR too (#605's web half);
  `mikui-graphics`/native and console were left as follow-ups.** The issue's
  Out-of-Scope line draws the line at "platform-specific accessibility
  backend implementation beyond the first adapter proof" — read plainly,
  exactly one *data* mapping is the strict minimum. `mikui-a11y`'s
  `aria_attributes(&AccessNode) -> AriaAttributes` is that proof: a pure
  function (no `web_sys`, no DOM) mapping a node's role/name/disabled/
  focusable into the `role`/`aria-label`/`aria-disabled`/`tabindex` values
  a DOM adapter would set. `mikui-web`'s DOM render path (`crates/web/
  src/render.rs`) turned out not to be blocked by anything — it already
  calls `mikui_runtime::access_semantics` per node to render it, so
  `aria_attributes_for_semantics(&AccessSemantics) -> AriaAttributes` (a
  sibling of `aria_attributes` sharing the same rules, added because
  `mikui-web` lays elements out through the browser's own CSS and never
  runs `mikui_layout::compute_layout`, so it has no `LayoutResult`/
  `AccessTree` to build an `AccessNode` from) is wired straight into
  `render_node`, setting the real HTML attributes on every element it
  creates. An `AccessKit`-shaped tree for `mikui-graphics`/native (#605,
  blocked on #56 — real `accesskit` dependency vetting) and a console
  textual-affordance adapter were left as follow-ups (see Consequences) — each
  is a real per-backend integration, not a design-doc-sized addition, and
  neither is gated by this issue's acceptance criteria, which ask only
  that adapters be *designed* for.
  - **The mapping is role-aware, not a blind name copy.** ARIA 1.2
    prohibits naming the `generic` role, explicit or implicit (a
    `StaticText` node renders with no `role` attribute at all, which
    defaults to `generic` too) —
    <https://www.w3.org/TR/wai-aria-1.2/#generic>. `aria_attributes`
    drops `aria-label` whenever the *resolved* role is `generic`,
    regardless of whether the node has a name. Separately, `region`
    (what `ScrollView` maps to) requires an accessible name
    (<https://www.w3.org/TR/wai-aria-1.2/#region>); since built-in
    `ScrollArea` never has one today, an unnamed `ScrollView` maps to the
    non-landmark `group` role instead, promoting to `region` only once a
    name is actually present (e.g. via a `Custom` node's `a11y` hint).
  - **Review follow-up: reconciliation, not just addition, for an
    opted-in `Custom` node.** `mikui-web`'s `apply_aria_attributes` used
    to only ever *set* an attribute the derived `AriaAttributes` carried
    a value for — never clear one a `CustomWebRenderable` had already
    set on its own element that the node's `"a11y"` hint now
    contradicts. Two concrete symptoms: `AriaAttributes::disabled` is
    `None` (not `Some(false)`) whenever a node isn't disabled, so a hint
    saying `disabled: false` produced no `aria-disabled` pair to set at
    all, leaving a renderer's own pre-existing `aria-disabled="true"` in
    place — an opted-in node that should read as enabled still read as
    disabled. And the "no name on `generic`" rule above only ever
    applied to what this crate itself computed; a renderer's own
    pre-existing `aria-label` (or `aria-labelledby`, the attribute
    `AriaAttributes` never emits at all) survived a role change to
    `generic` untouched, which is exactly the prohibited state ARIA 1.2
    says that role change should produce. Fixed by having
    `apply_aria_attributes` fully reconcile all five attributes it
    owns — `role`/`aria-label`/`aria-labelledby`/`aria-disabled`/
    `tabindex` — removing each one the derived value doesn't carry, not
    just skipping it. Deliberately *not* reconciled: a renderer's own
    native `disabled` attribute (as opposed to `aria-disabled`), since
    flipping it changes real interactive behavior, not just what
    assistive tech announces — out of scope for an accessibility-
    attributes pass. An unhinted `Custom` node never calls this function
    at all (gated on `custom_has_explicit_access_hint`), so it was, and
    remains, fully untouched either way.

## Consequences

**Status, 2026-12-26 (#1339): the gap for open overlays is closed on the native
hosts.** Layout omits overlay subtrees, so the walk alone left an open overlay
out. The host that paints it now adds it to this tree, and the macOS, Windows
and Linux adapters publish what the tree holds. The canvas and Console renderers
publish no accessibility tree at all, for the page or for overlays. The
[overlay report](../reports/overlay-accessibility-1339/README.md) lists each
form by host and what stays out.

2026-12-12 status, as of that date: #56 was completed and its declarative bridge
present, `mikui_a11y::native` supplied a dependency-free projection and guarded
request-resolution seam, and the platform adapter was open under #605; see the
[native evidence and vetting report](../design/native-accessibility-605.md).

- **The two follow-ups this ADR left** (the `mikui-web` DOM wiring that was to
  be a third was done with it):
  1. The native adapter exists, over `mikui_a11y::native`, in
     `crates/graphics/src/app/`: `appkit_accessibility.rs` on macOS (with the
     AppKit elements of `crates/native`), `windows_accessibility/` on Windows
     (UI Automation, through `accesskit`) and `linux_accessibility/` on Linux
     (AT-SPI).
  2. A console textual-affordance adapter (`crates/console`) was not built.
- **Open overlays are added by the host that painted them (#1339).**
  Layout omits overlay subtrees and some popups are painted without nodes,
  so the walk alone does not describe them. `AccessTree` can hold *parts*
  (`PartId`: the owner `NodeId` and a key that stays with a row while it
  scrolls), with the bounds that were painted, and side maps of relations
  (controls, expanded, active, described-by). `mikui-graphics` builds this
  from the completed frame and scopes the tree to the open modal, and every
  host publishes and resolves against that same tree. It covers Dropdown
  Menu, Context Menu, Menubar, Select, Combobox, Tooltip, Toast and
  `HoverCard::new`. A trigger or menu
  bar with nothing painted keeps its place in the focus order, with empty
  bounds. The host also describes the panels made of nodes: Dialog, Alert
  Dialog, Drawer, the mobile Sidebar, Popover, a Hover Card with a
  trigger and Navigation Menu, with the name and description their component
  declares or holds, and the relations of their triggers. Roles declared as
  element attributes are read by the walk's own reader, never by
  `tree_access_semantics`, so DOM and terminal output do not change. A Tooltip
  or Hover Card that hover or focus opens is described while it is open; a
  native window opens it by the same timed driver as the canvas (#1357).
  The Windows and Linux owner publishes these elements too, parts included,
  and runs their focus and press through the routes the AppKit owner uses. It
  keys them by `AccessTarget`, offers an action only if the request it becomes
  can be made, and compares the handlers an element would run, which
  `ActionRegistry::owned` lists for a row whose component keeps the ids.
  `AccessTree::retain_elements` lets it drop a node and keep what the node
  paints. What an element says on Windows, and what a request on one of its
  UIA patterns does, is decided from the `NativeSnapshot` in one portable
  module (`retained_accessibility/elements.rs`); the AccessKit mapping
  translates it and the provider only serves it. The Linux host takes the
  same decisions; `linux_accessibility/mapping.rs` translates them to AT-SPI and
  the C bridge serves the objects, relations, the Selection interface of a list
  and the events. Committed choices, not the published rows, say whether another
  option is chosen and whether a new choice was made; for a Select the latter is
  told by the value of its option, where the application gave it one.
  Toasts stay outside the modal scope where the pointer reaches them over a
  modal. The DOM, canvas and Console renderers do not use this.
- **Standalone images remain unnamed.** As of #276, `ImageProps::alt`
  supplies the accessible name of an image-backed Avatar. The role stays
  `Image` and the node has no actions. Without an image the Avatar's
  `StaticText` child exposes its own content. Older images without this
  optional field keep `name = None`.
- **`TextField`'s accessible name falls back to its placeholder**, not a
  real associated `<label>`: no label-association mechanism exists on
  `TextFieldProps` beyond the DOM-only `id`/`name` attributes `#405`
  added. Same "known gap, not silently approximated" posture as `Image`.
  - **Review follow-up (four rounds): `mikui-web` never sets this
    fallback as a real `aria-label` attribute.** The first three rounds
    had `apply_aria_attributes` set `aria-label` to the field's
    `placeholder`, then tried to detect a real native `<label>`
    association afterward and remove the fallback in its favor — fixing,
    in turn, a per-node check that ran before the tree was fully built, a
    CSS-selector-injection bug in that check, an early-exit that skipped
    the implicit (no `for=`) association for an id-less field, and
    finally (round four) the fact that *no* synchronous detect-and-remove
    pass, no matter when it ran, could see a `<label>` the host mounts
    this tree underneath, or adds to the document, *after* that pass
    already completed — `aria-label` would stay in place and permanently
    outrank the real label per the accname computation order
    (<https://www.w3.org/TR/accname-1.2/#computation-steps>). The actual
    fix needed no detection logic at all: HTML-AAM's own accessible-name
    computation for a text input already falls back to the native
    `placeholder` attribute, below `aria-label`/`aria-labelledby`, any
    `<label>`, and `title`
    (<https://www.w3.org/TR/html-aam-1.0/#input-type-text-input-type-password-input-type-search-input-type-tel-input-type-url-accessible-name-computation>),
    and does so live, recomputed by the browser on every DOM change —
    so simply never setting `aria-label` for a `TextField` gets every
    timing/mounting case right for free. `mikui_a11y::AriaAttributes`
    still computes the placeholder-derived name in its `label` field
    (a future non-DOM adapter, e.g. `AccessKit`, has no native fallback
    to lean on); only `mikui-web`'s DOM render path omits it.
- **Falsifiable claims, dated 2026-12-26:**
  `grep -rn "wgpu::\|web_sys::\|crossterm::" crates/a11y/src` finds one line, the
  doc comment in `lib.rs` that quotes this command.
  `grep -rn "mikui_a11y" crates/web/src` finds the DOM host only, `render.rs`
  and `live_update.rs`, which call `aria_attributes_for_semantics`; the canvas
  host does not use the crate.
  `grep -rln "mikui_a11y" crates/graphics/src` lists the native adapters, the
  overlay description and their tests.
  `grep -rn "mikui_a11y" crates/console/src` finds nothing.

## Alternatives considered

- **One combined crate that owns semantics, layout, and the tree.**
  Rejected — it would force `mikui-runtime`'s own consumers (the Rust
  builder, `mikui-c`, `mikui-py`, and any test that just wants
  `access_semantics` for a node with no layout pass at all) to pull in
  `mikui-layout` and its flex algorithm for no reason. The same "provide
  the vocabulary where its consumers already are, derive the tree one
  layer up where the geometry already is" split ADR 0014 used for
  layout itself.
- **Re-derive hidden/overlay omission independently inside `mikui-a11y`**
  (e.g. re-walk `ResolvedStyle::at_viewport(...).hidden` directly) instead
  of trusting `LayoutResult::get`'s absence. Rejected: it would require
  this crate to re-implement (or import) the viewport-breakpoint logic
  `mikui-layout`/`mikui-runtime::style` already own, and the two omission
  rules could drift out of agreement over time (an accessibility tree
  that disagrees with the visual tree about what's on screen is worse
  than one that inherits the same gap layout has). A single source of
  truth for "is this node part of the tree right now" is worth the
  coupling to `mikui-layout`'s own `is_overlay` tolerance.
- **Depend on the `accesskit` crate now** to get a production-shaped tree
  type for the wgpu/native adapter immediately. Rejected for this PR:
  pulling in a new external dependency means `deny.toml`/`audit.toml`
  updates for a type this issue's acceptance criteria do not require yet
  (only the ADR + one adapter *proof* are asked for) — real `AccessKit`
  wiring belongs with the follow-up issue that actually builds the
  wgpu/native adapter, where the dependency has a concrete consumer.
- **Mint a separate accessibility-id space instead of reusing `NodeId`.**
  Rejected — `NodeId`'s `(index, generation)` staleness guard already is
  exactly the stability contract an accessibility id needs; a parallel id
  space would need the same guard re-implemented for no benefit.
