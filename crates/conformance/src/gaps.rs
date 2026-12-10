use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::report::Report;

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

    /// Checks `report` against this manifest in both directions:
    ///
    /// - a failing case whose `case_id` is **not** listed here is an
    ///   *unexpected failure* — a real regression, not a known gap;
    /// - a listed gap whose case **now passes** is a *stale gap* — #591's
    ///   anti-silent-rot half, the same discipline pretext's known-failing
    ///   list enforces: a gap list that can only grow, never shrink, stops
    ///   being trustworthy. Fixing the underlying case must also update
    ///   this manifest, in the same change.
    pub fn check(&self, report: &Report) -> Result<(), GapCheckError> {
        let unexpected_failures: Vec<String> = report
            .cases
            .iter()
            .filter(|c| !c.passed && !self.reasons.contains_key(c.case_id.as_str()))
            .map(|c| c.case_id.clone())
            .collect();

        let passing: BTreeSet<&str> = report
            .cases
            .iter()
            .filter(|c| c.passed)
            .map(|c| c.case_id.as_str())
            .collect();
        let stale_gaps: Vec<String> = self
            .reasons
            .keys()
            .filter(|id| passing.contains(id.as_str()))
            .cloned()
            .collect();

        if unexpected_failures.is_empty() && stale_gaps.is_empty() {
            Ok(())
        } else {
            Err(GapCheckError {
                unexpected_failures,
                stale_gaps,
            })
        }
    }
}

/// [`KnownGaps::check`]'s failure: a case failed that wasn't a known gap,
/// a known gap now passes and should be removed from the manifest, or
/// both.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GapCheckError {
    pub unexpected_failures: Vec<String>,
    pub stale_gaps: Vec<String>,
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
                "stale known gaps (now passing — remove from the manifest): {:?}",
                self.stale_gaps
            )?;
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
    }

    #[test]
    fn check_rejects_a_known_gap_that_now_passes() {
        let report = Report::new(sample_oracle(), vec![CaseResult::pass("b")]);
        let gaps = KnownGaps::new([("b", "tracked in #1")]);
        let err = gaps.check(&report).unwrap_err();
        assert_eq!(err.stale_gaps, vec!["b".to_string()]);
        assert!(err.unexpected_failures.is_empty());
    }

    #[test]
    fn check_reports_both_kinds_of_mismatch_at_once() {
        let report = Report::new(
            sample_oracle(),
            vec![CaseResult::pass("stale"), CaseResult::fail("new", "drift")],
        );
        let gaps = KnownGaps::new([("stale", "tracked in #1")]);
        let err = gaps.check(&report).unwrap_err();
        assert_eq!(err.unexpected_failures, vec!["new".to_string()]);
        assert_eq!(err.stale_gaps, vec!["stale".to_string()]);
    }

    #[test]
    fn display_mentions_both_sections_when_present() {
        let err = GapCheckError {
            unexpected_failures: vec!["new".to_string()],
            stale_gaps: vec!["stale".to_string()],
        };
        let message = err.to_string();
        assert!(message.contains("unexpected conformance failures"));
        assert!(message.contains("stale known gaps"));
    }
}
