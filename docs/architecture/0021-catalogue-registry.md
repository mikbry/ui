# ADR 0021 — Catalogue registry: the fields of an entry

## Status

Proposed, 2026-12-18. Revised 2026-12-22 ([issue
#1284](https://github.com/mikbry/ui/issues/1284)) for the component layers of
[ADR 0023](0023-component-ownership.md), the design adapters of [ADR
0024](0024-design-adapters.md) and the parity evidence of [ADR
0025](0025-parity-evidence.md). The fields await the maintainer's confirmation
before the registry is written.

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
- The component viewer has two more lists there: `viewer-catalogue.json` (65
  component pages, in upstream's alphabetical order) and `viewer-examples.json`
  (the documented examples of each page), for another shadcn/ui revision than
  the parity targets.

Each list was written for one tool. None is derived from another, and none says
which of the pinned entries (the 62 of the pinned shadcn/ui registry, plus Data
Table, Date Picker and Typography, which are composed pages) exists in which
form. The catalogue application (ADR 0018), the check inventory and the parity
index need one source. This ADR is
[#1186](https://github.com/mikbry/ui/issues/1186).

Taken as given here: the catalogue is one application with the same pages on
the Graphics, Web and Console renderers, written against the component API, not
against a renderer crate ([ADR 0022](0022-application-core.md)). Renderers
implement elements only ([ADR 0018](0018-vocabulary-and-layers.md)), so an
entry never names code of a renderer. Core owns a component's behaviour and
named parts, Basic its unstyled form, Kit its shadcn/ui form and recipe (ADR
0023). This record defines the fields of an entry; what a reference, a scenario
or a result means is defined in ADR 0025.

The fields below describe the target. Today `crates/core/src/headless/` exposes
state, event and builder types (for Button, `ButtonState` with `disabled`,
`focused`, `pressed`, `loading`) and no named parts. `mikui-basic` and
`mikui-kit` do not exist: components are built in
`crates/core/src/components/`, and their shadcn/ui recipes are functions in
`crates/style/src/`.

## Decision

### 1. One registry, data only

Create one registry: a list of entries, with no code in it. Where an entry
needs code (its live example), it names a function by path; the function lives
with the catalogue's pages, not in the registry. Its location is proposed: a
data file read by a small crate with no renderer dependency. It must not depend
on any renderer crate. Every renderer, the catalogue application and the tools
(check inventory, parity index) read it. It holds authored data only: results
are generated, and live in separate files that name their entry.

### 2. The fields of an entry

Button is the running example, checked against the code: `ButtonVariant` has
six values (`Primary`, `Secondary`, `Destructive`, `Outline`, `Ghost`, `Link`;
`crates/runtime/src/props.rs`); the component builder has `variant`, `size`,
`disabled` and more (`crates/core/src/components/button.rs`); the catalogue id
today is `button`; one pinned reference file is
`apps/v4/registry/new-york-v4/ui/button.tsx`. Field names and values are
proposals.

| Field | Shape | Required | Meaning | Button |
|---|---|---|---|---|
| `name` | kebab-case string | yes | Stable identifier; the display name comes from the description key | `button` |
| `kind` | `component`, `pattern`, later `block` | yes | What the entry is. A `pattern` is a page composed from several components (Data Table, Date Picker, Typography). It was called `recipe` in the first version of this record; that word now means only a style recipe | `component` |
| `group` | string from the group list | yes | Sidebar group in the catalogue. The group list is itself data in the registry (today the five groups of `catalogue.rs`), and its order is the catalogue's own; an upstream inventory keeps its own order (ADR 0025) | `Actions` |
| `route` | path and command-line argument | yes | Deep link and the argument that opens the page; defaults to `name` | `button` |
| `parts` | list of part names | when the headless component exists | The named parts of the headless component in `mikui-core`; must match the anatomy declared there | to be defined with the headless component |
| `implementations` | path per layer: `headless`, `basic`, `kit` | yes; a layer with no code is absent | What implements the entry. While a component has not moved, `kit` names the builder that exists today, because it has the shadcn/ui look | `headless`: `mikui_core::headless::Button`; `kit`: `mikui_core::components::Button`, later `mikui_kit::Button`; `basic`: absent |
| `implemented` | per implementation (`basic`, `kit`) and renderer: `shared`, `partial`, `none` | yes | Whether that form of the component exists on each renderer, kept apart from any measurement, so "not implemented" and "implemented, not measured" stay distinct | `kit`: `shared` on the three renderers; `basic`: `none` |
| `recipe` | path of the style recipe, per implementation that has one | no, absent until the recipe exists | The recipe the entry uses. Basic has none | `kit`: `mikui_style::button` today, later in `mikui-kit` |
| `props` | list of option, with its values | yes | The documented options and variants the page shows. Each option value that changes the result (a variant, a size) is a *case* with a stable identifier, used as a key of the check inventory | `variant`: six values, six cases; `size`: one case per value; `disabled`: bool |
| `states` | names from the shared list (default, hover, focus-visible, pressed, disabled, open, selected, invalid), plus states named by the entry itself | yes | The states the component can be in; each becomes rows of the check inventory. A component-specific state (Checkbox's indeterminate, which is measured apart from checked today) is declared by the entry, never folded into a shared name | default, hover, focus-visible, pressed, disabled |
| `scenarios` | list of scenario identifiers | yes, may be empty | The sequences of inputs and assertions that check the entry (ADR 0025), shared by every renderer. A scenario says what is done; `props` and `states` say in which conditions | to be written |
| `preview` | path of a function | no, absent while the entry is planned | Names the function that builds the live example from the component API, written once for the three renderers and for every design system; the function never names a renderer crate | the path of the Button page's example function |
| `description` | localisation key | yes | A key, not text; English and French texts come later | `component.button.description` |
| `snippets` | per language (Rust, C, C++, Python): source, and `compiled-in-ci` or `not-available` | yes, per language | Example code on the page; a language marked not available says so on the page | Rust compiled, the others by binding |
| `references` | per reference family, a list of pin and mapping, with the page, file or module that is compared | yes; `pending` until examined | The counterparts the parity checks compare against. Families, pins and mappings are those of ADR 0025 | `shadcn-ui`: `direct`, `button.tsx` at the commit pinned in `examples/shadcn-parity/README.md`; the other families: `pending`, unpinned |
| `adapters` | list of adapter identifier and the design system it requires | no | The design adapters that have rules for this entry. It creates no reference family | absent |
| `acceptance` | per implementation: level 1 to 5 and the results behind it, each with its provenance | derived; kept with the results, not in the authored data | See below | not measured, except where reports exist |

An entry without a `preview` is a planned entry: its page shows the
description and says that no live example exists yet, and its inventory cells
exist and show as not measured. No placeholder example is written to fill the
field.

`acceptance` records, for each implementation, both a level and how it was
established. The levels are: 1 shared implementation; 2 keyboard, focus and
states tested; 3 computed style and bounds match on the Web renderer; 4 pixels
and metrics match on the Graphics renderer; 5 verified with a screen reader.
Under it, the generated data holds, per renderer, per kind of check and per
reference pin where one applies, one result: `not measured`, `measured and
matching` or `measured and different`, with the provenance ADR 0025 lists:
code, reference, what was run, configuration, environment and outcome. The
level is a summary of those results, and `not measured` is never written as a
pass.

Each level names the evidence that can establish it; a level with no
qualifying evidence stays unset:

| Level | Established by |
|---|---|
| 1 shared implementation | `implemented` is `shared` on the three renderers, for that implementation |
| 2 keyboard, focus and states tested | automated tests of the entry's states and keyboard paths, per renderer, run in CI |
| 3 computed style and bounds match on the Web renderer | the parity reports against one `shadcn-ui` pin, for every case and state of the inventory |
| 4 pixels and metrics match on the Graphics renderer | the Graphics captures compared with the same kind of pin, per case and state |
| 5 verified with a screen reader | a recorded manual run, with the platform, the screen reader and the revision |

Levels 3 and 4 concern Kit only. How levels add up to a summary, and which
claims have no level (Basic against Base UI, headless behaviour, adapters,
system materials), is in ADR 0025.

A result is credited only while it is `current`: its code, reference,
configuration and environment are unchanged, as ADR 0025 defines. A `stale` or
`unknown` result counts as not measured and stays visible. The exception is a
`mikui-parity-result/1` report, which does not record all of that: it is graded
on the candidate provenance it carries (`examples/shadcn-parity/README.md`),
and one whose measured build is `stale` or `unknown` counts as not measured.

Written by hand: every field except `acceptance`. Checked against the code by a
tool and not trusted: `parts` (compared with the anatomy in `mikui-core`),
`implementations` and `recipe` (each path must exist), `references` (each pin
must be declared) and `scenarios` (each identifier must be defined). Filled by
tools, in the generated files: the results and level of `acceptance`, from the
check reports once those reports exist; hand edits to them are rejected.

### 3. What is generated from the registry

**Application pages.** One page per entry: the description, live examples of
the props, every state, and the code snippets. The sidebar, its groups and the
routes come from `group` and `route`. The `components` argument list
(`--list`) comes from the same data.

**Check inventory.** One row per cell of component × case × state × theme ×
width × direction × reduced motion, from `props` (the cases) and `states`. A
cell is checked for each implementation and renderer, against each reference
pin that applies, by the entry's `scenarios` and by the computed-style and
pixel comparisons. A reference family that is `pending` with no pin yet still
has its checks, marked unpinned: they are applicable and not measured, so
missing coverage shows. Each report row maps to one cell by the entry's `name`,
the case, the state, the theme, the width, the direction and reduced motion,
and to one check of it by scenario, implementation, renderer and reference pin;
a report target that maps to no cell is an error, not a new row. The runners
read the inventory, so a cell exists before it is measured and shows as not
measured.

**Parity index.** The table that replaces the hand-written one in
`examples/shadcn-parity/README.md`, built from the inventory and the check
reports, one row per entry and implementation, with the per-renderer
`implemented` value, the acceptance level and the per-renderer results. Counts
are kept apart per reference pin, as ADR 0025 requires.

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
  the showcase builders. Its planned first content is the 62 pinned component
  entries plus the three patterns (Data Table, Date Picker, Typography). That
  list of 62 and 3 stays as the inventory of its own pin; the viewer's list is
  another inventory, for another pin. Blocks enter later with the same shape
  where it applies.
- Entries without a recipe, or whose references are `pending`, are allowed and
  show as such.
- Acceptance cannot be overstated: a level comes from recorded results.
- Costs: the headless components must declare their parts, and Basic and Kit
  must exist, before those fields are complete; scenarios have to be written
  and each reference examined; the check runners must read the inventory
  instead of their own target lists; every new field needs an amendment.

## Alternatives considered

**Keep the lists per renderer and per tool.** Rejected: they drift, as the
lists in the Context do today, and a gap between them is found only by a
reader.

**Generate the registry from the code by scanning.** Rejected: parts, states,
references and acceptance are not all in the code, and the registry must
exist before some pages do (a planned component has an entry and no code).

**Put rendering code in the registry.** Rejected: the registry is data. The
preview is a function over the component API, not over a renderer, so the same
entry serves the three renderers and the tools can read it without building any
of them.
