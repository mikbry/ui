//! Shared pin-oracle / extract / gen-tests / track-gaps conformance harness
//! primitives (#591).
//!
//! #577's issue thread researched two real precedents for conformance
//! testing against an external ground truth — Taffy's `test_fixtures/flex/
//! *.html` + `getchrome` + `gentest` pipeline, and pretext's per-engine
//! known-failing-case tracking — and found they share one shape:
//!
//! 1. **Pin** a real, versioned external oracle.
//! 2. **Extract** structured expected output from it systematically.
//! 3. **Generate** mikui-side regression tests/checks from that output.
//! 4. **Track** known gaps explicitly rather than hiding them.
//!
//! mikui already has two independently-invented, ad hoc instances of this
//! exact shape:
//!
//! - `mikui-style`'s `light_matches_pinned_tokens_css_root_block` /
//!   `dark_matches_pinned_tokens_css_dark_block` tests (#548, `crates/
//!   style/src/tokens.rs`): pin `examples/shadcn-parity/tokens.css` (a
//!   hand-vendored real shadcn/ui file) as the oracle, parse it as the
//!   extraction step, and diff it against `ColorTokens::light()`/`dark()`
//!   in both directions — pin/extract/compare, no gap tracking (every
//!   token is expected to match exactly, with no known exceptions). This
//!   crate adds a second test alongside them,
//!   `light_and_dark_tokens_as_a_mikui_conformance_report_has_no_known_gaps`,
//!   that re-runs the same comparison as a [`Report`] checked through
//!   [`KnownGaps`], proving the harness's types fit a real pinned-file
//!   oracle, not only #577's own.
//! - `mikui-graphics`'s `conformance_snapshot` (#577, extended #589,
//!   `crates/graphics/src/conformance.rs`): extracts computed layout + a
//!   depth-first, ancestor-aware slice of resolved theme from a real
//!   `mikui-layout` pass, attached to a
//!   `mikui_runtime::snapshot::TreeSnapshot`; its own module doc
//!   prose-lists what it resolves and the one remaining real gap
//!   (`render_button`'s `focus:` state has no color override to extract
//!   at all — only a ring).
//!
//! This crate ships the two pieces every such domain needs regardless of
//! what it extracts from or compares: an [`Oracle`] pin descriptor and a
//! [`Report`]/[`KnownGaps`] pair that enforces step 4 in both directions —
//! an unlisted failure fails the check (a real regression), and a listed
//! gap whose case has started passing also fails the check (forcing the
//! manifest to be kept honest instead of growing without bound). A gap
//! that can't be checked at all yet (no live data/API to extract and
//! compare — [`Outcome::Unsupported`]) is tracked for visibility
//! without pretending the manifest can auto-detect when it's resolved.
//!
//! ## Scope
//!
//! This crate does **not** ship an extractor for any particular oracle
//! (a pinned-browser shadcn/ui harness, a CSS/layout fixture renderer, a
//! text-shaping oracle, a platform-native one). #591's own issue body is
//! explicit that deciding those extractors' shape should happen once a
//! concrete domain (#590, for shadcn/ui) exists to generalize a second
//! *extraction* pattern from — this crate generalizes only the
//! oracle-pin/track-gaps shape, which already has two independent,
//! existing instances to generalize from (listed above). #590 and any
//! future CSS/text/platform-native conformance work are expected to
//! produce their own [`CaseResult`]s and plug them into a [`Report`] +
//! [`KnownGaps`] pair from this crate, the same way the wgpu-domain
//! consumer test in `crates/graphics/tests/conformance_known_gaps.rs` does for
//! #577's existing extraction.

mod gaps;
mod oracle;
mod report;

pub use gaps::{GapCheckError, KnownGaps};
pub use oracle::Oracle;
pub use report::{CaseResult, Outcome, Report};
