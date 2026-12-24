# ADR 0024 — Design adapters and system capabilities

## Status

Proposed, 2026-12-22. Records the maintainer's decision of 2026-12-21 on design
adapters ([issue #1282](https://github.com/mikbry/ui/issues/1282)). Builds on
[ADR 0023](0023-component-ownership.md). Awaiting the maintainer's
confirmation.

## Context

[ADR 0023](0023-component-ownership.md) makes the design system a choice: Kit
by default, or Basic. An application on macOS may also want Apple's design
rules applied to Kit's components: grouped toolbar actions, system materials,
system metrics. A brand, a compact density or a record-by-record reading view
are rules of the same kind. Without a contract they would become branches
inside Kit or inside renderers.

What exists today:

- Window vibrancy is a boolean on the Graphics renderer (`with_vibrancy`,
  `crates/graphics/src/high_level.rs`). It does nothing outside macOS, reports
  no result to the application, and the `mikui` facade does not forward it.
- `SurfaceMaterial` in `mikui-style` has one variant, `Flat`, and nothing reads
  it.
- `GlassMode` in Graphics picks an in-scene blur or an opaque fill; the caller
  decides.
- Reduced motion is one process-wide flag (`crates/runtime/src/animation.rs`),
  so two windows cannot differ through it. The Web style sheet also follows the
  browser's own preference.
- No crate reads the operating system's Reduce Transparency setting; only an
  example probe does (`examples/appkit-surface-probe`). `ContrastPreference` in
  Graphics is an application setting, not read from the system.
- There is no adapter trait, no resolver and no `mikui-apple` crate.

## Decision

- Choosing a design system and installing adapters are independent. A **design
  adapter** is an ordered set of rules over a selected design. Here "adapter"
  always means this; older records use the word for a GPU adapter, the winit
  adapter and accessibility adapters, which are unrelated.
- `mikui-basic` will publish a generic adapter trait and an ordered resolver.
  `mikui-kit` will supply typed intent for its variants and compositions. An
  adapter applies its rules to that intent before lowering.
- The first adapter is `mikui-apple`, an optional dependency of the facade,
  above Kit. Enabling it registers no other design system and selects no other
  renderer: Kit is still shadcn/ui, and the renderer still receives elements.
- Any crate can implement an adapter. No priority comes from a vendor or crate
  name, or from an adapter calling itself an accessibility adapter.
- Operating-system effects stay in the platform implementation. An adapter
  asks; the platform fulfils and reports.

### Ownership and dependencies

| Owner | Owns for adapters |
|---|---|
| `mikui-basic` | the trait, the stack, the resolver, generic roles and fields |
| `mikui-kit` | typed views of its intent (slots, variants) and its declared alternatives |
| `mikui-apple` | Apple placements, metrics, material preferences and diagnostics; no component, no state machine, no AppKit access |
| `mikui-style` | the neutral value types |
| `mikui-core` | the neutral request, capability and preference types, on the platform contract |
| platform implementation (with `mikui-native` on macOS) | native views, materials, reading system settings, reporting results |
| `mikui` | installing the stack, forwarding the `apple` feature |

Edges added to ADR 0023's target graph, where `A B` means "A depends on B":

```text
mikui mikui-apple
mikui-apple mikui-kit
```

The first is optional and off by default. An adapter may also depend on Basic
and Style directly, which adds no cycle. Kit has no edge to Apple, and Apple
has none to Native or to a renderer.

Core does not depend on Style, so a platform request cannot carry a Style type.
The resolver is in Basic, which sees both: it maps a resolved Style material
intent to the neutral Core request.

Proposed features: `apple` implies `kit`, and `kit` never brings in `apple`.
Compiling `apple` installs nothing; the application installs the adapter.

### The adapter trait

`Compact` below uses only the common API, so a third party can ship it and it
works in a Basic-only application. `use mikui::*;` gives the same names.

```rust
// Sketch, not compiled; spellings are proposals.
pub trait Adapter {
    fn id(&self) -> AdapterId;
    fn requirements(&self) -> Requirements { Requirements::default() }
    fn compose(&self, _cx: &Composition<'_>, _out: &mut Choices) {}
    fn present(&self, _cx: &Presentation<'_>, _out: &mut Proposals) {}
}

// Target API, not compiled: the application. `editor` builds its view.
use mikui::prelude::*;

fn main() -> Result<(), MikuiError> {
    Application::new()?.design_system(Kit::default())
        .adapter(Apple::system()).adapter(StudioBrand).adapter(Compact)
        .window(Window::new().title("Editor").child(editor()))
        .run()
}

// Target API, not compiled: the third-party crate.
impl Adapter for Compact {
    fn id(&self) -> AdapterId { AdapterId::new("example.compact") }

    fn present(&self, cx: &Presentation<'_>, out: &mut Proposals) {
        if cx.role() == Role::ToolbarAction {
            out.prefer(PaddingInline, px(6.0));
            out.prefer(VisualHeight, px(28.0));
            out.at_least(HitHeight, px(32.0));
        }
    }
}
```

- **Context is read-only.** It gives component and part ids, role, state,
  author intent, active design, theme, preferences and capabilities. A typed
  extension gives Kit's slots and variants. It gives no native handle, no
  editable tree node and no mutable application state.
- **Output is typed:** choices, preferences, bounds, allowed values and
  diagnostics, each tagged with the adapter's id and a rule id. It can name an
  existing action. It cannot create a command, change a permission or run a
  platform request.
- **Requirements** name the designs the adapter applies to, the extensions and
  other adapters it needs, and order assertions.
- **Rules are pure:** same inputs, same proposals.
- **Adapters are trusted compiled code.** The read-only context prevents
  accidents; it is not a sandbox.

### Resolution order

The two selections combine differently:

| Selection | From application to component |
|---|---|
| design system | nearest first; the nearest choice **replaces** the others ([ADR 0023](0023-component-ownership.md)) |
| adapters | they **accumulate**: application → window → subtree → component, in declaration order within each scope |

An adapter installed on one component applies to that component and its parts
only, not to its children. A scope can explicitly remove an inherited adapter,
replace it in place or append one.

Duplicate ids, a missing required adapter and a broken order assertion are
errors that name the adapters involved. The list is never re-sorted silently,
and there are no numeric priorities. An adapter that needs Kit is dormant on a
Basic subtree when inherited, and an error when installed there explicitly.

Resolution has two passes:

1. **Composition.** Every `compose` sees the same original intent. One choice
   is made per declared structural slot, outermost first, among alternatives
   that the application or Kit declared. An adapter cannot rewrite the tree.
2. **Presentation.** The parts of the chosen composition get their Basic or Kit
   defaults. Every `present` sees those same defaults, never another adapter's
   partial output. Proposals are merged per part and field.

The result is then validated and committed once, before layout. Hooks are not
re-run until they agree. Removing or reordering an adapter recomputes from the
original intent, so a rule applied twice cannot accumulate.

### Conflicts

**Preferences.** From low to high: the design default, the adapters in stack
order (the later wins), the caller's explicit value, the user's explicit
choice. This order only picks among values that the constraints allow.

**Constraints** apply regardless of order: framework invariants and required
accessibility, the user's accessibility preferences, what the platform can do,
and adapter bounds under the policy below. An adapter cannot raise the
authority of its own rule.

| Inputs | Result |
|---|---|
| different fields | both apply |
| competing preferences | the order above |
| minimum and maximum bounds | largest minimum, smallest maximum; the numeric preference is clamped |
| allowed sets | intersected; then the highest-ranked proposed value that is allowed, else the design default if allowed, else the first allowed value in the order the field declares, reported as changed |
| a structural slot | the highest-ranked choice in the order above |
| two different required choices for one slot, or adapter bounds or sets with an empty intersection | a conflict; see "Failures" |

**Policy of an adapter's bounds.** The application sets it per installed
adapter. No policy loosens a framework, accessibility or platform constraint,
and none limits the user's choice of an alternate presentation.

| Policy | Effect |
|---|---|
| none stated | the bounds limit design defaults and adapter preferences; an explicit caller value or user choice outside them stands and is reported |
| adaptive | they also limit caller values and user choices; a value outside is replaced by the nearest allowed one and reported |
| strict | they also limit caller values and user choices; a value outside is refused with a diagnostic naming the part and a correction |

**Explanation.** Every resolved field can be asked why. The answer gives the
winning source, the adapter and rule ids, the values that lost and the
constraint that excluded them. It is built on demand and contains no
application data. A preference that lost is normal, not an error; a rejected
stack is an error.

**Worked example.** A Kit toolbar has a solid surface by default. Apple prefers
glass, StudioBrand a blue accent, and `Compact` the values above. The user's
accessibility preferences ask for opaque surfaces and larger targets.

| Field | Proposals and constraints | Result |
|---|---|---|
| surface | Kit: solid; Apple: glass; user's accessibility preferences: opaque | solid |
| accent | StudioBrand: blue | blue |
| visual height | `Compact`: 28 px preferred | 28 px |
| hit height | `Compact`: at least 32 px; user's accessibility preferences: at least 44 px | 44 px, with layout reserving room so that hit areas do not overlap |

### Requests and their outcome

A request is a structural choice, a value, or a system effect such as a
material or a menu.

| Outcome | Meaning | Decided by | Reported |
|---|---|---|---|
| retained | applies as asked | resolver (value) or platform (system effect) | what applied |
| changed | a constraint or a policy replaced it with another allowed value | resolver | requested, applied, rule id, reason |
| rejected | refused by a constraint or strict policy | resolver, before anything is committed | the field, the values and both sources |
| unavailable | the platform cannot provide it in this window, or failed to apply it | platform | the reason, and the fallback applied or that none was allowed |

A request has exactly one outcome. An effect that the platform lacks is
unavailable even when its fallback was applied, so a fallback never hides it.

When the resolver replaces a request before sending it, the platform's answer
is about the replacement, but the report is still about the original request.
If a constraint or a policy made the replacement, and it was applied or needs
nothing from the platform, that is one outcome: changed. If the resolver used
the fallback because the window's capabilities lack the effect, the outcome is
unavailable, although nothing was sent. If the platform lacks the replacement
or fails to apply it, the one outcome is unavailable, and its reason also names
the rule that made the change.

The resolver checks the window's capabilities, then sends the neutral request,
and the platform answers with what it applied. A visual effect carries an
opaque or otherwise approved fallback, unless the application marks it
required. The geometry of a material region follows layout and never feeds back
into it.

Three effects stay distinct in requests and reports: blur of the scene's own
content (Graphics), standard macOS vibrancy (`NSVisualEffectView`), and Liquid
Glass (`NSGlassEffectView`, macOS 26 and later, not implemented in
`mikui-native` today). A GPU blur is never reported as a system material.

### Failures

| When | Behaviour |
|---|---|
| the first stack is invalid: missing adapter, wrong order, empty intersection | start-up returns a structured error |
| a later stack is invalid | it is refused whole; the previous valid stack and mounted state stay |
| a required effect is unavailable when the stack is installed | the stack is invalid, as in the two rows above |
| a strict adapter being installed contradicts required accessibility or a user's accessibility preference | a later stack is refused; at start-up (proposed) the rule is suspended and reported instead, so that a user's setting never stops the application from starting |
| the same contradiction without strict | the adapter's bound yields for that field and is reported |
| a live change of a setting or capability makes an installed rule incompatible | the new requirement applies immediately, the rule is suspended, a safe accessible presentation is used and the degraded state is reported; the old frame is not kept |
| an optional effect fails to apply while a stack is being replaced | the replacement goes on, with the fallback, and the effect is reported unavailable |
| a required effect fails to apply while a stack is being replaced | it has no fallback: the replacement is refused, and the platform restores the effects of the previous stack before the resolver keeps it |
| an effect of an installed stack fails, either later or on its first use, for example when a part mounts | as for a live change |
| (proposed) adapters conflict only once a part mounts or changes state | for that part and field the conflicting adapter rules are all set aside, the remaining values and constraints decide, and the conflict is reported |

### Capabilities and preferences per window

Each window has its own read-only snapshot, with a revision:

- **Capabilities:** materials available, whether the application may change the
  window (an embedded or borrowed window must grant it), menus and other
  services, system metrics.
- **Preferences:** reduced transparency, contrast, reduced motion, size of
  targets, appearance. The platform implementation supplies the system's
  settings; the application adds the choices the user made in it. Neither can
  cancel an accessibility need stated by the other.

The types are neutral and in `mikui-core`. A change re-resolves only the
windows it affects, and two windows may differ. An embedded window, a browser
page, a terminal and the test platform report what they lack as unavailable. A
capability means the platform can do it here, not that it was applied: the
outcome says that.

**Cost (target, not measured).** Adapters run when an input they can read
changes: the stack, scope, author intent, state, theme, preferences or
capabilities. A frame with no change makes no adapter call. Results are kept on
mounted parts, and keeping them must not change the result.

The platform methods for these are in the [amendment to ADR
0022](0022-application-core.md#amendment-of-2026-12-22), and today's global
reduced-motion flag becomes the window's preference.

### Accessibility

| Concern | Owner | Adapters |
|---|---|---|
| **Required access:** names, roles, values, states, reading order, keyboard operation, visible focus, an alternative to pointer gestures, focus restoration | Core, Basic, Kit and the accessibility tree; present without any adapter | cannot change it |
| **The user's accessibility preferences:** opaque surfaces, contrast, larger targets, reduced motion | the window's preferences snapshot; constraints on Basic and Kit with or without adapters | cannot override them |
| **Alternate presentations**, for example a table shown as a list of labelled records; optional | declared by the application | may prefer one as the initial presentation, while the user has made no choice; the user's choice always wins |

**An adapter can never override required accessibility, whatever its order, its
policy or its name.** A missing name or an unreachable action is a defect to
fix in its owner, never something an adapter supplies.

For alternate presentations:

- The application declares the alternatives, stable record, field and action
  keys, and how focus maps between them. An adapter cannot invent the meaning
  of an unlabelled column.
- They share data, commands, permissions, validation and undo. Only the active
  one takes input and is present in the accessibility tree.
- Once a presentation is mounted, an adapter does not switch it: only the user
  or the application does. Switching keeps selection, draft, scroll anchor and
  logical focus, and can be undone. A voluntary switch waits while an input
  method is composing text.
- Preferences are named settings the user can combine. No disability is
  inferred or recorded.
- They work under Basic and without `mikui-apple`.

### Identity

Turning an adapter on or off, or reordering it, keeps component, part and
action ids, model state, focus, caret and handlers; each input still fires one
action. A composition choice may replace nodes: focus is then mapped by record,
field and action, and stale ids are retired.

### Example: one Apple rule

The application marks Undo and Redo as related. In every context below, action
ids, names, order, shortcuts and focus targets are unchanged.

| Context | Decision |
|---|---|
| Kit alone | Kit's button group |
| Kit with Apple, in a toolbar | one toolbar group is requested; per-button fills are removed if the platform draws the group |
| Kit with Apple, in a content card | the content surface is kept; a requested glass background on the card is replaced under an adaptive policy and refused under a strict one |
| material unavailable | the approved opaque alternative and the reason, or refused before commit if required |

### Not decided

- **A full macOS design system**, with its own recipes. It is not this adapter
  and needs its own proposal. It is what is needed if `mikui-apple` starts to
  define a replacement for every Kit component.
- **A renderer of native controls**, the fourth renderer of [ADR
  0018](0018-vocabulary-and-layers.md). It needs its own proposal covering
  ownership, input, layout and accessibility.
- API spellings and feature names, including how an application states a policy
  or a required effect, and how a window, subtree or component installs an
  adapter.
- How the bindings expose adapters.
- Which materials and regions come first.
- New merge rules: added only when two real adapters need one.
- Whether an application can ask for Apple on macOS only.

## Consequences

- Apple and third-party rules apply without forking Kit or adding branches to
  it or to renderers.
- Each result can be explained, and access cannot be lost through styling.
- Costs: a resolver and a public trait to keep stable; Kit must publish typed
  intent; the platform trait grows; each platform must report its capabilities
  honestly; there are more combinations to test.
- The implementation is expected to prove it with an adapter built outside the
  workspace, a Basic-only build, reordering tests, two windows with different
  snapshots, a live Reduce Transparency change, and a check that Kit has no
  Apple or AppKit dependency.
- This ADR implements nothing.

## Alternatives considered

**Apple branches inside Kit.** Rejected: Kit would stop being shadcn/ui, and
every other adapter would need the same privilege.

**A blanket glass theme.** Rejected: a theme cannot tell a toolbar from a card,
know what the window can do, or yield to Reduce Transparency.

**Component recipes in `mikui-native`.** Rejected: it puts design policy in the
crate that owns native lifetimes, and duplicates Kit.

**`mikui-apple` as a design system on Basic, beside Kit.** Rejected here: it is
a second component catalogue to maintain, and belongs to the separate macOS
proposal above.

**Numeric priorities or automatic ordering.** Rejected: authors would outbid
each other, and the result could not be read from the application's code.
