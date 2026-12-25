# Architecture Decision Records

This directory tracks the load-bearing architectural decisions in mkui's
history. Each record (ADR) documents one decision: why it was made, what was
considered, and what the consequences are. New contributors and reviewers
should be able to understand the shape of the workspace by reading this index
and the records below.

## Index

- [ADR 0001 — `mkui-core` as the contract crate](0001-mkui-core-as-contract-crate.md)
  — A single, domain-free contract crate that every backend depends on; the
  dependency graph is strictly one-way from bindings down to `mkui-core`.
- [ADR 0002 — mikui owns the text pipeline](0002-mkui-text-own-the-stack.md)
  — Zero external text-stack dependencies; the bitmap prototype today, GPU
  outline rendering in future sprints, all owned in-tree.
- [ADR 0003 — `mkui-web` registry-based extension](0003-mkui-web-registry-based-extension.md)
  — A `TypeId`-keyed registry replaces the closed-set downcast, so downstream
  crates can register custom component renderers without patching `mkui-web`.
- [ADR 0004 — `mkui-wgpu` 2D HUD pipeline port](0004-mkui-wgpu-2d-hud-pipeline-port.md)
  — A bounded port of an upstream 2D HUD renderer (~600 lines) + a `winit`
  `ApplicationHandler` shell gives `mkui-wgpu` a working wgpu surface in one
  sprint.
- [ADR 0005 — `mkui-runtime` as the portable AppTree substrate](0005-mkui-runtime-portable-substrate.md)
  — A new `mkui-runtime` crate owns the arena-backed `AppTree`,
  generation-counter `NodeId` / `ActionId` handles, and the class parser
  every binding shares.
- [ADR 0006 — `mkui-wgpu` declarative bridge over `mkui-runtime::AppTree`](0006-wgpu-declarative-bridge.md)
  — `mkui-wgpu` walks the runtime tree into the existing tessellation
  pipeline; `WgpuRenderable` + `WgpuRendererRegistry` stay backend-local.
  The declarative `Mkui::new()?.child(...).run()` API is the documented
  primary path; `Mkui::with_scene` is a retained low-level raw-scene escape
  hatch (renderer tests, custom HUDs, headless tessellation demos, future
  direct-GPU experiments), not deprecated.
- [ADR 0007 — GPU resource ownership for wgpu text and `mkui-vector2d`](0007-gpu-resource-ownership-text-vector2d.md)
  — A strictly acyclic four-crate split: `mkui-text` and `mkui-vector2d` own
  the backend-neutral CPU contracts (font/outline, Slug encoding), while
  `mkui-vector2d-wgpu` and `mkui-wgpu` own the GPU resources and surface/frame
  lifecycle. Bitmap stays the v0.10.0 default; the `slug` feature is default-off.
- [ADR 0008 — Bitmap labels restricted to integer scales + device-pixel snap, not routed through Slug](0008-bitmap-vs-slug-labels.md)
  — Codex plan step 8's demo label stays on the bitmap lane; its two
  correctness gaps (non-integer scaling, unsnapped sub-pixel positions) are
  fixed instead, since the ratified reference-harness adapter has no way to
  verify a Slug-routed label at arbitrary font sizes.
- [ADR 0009 — Track the host's `wgpu` release; no skew window](0009-wgpu-version-skew-policy.md)
  — `mkui-wgpu` keeps its ordinary caret `wgpu` requirement in lockstep with
  the host ecosystem instead of widening it into a multi-release range; a
  host must overlap `mkui-wgpu`'s current `wgpu` requirement to unify
  dependency graphs, and each bump is a reviewed, documented PR like this
  one, not a permissive range that would silently break on either end.
- [ADR 0010 — `PlatformHost` trait for clipboard and native share](0010-platform-host-trait-for-clipboard-and-share.md)
  — A plain trait in `mkui-core`, with only a `NoopPlatformHost` default
  shipped; applications wire a real implementation by capturing it in a
  `Button::on_press` closure, with no new action-registry plumbing.
- [ADR 0011 — Input routing contract for embedding hosts](0011-input-routing-contract.md)
  — A standalone `InputRouter` reports `mkui_core::input::Routed`
  (consumed/ignored) per `winit::WindowEvent`: gesture-length pointer
  capture, a modal stack that gives Escape dialog precedence, a text-focus
  slot that swallows every other key, and corner-exact hit-testing.
- [ADR 0012 — Host-owned GPU and frame: `EmbeddedRenderer`](0012-host-owned-gpu-embedding.md)
  — `EmbeddedRenderer` borrows a host's `wgpu::Device` + target format
  (ADR 0007's borrowed-resources discipline, one layer up) and records its
  UI pass into the host's own command encoder and texture view — no
  instance/surface/window of its own, one submission per frame, no extra
  texture copy. Parallel to the winit-owned standalone shell, not a
  replacement for it.
- [ADR 0013 — mkui's goal and the shared-contract/three-backend bar](0013-mkui-goal-and-three-backend-bar.md)
  — The shadcn/ui catalogue, in Rust, on one shared contract; a component
  is done only when `mkui-core` has it and all three back ends render it.
  Host-shaped work splits three ways: mkui, a second-class `mkui-hud`
  crate, or the host itself. Appended 2026-11-19 (#290): the concrete
  `mkui-hud` boundary test, plus #230/#250/#262's dispositions.
- [ADR 0014 — `mkui-layout`: a backend-neutral flex layout engine over `AppTree`](0014-mkui-layout-backend-neutral-flex-engine.md)
  — A new crate, written from scratch (no external layout crate), consumes
  `AppTree` + `ResolvedStyle` directly and measures leaves through a
  caller-supplied callback instead of depending on `mkui-text`. Turns the
  Sprint 5 wgpu-local layout seam into the permanent, backend-neutral
  substrate; wiring `mkui-wgpu`'s walker to actually consume it is tracked
  separately (issue #287).
- [ADR 0015 — The component-promotion process, and Card as its second proof](0015-component-promotion-process.md)
  — The repeatable checklist for promoting a `mkui-wgpu`-only component
  into the shared `NodeKind` contract across all three back ends, worked
  through with `Card` (#270) and folding in `Button`'s `disabled` field
  (#245) as the first completed case. Includes the component status table
  and why Tooltip is next but not yet.
- [ADR 0016 — A backend-neutral accessibility tree over `AppTree`](0016-backend-neutral-accessibility-tree.md)
  — `mikui_runtime::semantics` owns role/name/action vocabulary; the new
  `mikui-a11y` crate pairs it with `mikui-layout`'s computed rects (and
  reuses its hidden/overlay omission rule) into a tree with derived focus
  order. The ARIA mapping ships wired into `mikui-web`'s real DOM
  elements; wgpu/native `AccessKit` (#605, blocked on #56) and console
  adapters are follow-ups (#68).

- [ADR 0017 — macOS-first native windowing and input](0017-macos-native-windowing-and-input.md)
  — Proposed native AppKit interface, separate renderer dependency boundary,
  winit upgrade/fork comparison, and migration gates for public #676.
- [ADR 0018 — Vocabulary and layers: elements, headless, components](0018-vocabulary-and-layers.md)
  — One term per concept (element, headless, component, Basic, Kit, recipe,
  design adapter, block, registry, renderer, backend, primitive, scene,
  application, window, platform, surface). Three layers: elements, headless,
  components. A component's headless state and named parts are in `mikui-core`
  (colourless); Basic builds the unstyled control and Kit adds the shadcn/ui
  recipe; the component lowers into elements. Renderers implement elements only and no renderer realizes a
  component; what the operating system draws is a platform service.
- [ADR 0019 — Own the stack: the rule and its exceptions](0019-own-the-stack.md)
  — mikui writes its stack; a new external dependency in a library crate
  needs either an exception with a reason and an exit, or a place in one of
  the dependency groups the ADR classifies (proposed, awaiting the
  maintainer). HarfRust and AccessKit are to be removed; `crossterm` is a
  temporary exception and locale data an exception.
- [ADR 0020 — Primitives API: the scene module of mikui-graphics, and backend crates](0020-primitives-api.md)
  — There is no `mikui-primitives` crate: primitives, `Scene` and the backend
  trait are the `scene` module of `mikui-graphics`, which has no GPU
  dependency. Each backend (wgpu first) is its own crate on top of it.
  `mikui-vector2d` becomes `mikui-vector` (no parsing), all SVG parsing moves to
  `mikui-svg`, and core takes parsed vector data (proposed, awaiting the
  maintainer).
- [ADR 0021 — Catalogue registry: the fields of an entry](0021-catalogue-registry.md)
  — One data registry replaces the hand-kept lists (catalogue entries,
  showcase recipes, parity table, parity targets). An entry names its parts,
  implementations, recipe, props, states, scenarios, preview, snippets,
  references and adapters; the pages, check inventory and parity index are
  generated from it, and results are kept apart (proposed, awaiting the
  maintainer).
- [ADR 0022 — Application core: application, window, platform](0022-application-core.md)
  — One application per process (per mount on a browser page) owns the
  event loop and the renderer state shared by its windows; each window owns
  its tree, focus and surface. A platform trait, implemented once per
  environment, replaces `PlatformHost`; `Application` and `Window` replace
  the public `Mikui`, `app()` and `run!`. Views, the retained tree and the
  scene are three registers; accessibility belongs to the platform
  (accepted). An amendment of 2026-12-22 adds the design system, adapters and
  platform capabilities (proposed, awaiting the maintainer).
- [ADR 0023 — Component ownership: Core, Style, Basic and Kit](0023-component-ownership.md)
  — `mikui-core` owns state and actions, a new `mikui-basic` builds unstyled
  controls, `mikui-style` holds shared values and no component recipes, and a
  new `mikui-kit` is shadcn/ui. The facade selects Kit by default and allows
  Basic from the application down to one component; renderers implement
  elements only (proposed, awaiting the maintainer).
- [ADR 0024 — Design adapters and system capabilities](0024-design-adapters.md)
  — an ordered set of design adapters applies rules over the selected design,
  with `mikui-apple` as the first, optional over Kit. Adapters ask and the
  platform fulfils and reports; none can override required accessibility
  (proposed, awaiting the maintainer).
- [ADR 0025 — Parity evidence and reference identity](0025-parity-evidence.md)
  — one registry links parts and scenarios to versioned reference families: Kit
  is judged against shadcn/ui, Basic against Base UI, headless behaviour
  against traces, with adapter and native evidence kept apart. A mounted
  example shows presence only, and no percentage spans unrelated references
  (proposed, awaiting the maintainer).
- [ADR 0026 — Application state, views and async work](0026-state-views-and-async.md)
  — a state has one owner (application or component) and is reached through a
  copyable handle that is passed on, with no lookup by type. A view runs again
  when a state it read changes; components in lists keep their state by key.
  Resources load data by themselves and, like tasks, stop with their owner; other threads send changes, and no async
  runtime is required. A trial decides how differences are found (proposed,
  awaiting the maintainer).

## Related pages

- [Settings of `Mikui` and their replacements](../application-settings.md)
  — what `Application` and `Window` offer for each setting of the deprecated
  `Mikui` types, and what they do not offer yet (ADR 0022).

## ADR format conventions

Each ADR is one file, one decision, one page.

### File naming

`NNNN-short-kebab-case-name.md` — four-digit zero-padded sequence number,
followed by a short hyphenated descriptor. Numbers are append-only; a
superseded ADR keeps its number and updates its Status field to point at
the superseding ADR.

### Section structure

Every ADR has these sections, in this order:

- **Status** — `Accepted`, `Proposed`, `Superseded by ADR NNNN`, or
  `Deprecated`. Include the sprint and date when the decision was made.
- **Context** — what forces the decision: the situation, the constraints,
  the prior state. No "Decision" content here.
- **Decision** — the call that was made, stated decisively. Imperative
  voice: "Replace the closed-set downcast with `WebRendererRegistry`",
  not "We could replace it…".
- **Consequences** — what changes as a result. Both the wins and the
  costs. A future maintainer reading the Consequences should know what
  they are signing up for.
- **Alternatives considered** — at least one rejected alternative, with
  a one-paragraph reason for rejection. This is the section that prevents
  the same conversation from being re-litigated next sprint.

### When to write an ADR

- A decision changes the shape of the dependency graph or a crate boundary.
- A decision commits to or rejects a substrate choice (rendering, text,
  layout, async, etc.).
- A decision is non-obvious from the code — a future maintainer reading the
  diff would ask "why was this chosen over X?".

If a change is a routine bug fix, refactor, or feature addition that does
not change architecture, it does not need an ADR. The commit message and PR
description are enough.

### When NOT to write an ADR

- Every PR. ADRs are reserved for architectural decisions, not changelog
  entries.
- Decisions still under active debate. Use a draft proposal or an issue
  thread; promote to an ADR once accepted.
- Implementation detail captured by the code itself (a struct's field
  ordering, a function's error type, a test's assertion shape).
