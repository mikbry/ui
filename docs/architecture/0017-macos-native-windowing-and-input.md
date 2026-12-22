# ADR 0017 — macOS-first native windowing and input

## Status

Proposed, 2026-12-12. Design pass for public [#676](https://github.com/mikbry/ui/issues/676),
against `d5da9e856d7926b431a5cba06283151e72e11e69`. No implementation or
backend switch is approved by this record. #676 remains open; prototype,
physical-console verification, and Wayland proof are pending.

Bounded prototype progress is tracked separately: the standalone surface,
native lifecycle/input and [NSTextInputClient proof](../reports/appkit-text-676/README.md)
provide local evidence without approving a production backend. The text
proof uses handwritten FFI and immutable native receivers per session;
physical keyboard/IME and Retina acceptance remain open. It is independent
of accessibility projection and the existing winit adapter.

Related since 2026-12-22 (both proposed): [ADR 0024](0024-design-adapters.md)
says what a design adapter may ask of a native window, such as a material, and
how the result is reported, and the [amendment to ADR
0022](0022-application-core.md#amendment-of-2026-12-22) adds the platform
methods that carry it. This record still decides who owns the AppKit views,
their lifetimes and the presentation surface.

## Context

Mikui needs explicit application/window ownership, host-loop embedding,
native chrome/materials, stable live resize, and focus-owned text input.
The existing dependency-free `mikui-native` bridge implements menus/tray;
`mikui-graphics` owns the current winit window and renderer shell. These are
useful seams, not an existing AppKit window/input backend.

The workspace requirement `winit = "0.30.12"` resolves to **0.30.13** in
`Cargo.lock`. Targeted offline dependency inspection on both macOS targets
separates winit's `objc2` 0.5.2 from WGPU 30.0.1's Metal-side `objc2` 0.6.4.
Removing the former does not remove the latter.

Public upstream evidence checked on 2026-12-12:

- [0.30.13 notes](https://github.com/rust-windowing/winit/releases/tag/v0.30.13)
  include a Pinyin selected-range crash fix already present in the lockfile.
- [0.31 beta.3](https://github.com/rust-windowing/winit/releases/tag/v0.31.0-beta.3)
  adds public visual-effect materials, changes the content-view hierarchy
  while retaining the raw handle, and fixes Unicode preedit offsets,
  disabling IME, and obsolete deferred resizes.
- [beta.4](https://github.com/rust-windowing/winit/releases/tag/v0.31.0-beta.4)
  fixes click-out/disable composition handling and changes preedit/commit
  ordering; [beta.5](https://github.com/rust-windowing/winit/releases/tag/v0.31.0-beta.5)
  adds external event-loop providers and fixes Character Viewer commits.
  These warrant a controlled upgrade experiment before carrying workarounds.
- The [beta.5 AppKit manifest](https://github.com/rust-windowing/winit/blob/v0.31.0-beta.5/winit-appkit/Cargo.toml)
  still depends on `objc2`. Neither that upgrade nor extension-only FFI
  satisfies #676's windowing dependency goal.

## Decision

Propose a Mikui-owned, opt-in AppKit window/input backend behind a
renderer-independent native interface. Build on `mikui-native`'s narrow
FFI conventions, after an architecture-specific ABI/ownership audit.
Keep the existing winit adapter and public entry points as compatibility
paths until the [design and gates](../design/native-windowing-676.md) pass.

Put portable input/session vocabulary in `mikui-core`, native lifecycle
and platform implementations in `mikui-native`, and surface/device/frame
management in `mikui-graphics`. The native contract exposes neither winit nor
WGPU types. Raw handles are a separate lifetime-bound interoperability seam.
AppKit owns its view hierarchy; the renderer owns its presentation layer.
Do not require replacing the Metal renderer to land windowing.

Require session provenance before input is queued. A Wayland adapter must
retain text-input-v3 batch serials and their enable/disable session mapping;
labeling a window-level event with current focus is insufficient. Both
[0.30.13](https://github.com/rust-windowing/winit/blob/v0.30.13/src/platform_impl/linux/wayland/seat/text_input/mod.rs)
and [beta.5](https://github.com/rust-windowing/winit/blob/v0.31.0-beta.5/winit-wayland/src/seat/text_input/mod.rs)
discard the `Done` serial. Upgrading alone does not establish this fence.

## Consequences

Mikui can control host coexistence and the windowing dependency boundary,
but takes responsibility for unsafe ABI, AppKit reentrancy, lifetime,
text-input, and OS-version maintenance. Start with a small independent
prototype; do not refactor the regression-sensitive production shell or
in-flight input work as part of this design pass. Promotion requires real
Apple Silicon and Intel evidence, renderer teardown proof, and unchanged
fallback behavior. This record supplies no runtime acceptance evidence.

## Alternatives considered

| Option | Dependency goal | Compatibility and maintenance | Disposition |
| --- | --- | --- | --- |
| Keep locked 0.30.13; add extensions | Fails: windowing keeps `objc2` | Lowest churn; existing winit handles; cannot restore discarded protocol provenance after delivery | Baseline and rollback |
| Pin 0.31.0-beta.5 in an isolated experiment | Fails alone | Public materials and input/resize fixes reduce local patches; event/input APIs and view hierarchy require migration tests; prerelease churn | Evaluate before duplicating fixes; no lockfile change here |
| Fork winit and replace macOS bindings with narrow FFI | Can pass only after all transitive windowing paths are removed | Retains winit-facing handles/API; replaces binding-dependent application, view, input and dispatch code, requiring recurring rebases and ABI review | Reserve for demonstrated native-interface compatibility failure; extension-only fork is insufficient |
| Mikui-owned AppKit backend | Can pass with target-isolated winit fallback | Stable Mikui interface and direct host ownership; largest native correctness burden, smaller intentionally supported surface | Preferred prototype, gated before adoption |
