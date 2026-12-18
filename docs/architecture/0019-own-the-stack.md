# ADR 0019 — Own the stack: the rule and its exceptions

## Status

Proposed, 2026-12-18. Records the maintainer's rule of 2026-05-21 and the
exceptions that exist on 2026-12-18; the scope of the rule and the
classification of the other dependencies are proposed and await the
maintainer's confirmation.

## Context

On 2026-05-21 the maintainer set the rule: do not use external crates; write
the stack. [ADR 0002](0002-mkui-text-own-the-stack.md) applied it to text. The
layout engine ([ADR 0014](0014-mkui-layout-backend-neutral-flex-engine.md)),
the accessibility tree
([ADR 0016](0016-backend-neutral-accessibility-tree.md)) and the AppKit layer
([ADR 0017](0017-macos-native-windowing-and-input.md)) follow it. Static CFF
decoding replaced a third-party font parser
([#1152](https://github.com/mikbry/ui/issues/1152)), and an owned OpenType
shaper was added ([#1154](https://github.com/mikbry/ui/issues/1154)).

The rule has also bent in places with no record outside ADR 0002: HarfRust
shaping, AccessKit in the Windows accessibility adapter, and `crossterm` in
the Console renderer. Localisation will need locale data, which is a fourth
case. Audits have proposed adopting third-party layout, text and accessibility
libraries. This ADR records why not, and where the line is.

## Decision

### 1. The rule

mikui owns its stack: text, layout, styling, scene and primitives, the
accessibility model, input routing, component behaviour, and the platform
layers it can write against an operating-system or browser API. A new
external dependency in a library crate needs either an entry in this ADR (an
exception, with a reason and an exit) or a place in one of the groups of
point 4. Adding one without that is a review finding.

### 2. Scope (proposed)

The rule applies to the library crates under `crates/`. Examples, test-only
dependencies (dev-dependencies) and build tooling are outside it, except that
a test-only oracle must not become a runtime dependency. Examples use other
crates: one embedding demo uses a game engine (`bevy`, optional), and a
gamepad example uses `gilrs` (optional). They are not covered.

### 3. The four exceptions

#### HarfRust

- **What.** `harfrust`, pinned `=0.16.2`, with `default-features = false` and
  the `std` feature. Optional dependency of `mikui-text`, enabled by the
  `opentype-shaping` feature, which `mikui-graphics/opentype-shaping`
  forwards. Off by default; no renderer enables it. All targets.
- **Why.** Complete OpenType shaping, used as the opt-in shaping path and as
  the comparison for the owned shaper. The owned shaper
  (`shaping::owned::shape_span`) covers Latin and Arabic directional spans:
  GSUB lookup types 1, 2, 4, 5 and 6, GPOS types 1, 2, 3, 4, 6, 7 and 8,
  static fonts only. It matches the checked-in HarfBuzz oracles on the pinned
  Lato and Amiri fonts. No `TextSystem`, planner or renderer calls it yet;
  HarfRust stays the provider on the opt-in path until a cutover is verified.
  Other scripts and font kinds have no owned shaping.
- **Boundary.** No HarfRust type escapes the adapter. The detail is in
  [ADR 0002](0002-mkui-text-own-the-stack.md): the permission is scoped to the
  opt-in `shaping::opentype` adapters, and the default text path never
  reaches it.
- **Exit.** The owned shaper reaches parity at the current entry points,
  not only on the span fixtures (`owned_vs_harfrust` already compares the
  two for Latin and Arabic, but tolerates some owned face refusals): the bidi
  planner and the retained paint path give the same result, including the
  whole-input retry on another face after a refusal, and the normal-entry
  right-to-left verification of the
  [shaping notes](../../crates/text/src/shaping/README.md) passes. Then the
  owned shaper becomes the implementation behind the `opentype-shaping`
  feature and the HarfRust dependency is removed. The feature itself stays,
  because it gates public modules (`shaping::opentype` in `mikui-text`, and
  modules of `mikui-graphics`); removing or renaming it would be a separate
  breaking change.

#### AccessKit

- **What.** `accesskit` `=0.24.1` and `accesskit_consumer` `=0.38.0`. Optional
  dependencies of `mikui-graphics`, in the Windows target table only, enabled
  by the `windows-accessibility` feature. They are used only in
  `crates/graphics/src/app/windows_accessibility/`; a search of `crates/` and
  `examples/` finds no other use.
- **Why.** The Windows UI Automation provider is large, and what it exposes
  must match what screen readers expect. AccessKit's schema and consumer give
  an existing, widely used mapping. The adapter has not yet been verified with
  a screen reader.
- **Boundary.** AccessKit types stay inside the Windows adapter. The shared
  model is mikui's own tree ([ADR 0016](0016-backend-neutral-accessibility-tree.md)),
  and the adapter maps from it. Other platforms do not use AccessKit.
- **Exit.** An owned UI Automation mapping fed from the ADR 0016 tree, once it
  passes the same Windows checks. Then the two crates are removed.

#### crossterm

- **What.** `crossterm` `0.28` (workspace requirement). Dependency of
  `mikui-console`, not optional, all targets, used throughout the Console
  renderer: terminal session set-up and tear-down, cursor and style commands,
  and key, mouse and resize events.
- **Why.** Raw mode, the alternate screen, input events and output differ
  across Unix terminals and the Windows console. `crossterm` hides those
  differences.
- **Boundary.** Today the boundary leaks. Public functions of `mikui-console`
  take crossterm types: `KeyEvent` in `ConsoleSidebar::key`
  (`crates/console/src/sidebar.rs`), `ConsoleCalendar::key`, and the carousel
  and navigation menu; `KeyCode` in the sheet's `key` and in
  `overlay::to_core_key`. The crate does not re-export `crossterm`. New public API
  should take mikui's own input types instead, and the existing signatures
  should move to them. This ADR changes no code.
- **Exit.** An owned terminal layer: ANSI output plus a raw-mode and input
  layer per operating system, once the Console renderer's terminal needs are
  fixed and covered by tests. Until then `crossterm` stays, and the leak
  above is the first thing to close.

#### Locale data

- **What.** No dependency today, and no locale type or formatting trait
  exists in any crate (a search of `crates/*/src` finds only doc comments
  saying the calendar is independent of locale). Planned shape: a formatting
  trait in the core (dates, numbers, plurals) with an English implementation,
  and real locale data in an optional crate.
- **Why.** The data is Unicode CLDR, which is large and updated regularly.
  Writing it by hand is not ownership but copying.
- **Boundary.** The trait. Components depend on the trait, never on a data
  provider.
- **Exit.** None planned for the data itself. The trait lets the provider be
  replaced, for example by tables generated from CLDR by an owned tool. The
  provider is not chosen.

### 4. Other external dependencies (proposed classification)

The table classifies the other external dependencies found in the manifests of
the library crates. It is proposed and awaits the maintainer.

| Group | Crates (library crates, as found) | Reason | Exit |
|---|---|---|---|
| GPU and windowing | `wgpu` 30.0.1 (`mikui-graphics`, `mikui-vector2d-wgpu`; optional in `mikui-web` behind `webgpu`); `bytemuck` 1.25.0 (same two); `winit` 0.30.12 (`mikui-graphics`, optional, non-wasm, feature `winit`); `pollster` 0.4.0 (`mikui-graphics`, optional except on macOS, features `winit` and `offscreen`); `objc2-quartz-core` 0.3.2 (`mikui-graphics`, macOS, optional, pulled in by the `winit` feature) | The GPU API and the cross-platform window layer are the platform interface. [ADR 0017](0017-macos-native-windowing-and-input.md) already replaces winit on macOS with an owned AppKit layer: `mikui` selects `appkit-host` there, and `winit` remains an opt-in route. | `winit` and `objc2-quartz-core`: on macOS the owned AppKit layer already makes them optional. Elsewhere [ADR 0022](0022-application-core.md) ports the winit loop onto the platform trait and keeps it as the Windows and Linux platform; `winit` is removed only when owned platforms replace it on every operating system that still uses it, which no ADR plans yet. `wgpu` stays as the Graphics renderer's GPU interface (the backend of [ADR 0018](0018-vocabulary-and-layers.md)), not replaced. `bytemuck` stays with `wgpu`: it packs vertex and uniform data into GPU buffers; exit, hand-written byte packing, if it ever costs anything. `pollster` blocks on `wgpu`'s asynchronous adapter and device requests (the windowed renderer's start-up and the offscreen renderer use it); exit, an owned minimal executor, if it ever costs anything. |
| Browser bindings | `wasm-bindgen` 0.2 (`mikui-web`; `mikui-core` on wasm32; optional in `mikui`); `web-sys` 0.3 (`mikui-web`; optional in `mikui`); `js-sys` 0.3 and `wasm-bindgen-futures` 0.4 (`mikui-web`); `console_error_panic_hook` 0.1 (`mikui-web`, optional) | The only way Rust compiled to WebAssembly reaches the browser API. | None. |
| Operating-system bindings | `windows` and `windows-core` `=0.62.2` (`mikui-graphics`, Windows, optional, feature `windows-accessibility`); `libc` 0.2 (`mikui-c`) | Bindings to the system API, not functionality. | None. |
| Language bindings | `pyo3` 0.29.0 (`mikui-py`); `cbindgen` 0.29.2 (`mikui-c`, build); `pyo3-build-config` 0.29.0 (`mikui-py`, build) | The Python and C bindings. | None. |
| Formats | `png` 0.17.16 and `image-webp` 0.2 (`mikui-core`): image decoding for the Image component. `roxmltree` 0.21 (`mikui-vector2d-svg`): XML tokenising for the sanitised SVG subset; value parsing is owned, and `svgtypes` and `usvg` are banned in `deny.toml`. `serde` 1.0 (`mikui-runtime`; optional in `mikui-core`) and `serde_json` 1.0 (`mikui-runtime`, `mikui-core`, `mikui-layout`, `mikui-console`, `mikui-graphics`, `mikui-web`): serialisation, and the JSON props of the untyped extension node | Standard formats whose decoders are long and security-sensitive. | `png` and `image-webp`: replace by owned decoders for the subset the Image component accepts, if the decoders are ever a cost. `roxmltree`: none planned. `serde`, `serde_json`: none planned; revisit if the snapshot and props formats are narrowed. |
| Errors | `thiserror` 1.0 (`mikui-text`, `mikui-core`, `mikui-console`, `mikui-web`, `mikui-vector2d`, `mikui-vector2d-svg`) | The exception already recorded in ADR 0002: typed errors, no functionality. | Hand-written `Display` and `Error` implementations, if it ever costs anything. |
| Test-only | `ttf-parser` 0.25 (`mikui-text`, independent oracle for the text tests); `wasm-bindgen-test` 0.3 (`mikui-web`); `toml` 0.9 (`mikui-py`) | Outside the rule (point 2). | Not applicable. |

### 5. How the rule is checked

`deny.toml` `[bans]` already bans `svgtypes` and `usvg`. Reviews check new
manifest entries against this ADR. An automated check of the allowed list is
possible later; this ADR does not add one.

## Consequences

- More code to write and maintain: shaping, accessibility adapters and a
  terminal layer are all on the list.
- Each exception is bounded so that it can be removed without touching public
  APIs. The `crossterm` exception does not meet that bar today, because its
  types appear in `mikui-console`'s public functions; closing that leak is the
  first step of its exit.
- Audits that propose third-party layout, text or accessibility libraries are
  answered by this ADR.
- A new dependency in a library crate needs this ADR amended, or a place in a
  group of point 4. The classification of point 4 changes only by amendment.

## Alternatives considered

**Adopt the common ecosystem crates for text, layout and accessibility.**
Rejected: it is against the maintainer's rule, the owned stacks already exist
and work, and ownership keeps the three renderers on one model instead of
three third-party models to reconcile.

**No exceptions at all.** Rejected: platform and browser bindings cannot be
written by a UI library, and locale data is data, not code. A rule with no
room for these would be broken the first day.

**Exceptions without exits.** Rejected: an exception without an exit becomes
permanent by default. Each exception above names what replaces it and the
condition for removal; the groups of point 4 that have no exit say so.
