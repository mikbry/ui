# ADR 0023 — Component ownership: Core, Style, Basic and Kit

## Status

Proposed, 2026-12-22. Records the maintainer's decision of 2026-12-21 on who
owns what in a component ([issue
#1281](https://github.com/mikbry/ui/issues/1281)). Awaiting the maintainer's
confirmation.

## Context

[ADR 0018](0018-vocabulary-and-layers.md) names three layers (elements,
headless, components). As first written, it put a component's recipe in
`mikui-style` and did not separate a usable control from a design system.

Today the component builders are in `mikui-core` and lower to elements there.
Some lower into `NodeKind::Custom` and are then recognized by name. An
application cannot build without a design system's choices, and those of
shadcn/ui are spread over Style, Core and the renderers. [ADR
0022](0022-application-core.md) adds `Application` and `Window`, where a
selection can live.

## Decision

- `mikui-core` owns semantic state and actions.
- A new crate, `mikui-basic`, builds usable unstyled controls from those
  contracts and lowers their parts to elements.
- `mikui-style` provides shared presentation values, not component recipes.
- A new crate, `mikui-kit`, supplies the shadcn/ui design system: its component
  API and concrete recipes. **Kit is shadcn/ui.**
- The facade, `mikui`, selects Kit by default when Kit is compiled and allows
  Basic per application, window, subtree or component. A component keeps its
  logical identity when the choice changes.
- Renderers implement elements only, as in ADR 0018.

Basic and Kit divide what ADR 0018 calls the components layer. A Basic control
is a component without a recipe. Headless still means pure behaviour, with no
rendering; Basic is renderable, unstyled composition.

Neither `mikui-basic` nor `mikui-kit` exists in the code yet.

### Ownership

| Owner | Owns | Excludes |
|---|---|---|
| `mikui-core` | state transitions, typed actions, keyboard and focus rules, roles and names, semantic part ids, the lowering contracts over the element schema, neutral platform requests | colours and theme sizes, any design system's choices, concrete recipes, native handles |
| `mikui-style` | shared tokens and refinement types, colours (through `mikui-color`), lengths, typography, borders, radii, shadow layers, material intent, neutral resolved presentation values and override operations | named component recipes, operating-system calls, CSS output, GPU algorithms |
| `mikui-basic` | usable unstyled controls, typed props, the required part structure, stable identities, bindings, event wiring, structural layout, the default lowering to elements, public customization of parts | branded appearance, a second state machine, platform branches |
| `mikui-kit` | the shadcn/ui component builders, slots, variants, sizes, composed patterns, pinned palettes and default recipes | platform-specific design rules, native imports, reference code in production |
| `mikui-runtime` | the element schema and tree, node ownership, opaque attachments, invalidation | component names in new dispatch, design systems, platform decisions |
| `mikui-layout` | resolved layout inputs and geometry; it consumes Runtime contracts | component names in new dispatch, design systems, platform decisions |
| `mikui` (the facade) | public imports, feature forwarding, registration of the selected layers, per-application defaults | a second implementation of a component or recipe |
| Renderers (`mikui-web`, `mikui-console`, `mikui-graphics`) | showing elements; blend spaces, blur kernels, glyph coverage, conversion to CSS, pixels or cells | component names, recipes, variants |

The element contract has two halves. Runtime keeps the neutral schema it
stores: `NodeKind`, its payload types and the tree, as in
[ADR 0005](0005-mkui-runtime-portable-substrate.md). Core owns what sits on
top:
the lowering API and the semantics of a component's parts. The stored types do
not move to Core, because Runtime would then depend on Core.

A contract lives with its subject: a generic style value in Style, the contract
for customizing unstyled parts in Basic, shadcn/ui variants and recipes in Kit.
Runtime does not depend on Style, so it cannot name Style types: values that
reach a renderer through the tree travel as element values or opaque
attachments.

### Dependency graph

Today, from the Cargo manifests: normal dependencies on workspace crates, `?`
marking an optional one.

```text
mikui               -> core, graphics?, web?, console?
mikui-core          -> runtime, style, text, vector
mikui-runtime       -> vector
mikui-layout        -> runtime
mikui-style         -> color
mikui-console       -> core, runtime, layout
mikui-web           -> core, runtime, layout, style, a11y, vector, graphics?, text?
mikui-graphics      -> core, runtime, layout, style, color, text, vector?, vector2d-wgpu?, a11y?, native
mikui-a11y          -> runtime, layout
mikui-vector        -> text
mikui-svg           -> vector
mikui-vector2d-wgpu -> color, svg, vector
mikui-c             -> mikui, core, runtime, console?
mikui-py            -> mikui, core, runtime, console?, showcase-common
```

`a11y` is optional in Graphics on Linux, macOS and Windows. `native` is
required on macOS and optional on other native targets. `mikui-color`,
`mikui-text`, `mikui-native`, `mikui-hud` and `mikui-conformance` have no
normal workspace dependency.

The target, where `A B` means "A depends on B". The facade's edge to Kit is
optional and on by default; it selects one renderer per build.

```text
mikui mikui-kit
mikui mikui-basic
mikui mikui-core
mikui mikui-web
mikui mikui-console
mikui mikui-graphics
mikui-kit mikui-basic
mikui-kit mikui-style
mikui-basic mikui-core
mikui-basic mikui-style
mikui-core mikui-runtime
mikui-layout mikui-runtime
mikui-style mikui-color
mikui-web mikui-core
mikui-web mikui-runtime
mikui-web mikui-layout
mikui-web mikui-style
mikui-console mikui-core
mikui-console mikui-runtime
mikui-console mikui-layout
mikui-graphics mikui-core
mikui-graphics mikui-runtime
mikui-graphics mikui-layout
mikui-graphics mikui-style
```

```text
mikui ──> kit ──> basic ──> core ──> runtime <── layout
            └───────┴─────> style ──> color
renderers ──> core, runtime, layout     web, graphics ──> style
```

The renderers' edges to Core are for the lowering contracts and part semantics,
and those to Runtime for the element schema; those to Style are for shared
values only. Today Web and Graphics also read recipes through them. The graph
leaves out existing edges that do not change: those to text, vector, SVG, a11y,
native and `vector2d-wgpu`, the direct Graphics edge to `mikui-color`, the
optional Web edge to Graphics, and the bindings' edges.

Invariants of the target: neither Core nor Style depends on Basic or Kit; Core
does not depend on Style; Basic does not depend on Kit; no renderer depends on
Basic or Kit. The graph is acyclic. One topological order, dependents first:
`mikui`, `mikui-kit`, `mikui-web`, `mikui-console`, `mikui-graphics`,
`mikui-basic`, `mikui-layout`, `mikui-style`, `mikui-core`, `mikui-color`,
`mikui-runtime`.

On main, Core depends on `mikui-style` since
[#1280](https://github.com/mikbry/ui/pull/1280), because its builders call the
recipes there. That edge is transitional and goes when the builders have moved.

### Public API

All spellings below are proposals. They use ADR 0022's `Application` and
`Window`. Kit is the default:

```rust
// Target API, not compiled.
use mikui::*;

fn main() -> Result<(), MikuiError> {
    mikui::Application::new()?
        .window(Window::new().title("Settings").child(
            View::new().child(Button::new("Save").variant(ButtonVariant::Primary)),
        ))
        .run()
}
```

```rust
// Target API, not compiled.
use mikui::prelude::*;

fn main() -> Result<(), MikuiError> {
    Application::new()?
        .window(Window::new().title("Settings").child(
            View::new().child(Button::new("Save").variant(ButtonVariant::Primary)),
        ))
        .run()
}
```

Basic for the whole application, under either import:

```rust
// Target API, not compiled.
use mikui::*;

fn main() -> Result<(), MikuiError> {
    mikui::Application::new()?
        .design_system(Basic)
        .window(Window::new().title("Settings").child(
            View::new().child(Button::new("Save")),
        ))
        .run()
}
```

With the prelude, only these lines differ:

```rust
// Target API, not compiled.
use mikui::prelude::*;
    Application::new()?
```

For one component, explicit construction paths pin the design over the same
shared state:

```rust
// Target API, not compiled. `save` is an `Rc<dyn Fn()>`.
let (plain, shared) = (save.clone(), save);
View::new()
    .child(basic::Button::new("Save").on_press(move || plain()))
    .child(kit::Button::new("Save").on_press(move || shared()))
```

These paths choose for that component and its parts only, not for its children.
A choice for a whole subtree is a separate selector on the view that contains
it, and its spelling is not decided.

The selection resolves nearest first: component, nearest subtree, window,
application, build default.

There is one builder identity. Both builds export the same unqualified names
(`Button`, `Checkbox`). Common constructors and behaviour are on the Basic
builder, and Kit extends it. Turning on a Cargo feature never changes which
concrete type a public name means, because Cargo unifies features across a
build. Existing calls such as
`Button::new("Save").variant(ButtonVariant::Primary)` keep compiling during the
migration.

Cargo features control what is available; the application or window makes the
selection at run time.

| Proposed features of `mikui`, plus one renderer feature | Compiled | Default |
|---|---|---|
| ordinary defaults | Basic and Kit | Kit |
| no default features | Basic only; no Kit in the graph | Basic |
| no default features, `kit` | Basic and Kit | Kit |

Today `mikui` has no default renderer and its default feature is `slug`, so
turning default features off also drops `slug` unless it is named. A build
without Kit cannot call Kit-only APIs. A library that needs Basic asks for it
explicitly, since another dependency may turn Kit on.

Theme (light or dark, colour refinements), locale, direction, renderer and
platform are independent of the design system.

### Example: Checkbox

The same code runs under Kit and under Basic:

```rust
// Target API, not compiled.
View::new()
    .child(
        Checkbox::new()
            .id("alerts")
            .default_checked(true)
            .indeterminate(false)
            .disabled(false)
            .class("shrink-0")
            .on_change(|checked| println!("alerts: {checked}")),
    )
    .child(Label::new("Email alerts").for_id("alerts"))
```

The look comes from the selection, not from a method on the builder. There is
no branded method such as `.nova()`: a style of the design system (Nova is one
of shadcn/ui's styles) is configuration of Kit, not of a component.

Unstyled does not mean invisible. Basic lowers neutral cues into elements, so
that checked, mixed, disabled and keyboard-focused stay distinct on the three
renderers without Kit. Kit replaces their appearance, not their meaning.

| For Checkbox | Owner |
|---|---|
| state and toggle rule, keyboard, role | Core |
| root, indicator, wiring, lowering, neutral cues for each state and for focus | Basic |
| box size, radius, colours, focus ring, check icon per state | Kit |
| neutral values | Style |
| drawing | renderer |

### Migration

- **Direct users of Core components.** The builders are in
  `crates/core/src/components/`, exported by `mikui_core::prelude` and
  re-exported by the facade. Composition moves to Basic family by family;
  behaviour stays in Core. Facade users keep their imports. Core cannot
  re-export Basic, which would be a cycle, so a crate that imports builders
  from `mikui_core` has to move to `mikui` or `mikui-basic`. A deprecated local
  path stays in Core only while needed, is tested for equivalence, and the
  release that removes it is announced.
- **Registration.** `LoweringRegistry::with_defaults()`
  (`crates/core/src/components/mod.rs`) hard-codes the built-in list in Core,
  and `Mikui::new` and `Mikui::with_tree` use it. It becomes a registry that
  the facade or the caller supplies, also in programs that start a renderer
  directly. The extension hooks (`LoweringRegistry::register`, `LowerToTree`,
  the Web and Graphics custom renderer registries) stay.
- **Selection reaches lowering.** The registry keys handlers by type and a
  second registration overwrites the first, so registration alone cannot give
  one window both a Basic and a Kit `Button`. Lowering therefore receives the
  resolved design as context: a subtree's choice replaces the inherited one for
  everything below it, while a component's own choice applies to that component
  and its parts only, and its children keep the inherited design. A shared
  builder
  keeps one registered type, and its lowering reads that context. How the
  context is passed is an implementation choice.
- **Bindings.** `mikui-c` and `mikui-py` own their tree and hand it over
  through `Mikui::with_tree`. They register the same lowerers at start-up.
  Registration alone does not restyle what they build: their functions push
  elements such as buttons straight into the tree, so those functions have to
  go through the Basic or Kit lowering. Existing handles, callback lifetimes
  and variant integer codes stay stable. The design choice is additional
  configuration with a capability query, and a design system that is not
  compiled in returns a typed error.
- **Binding builds.** `mikui-c` and `mikui-py` depend on `mikui` with its
  default features, which would always bring Kit in. They turn those defaults
  off and forward `kit` (and `slug`) as features of their own, on by default,
  so a binding can be built without Kit. `run_showcase()` in `mikui-py` builds
  Rust components through `showcase-common`; that dependency is unconditional
  today, so it becomes optional, behind a feature that requires `kit` and also
  gates `run_showcase()`. (proposed) That feature is on by default, so a
  default Python build keeps `run_showcase()`.
- **Order (proposed).** One family at a time, each with a before and after
  comparison; file moves are separate from behaviour changes; if a measurement
  regresses, that family's routing is reverted. Card goes first, as it has a
  recipe and no interactive state, then Button and Checkbox.

### Transitional today

- The shadcn/ui recipes are in Style: `mikui_style::card()` and `CardRecipe`
  (`crates/style/src/card.rs`, #1277) were the first, and #1280 added those of
  most other components. Core's builders, Graphics and Web read them directly.
  The recipes move to Kit, and their values reach the renderers as element
  values. Neutral types, such as `ShadowLayer`, stay in Style.
- Builders in `mikui-core` lower into `NodeKind::Custom` and are recognized by
  name. Checkbox lowers to `"checkbox"`, which renderers match, and so does
  `crates/runtime/src/semantics.rs` to derive its role.
- `ButtonVariant` is defined in `crates/runtime/src/props.rs` and carried by
  the `Button` element, so shadcn/ui's variant names are in the element
  contract.
- #1280 added branded methods for its comparisons: `.nova()` on Badge, Checkbox
  and Command, and `.rhea()` on the conversation bubble. None is added after
  this ADR is confirmed, and each is removed as its family moves to Kit.

The other records follow this decision: ADRs 0018 and 0021 are revised, ADR
0022 has an amendment, and ADRs 0001, 0003, 0005, 0013, 0015 and 0016 carry a
note ([issue #1284](https://github.com/mikbry/ui/issues/1284)). Where one still
differs on who owns what, this ADR wins, once confirmed.

### Not decided

- API spellings and feature names, including the selector for a subtree.
- Whether Nova is the default style of Kit.
- How a Kit-only variant is attached to the shared builder in a Basic-only
  build, and where `ButtonVariant` ends up.
- How Console, which has no Style edge, receives presentation values.
- The exact order of the family moves and the release that drops the deprecated
  paths.

Design adapters over Kit are a separate decision, [ADR
0024](0024-design-adapters.md).

## Consequences

- An application can choose unstyled controls without undoing a design system,
  and a build without Kit leaves it out of the dependency graph.
- Kit and Basic share one state machine, so a focus or keyboard fix is made
  once.
- Renderers lose their knowledge of component names and recipes, one family at
  a time.
- Costs: two new crates; a long migration during which both shapes coexist; a
  source change for crates that import builders from `mikui_core`; a registry
  that the facade or caller must supply; new start-up and lowering paths for
  the bindings.

## Alternatives considered

**Keep every recipe function in Style.** Rejected: it exposes design choices to
every renderer that depends on Style, and makes a second design system or an
unstyled build impossible to separate.

**Keep all builders in Core.** Rejected: Kit's defaults would need a reverse
dependency from Core to Kit, or renderers would go on dispatching by component
name.

**Give Basic and Kit separate state machines.** Rejected: behaviour is
duplicated, so focus and keyboard fixes are made twice and drift.

**Ship Kit alone, without a renderable Basic.** Rejected: an application that
wants its own look would have to undo Kit's styling or rebuild composition from
the headless state.
