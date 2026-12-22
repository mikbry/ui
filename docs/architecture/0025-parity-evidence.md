# ADR 0025 — Parity evidence and reference identity

## Status

Proposed, 2026-12-22. Records the maintainer's decision of 2026-12-21 on parity
evidence ([issue #1283](https://github.com/mikbry/ui/issues/1283)). Builds on
[ADR 0021](0021-catalogue-registry.md), [ADR 0023](0023-component-ownership.md)
and [ADR 0024](0024-design-adapters.md). Awaiting the maintainer's
confirmation.

## Context

[ADR 0021](0021-catalogue-registry.md) gives an entry one `reference`, a pinned
shadcn/ui file. [ADR 0023](0023-component-ownership.md) splits a component into
headless behaviour, Basic and Kit, and [ADR 0024](0024-design-adapters.md) adds
adapters. One reference cannot judge all of them: an unstyled Basic control has
no reason to look like shadcn/ui, and Apple rules make Kit differ from it on
purpose.

What exists today:

- The parity runner compares the Web renderer with shadcn/ui `new-york-v4` at
  revision `0e5b2e621a9ee4cf6a604bbe6c5c0d5b70561eb4`, whose components use
  Radix; its reference page mounts only Checkbox with Radix, the rest mostly as
  static markup. It writes `mikui-parity-result/1`
  (`examples/shadcn-parity/compare-lib.mjs`).
- The component viewer ([#1280](https://github.com/mikbry/ui/pull/1280)) uses
  a second set of references: shadcn/ui at revision
  `b37b8de86abf8da35698ac8a0249118959330ed6`, mostly in its Base Nova style and
  partly in Base Rhea, built on Base UI 1.6.0. A `pass` there means that a
  preview mounted. No reference uses the parts of Base UI directly, without
  shadcn/ui around them.
- A report carries its source, build and tooling identity and is `current`,
  `stale` or `unknown` (`evidenceStatus`). That check covers source, served
  files and tooling. The browser version is recorded in `reference.browser` but
  not compared; operating system and graphics adapter are not recorded.
- The source digest covers `crates/`, the fixture and the workspace build
  files. It misses `examples/showcase-common`, which the fixture's browser
  build compiles.
- The [register of deferred acceptances](../acceptance-register.md) found that
  entries meeting level 2, keyboard and state tests, still differed from
  shadcn/ui: a tested component is not a matching one. It also records that ADR
  0021 does not say whether its levels are cumulative.

## Decision

- One component registry ([ADR 0021](0021-catalogue-registry.md)) links parts
  and scenarios to several versioned reference families. There is no separate
  catalogue per reference family or per adapter.
- Kit is measured against shadcn/ui; Basic against direct Base UI examples
  where they exist; headless behaviour against observable traces. Adapter
  policy and native platform evidence are recorded separately.
- A mounted example establishes presence only.
- No single parity percentage is computed across unrelated references.
- The five acceptance levels of ADR 0021 and their evidence stay.

### Reference families

A reference family is a named source with one or more pins.

| Reference family | Judges | Source | Never counts for |
|---|---|---|---|
| `shadcn-ui` | Kit: style, text, bounds, pixels, states and actions | shadcn/ui at a pinned revision and style | Basic |
| `base-ui` | Basic: parts, behaviour, labels, keyboard, focus, accessibility semantics | the Base UI package at a pinned version, its parts used directly, with no shadcn/ui wrapper or stylesheet | Kit's look |
| `trace` | headless: observable outcomes of a sequence of inputs | a recorded run of a pinned upstream example, named with its pin | layout, focus delivery by a browser, input methods, system accessibility |
| `native` | what a platform applied, and Kit with an adapter beside system controls | a small versioned native application with equivalent content, on a recorded system version | shadcn/ui parity |

- A pin names everything that decides what the reference shows: revision or
  package version, style, lockfile, fonts and assets by digest, and every local
  adaptation, each listed. Licences are kept.
- Results against one pin never count for another. A pin is replaced by adding
  the new one; the old one stays while its results are used. A shadcn/ui style
  built on Base UI is still `shadcn-ui` evidence, not `base-ui` evidence. The
  `new-york-v4` pin stays valid for the comparisons that use it. Which style is
  Kit's default is open in ADR 0023; the pin says which style was measured.
- For each entry, reference family and pin the registry records one
  **mapping**, so a new pin never changes how earlier results are read:
  `direct` (the reference has the same control), `composed` (the reference
  builds it from other parts, which are named; only those parts are compared
  directly), `no-equivalent` (with the reason) or `pending` (not yet examined).
  A reference family with no pin yet has one `pending` mapping, marked
  unpinned. A similar-looking control is never substituted silently.
- Each upstream inventory keeps its own order, names and pin, and joins the
  registry through entry names and scenario identifiers. Every documented
  upstream example maps to its scenarios or to a stated reason. A matching
  count proves nothing: two swapped rows have the same count.

### Scenarios

A scenario is a stable identifier within an entry and: the starting state and
fixture data; selectors by semantic part; the sequence of inputs; the
observable assertions, with thresholds and their units fixed before the run;
the reference families and renderers it applies to; how to reset it. Several
upstream examples can share one. The same scenario feeds every renderer. It
complements ADR 0021's check inventory: a cell (case, state, theme, width,
direction, reduced motion) says in which conditions, a scenario says what is
done and checked in them. `mikui-parity-result/1` uses `scenario` for direction
and group width only.

For a trace, compare at settled steps the values, callback counts and order,
disabled and expanded state, active item, focus intent and reason for
dismissal. Leave out generated ids, elapsed time and implementation event
names. Report the first mismatch and the whole trace.

### What a result says

Four separate questions, asked in this order, for one cell, scenario,
implementation, renderer and reference pin (or none, for a claim that needs no
reference):

1. **Applicability**, declared before the run: `applicable`, or `not
   comparable` with a reason. Only two reasons are valid: the reference has no
   equivalent, or the renderer cannot express the check (pixels in a terminal).
   Something Mik/ui has not built, or promised and fails to do, is applicable.
   A `pending` mapping is applicable too.
2. **Presence**: `mounted`, `not implemented` or `failed`. Mounted means that
   the expected part was found, and its action target when the scenario acts on
   one, not that a page loaded. A headless run mounts nothing: its presence is
   `constructed`, `not implemented` or `failed`.
3. **Measurement**: ADR 0021's `not measured`, `measured and matching` or
   `measured and different`. A listed known gap is still `measured and
   different`, admitted. A runner error is recorded with its message, and the
   measurement stays `not measured`.
4. **Freshness**: `current`, `stale` or `unknown` (see "Staleness"). Only a
   current result is credited; the others count as `not measured` and stay
   visible.

A cell is matching only when every check applicable to it matches. If two
current results for the same check disagree, the cell counts as `measured and
different` until the cause is found.

**Summaries** are always for one reference pin, one implementation and one
renderer. Cells of an unpinned reference family have a summary of their own,
applicable and not measured. A summary gives present of expected, measured of
applicable and matching of applicable. The last is the only match rate that may
be quoted; matching of measured is a diagnostic, because it can rise when a
target disappears. Beside the counts it lists the cells that are not
comparable, failed, stale or in error. Not implemented, failed, pending, stale
and unmeasured cells stay in the applicable count, so a missing target cannot
raise the match rate. Counts from different reference families, or with and
without an adapter, are never added or averaged.

### Provenance

Each result records the following. A field that does not apply, such as the
reference of a keyboard test, says so; that is not a missing field.

- **Code:** commit, the content digest of the sources, whether the tree was
  modified, the digest of the build.
- **Reference:** reference family, pin, digest of what was served, mapping.
- **What was run:** entry, implementation (headless, Basic, Kit), scenario,
  cell, renderer, check with its threshold, runner version.
- **Configuration:** design system, theme, adapters in order with their policy,
  preferences, features compiled.
- **Environment**, which here means what the run happened on: operating system
  and version, browser or terminal, graphics adapter and driver, display scale,
  fonts, system accessibility settings.
- **Outcome:** measured and expected values, status, evidence files with their
  digests, date. For a system effect, the outcome [ADR
  0024](0024-design-adapters.md) defines: retained, changed, rejected or
  unavailable, with what was applied.

### Staleness

A result is current while everything it recorded and depends on is unchanged.

- **Code** is compared by content digest, not by commit, so a rebase of the
  same content, or a commit that changes only documents outside the digested
  directories, does not make it stale. The digest must cover all crates, the
  fixture, every file the build compiles and the workspace build files; today's
  misses the crate named in the Context. A narrower set may be used only if a
  tool computes it from the dependency graph; it is never chosen by hand.
- **Reference:** a changed pin, served file or adaptation makes the results
  against it stale.
- **Configuration:** a changed scenario, threshold, theme value, adapter,
  adapter order or feature set makes the results that used it stale.
- **Environment:** each check declares the environment it is graded in. A
  result from another environment is a separate result and does not replace it.
  When the declared environment changes (a new browser version, for instance),
  results from the old one are stale.
- In the new result format, a recorded input that is missing gives `unknown`,
  never `current`.
- (proposed) A result from a modified tree helps development and cannot grade a
  revision.
- Time alone does not make a result stale. Stale results are kept as history
  with their provenance, never edited or deleted to improve a summary.
- These rules hold for manual runs too: a screen-reader run is graded on the
  revision it was made on.

### Evidence for each claim

A level is recorded per entry and per implementation, because Kit and Basic
make different claims.

| Claim | Reference family | Evidence needed | Level |
|---|---|---|---|
| "It exists on the three renderers" | none | the shared implementation on each renderer | 1 |
| "Its keyboard, focus and states work" | none required; `base-ui` or `trace` results are recorded beside it | automated tests per renderer, run in CI | 2 |
| "Kit looks like shadcn/ui on the Web" | `shadcn-ui` | computed style and bounds, every case and state | 3 |
| "Kit looks like shadcn/ui on Graphics" | `shadcn-ui` | pixels and metrics, per case and state | 4 |
| "It works with a screen reader" | none | a recorded manual run: platform, screen reader, revision | 5 |
| "Basic behaves like Base UI" | `base-ui` | behaviour, semantics and keyboard, scenario by scenario | none; reported as its own summary |
| "The headless component behaves like the reference" | `trace` | matching traces | none; its own summary |
| "The adapter's rules are applied" | none | the resolved result and its explanation (ADR 0024), with the adapter stack | none |
| "The system material is applied" | `native` | the outcome the platform reported and a capture of the real window on that system | none |

- Levels 3 and 4 do not apply to Basic: it makes no claim to look like a
  reference. They are shown as not applicable, not as reached.
- (proposed) Levels are cumulative in the summary: it names the highest level
  reached with every lower applicable level also met, and always names the
  implementation. When it credits Kit's level 3 or 4 it also names the
  `shadcn-ui` pin, and the two combine only when both were reached against that
  same pin. A summary for Basic names no `shadcn-ui` pin, at level 5 either.
  The status of each level stays visible. This settles the question the
  acceptance register left open.
- Kit's levels are measured with no adapter installed. A run with an adapter is
  labelled with its stack and enters no shadcn/ui count.
- Automated semantics, visual inspection and a real screen-reader run are three
  kinds of evidence; none stands for another. A browser screenshot says nothing
  about a macOS material. One matching theme, width or state says nothing about
  the others.
- A match with the reference does not excuse an accessibility defect, including
  one the reference has. An alternate presentation (ADR 0024) is compared on
  tasks, information, actions and focus, not on the reference's pixels.

### The result format

- `mikui-parity-result/1` stays as it is for the comparisons that write it. Its
  rows name the reference value `shadcn`, so writing a Base UI value there
  would change a field's meaning.
- New reference families, and new comparisons for Kit, use a new version,
  `mikui-parity-result/2` (name proposed), with neutral names for the two
  values, the reference family and pin on each row, and the four answers and
  provenance above. What `/1` calls `scenario` becomes `conditions`.
- `mikui-parity-captures/1` rejects unknown keys and any backend but `dom`, so
  it cannot be extended in place either: other renderers and reference families
  need its version 2.
- For later changes: a new optional field, whose absence has a defined meaning,
  keeps the version where readers accept unknown fields. A field removed,
  renamed or given another meaning, or a new status value, takes a new version.
  A reader refuses a version it does not know, and never guesses.
- Reading `/1` in the new terms starts with the report's `run` outcome: an
  aborted or incomplete run has no rows, and is kept as a runner error with its
  reason, not measured. Then, row by row: a row marked `missing` is not
  measured, although its status is `gap`; otherwise `pass` is measured and
  matching, and `gap` is measured and different, admitted when `known`. Counts
  are recomputed from the rows, because the report's `summary` counts missing
  rows as measured. An `unverified` entry is not measured, unless its reason is
  one of the two valid for not comparable.
- A `/1` report belongs to `shadcn-ui`, with no adapter, and to the one pin
  that agrees with everything the report recorded about its reference:
  revision, style, reference font, and the digests of the served reference and
  font files, in which the adaptations show. The names alone are not enough,
  because the fixture can change under the same revision. The font matters too:
  the same revision is measured with a normalized Lato and with the reference's
  own Geist, and these are two pins. Rows are credited only when the font
  observed on the reference confirms the one the report declares (for Geist,
  `font.shadcn.pinFaithful` is true; for Lato, `font.shadcn.normalized`). A
  report that fits no pin, or more than one, is credited to none.
  Environment fields other than the browser and fonts are unknown. Existing
  reports are neither rewritten nor converted, and keep the crediting of ADR
  0021 for their own pin until a version 2 result covers the same cell.
- Authored data (the registry) and generated data (results) stay in separate
  files. A generated list with an unknown entry or scenario, or one older than
  its source, fails a check.

### Registry entry

The spellings are proposals. ADR 0021 is revised under [issue
#1284](https://github.com/mikbry/ui/issues/1284).

Target shape, not implemented:

```json
{
  "name": "checkbox",
  "parts": ["root", "indicator"],
  "implementations": {
    "headless": "mikui_core::headless::Checkbox",
    "basic": "mikui_basic::Checkbox",
    "kit": "mikui_kit::Checkbox"
  },
  "references": {
    "shadcn-ui": [{ "pin": "<revision, style, font>", "mapping": "direct", "page": "checkbox" }],
    "base-ui": [{ "pin": "<package version>", "mapping": "direct", "module": "@base-ui/react/checkbox" }]
  },
  "scenarios": ["space-toggle", "label", "mixed", "disabled", "controlled", "rtl"],
  "adapters": [{ "id": "apple", "requires": "kit" }]
}
```

`adapters` says which adapters have rules for this entry; it creates no
reference family. Under #1284, ADR 0021's single `reference` field becomes
`references`, `recipe` and `implemented` become per implementation, the
crediting rule gains the reference, configuration and environment causes, and
`kind`'s value `recipe` (a composed page) needs a name that does not collide
with a style recipe.

### Four examples

- **Direct match: Checkbox under Basic.** Once a Base UI reference is pinned,
  the mapping is `direct` to its Checkbox. Scenario `space-toggle`: focus an
  enabled, named, unchecked box, press and release Space, expect one change and
  checked; repeat, expect one change and unchecked. A match is a `base-ui`
  result for that scenario on that renderer. It says nothing about colours.
- **Kit-only composition: Card.** `direct` to shadcn/ui and, once Base UI is
  pinned, `no-equivalent` there, as it has no card. Its `base-ui` cells are not
  comparable and listed; its style and bounds count under `shadcn-ui`.
- **Reference not available: any Basic entry today.** No `base-ui` reference is
  pinned, and the viewer's shadcn/ui references built on Base UI do not count
  as one, so its mapping is `pending`. Its cells are applicable and not
  measured, not excluded. The same holds when a pinned reference fails to load:
  runner error, not measured.
- **Platform fallback: a toolbar with Apple rules.** On a system without the
  requested material, the platform reports `unavailable` and the opaque
  fallback that was used. That is a correct `native` result for the fallback.
  It is not evidence that the material works.

### Not decided

- API and field spellings; where results are stored and for how long.
- Which shadcn/ui revision and style Kit is graded on, and when the
  `new-york-v4` pin is retired.
- Pixel thresholds for Graphics.
- Which checks a pull request must run, and which run only for a release.
- What a Console reference looks like beyond text, cell positions, input and
  the colours it can express.

## Consequences

- Wins: each claim names its evidence; Basic can be right without looking like
  shadcn/ui; adapters cannot raise or lower Kit's score; a pin or browser
  update shows as stale instead of silently passing.
- Costs: more pins to maintain and licences to keep; more cells that show as
  not measured, so early summaries look worse; runners must record more; a
  second format version to read during the transition; scenarios to author.
  Manual screen-reader runs go stale with any change to the digested sources
  until a tool computes a narrower set.
- Issue #1284 revises ADR 0021. Until then, this ADR wins where they differ,
  once confirmed.
- This ADR implements nothing.

## Alternatives considered

**One percentage across all references.** Rejected: it hides which claim fails,
and a well-measured reference family masks an unmeasured one.

**A separate catalogue per reference family or adapter.** Rejected: the lists
drift, as ADR 0021's Context shows.

**Judge Basic against shadcn/ui.** Rejected: Basic would fail for lacking a
look it does not claim, or would import Kit's styles.

**Extend `mikui-parity-result/1` in place.** Rejected: the value named `shadcn`
would hold something else, and old readers would misread it.

**Accept browser screenshots as evidence for a system material.** Rejected: the
browser does not draw it.
