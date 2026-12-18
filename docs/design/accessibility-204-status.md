# Accessibility acceptance audit (#204)

The [bounded default-DOM AX coverage report](../reports/dom-a11y-204/README.md)
builds on #606 and adds trusted keyboard checks for the existing contrast recipe.
Full Chrome 158 passed at both tested zoom levels. The report includes the
reproducible host bundle and compressed measurements. Physical screen-reader
announcements, the remaining P0 screens and #605's native work remain open.

Later implementation: the [selectable DOM contrast palette report](../reports/contrast-204/README.md)
advances the palette row after #707/#729 using `WebApp` and an opt-in CSS recipe.
The audit below is the historical #707 baseline, not the current implementation
status of that row. The [opt-in DOM plain-font report](../reports/plain-font-204/README.md)
adds a persisted, reversible decorative-to-body font case after #750.
The [opt-in native plain-font slice](../reports/native-plain-font-204/README.md)
adds registered-face selection/restoration for an owned WGPU app.
Native attachment and hardware screen-reader acceptance remain open; these
font recipes do not close #204.

The [opt-in native contrast slice](../reports/native-contrast-204/README.md)
adds an owner-thread WGPU preference using the shipped DOM semantic colors,
with real Metal readback at default/nondefault UI scale. It preserves
unconfigured defaults and restores custom themes. Its explicit control/state
inventory is narrower than #204's complete P0-screen acceptance, and it does
not implement or enable #605 or change #281 chrome.

## Decision and baseline

Audit dated 2026-12-12 against public main
`641a6107b6f13ad0f6bceccd03c5dbc70fa2dc10`, rechecked with
`git ls-remote origin refs/heads/main`. The editing checkout remains at
`e1b12fcf73aeeb42ed2cf15d53ad2d24796a36ff`; subsequent commits were
reviewed through public comparisons and a temporary source snapshot at
`64e52e3a`. The final `641a6107` delta is documentation only (#703), with
identical runtime, manifests and test sources. The environment denied writes to the checkout's shared Git
metadata, including a retry, so no branch or Git metadata was changed.
[#204](https://github.com/mikbry/ui/issues/204) remains open. This document
changes no runtime behavior, dependencies, defaults or public APIs.

The parent [#173](https://github.com/mikbry/ui/issues/173) targets desktop
game-host embedding on macOS/Windows first and requires Linux/Vulkan to
remain viable; browser/mobile adoption is a separate gate. DOM and console
evidence below identifies reusable shipped support, not an expansion of
#204 into a new all-platform certification requirement.

Retain an evidence-only change. The missing user-selectable behaviors need
integration across settings, font selection or renderer resolution. Adding
unused high-contrast literals alone would not demonstrate selectable,
visibly changed components. The smallest useful integrated slice is not
isolated from the active shared rendering work below. This is a scope
decision for this pass, not a claim that every possible token change conflicts.

## Acceptance status

| #204 acceptance | Shipped evidence | Remaining evidence or implementation |
| --- | --- | --- |
| A screen reader navigates every P0 screen and announces names/states | #68's backend-neutral semantics/tree and DOM ARIA integration shipped in [#606](https://github.com/mikbry/ui/pull/606). | Native platform adapter and action/focus routing, missing metadata/overlay coverage, and a named P0 screen inventory with live screen-reader results. A Rust tree test does not establish this acceptance. |
| Tree and high-contrast tokens remain correct under #179 UI scale | [#179](https://github.com/mikbry/ui/issues/179) is closed; WGPU already applies a combined OS/UI scale to viewport and hit testing. | Verify the future native snapshot's final bounds/focus and the selected contrast mode under that existing scale setting. Do not reopen #179 or add a separate general scaling acceptance bar. |
| Plain-font toggle replaces decorative font without breaking layout | Registered font selection and ordered fallback exist; font changes can invalidate layout. | An explicit plain/body versus decorative policy, reversible user toggle, renderer wiring, and before/after layout/focus/hit-test evidence. |
| Selectable high-contrast tokens visibly change components | Shared light/dark color catalog, partial refinements, backend theme switching and DOM focus-outline fallback exist. | A defined opt-in contrast palette, actual selection/application path, complete affected-state mapping and rendered contrast evidence. Light/dark switching and forced-colors outline preservation do not prove this acceptance. |

The 2026-12-10 issue comment describes #68 as in progress and says it covers
the first bullet. #68 is now closed, but its own scope explicitly excludes
full screen-reader certification and platform implementation beyond an
initial proof. Treat that comment as substrate tracking, not evidence that
every P0 screen can already be navigated by assistive technology.

## Source evidence and shipped changes

- [Runtime semantics](../../crates/runtime/src/semantics.rs) derive roles,
  names, disabled/focusable state and Press actions. Buttons require an
  enabled handler; TextField names fall back to placeholders, Image has no
  alternative-text field, and custom nodes can supply `a11y` JSON hints.
  Shared semantics have no checked/expanded state, text value/selection,
  label relationships or collection position/count metadata.
- [Accessibility tree](../../crates/a11y/src/lib.rs) joins those facts to
  supplied layout rectangles and preorder focus eligibility. It reuses
  complete runtime IDs and omits the synthetic root. Hidden nodes and
  layout-excluded overlay subtrees are omitted, including open overlays.
  Focus order is not current keyboard focus. Both inputs must represent
  the same tree revision. Existing tests cover IDs, bounds, omission,
  traversal eligibility and metadata; they do not attach an OS adapter.
- [DOM rendering](../../crates/web/src/render.rs) already applies generated
  ARIA semantics. [Browser tests](../../crates/web/tests/aria_attrs.rs)
  exercise labels, tabindex, disabled state and custom reconciliation.
  TextField deliberately leaves browser label precedence intact. These
  wasm-only tests are not executed by native `cargo test`.
- [#699](https://github.com/mikbry/ui/pull/699), merged as `ad94f9b1`, adds
  only [the #605 adapter scope](native-accessibility-605.md). It documents
  activation, IDs, focus, bounds, action dispatch and teardown requirements;
  it does not add AccessKit integration. AccessKit's presence in the lockfile
  through the optional Bevy example does not make `mikui-graphics` accessible.
  Keep adapter implementation and physical native validation in
  [#605](https://github.com/mikbry/ui/issues/605), with results linked back
  to #204's broader screen acceptance.
- [UI-scale contract](../architecture/0006-wgpu-declarative-bridge.md#ui-scale-setting-179)
  and [WGPU app](../../crates/graphics/src/app.rs) already implement
  `physical / (os_scale * ui_scale)`, clamp UI scale to 0.5–3.0 and ignore
  nonfinite requests. Existing tests exercise redraw and scaled hit testing.
  A native accessibility consumer still needs the actual post-scroll,
  transformed/clipped bounds converted to the platform's coordinate space.
- [Shared tokens](../../crates/style/src/tokens.rs) offer `light`, `dark`,
  `refine` and `refined`; [StyleSpec](../../crates/style/src/lib.rs) has
  light/dark constructors. Neither exposes a named high-contrast preset.
  [Core theme choices](../../crates/core/src/theme.rs) contain no contrast
  mode. [WGPU themes](../../crates/graphics/src/theme.rs) resolve light/dark
  catalogs into backend tokens, preserving backend alpha and derived fills;
  an arbitrary shared refinement is not automatically applied to that map.
  [WebApp](../../crates/web/src/app.rs) applies theme classes and saves
  existing theme preferences; a new class needs actual CSS definitions.
  [Web styles](../../crates/web/styles.css) retain real focus outlines for
  forced-colors fallback; this is narrower than a selectable contrast theme.
- [#692](https://github.com/mikbry/ui/pull/692), merged as `1d0d296d`, adds
  theme sizing tokens and console color resolution, not a contrast setting.
  [#693](https://github.com/mikbry/ui/pull/693), merged as `a1eebf26`, adds
  IME/selection behavior, not shared screen-reader text-editing metadata.
  [#698](https://github.com/mikbry/ui/pull/698), merged as `e65f50ae`, adds
  [ordered SFNT fallback](../../crates/text/src/fallback.rs): the primary
  face still wins when it contains a scalar. It therefore does not replace
  decorative text with a plain font. [#700](https://github.com/mikbry/ui/pull/700)
  adds positioned shaping clusters, not a user-facing font override.
  Existing `WgpuApp::set_slug_font_id` and weight-specific setters are useful
  integration seams, with dirty-layout handling, but are not a plain-font
  toggle or a cross-backend font-role policy.
- Main advanced during validation: [#701](https://github.com/mikbry/ui/pull/701)
  (`8e539733`) adds shared Aspect Ratio wrappers, preserving authored roles.
  [#702](https://github.com/mikbry/ui/pull/702) (`64e52e3a`) calibrates
  Default/Ghost translucent button fills for the actual blend space and
  backdrop, with pixel regressions and an alpha audit. Neither adds a
  contrast setting, font override or native accessibility adapter. Future
  contrast work must preserve that target-specific resolution rather than
  blanket-converting token alpha. The two-commit public comparison contains
  no additional commits or accessibility-setting implementation.
  The final main update, [#703](https://github.com/mikbry/ui/pull/703)
  (`641a6107`), adds only an application-state contract audit; it implements
  no accessibility settings and changes no executable source.

## Active overlap checked

Public open PR listing and complete changed-filename lists rechecked on
2026-12-12 after #701/#702 merged; the final public comparison then confirmed
#703 had also merged with documentation only. Recheck before implementation.

| Active PR | Relevant changed files | Scope implication |
| --- | --- | --- |
| [#690: windowed scroll collections](https://github.com/mikbry/ui/pull/690) | `crates/graphics/src/{app,lib,walker}.rs`, `crates/console/src/{components,high_level}.rs`, shared runtime/tree/actions/layout and DOM/canvas rendering | Defer snapshot/focus/scroll integration, app settings/font invalidation and console behavior edits. Collection semantics must reflect the eventual windowing contract. |
| [#704: shared Tooltip state](https://github.com/mikbry/ui/pull/704) | `crates/console/src/components.rs`, `crates/web/src/{lib,render,tooltip}.rs`, `crates/graphics/src/tooltip.rs`, core Tooltip/headless state and backend tests | Defer tooltip/overlay semantics and console/DOM integration edits until state ownership settles. |
| [#705: host gamepad navigation](https://github.com/mikbry/ui/pull/705) | `crates/core/src/{input,headless/menu_list}.rs`, host-embed-wgpu controller/main and navigation documentation | Avoid preempting menu navigation/action ownership when designing assistive-tech routing. |
| [#706: focus-ring timing evidence](https://github.com/mikbry/ui/pull/706) | `examples/shadcn-parity/src/lib.rs`, parity measurement scripts/README and focus-ring report/captures | Avoid overlapping the active parity fixture and evidence work for contrast/focus demonstrations. |

#693 is already merged, so #699's instruction to wait for #693/#690 should
now be read as waiting for the still-open #690 integration surface. #701
was active in the initial check and is now shipped, not an active blocker.
#703 also merged during validation and is no longer an active blocker.
No active PR changed `crates/style/src/tokens.rs` in this snapshot; an isolated
palette-data proposal is possible later, but does not by itself deliver
the missing selectable behavior. This audit edits none of the active files.
Likewise, #605's issue text still lists #56 as a blocker, but #699 records
that the bridge already shipped in #60. The remaining dependency work is
adapter integration and vetting its enabled graph, not implementing the
bridge again or assuming a lockfile entry is an approved native adapter.

## Focused remaining work and closure evidence

1. Establish the exact P0 screen/control inventory and supported backend/AT
   combinations. For each, record expected name, role, state, reading order,
   keyboard focus and supported actions; include custom controls and open
   overlays. This audit does not invent an application screen inventory.
2. Implement #605's native mapping/host seam after checking current overlap.
   Supply consistent layout/current-focus snapshots, generation-safe IDs,
   executable actions and lifecycle handling. Extend semantics for controls
   in the inventory that lack labels, states or editing/collection metadata;
   include visible overlays and virtualized content where applicable.
3. Define an explicit opt-in plain-font selection over registered body and
   decorative faces, including weights, missing glyphs and unavailable
   faces. Wire measurement and paint to the same resolved choice and
   invalidate affected caches/layout on both toggle directions. Verify
   wrapping, clipping, focus and hit targets at the existing UI scales;
   terminal font choice belongs to the terminal host, so document that
   capability boundary rather than promising per-widget console fonts.
4. Define the contrast palette and component/state pairs it affects, then
   apply it through a reversible setting without changing existing defaults.
   Cover foreground/surface, muted text, borders, focus, selection,
   disabled/invalid/hover/pressed states and alpha-composited surfaces.
   Backend-derived colors and terminal palette limits need explicit handling.
   Test the actual selected output; constructor tests alone cannot establish
   visible component changes or contrast against the real backdrop.
5. Record live screen-reader navigation, announcements, activation and focus
   on the inventory, including scroll/resize, scale changes, font/contrast
   changes and teardown. Validate browser accessibility output separately
   from native attachment. Keep #204 open until all four acceptance rows
   have implementation and execution evidence.

## Local validation and environment limits

The editing checkout at `e1b12fcf` passed the full local preflight and
supplemental package checks, all with locked dependencies:

- Formatting; strict all-target workspace Clippy; strict all-target
  `mikui-graphics --no-default-features` Clippy; strict rustdoc with no dependencies.
- Workspace tests (including doctests) and workspace build.
- Separate tests/builds and strict all-target Clippy for `console-showcase`,
  `web-showcase` and `native-showcase`.
- Separate default-feature `mikui-py` tests/build and strict all-target Clippy.
  This does not execute its optional interpreter-embedded `parity-test` suite.

Workspace invocations use `--locked --workspace --exclude console-showcase
--exclude web-showcase --exclude native-showcase --exclude mikui-py`.
Excluding backend-pinned examples avoids Cargo unifying mutually exclusive
primary backends; excluding Python matches macOS CI's aggregate scope, and
the supplemental commands cover it separately. Clippy uses `--all-targets
-- -D warnings`; rustdoc uses `RUSTDOCFLAGS="-D warnings"` and `--no-deps`.

The refreshed main source snapshot at `64e52e3a`, with this audit copied in,
also passed the same complete local preflight and supplemental commands
(all exited zero). Thus both the editing base and the refreshed main
snapshot have workspace test/build and strict Clippy evidence, including
separate Python and backend-pinned showcase checks. Existing explicitly
ignored doctests remain ignored. No runtime patch is under test.
The final main tip `641a6107` adds only the #703 Markdown document; its
runtime, manifests and test sources are identical to the validated snapshot.
That final documentation-only delta was reviewed, not separately rebuilt.

Host is macOS arm64 with Command Line Tools installed. No physical VoiceOver
navigation/listening session, Windows/NVDA host or Linux/AT-SPI session was
performed. No claim is made about those environments, browser assistive
technology, forced-colors rendering, x86_64 macOS or MSRV execution from
native workspace checks. Browser ARIA test source inspection is not a
browser run. These gaps are separate from compilation and must remain
explicit even if every local gate passes.

The optional `gpu-tests` feature is not part of these default workspace
checks. In particular, #702's new translucent-pixel regression requires a
Vulkan CPU adapter (Lavapipe); a macOS Metal run is not that hardware/backend
gate. No Linux/Lavapipe run or Wasm browser execution was performed here.
