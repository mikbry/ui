# ADR 0018 — Vocabulary and layers: elements, base, components

## Status

Proposed, 2026-12-18. Records the vocabulary and layering decided on
2026-12-17; awaiting the maintainer's confirmation of the terms.

## Context

The code, the ADRs and the reports used several words for one thing. "Primitive"
meant a node kind, a draw item and a shadcn/ui component. "Back end" meant a
renderer and a GPU API. "Host" and "surface" were used interchangeably. Reviews
argued about scope because two people used the same word for different things.

The first three terms below (element, primitive, component) follow the usage of
GPUI, the UI framework of the Zed editor.

## Decision

Use the following terms, and only in these senses.

| Term | Meaning | Replaces |
|---|---|---|
| Element | a node kind that every renderer implements (view, text, button, image and so on) | "typed node kind"; "primitive" in some notes |
| Primitive | a draw item (quad, glyph, path and so on) | "scene primitive" |
| Component | a catalogue entry, composed from elements and the base | "primitive" when speaking of shadcn/ui |
| Base | headless state machines and semantics, with no rendering | "headless layer" |
| Scene | the ordered primitives of one frame of one window | "display list" |
| Catalogue | the set of components, and the application that shows them | |
| Renderer | one of three projection families: Web, Console, Graphics | "back end" |
| Back end | what draws a scene: wgpu today; Metal, D3D12, Vulkan, PDF or PNG later | |
| Surface (or host) | where a back end presents: a winit window, an AppKit window, a web canvas, a HUD overlay in a host application | "host" alone |
| Tree component | a component that lowers into the shared tree | |
| Host-owned component | a component that exists as a separate type per renderer | "stand-alone" |

The three renderers are `mikui-web` (DOM today, server HTML later),
`mikui-console`, and `mikui-graphics`, which turns the tree into a scene of
primitives.

There are three layers: elements, base, components. **Renderers implement
elements only.** Components are built from elements and the base, so a renderer
never needs to know a component by name.

Where each term lives in the code today:

- Elements are the typed `NodeKind` variants in `crates/runtime/src/tree.rs`:
  eleven besides `Root` and `Custom` (`View`, `Text`, `Button`, `Card`,
  `TextField`, `Image`, `ScrollArea`, `Table`, `TableSection`, `TableRow`,
  `TableCell`).
- Primitives are the `Primitive` enum, and the scene is `Scene`, both in
  `crates/graphics/src/types.rs`.
- The base is `crates/core/src/headless/`.

## Consequences

- Today some components reach renderers through the untyped `Custom` node and
  are known to each renderer by type name (for example in
  `crates/console/src/components.rs`). Under this rule that by-name knowledge
  has to go, component by component: each either lowers into existing elements
  and the base, or is promoted to an element by the process in
  [ADR 0015](0015-component-promotion-process.md).
- Primitives and the scene are planned to move into their own crate,
  `mikui-primitives`, built on `mikui-vector2d` with no GPU dependency. The
  wgpu drawing code later becomes a back-end crate named `mikui-wgpu`. Neither
  crate exists yet; the code is in `mikui-graphics` today.
- Older ADRs, reports, issues and commit messages keep their own wording. This
  ADR is the key for reading them: where an older text says "primitive" for a
  node kind or a shadcn/ui component, read "element" or "component"; where it
  says "back end" for a renderer, read "renderer". Older ADRs are not edited.
- Costs: prose is renamed over time as files are touched, and contributors must
  learn the distinction between an element and a component.

## Alternatives considered

**Keep the existing mixed wording.** Rejected: the same word meant three
things, and reviews argued about scope because of it. The cost of a shared
vocabulary is small next to the repeated cost of that confusion.

**Let each renderer implement components directly.** Rejected: every component
is then written three times and the renderers drift apart, which is what the
`Custom` by-name dispatch shows today. Restricting renderers to a small set of
elements keeps the cost of a new component at one implementation.
