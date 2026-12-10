use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::report::{Outcome, Report};

/// Explicitly tracked, known-failing [`crate::CaseResult::case_id`]s for one
/// [`Report`] (#591's "track known gaps explicitly rather than silently"
/// step — mirrors pretext's per-engine known-failing-case list). Keyed by
/// `case_id`; the value is the reason the gap exists, surfaced in
/// [`GapCheckError`]'s message so it names the tracking issue/explanation
/// instead of leaving a reader to guess.
#[derive(Debug, Clone, Default)]
pub struct KnownGaps {
    reasons: BTreeMap<String, &'static str>,
}

impl KnownGaps {
    /// Builds a manifest from `(case_id, reason)` pairs.
    pub fn new(gaps: impl IntoIterator<Item = (&'static str, &'static str)>) -> Self {
        Self {
            reasons: gaps
                .into_iter()
                .map(|(id, reason)| (id.to_string(), reason))
                .collect(),
        }
    }

    /// Checks `report` against this manifest, by `case_id` (not by
    /// position — a `case_id` can appear more than once in a [`Report`],
    /// e.g. one case per fixture variant sharing a gap) in three
    /// directions:
    ///
    /// - a failing `case_id` that is **not** listed here is an *unexpected
    ///   failure* — a real regression, not a known gap;
    /// - a listed gap whose every case **now passes** is a *stale gap* —
    ///   #591's anti-silent-rot half, the same discipline pretext's
    ///   known-failing list enforces: a gap list that can only grow, never
    ///   shrink, stops being trustworthy. Fixing the underlying case must
    ///   also update this manifest, in the same change.
    /// - a listed gap whose `case_id` **never appears** in `report` at all
    ///   is an *orphaned gap* — the fixture/case was renamed or removed out
    ///   from under the manifest, which would otherwise let that entry sit
    ///   unchecked forever (the same rot the stale-gap check exists to
    ///   catch, just from the other side).
    ///
    /// A [`crate::Outcome::Unsupported`] case is deliberately exempt from
    /// the *stale* side of this: nothing computes a real outcome for it,
    /// so it can never legitimately flip to passing on its own, and
    /// treating it as stale would falsely imply this manifest can
    /// auto-detect when it's been resolved. It can still be *orphaned*
    /// (its `case_id` disappearing is real drift either way), and an
    /// `Unsupported` outcome for an id with **no** listed gap at all still
    /// counts as seen, but is not an *unexpected failure* either — an
    /// `Unsupported` case has nothing to regress.
    ///
    /// A stale or orphaned gap's manifest reason travels with it into
    /// [`GapCheckError`], so the failure message names *why* the entry was
    /// tracked, not just its `case_id`.
    pub fn check(&self, report: &Report) -> Result<(), GapCheckError> {
        let mut seen_ids: BTreeSet<&str> = BTreeSet::new();
        let mut failing_ids: BTreeSet<&str> = BTreeSet::new();
        let mut unsupported_ids: BTreeSet<&str> = BTreeSet::new();
        for case in &report.cases {
            seen_ids.insert(case.case_id.as_str());
            match case.outcome {
                Outcome::Fail => {
                    failing_ids.insert(case.case_id.as_str());
                }
                Outcome::Unsupported => {
                    unsupported_ids.insert(case.case_id.as_str());
                }
                Outcome::Pass => {}
            }
        }

        let unexpected_failures: Vec<String> = failing_ids
            .iter()
            .filter(|id| !self.reasons.contains_key(**id))
            .map(|id| id.to_string())
            .collect();

        let stale_gaps: Vec<(String, &'static str)> = self
            .reasons
            .iter()
            .filter(|(id, _)| {
                seen_ids.contains(id.as_str())
                    && !failing_ids.contains(id.as_str())
                    && !unsupported_ids.contains(id.as_str())
            })
            .map(|(id, reason)| (id.clone(), *reason))
            .collect();

        let orphaned_gaps: Vec<(String, &'static str)> = self
            .reasons
            .iter()
            .filter(|(id, _)| !seen_ids.contains(id.as_str()))
            .map(|(id, reason)| (id.clone(), *reason))
            .collect();

        if unexpected_failures.is_empty() && stale_gaps.is_empty() && orphaned_gaps.is_empty() {
            Ok(())
        } else {
            Err(GapCheckError {
                unexpected_failures,
                stale_gaps,
                orphaned_gaps,
            })
        }
    }
}

/// [`KnownGaps::check`]'s failure: a case failed that wasn't a known gap, a
/// known gap now passes and should be removed from the manifest, a known
/// gap's `case_id` no longer appears in the report at all, or any
/// combination of the three. [`Self::stale_gaps`] and [`Self::orphaned_gaps`]
/// carry each entry's manifest reason alongside its `case_id`, so the
/// tracked explanation survives into the failure message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GapCheckError {
    pub unexpected_failures: Vec<String>,
    pub stale_gaps: Vec<(String, &'static str)>,
    pub orphaned_gaps: Vec<(String, &'static str)>,
}

impl fmt::Display for GapCheckError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if !self.unexpected_failures.is_empty() {
            writeln!(
                f,
                "unexpected conformance failures (not in the known-gaps manifest): {:?}",
                self.unexpected_failures
            )?;
        }
        if !self.stale_gaps.is_empty() {
            writeln!(
                f,
                "stale known gaps (now passing — remove from the manifest):"
            )?;
            for (id, reason) in &self.stale_gaps {
                writeln!(f, "  {id}: {reason}")?;
            }
        }
        if !self.orphaned_gaps.is_empty() {
            writeln!(
                f,
                "orphaned known gaps (case_id no longer appears in the report — remove from the manifest):"
            )?;
            for (id, reason) in &self.orphaned_gaps {
                writeln!(f, "  {id}: {reason}")?;
            }
        }
        Ok(())
    }
}

impl std::error::Error for GapCheckError {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CaseResult, Oracle};

    fn sample_oracle() -> Oracle {
        Oracle {
            id: "sample",
            version: "1",
            source: "test fixture",
        }
    }

    #[test]
    fn check_passes_when_every_failure_is_a_known_gap() {
        let report = Report::new(
            sample_oracle(),
            vec![
                CaseResult::pass("a"),
                CaseResult::fail("b", "not implemented"),
            ],
        );
        let gaps = KnownGaps::new([("b", "tracked in #1")]);
        assert!(gaps.check(&report).is_ok());
    }

    #[test]
    fn check_rejects_an_unlisted_failure() {
        let report = Report::new(sample_oracle(), vec![CaseResult::fail("b", "drifted")]);
        let gaps = KnownGaps::new([]);
        let err = gaps.check(&report).unwrap_err();
        assert_eq!(err.unexpected_failures, vec!["b".to_string()]);
        assert!(err.stale_gaps.is_empty());
        assert!(err.orphaned_gaps.is_empty());
    }

    #[test]
    fn check_rejects_a_known_gap_that_now_passes() {
        let report = Report::new(sample_oracle(), vec![CaseResult::pass("b")]);
        let gaps = KnownGaps::new([("b", "tracked in #1")]);
        let err = gaps.check(&report).unwrap_err();
        assert_eq!(err.stale_gaps, vec![("b".to_string(), "tracked in #1")]);
        assert!(err.unexpected_failures.is_empty());
        assert!(err.orphaned_gaps.is_empty());
    }

    #[test]
    fn check_rejects_a_known_gap_whose_case_id_never_appears() {
        let report = Report::new(sample_oracle(), vec![CaseResult::pass("a")]);
        let gaps = KnownGaps::new([("b", "tracked in #1")]);
        let err = gaps.check(&report).unwrap_err();
        assert_eq!(err.orphaned_gaps, vec![("b".to_string(), "tracked in #1")]);
        assert!(err.unexpected_failures.is_empty());
        assert!(err.stale_gaps.is_empty());
    }

    #[test]
    fn check_reports_all_three_kinds_of_mismatch_at_once() {
        let report = Report::new(
            sample_oracle(),
            vec![CaseResult::pass("stale"), CaseResult::fail("new", "drift")],
        );
        let gaps = KnownGaps::new([("stale", "tracked in #1"), ("orphaned", "tracked in #2")]);
        let err = gaps.check(&report).unwrap_err();
        assert_eq!(err.unexpected_failures, vec!["new".to_string()]);
        assert_eq!(err.stale_gaps, vec![("stale".to_string(), "tracked in #1")]);
        assert_eq!(
            err.orphaned_gaps,
            vec![("orphaned".to_string(), "tracked in #2")]
        );
    }

    #[test]
    fn a_known_gap_with_one_failing_and_one_passing_case_of_the_same_id_is_not_stale() {
        // Two fixture variants can share a `case_id` (one gap, several
        // cases). As long as at least one instance still fails, the gap is
        // real — it must not be judged stale just because some other
        // instance of the same id happens to pass.
        let report = Report::new(
            sample_oracle(),
            vec![CaseResult::pass("b"), CaseResult::fail("b", "still broken")],
        );
        let gaps = KnownGaps::new([("b", "tracked in #1")]);
        assert!(gaps.check(&report).is_ok());
    }

    #[test]
    fn a_known_gap_backed_only_by_an_unsupported_case_is_not_stale() {
        // Unsupported ≠ Pass: nothing here computes a real outcome for
        // this case_id, so it must never be judged "now passing" just
        // because it also isn't failing.
        let report = Report::new(
            sample_oracle(),
            vec![CaseResult::unsupported("b", "no api to check this yet")],
        );
        let gaps = KnownGaps::new([("b", "tracked in #1")]);
        assert!(gaps.check(&report).is_ok());
    }

    #[test]
    fn an_unlisted_unsupported_case_is_not_an_unexpected_failure() {
        // Unsupported has nothing to regress from, so it must not be
        // treated the same as an unlisted Fail.
        let report = Report::new(
            sample_oracle(),
            vec![CaseResult::unsupported("b", "no api to check this yet")],
        );
        let gaps = KnownGaps::new([]);
        assert!(gaps.check(&report).is_ok());
    }

    #[test]
    fn an_unsupported_known_gap_whose_case_id_disappears_is_still_orphaned() {
        let report = Report::new(sample_oracle(), vec![CaseResult::pass("a")]);
        let gaps = KnownGaps::new([("b", "tracked in #1")]);
        let err = gaps.check(&report).unwrap_err();
        assert_eq!(err.orphaned_gaps, vec![("b".to_string(), "tracked in #1")]);
    }

    #[test]
    fn display_mentions_all_three_sections_and_each_entrys_reason() {
        let err = GapCheckError {
            unexpected_failures: vec!["new".to_string()],
            stale_gaps: vec![("stale".to_string(), "tracked in #1")],
            orphaned_gaps: vec![("orphaned".to_string(), "tracked in #2")],
        };
        let message = err.to_string();
        assert!(message.contains("unexpected conformance failures"));
        assert!(message.contains("stale known gaps"));
        assert!(message.contains("stale: tracked in #1"));
        assert!(message.contains("orphaned known gaps"));
        assert!(message.contains("orphaned: tracked in #2"));
    }
}
