use crate::oracle::Oracle;

/// What one [`CaseResult`] found (#591).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Matched the oracle.
    Pass,
    /// Did not match the oracle — a real, checkable mismatch.
    Fail,
    /// A real, acknowledged gap that nothing here can actually *check*:
    /// there is no live data or API to extract and compare against yet
    /// (e.g. no interaction-state parameter exists to compute a `hover:`
    /// override from at all). Tracked so the gap is enumerable in a
    /// [`Report::coverage_table`] rather than silently absent from it, but
    /// — unlike [`Outcome::Fail`] — never counted as a *check* result:
    /// [`crate::KnownGaps::check`] deliberately excludes an `Unsupported`
    /// case from stale-gap detection, since nothing here ever computes a
    /// real outcome for it to flip to passing. Only a future change that
    /// adds real plumbing (switching the case to `Pass`/`Fail`) can resolve
    /// it, and that change necessarily touches this code, not the manifest
    /// alone.
    Unsupported,
}

/// Outcome of one named conformance check against a [`Oracle`] (#591's
/// "generate tests" step feeds these in bulk; a domain can also build one
/// by hand for a single assertion). `case_id` should be stable across runs
/// — it's the key [`crate::KnownGaps`] tracks gaps by.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaseResult {
    pub case_id: String,
    pub outcome: Outcome,
    /// Human-readable detail for a failing or unsupported case (what was
    /// expected vs. found, or why it can't be checked at all). `None` for
    /// a passing case.
    pub detail: Option<String>,
}

impl CaseResult {
    /// A case that matched the oracle.
    pub fn pass(case_id: impl Into<String>) -> Self {
        Self {
            case_id: case_id.into(),
            outcome: Outcome::Pass,
            detail: None,
        }
    }

    /// A case that did not match the oracle, with human-readable detail on
    /// why (what was expected vs. found, or why it's not implemented yet).
    pub fn fail(case_id: impl Into<String>, detail: impl Into<String>) -> Self {
        Self {
            case_id: case_id.into(),
            outcome: Outcome::Fail,
            detail: Some(detail.into()),
        }
    }

    /// A known gap this report can't actually check (see [`Outcome::Unsupported`]),
    /// with human-readable detail on why there's nothing to compute.
    pub fn unsupported(case_id: impl Into<String>, detail: impl Into<String>) -> Self {
        Self {
            case_id: case_id.into(),
            outcome: Outcome::Unsupported,
            detail: Some(detail.into()),
        }
    }
}

/// A batch of [`CaseResult`]s produced against one pinned [`Oracle`] —
/// #591's "generate tests" step's output, and the input [`crate::KnownGaps`]
/// checks.
#[derive(Debug, Clone)]
pub struct Report {
    pub oracle: Oracle,
    pub cases: Vec<CaseResult>,
}

impl Report {
    pub fn new(oracle: Oracle, cases: Vec<CaseResult>) -> Self {
        Self { oracle, cases }
    }

    /// `case_id`s of every [`Outcome::Fail`] case, in the order they appear
    /// in [`Self::cases`]. [`Outcome::Unsupported`] cases are real gaps too,
    /// but are not *failures* of a check — see that variant's docs.
    pub fn failing_case_ids(&self) -> Vec<&str> {
        self.cases
            .iter()
            .filter(|c| c.outcome == Outcome::Fail)
            .map(|c| c.case_id.as_str())
            .collect()
    }

    /// A plain-text `case_id: PASS|FAIL|UNSUPPORTED` table, one line per
    /// case in declaration order — so gaps are enumerable by reading a
    /// report rather than discovered by someone happening to look (#591's
    /// own motivating complaint). Diagnostic only; [`crate::KnownGaps::check`]
    /// is what a test should actually assert against.
    pub fn coverage_table(&self) -> String {
        let mut table = format!(
            "{} {} ({})\n",
            self.oracle.id, self.oracle.version, self.oracle.source
        );
        for case in &self.cases {
            let status = match case.outcome {
                Outcome::Pass => "PASS",
                Outcome::Fail => "FAIL",
                Outcome::Unsupported => "UNSUPPORTED",
            };
            table.push_str(&format!("  {status}  {}\n", case.case_id));
        }
        table
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_oracle() -> Oracle {
        Oracle {
            id: "sample",
            version: "1",
            source: "test fixture",
        }
    }

    #[test]
    fn failing_case_ids_returns_only_fail_outcomes_in_order() {
        let report = Report::new(
            sample_oracle(),
            vec![
                CaseResult::pass("a"),
                CaseResult::fail("b", "mismatch"),
                CaseResult::unsupported("c", "no api to check this yet"),
                CaseResult::fail("d", "not implemented"),
            ],
        );
        assert_eq!(report.failing_case_ids(), vec!["b", "d"]);
    }

    #[test]
    fn coverage_table_lists_every_case_with_its_status() {
        let report = Report::new(
            sample_oracle(),
            vec![
                CaseResult::pass("a"),
                CaseResult::fail("b", "mismatch"),
                CaseResult::unsupported("c", "no api to check this yet"),
            ],
        );
        let table = report.coverage_table();
        assert!(table.contains("sample 1 (test fixture)"));
        assert!(table.contains("PASS  a"));
        assert!(table.contains("FAIL  b"));
        assert!(table.contains("UNSUPPORTED  c"));
    }
}
