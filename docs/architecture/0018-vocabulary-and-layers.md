# ADR 0018 — Vocabulary and layers: elements, headless, components

## Status

Proposed, 2026-12-18. Records the vocabulary and layering decided on
2026-12-17, with the maintainer's changes of 2026-12-18. Revised 2026-12-19
after the maintainer's review ([issue #1218](https://github.com/mikbry/ui/issues/1218)).
The open question of that revision was settled by the maintainer on
2026-12-19: renderers implement elements only (see "Renderers implement
elements only" below). Awaiting the maintainer's confirmation.

## Context

The code, the ADRs and the reports used several words for one thing.
"Primitive" meant a node kind, a draw item and a shadcn/ui component. "Back
end" meant a renderer and a GPU API. "Host" meant a window system, a surface
and the application that embeds mikui. Reviews argued about scope because two
people used the same word for different things.

The layer of state machines without rendering was sometimes called the "base".
That word collides with Base UI, the headless library shadcn/ui now uses by
default, and the code already calls the layer `headless`.

## Decision

Use the following terms, and only in these senses.

| Term | Meaning | Replaces |
|---|---|---|
| Element | a node kind that every renderer implements (view, text, button, image and so on) | "typed node kind"; "primitive" in some notes |
| Headless | state machines and semantics, with no rendering | "base"; "headless layer" |
| Component | an entry with headless state, named parts and a recipe, which a renderer shows | "primitive" when speaking of shadcn/ui |
| Part | a named piece of a component's anatomy (for a card: root, header, title, content, footer). Parts are named in `mikui-core`, with no style | |
| Recipe | per part, variant and state, the style values built from tokens. One style function per component, in `mikui-style`, returns a plain style struct | |
| Tree component | a component that lowers into the shared tree | |
| Renderer-owned component | a component that exists as a separate type per renderer | "host-owned component"; "stand-alone" |
| Block | a composition of several components that forms one section of a screen (a login form, a dashboard, a settings page), as shadcn/ui and other libraries use the word. None exist yet | |
| Registry | the data list of components, and later blocks, from which the catalogue, the checks and the parity index are generated. [ADR 0021](0021-catalogue-registry.md) defines its fields | "catalogue" for the list itself |
| Catalogue | the showcase application that shows the registry's entries on the three renderers | "catalogue" for the shadcn/ui index |
| Renderer | a projection family that implements the elements: Web, Console and Graphics today; a renderer of native controls would be a fourth (see "Renderers implement elements only") | "back end" |
| Backend | what a renderer outputs through. Web: the DOM today, server HTML later. Console: an ANSI terminal, through `crossterm`. Graphics: wgpu today; Metal, D3D12, Vulkan, PDF or PNG later | "back end" (two words) |
| Primitive | an item of a scene in the Graphics renderer: a draw item (quad, glyph, path and so on) or a change of render state that later items depend on (clip, transform) | "scene primitive" |
| Scene | the ordered primitives of one frame of one window, or of one offscreen target, in the Graphics renderer | "display list" |
| Application | one per process, and one per mount on a browser page; owns the windows, the event loop and the renderer state they share | |
| Window | one surface with its own tree and its own per-window renderer state. A terminal is an application with one window; on a browser page, each mount is an application with one window, the element it mounts into | |
| Platform | the implementation of the platform trait for one environment: AppKit, winit, Windows, a browser page, a terminal | "host" |
| Surface | where a backend presents: a window's drawable, a web canvas, an overlay in another application | "host" |

"Host" is not a term. In prose, say "environment" for what a platform targets.
Primitive and scene belong to the Graphics renderer only; Web and Console have
no scene. Application, window and platform are defined in detail by
[ADR 0022](0022-application-core.md).

The three renderers are `mikui-web`, `mikui-console` and `mikui-graphics`,
which turns the tree into a scene of primitives.

There are three layers: elements, headless, components.

**Headless components.** `mikui-core` holds the headless component: its state,
events, keyboard handling, focus, accessibility semantics and the named parts
of its anatomy. Core stays colourless: it holds no colour and no size taken
from a theme. The component's recipe lives in `mikui-style`
(`crates/style`), next to the colour tokens: one style function per component
that returns a plain style struct. The component lowers into headless state,
which holds no style, and into elements, which carry the style values of its
recipe; each renderer shows those elements: Web as CSS, Graphics as primitives, Console as cells.
Renderers do not re-decide colours or sizes, and no renderer realizes a
component itself (see "Renderers implement elements only" below).

| Part of a component | Defined in | What it holds |
|---|---|---|
| Headless state | `mikui-core` | the state machine and its transitions |
| Events, keyboard, focus | `mikui-core` | what the component reacts to, and how focus moves through it |
| Accessibility semantics | `mikui-core` | role, name and actions of the component and its parts |
| Named parts | `mikui-core` | the anatomy: the parts, with no style |
| Recipe and tokens | `mikui-style` | style values per part, variant and state, built from tokens |
| Rendering of its elements | each renderer: `mikui-web` (CSS), `mikui-graphics` (primitives), `mikui-console` (cells) | how the elements the component lowers into, with its recipe's style values, are shown |
| Registry entry | the registry ([ADR 0021](0021-catalogue-registry.md)) | the name of the component, its parts and its recipe |

### Renderers implement elements only

Decided by the maintainer on 2026-12-19. **Renderers implement elements only;
no renderer realizes a component.** A component lowers into elements and
headless state, so a renderer never needs to know a component by name. A
component that needs something no element offers is promoted to an element by
the process in [ADR 0015](0015-component-promotion-process.md); it does not
become a renderer-owned component.

Two consequences:

1. **What the operating system draws is a platform service, not a
   component.** The system tray, the menu bar, file dialogs, alerts,
   notifications and the share sheet are methods of the platform trait
   ([ADR 0022](0022-application-core.md)). A platform that cannot offer one
   returns "not supported", and the application decides what to do instead.
2. **A UI built from real native controls is a fourth renderer.** A renderer
   that shows the tree with, for example, AppKit views implements the same
   elements with those controls. It needs no exception to the rule.

Where each term lives in the code today:

- Elements are the typed `NodeKind` variants in `crates/runtime/src/tree.rs`:
  eleven besides `Root` and `Custom` (`View`, `Text`, `Button`, `Card`,
  `TextField`, `Image`, `ScrollArea`, `Table`, `TableSection`, `TableRow`,
  `TableCell`).
- Headless state machines are in `crates/core/src/headless/`.
- Primitives are the `Primitive` enum, and the scene is `Scene`, both in
  `crates/graphics/src/types.rs`.

## Consequences

- Today some components reach renderers through the untyped `Custom` node and
  are known to each renderer by type name (for example in
  `crates/console/src/components.rs`). Because renderers implement elements
  only, that by-name knowledge has to go, component by component: each either
  lowers into existing elements and headless state, or is promoted to an
  element by the process in [ADR 0015](0015-component-promotion-process.md).
  Until a component has moved, its by-name dispatch stays as it is; no new
  one is added.
- Primitives and the scene are planned to move into their own crate,
  `mikui-primitives`, built on `mikui-vector2d` with no GPU dependency. The
  wgpu drawing code later becomes a backend crate named `mikui-wgpu`. Neither
  crate exists yet; the code is in `mikui-graphics` today.
- Older ADRs, reports, issues and commit messages keep their own wording. This
  ADR is the key for reading them: where an older text says "primitive" for a
  node kind or a shadcn/ui component, read "element" or "component"; where it
  says "back end" for a renderer, read "renderer"; where it says "base", read
  "headless"; where it says "host", read "platform", "surface" or
  "environment" as the sentence requires. Older ADRs are not edited.
- Costs: prose is renamed over time as files are touched, and contributors must
  learn the distinction between an element and a component, and between a
  renderer and a backend.

## Alternatives considered

**Keep the existing mixed wording.** Rejected: the same word meant three
things, and reviews argued about scope because of it. The cost of a shared
vocabulary is small next to the repeated cost of that confusion.

**Call the middle layer "base".** Rejected: it reads as Base UI, a separate
library that shadcn/ui builds on, and the code already names the layer
`headless`.

**Let each renderer implement components directly.** Rejected by the
maintainer on 2026-12-19. For: a renderer can use what its backend does best.
Against: every component is then written three times and the renderers drift
apart, which is what the `Custom` by-name dispatch shows today; restricting
renderers to a small set of elements keeps the cost of a new component at one
implementation. What a backend does best stays reachable: pieces the
operating system draws are platform services, and a UI of native controls is
a renderer of its own.
