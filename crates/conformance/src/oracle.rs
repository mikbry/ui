/// A pinned external ground-truth source (#591's "pin" step) — e.g. a
/// specific shadcn/ui release rendered by a specific pinned browser
/// version, or a vendored reference file like `examples/shadcn-parity/
/// tokens.css`. Every [`crate::Report`] carries one, so re-pinning to a
/// newer oracle version shows up as a visible, reviewable change to the
/// report rather than silently changing what "conformant" means.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Oracle {
    /// Short, stable identifier for the oracle (e.g. `"shadcn-ui"`,
    /// `"tokens-css"`). Used to tell two domains' reports apart; not
    /// required to be globally unique across every mikui conformance
    /// consumer, only within whatever is comparing reports.
    pub id: &'static str,
    /// The pinned version string (a package version, a browser version, a
    /// commit SHA — whatever "pinned" means for this oracle).
    pub version: &'static str,
    /// Where the pinned oracle lives (a URL, a vendored file path). Plain
    /// documentation, not resolved or fetched by this crate.
    pub source: &'static str,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oracle_is_plain_comparable_data() {
        let a = Oracle {
            id: "tokens-css",
            version: "shadcn/ui 2026-pinned",
            source: "examples/shadcn-parity/tokens.css",
        };
        let b = a;
        assert_eq!(a, b);
    }
}
