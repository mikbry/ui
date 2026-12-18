# ADR 0021 — Catalogue registry: the fields of an entry

## Status

Proposed, 2026-12-18. The fields await the maintainer's confirmation before
the registry is written.

## Context

The list of components is kept by hand in several places, and the lists drift.
Terms are those of [ADR 0018](0018-vocabulary-and-layers.md).

- The Graphics-only catalogue, `examples/components/src/catalogue.rs`, holds a
  static list of 38 entries in 5 groups (Actions, Inputs, Layout, Data display,
  Feedback). An entry has an `id`, a `label` and a `Preview` of one of five
  shapes. The application resolves its command-line argument against these ids
  (`components <component>`, `--list`, `--check`).
- The showcase examples share `examples/showcase-common`, whose `lib.rs`
  declares 22 modules and a set of section and recipe builders. Which of them
  the catalogue uses is written again in `catalogue.rs`.
- The parity table in `examples/shadcn-parity/README.md` is hand-written, one
  row per group of pinned entries, with a status per renderer (`Yes`,
  `Partial`, `None`).
- `examples/shadcn-parity/parity-targets.mjs` holds the comparison targets
  (42 today), a list of 58 planned component ids (`PLANNED_COMPONENTS`) and the
  `UNVERIFIED` entries; `known-gaps.mjs` holds the known gaps.

Each list was written for one tool. None is derived from another, and none
says which of the pinned entries (the 62 of the pinned shadcn/ui registry,
plus Data Table, Date Picker and Typography as recipes) exists in which form.
The catalogue application (ADR 0018), the check inventory and the parity index
need one source. This ADR is
[#1186](https://github.com/mikbry/ui/issues/1186).

Decided by the maintainer and taken as given here: the catalogue is one
application with the same pages on the Graphics, Web and Console renderers,
written against the headless layer and the components, not against a renderer
crate ([ADR 0022](0022-application-core.md)). `mikui-core` holds headless
components: state, events, keyboard, focus, accessibility semantics and each
component's named parts (its anatomy), and stays colourless. A component's
recipe, the style values per part, variant and state built from tokens, lives
in `mikui-style` beside the colour tokens, as a style function per component
that returns a plain style struct. Each renderer realizes a component from its
headless state and its recipe and does not re-decide colours or sizes. How
this fits ADR 0018's rule that renderers implement elements only, and whether
a renderer may realize a component itself instead of lowering it into
elements, is to be settled with ADR 0018's revision; until then the rule of
ADR 0018 stands. The registry is not affected either way: an entry names its
recipe, not the code that applies it.

Today neither part exists as such in the code: `crates/core/src/headless/`
exposes state, event and builder types (for Button, `ButtonState` with
`disabled`, `focused`, `pressed`, `loading`) and no named parts, and
`crates/style/src/` holds colour tokens only, no per-component style function.
The fields below describe the target.

## Decision

### 1. One registry, data only

Create one registry: a list of entries, with no code in it. Where an entry
needs code (its live example), it names a function by path; the function
lives with the catalogue's pages, not in the registry. Its location is
proposed: a data file read by a small crate with no renderer dependency. It
must not depend on any renderer crate. Every renderer, the catalogue
application and the tools (check inventory, parity index) read it.

### 2. The fields of an entry

Button is the running example, checked against the code: `ButtonVariant` has
six values (`Primary`, `Secondary`, `Destructive`, `Outline`, `Ghost`, `Link`;
`crates/runtime/src/props.rs`); the component builder has `variant` and
`disabled` (`crates/core/src/components/button.rs`); the catalogue id today is
`button`; the pinned reference file is
`apps/v4/registry/new-york-v4/ui/button.tsx`.

| Field | Shape | Required | Meaning | Button |
|---|---|---|---|---|
| `name` | kebab-case string | yes | Stable identifier; the display name comes from the description key | `button` |
| `kind` | `component`, `recipe`, later `block` | yes | What the entry is. A `recipe` entry is a composed example page (Data Table, Date Picker, Typography), not the style recipe of the `recipe` field | `component` |
| `group` | string from the group list | yes | Sidebar group in the catalogue. The group list is itself data in the registry (today the five groups of `catalogue.rs`) | `Actions` |
| `route` | path and command-line argument | yes | Deep link and the argument that opens the page; defaults to `name` | `button` |
| `parts` | list of part names | when the headless component exists | The named parts of the headless component in `mikui-core`; must match the anatomy declared there | to be defined with the headless component |
| `recipe` | name of a style function in `mikui-style` | no, absent until the recipe exists | The recipe the entry uses | absent today |
| `props` | list of option, with its values | yes | The documented options and variants the page shows. Each option value that changes the result (a variant, a size) is a *case* with a stable identifier, used as a key of the check inventory | `variant`: six values, six cases; `disabled`: bool |
| `states` | names from the shared list (default, hover, focus-visible, pressed, disabled, open, selected, invalid), plus states named by the entry itself | yes | The states the component can be in; each becomes rows of the check inventory. A component-specific state (Checkbox's indeterminate, which is measured apart from checked today) is declared by the entry, never folded into a shared name | default, hover, focus-visible, pressed, disabled |
| `preview` | path of a function | no, absent while the entry is planned | Names the function that builds the live example from the headless and component API, written once for the three renderers; the function never names a renderer crate | the path of the Button page's example function |
| `description` | localisation key | yes | A key, not text; English and French texts come later | `component.button.description` |
| `snippets` | per language (Rust, C, C++, Python): source, and `compiled-in-ci` or `not-available` | yes, per language | Example code on the page; a language marked not available says so on the page | Rust compiled, the others by binding |
| `reference` | pinned shadcn/ui file and version | no | The counterpart the parity checks compare against | `button.tsx`, pinned commit of `examples/shadcn-parity/README.md` |
| `implemented` | per renderer: `shared`, `partial`, `none` | yes | Whether the component exists on each renderer, kept apart from any measurement, so "not implemented" and "implemented, not measured" stay distinct | `shared` on the three renderers |
| `acceptance` | level 1 to 5 and the results behind it | derived | See below | not measured, except where reports exist |

An entry without a `preview` is a planned entry: its page shows the
description and says that no live example exists yet, and its inventory cells
exist and show as not measured. No placeholder example is written to fill the
field.

`acceptance` records both a level and how it was established. The levels are:
1 shared implementation; 2 keyboard, focus and states tested; 3 computed style
and bounds match on the Web renderer; 4 pixels and metrics match on the
Graphics renderer; 5 verified with a screen reader. Under it, the registry
stores, per renderer and per kind of check, one result: `not measured`,
`measured and matching` or `measured and different`, with the revision of the
code it was measured on. The level is a summary of those results, and
`not measured` is never written as a pass.

Each level names the evidence that can establish it; a level with no
qualifying evidence stays unset:

| Level | Established by |
|---|---|
| 1 shared implementation | `implemented` is `shared` on the three renderers |
| 2 keyboard, focus and states tested | automated tests of the entry's states and keyboard paths, per renderer, run in CI |
| 3 computed style and bounds match on the Web renderer | the parity reports (`mikui-parity-result/1` rows) for every case and state of the inventory |
| 4 pixels and metrics match on the Graphics renderer | the Graphics captures compared with the reference, per case and state |
| 5 verified with a screen reader | a recorded manual run, with the platform, the screen reader and the revision |

A result is credited only when its evidence belongs to the revision being
graded: a report whose provenance says the measured build is `stale` or
`unknown` (the candidate provenance of `examples/shadcn-parity/README.md`)
counts as not measured.

Written by hand: `name`, `kind`, `group`, `route`, `props`, `states`,
`preview`, `description`, `snippets`, `reference`, `implemented`, and `recipe` when the
recipe is added. Checked against the code by a tool and not trusted: `parts`
(compared with the anatomy in `mikui-core`) and `recipe` (the function must
exist in `mikui-style`). Filled by tools: the results and level of
`acceptance`, from the check reports (the `mikui-parity-result/1` rows, each
with component, target, state, property and status `pass` or `gap`, and its
`unverified` entries with their reason) once those reports exist; hand edits
to them are rejected.

### 3. What is generated from the registry

**Application pages.** One page per entry: the description, live examples of
the props, every state, and the code snippets. The sidebar, its groups and the
routes come from `group` and `route`. The `components` argument list
(`--list`) comes from the same data.

**Check inventory.** One row per cell of component × case × state × theme ×
width × direction × reduced motion, from `props` (the cases) and `states`. Each
report row maps to one cell by the entry's `name`, the case identifier and the
state; a report target that maps to no cell is an error, not a new row. The runners read the
inventory, so a cell exists before it is measured and shows as not measured.

**Parity index.** The table that replaces the hand-written one in
`examples/shadcn-parity/README.md`, built from the inventory and the check
reports, one row per entry, with the per-renderer `implemented` value, the
acceptance level and the per-renderer results.

Once generated, none of the three is edited by hand.

### 4. Rules

- A component without a registry entry has no catalogue page and no checks. A
  new component enters with its entry, as part of its promotion
  ([ADR 0015](0015-component-promotion-process.md)).
- An entry is not removed while a page or a check refers to it.
- Adding a field amends this ADR.

## Consequences

- There is one place to edit, and the three outputs cannot drift from it.
- The registry change that follows replaces the lists in `catalogue.rs` and in
  the showcase recipes. Its planned first content is the 62 pinned component
  entries plus the three recipe entries (Data Table, Date Picker, Typography).
  Blocks enter later with the same shape where it applies.
- Entries without a recipe or a reference are allowed and show as such.
- Acceptance cannot be overstated: a level comes from recorded results.
- Costs: the headless components must declare their parts and the style crate
  must grow one function per component before those two fields can be filled;
  the check runners must read the inventory instead of their own target lists;
  every new field needs an amendment.

## Alternatives considered

**Keep the lists per renderer and per tool.** Rejected: they drift, as the four
lists in the Context do today, and a gap between them is found only by a
reader.

**Generate the registry from the code by scanning.** Rejected: parts, states,
references and acceptance are not all in the code, and the registry must
exist before some pages do (a planned component has an entry and no code).

**Put rendering code in the registry.** Rejected: the registry is data. The
preview is a function over the headless and component API, not over a
renderer, so the same entry serves the three renderers and the tools can read
it without building any of them.
