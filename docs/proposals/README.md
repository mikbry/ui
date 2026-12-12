# Proposals

This directory holds **proposed, not-yet-decided** design directions for
mikui — the complement to [`docs/architecture/`](../architecture/README.md).

The ADR series is explicitly reserved for "load-bearing architectural
decisions... already made" (see the
[ADR index](../architecture/README.md)). A proposal belongs here instead
when the design intent is real and worth preserving, but the decision has
not been made yet — most commonly because the work is an unscheduled
future candidate. This mirrors how other projects split a decision log
(ADRs) from a request-for-comments / design-proposal track (e.g. the Rust
language's `rfcs` repo, Kubernetes KEPs): the proposal is where design
intent and open questions live before anyone accepts a shape; the ADR is
where an accepted shape gets a permanent record.

## Index

- [Proposal 0002 — Text shaping contract and source-cluster proof](0002-text-shaping.md)
  — Isolated #302 design and fixture prototype; production integration and
  script coverage remain pending. Coordinates cluster fallback with #273.
- [Proposal 0001 — RSX-style proc-macro: JSX-like syntax lowering into AppTree](0001-rsx-proc-macro.md)
  — A `syn`/`quote` proc-macro that lowers JSX-like syntax into the same
  `mikui_runtime::AppTree` the builder API produces. Sprint 7+ candidate;
  not currently scheduled. Originally tracked in issue #76.

## Format conventions

Proposals use the same numbering scheme as ADRs, in their own sequence.

### File naming

`NNNN-short-kebab-case-name.md` — four-digit zero-padded sequence number
(starting at `0001` in this directory's own sequence), followed by a short
hyphenated descriptor. Numbers are append-only.

### Section structure

Every proposal has these sections, in this order:

- **Status** — `Proposed` (not yet scheduled or accepted), `Scheduled`
  (picked up for a named sprint), or `Promoted to ADR NNNN` (accepted and
  superseded by a real ADR once implemented). Include the date the
  proposal was written.
- **Motivation** — why this direction matters; what gap it closes.
- **Design sketch** — the shape of the proposed solution, illustrated with
  example code or syntax where useful. This is a sketch, not a spec — it
  is expected to change once implementation starts.
- **Scope and prerequisites** — what must happen before or during
  implementation (re-adding a deleted crate, a mandatory pre-implementation
  review, decisions still open, etc.).
- **Out of scope** — what this proposal explicitly does not cover.
- **Dependencies** — related issues/ADRs this builds on or is blocked by.

### When to write a proposal

- A design direction is worth preserving (e.g. it was deliberately deferred
  rather than abandoned) but nothing has been decided or scheduled yet.
- The content would otherwise live only in an issue body, where it risks
  getting lost in the audit/roadmap churn.

### When a proposal becomes an ADR

Once a proposal is picked up, reviewed (per this repo's substrate-tier
pre-implementation review requirement, where applicable), and actually
implemented, the accepted shape gets its own ADR under
[`docs/architecture/`](../architecture/README.md) describing what was
actually decided and built. The proposal's Status is then updated to
`Promoted to ADR NNNN` rather than deleted, so the history of how the
design intent evolved stays visible.
