# ADR 0018 — Vocabulary and layers: elements, headless, components

## Status

Proposed, 2026-12-18. Records the vocabulary and layering decided on
2026-12-17, with the maintainer's changes of 2026-12-18. Revised 2026-12-19
after the maintainer's review ([issue
#1218](https://github.com/mikbry/ui/issues/1218)). The open question of that
revision was settled by the maintainer on 2026-12-19: renderers implement
elements only (see "Renderers implement elements only" below). Revised
2026-12-22 for the component layers of [ADR 0023](0023-component-ownership.md)
([issue #1284](https://github.com/mikbry/ui/issues/1284)): Basic, Kit, design
system and design adapter are defined, and a recipe belongs to Kit. Awaiting
the maintainer's confirmation.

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
| Component | a control or a composition with headless state and named parts, built by Basic or by Kit and lowered into elements | "primitive" when speaking of shadcn/ui |
| Part | a named piece of a component's anatomy (for a card: root, header, title, content, footer). Parts are named in `mikui-core`, with no style | |
| Basic | the layer of usable, unstyled controls: it composes a component's parts over its headless state and lowers them into elements. The crate is `mikui-basic` | |
| Kit | the shadcn/ui design system: its component API, its variants and its recipes, built on Basic. The crate is `mikui-kit` | |
| Design system | what is selected to build components: Kit, the default, or Basic, which is the unstyled choice | |
| Recipe | the concrete presentation of one component in a design system: the style values per part, variant and state, built from tokens. The shadcn/ui recipes belong to Kit. A page composed from several components is a pattern, not a recipe | "recipe" for a composed example page |
| Design adapter | a set of rules applied over the selected design system before lowering ([ADR 0024](0024-design-adapters.md)). It is neither a design system nor a renderer. A GPU adapter, the winit adapter and an accessibility adapter are unrelated | |
| Tree component | a component that lowers into the shared tree | |
| Renderer-owned component | a component that exists as a separate type per renderer | "host-owned component"; "stand-alone" |
| Block | a composition of several components that forms one section of a screen (a login form, a dashboard, a settings page), as shadcn/ui and other libraries use the word. None exist yet | |
| Registry | the data list of components and patterns, and later blocks, from which the catalogue, the checks and the parity index are generated. [ADR 0021](0021-catalogue-registry.md) defines its fields | "catalogue" for the list itself |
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

There are three layers: elements, headless, components. The components layer
has two parts, Basic and Kit on top of it. Headless is pure behaviour and shows
nothing; Basic is renderable and unstyled; Kit is styled as shadcn/ui.

**Who builds a component.** `mikui-core` holds its headless side: state,
events, keyboard handling, focus, accessibility semantics and the named parts
of its anatomy. Core stays colourless: it holds no colour and no size taken
from a theme. `mikui-basic` composes the parts and lowers them into elements.
`mikui-kit` adds the shadcn/ui component API and the recipes. `mikui-style`
holds the values they share, such as colour tokens, typography, radii and
shadow layers, and no component's recipe. The elements carry the resolved style
values, and each renderer shows them: Web as CSS, Graphics as primitives,
Console as cells. Renderers do not re-decide colours or sizes, and no renderer
realizes a component itself (see "Renderers implement elements only" below).

| Part of a component | Defined in | What it holds |
|---|---|---|
| Headless state | `mikui-core` | the state machine and its transitions |
| Events, keyboard, focus | `mikui-core` | what the component reacts to, and how focus moves through it |
| Accessibility semantics | `mikui-core` | role, name and actions of the component and its parts |
| Named parts | `mikui-core` | the anatomy: the parts, with no style |
| Composition and lowering | `mikui-basic` | the unstyled control, its wiring, and its parts as elements |
| Shared style values | `mikui-style` | tokens and neutral value types |
| Recipe and variants | `mikui-kit` | the shadcn/ui style values per part, variant and state, built from tokens |
| Rules over the design | a design adapter, such as `mikui-apple` | preferences and bounds, never a component |
| Rendering of its elements | each renderer: `mikui-web` (CSS), `mikui-graphics` (primitives), `mikui-console` (cells) | how the elements, with their style values, are shown |
| Registry entry | the registry ([ADR 0021](0021-catalogue-registry.md)) | the component's name, parts, implementations and references |

[ADR 0023](0023-component-ownership.md) has the full ownership table by crate,
the dependency graph, the selection of a design system and the migration.

### Transitional paths today

`mikui-basic`, `mikui-kit` and `mikui-apple` do not exist yet. Until a
component has moved, the code differs from the table above in these ways. A
component added before those crates exist still takes the first two paths, but
adds no branded method and no by-name dispatch.

- Component builders live in `crates/core/src/components/`, which composes the
  parts and lowers them.
- The shadcn/ui recipes are functions in `crates/style/src/`. Core's builders
  and the Graphics and Web renderers call them, so Core depends on
  `mikui-style`.
- Four builders have a method named after a shadcn/ui style: `.nova()` on
  Badge, Checkbox and Command, `.rhea()` on the conversation bubble.
- `ButtonVariant`, which holds shadcn/ui's variant names, is part of the
  `Button` element.
- Some components reach renderers through the untyped `Custom` node and are
  known there by type name (see Consequences).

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
  twelve besides `Root` and `Custom` (`View`, `Text`, `Button`, `Card`,
  `TextField`, `Image`, `Icon`, `ScrollArea`, `Table`, `TableSection`,
  `TableRow`, `TableCell`).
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
- Primitives and the scene stay in `mikui-graphics`, as its scene module, and
  each backend becomes a crate on top of it, starting with wgpu ([ADR
  0020](0020-primitives-api.md), proposed). No separate primitives crate is
  planned any more.
- Older ADRs, reports, issues and commit messages keep their own wording. This
  ADR is the key for reading them: where an older text says "primitive" for a
  node kind or a shadcn/ui component, read "element" or "component"; where it
  says "back end" for a renderer, read "renderer"; where it says "base", read
  "headless"; where it says "host", read "platform", "surface" or "environment"
  as the sentence requires. Older ADRs keep their text. When a newer record
  changes one, it gets a status note or a linked amendment that points to the
  newer record, not a rewrite.
- Costs: prose is renamed over time as files are touched, and contributors must
  learn the distinctions between an element and a component, between Basic and
  Kit, and between a renderer and a backend.

## Alternatives considered

**Keep the existing mixed wording.** Rejected: the same word meant three
things, and reviews argued about scope because of it. The cost of a shared
vocabulary is small next to the repeated cost of that confusion.

**Call the middle layer "base".** Rejected: it reads as Base UI, a separate
library that shadcn/ui builds on, and the code already names the layer
`headless`. Basic is a different layer, the unstyled controls above headless.

**Keep each recipe as a function in `mikui-style`**, as this ADR first said.
Rejected on 2026-12-21, for the reasons in ADR 0023's alternatives.

**Let each renderer implement components directly.** Rejected by the
maintainer on 2026-12-19. For: a renderer can use what its backend does best.
Against: every component is then written three times and the renderers drift
apart, which is what the `Custom` by-name dispatch shows today; restricting
renderers to a small set of elements keeps the cost of a new component at one
implementation. What a backend does best stays reachable: pieces the
operating system draws are platform services, and a UI of native controls is
a renderer of its own.
