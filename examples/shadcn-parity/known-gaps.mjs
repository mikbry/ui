// #590: the pre-existing, already-diagnosed-by-hand gaps `compare-computed-
// styles.mjs` (#406) finds every run, named explicitly so a future run can
// tell "a known gap, still open" from "a new regression" instead of just
// printing every mismatch undifferentiated (#590's own motivating
// complaint: gaps enumerable, not discovered by someone happening to look).
//
// Keyed by `${target}/${property}` (no `@ combo` suffix) — the same gap
// reproduces across every {theme, width, focus} combination this fixture
// captures (see README.md's "Computed-style diff workflow"), so one entry
// here covers all of them; `mikui_conformance::KnownGaps` is keyed the same
// way and tolerates a `case_id` appearing more than once in a `Report`.
//
// This is the "baseline/allowlist" half of #411: `compare-computed-
// styles.mjs` partitions its findings against this map (`compare-lib.mjs`'s
// `partitionFindings`) and exits non-zero on a finding that isn't listed
// here *or* on a listed entry that no longer reproduces (`staleKeys`) — so
// this map earns its keep only while real gaps are still open. #647 fixed
// all 34 pre-existing button/input/card gaps this map used to carry
// (line-height/padding on `.btn.parity-btn`, `shadow-xs`/`dark:bg-input/30`
// on `.text-field`, `.card`'s `rounded-xl` radius), so the map is empty
// again — add an entry here only for a newly-diagnosed, not-yet-fixed gap.
export const KNOWN_GAPS = {};
