# ADR 0018 — Vocabulary and layers: elements, headless, components

## Status

Proposed, 2026-12-18. Records the vocabulary and layering decided on
2026-12-17, with the maintainer's changes of 2026-12-18. Revised 2026-12-19
after the maintainer's review ([issue #1218](https://github.com/mikbry/ui/issues/1218));
awaiting the maintainer's confirmation of the terms and of the open question
below.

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
| Renderer | one of three projection families: Web, Console, Graphics | "back end" |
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
that returns a plain style struct. Each renderer realizes the component from
its headless state and its recipe: Web as CSS, Graphics as primitives, Console
as cells. Renderers do not re-decide colours or sizes.

| Part of a component | Defined in | What it holds |
|---|---|---|
| Headless state | `mikui-core` | the state machine and its transitions |
| Events, keyboard, focus | `mikui-core` | what the component reacts to, and how focus moves through it |
| Accessibility semantics | `mikui-core` | role, name and actions of the component and its parts |
| Named parts | `mikui-core` | the anatomy: the parts, with no style |
| Recipe and tokens | `mikui-style` | style values per part, variant and state, built from tokens |
| Realization | each renderer: `mikui-web` (CSS), `mikui-graphics` (primitives), `mikui-console` (cells) | how the state and the recipe are shown |
| Registry entry | the registry ([ADR 0021](0021-catalogue-registry.md)) | the name of the component, its parts and its recipe |

### Open question: may a renderer realize a component itself?

Open, for the maintainer. Two options:

1. **Lowering into elements only.** A component lowers into elements and
   headless state, and a renderer implements elements only, so it never needs
   to know a component by name.
2. **A renderer realizes a component itself,** from its headless state and its
   recipe, instead of lowering it into elements.

The final wording of the rule "renderers implement elements only" waits for the
maintainer's answer. Until then the existing by-name dispatch stays as it is,
and a new component enters as a tree component, not as a renderer-owned
component ([CONTRIBUTING.md](../../CONTRIBUTING.md), rule 3).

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
  `crates/console/src/components.rs`). What happens to that by-name dispatch
  follows the open question. If renderers implement elements only, the
  by-name knowledge has to go, component by component: each either lowers into
  existing elements and headless state, or is promoted to an element by the
  process in [ADR 0015](0015-component-promotion-process.md). If a renderer may
  realize a component itself, the by-name dispatch stays for those components,
  and it reads the headless state and the recipe instead of its own colours and
  sizes.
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

**Let each renderer implement components directly.** Open, see the open
question above. For: a renderer can use what its backend does best. Against:
every component is then written three times and the renderers drift apart,
which is what the `Custom` by-name dispatch shows today; restricting renderers
to a small set of elements keeps the cost of a new component at one
implementation. Sharing the headless state and the recipe limits that drift
under either answer.
