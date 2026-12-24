//! The color-token catalog itself: [`ColorTokens`] (a full base set) and
//! [`ColorTokensRefinement`] (an optional partial override), mirroring Zed's
//! `ThemeColorsRefinement` pattern — formalizing what
//! `examples/shadcn-parity::light_theme()` already does ad hoc today
//! (`let mut theme = WgpuTheme::default(); theme.tokens.primary = ...;`).

use crate::Oklch;

/// Defines `ColorTokens`, `ColorTokensRefinement`, their conversions, and
/// `COLOR_TOKEN_FIELDS` from one field list, so a field can't be added to
/// the struct without also appearing in the table the drift test (see
/// `tests::tokens_css_drift`) walks.
macro_rules! color_tokens {
    ($( $field:ident => $css_var:literal ),+ $(,)?) => {
        /// Shadcn's neutral-base color-token catalog, as plain oklch spec
        /// data — one field per `tokens.css` custom property (see
        /// `examples/shadcn-parity/tokens.css`'s `:root`/`.dark` blocks).
        ///
        /// No renderer-specific blend-space correction lives here; that
        /// stays at each color-capable backend's own resolve step (see this
        /// crate's own doc comment).
        #[derive(Debug, Clone, Copy, PartialEq)]
        pub struct ColorTokens {
            $(
                #[doc = concat!("`--", $css_var, "`")]
                pub $field: Oklch,
            )+
        }

        /// A partial override of [`ColorTokens`] — every field optional, so
        /// a caller can swap just the tokens it actually wants to change
        /// (mirrors Zed's `ThemeColorsRefinement`). Deliberately **not**
        /// `#[non_exhaustive]`: struct-update syntax
        /// (`ColorTokensRefinement { primary: Some(..), ..Default::default() }`)
        /// from outside this crate is the whole point.
        #[derive(Debug, Clone, Copy, Default, PartialEq)]
        pub struct ColorTokensRefinement {
            $( pub $field: Option<Oklch>, )+
        }

        impl ColorTokens {
            /// Returns a copy of `self` with every field the refinement sets
            /// overridden, and every other field left as `self`'s own.
            pub fn refined(&self, refinement: &ColorTokensRefinement) -> ColorTokens {
                ColorTokens {
                    $( $field: refinement.$field.unwrap_or(self.$field), )+
                }
            }

            /// Applies a refinement in place, overriding only the fields it
            /// sets.
            pub fn refine(&mut self, refinement: &ColorTokensRefinement) {
                $(
                    if let Some(value) = refinement.$field {
                        self.$field = value;
                    }
                )+
            }

            /// Looks up a field by its Rust identifier (e.g. `"card_foreground"`).
            /// Used by the drift test below to walk every field without a
            /// second, hand-written list that could drift from the struct
            /// itself.
            #[cfg(test)]
            fn get(&self, field: &str) -> Option<Oklch> {
                match field {
                    $( stringify!($field) => Some(self.$field), )+
                    _ => None,
                }
            }
        }

        /// `(struct field name, pinned tokens.css custom-property name)` —
        /// the same pairing the drift test below uses to assert every
        /// [`ColorTokens`] field maps to a real `tokens.css` variable (and
        /// vice versa).
        pub const COLOR_TOKEN_FIELDS: &[(&str, &str)] = &[
            $( (stringify!($field), $css_var), )+
        ];
    };
}

color_tokens! {
    background => "background",
    foreground => "foreground",
    card => "card",
    card_foreground => "card-foreground",
    primary => "primary",
    primary_foreground => "primary-foreground",
    secondary => "secondary",
    secondary_foreground => "secondary-foreground",
    muted => "muted",
    muted_foreground => "muted-foreground",
    accent => "accent",
    accent_foreground => "accent-foreground",
    destructive => "destructive",
    border => "border",
    input => "input",
    ring => "ring",
}

impl ColorTokens {
    /// Blue accent on the neutral base, from shadcn/ui's legacy blue theme.
    pub fn blue(dark: bool) -> Self {
        let mut tokens = if dark { Self::dark() } else { Self::light() };
        tokens.primary = if dark {
            Oklch::new(0.424, 0.199, 265.638)
        } else {
            Oklch::new(0.488, 0.243, 264.376)
        };
        tokens.primary_foreground = Oklch::new(0.97, 0.014, 254.604);
        tokens.secondary = if dark {
            Oklch::new(0.274, 0.006, 286.033)
        } else {
            Oklch::new(0.967, 0.001, 286.375)
        };
        tokens.secondary_foreground = if dark {
            Oklch::new(0.985, 0.0, 0.0)
        } else {
            Oklch::new(0.21, 0.006, 285.885)
        };
        tokens
    }

    /// shadcn/ui's pinned "neutral" light-mode palette
    /// (`examples/shadcn-parity/tokens.css`'s `:root` block).
    pub fn light() -> Self {
        Self {
            background: Oklch::new(1.0, 0.0, 0.0),
            foreground: Oklch::new(0.145, 0.0, 0.0),
            card: Oklch::new(1.0, 0.0, 0.0),
            card_foreground: Oklch::new(0.145, 0.0, 0.0),
            primary: Oklch::new(0.205, 0.0, 0.0),
            primary_foreground: Oklch::new(0.985, 0.0, 0.0),
            secondary: Oklch::new(0.97, 0.0, 0.0),
            secondary_foreground: Oklch::new(0.205, 0.0, 0.0),
            muted: Oklch::new(0.97, 0.0, 0.0),
            muted_foreground: Oklch::new(0.556, 0.0, 0.0),
            accent: Oklch::new(0.97, 0.0, 0.0),
            accent_foreground: Oklch::new(0.205, 0.0, 0.0),
            destructive: Oklch::new(0.577, 0.245, 27.325),
            border: Oklch::new(0.922, 0.0, 0.0),
            input: Oklch::new(0.922, 0.0, 0.0),
            ring: Oklch::new(0.708, 0.0, 0.0),
        }
    }

    /// shadcn/ui's pinned "neutral" dark-mode palette
    /// (`examples/shadcn-parity/tokens.css`'s `.dark` block).
    pub fn dark() -> Self {
        Self {
            background: Oklch::new(0.145, 0.0, 0.0),
            foreground: Oklch::new(0.985, 0.0, 0.0),
            card: Oklch::new(0.205, 0.0, 0.0),
            card_foreground: Oklch::new(0.985, 0.0, 0.0),
            primary: Oklch::new(0.922, 0.0, 0.0),
            primary_foreground: Oklch::new(0.205, 0.0, 0.0),
            secondary: Oklch::new(0.269, 0.0, 0.0),
            secondary_foreground: Oklch::new(0.985, 0.0, 0.0),
            muted: Oklch::new(0.269, 0.0, 0.0),
            muted_foreground: Oklch::new(0.708, 0.0, 0.0),
            accent: Oklch::new(0.269, 0.0, 0.0),
            accent_foreground: Oklch::new(0.985, 0.0, 0.0),
            destructive: Oklch::new(0.704, 0.191, 22.216),
            border: Oklch::with_alpha(1.0, 0.0, 0.0, 0.10),
            input: Oklch::with_alpha(1.0, 0.0, 0.0, 0.15),
            ring: Oklch::new(0.556, 0.0, 0.0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refined_with_empty_refinement_is_identity() {
        let base = ColorTokens::dark();
        assert_eq!(base.refined(&ColorTokensRefinement::default()), base);
    }

    #[test]
    fn refined_overrides_only_the_given_field() {
        let base = ColorTokens::light();
        let override_value = Oklch::new(0.1, 0.2, 30.0);
        let refinement = ColorTokensRefinement {
            primary: Some(override_value),
            ..Default::default()
        };

        let refined = base.refined(&refinement);

        assert_eq!(refined.primary, override_value);
        assert_eq!(refined.secondary, base.secondary);
        assert_eq!(refined.background, base.background);
    }

    #[test]
    fn refine_mutates_only_the_given_field_in_place() {
        let mut tokens = ColorTokens::dark();
        let original_secondary = tokens.secondary;
        let override_value = Oklch::new(0.5, 0.0, 0.0);

        tokens.refine(&ColorTokensRefinement {
            ring: Some(override_value),
            ..Default::default()
        });

        assert_eq!(tokens.ring, override_value);
        assert_eq!(tokens.secondary, original_secondary);
    }

    #[test]
    fn get_resolves_every_declared_field_and_rejects_unknown_names() {
        let tokens = ColorTokens::light();
        for (field, _) in COLOR_TOKEN_FIELDS {
            assert!(tokens.get(field).is_some(), "missing field {field}");
        }
        assert_eq!(tokens.get("not-a-real-field"), None);
    }

    // --- Drift test (issue #548 acceptance criterion 3) -------------------
    //
    // Reads the *actual* pinned reference file instead of re-asserting the
    // literals above against themselves, so a future edit to
    // `tokens.css` (or to this crate's own light()/dark()) that lets them
    // diverge fails here rather than silently drifting.

    /// Extracts the body of a top-level `{ ... }` CSS block whose selector
    /// is `selector` (e.g. `:root`, `.dark`). Both blocks this test reads
    /// contain no nested braces.
    fn extract_block<'a>(css: &'a str, selector: &str) -> &'a str {
        let selector_at = css
            .find(selector)
            .unwrap_or_else(|| panic!("tokens.css has no {selector:?} selector"));
        let open = css[selector_at..]
            .find('{')
            .map(|i| selector_at + i + 1)
            .unwrap_or_else(|| panic!("{selector:?} selector has no opening brace"));
        let close = css[open..]
            .find('}')
            .map(|i| open + i)
            .unwrap_or_else(|| panic!("{selector:?} block has no closing brace"));
        &css[open..close]
    }

    /// Parses a CSS `oklch(L C H)` / `oklch(L C H / N%)` value.
    fn parse_oklch(value: &str) -> Oklch {
        let inner = value
            .strip_prefix("oklch(")
            .and_then(|rest| rest.strip_suffix(')'))
            .unwrap_or_else(|| panic!("not an oklch() value: {value:?}"));
        let (triplet, alpha_part) = match inner.split_once('/') {
            Some((triplet, alpha)) => (triplet.trim(), Some(alpha.trim())),
            None => (inner.trim(), None),
        };
        let mut components = triplet.split_whitespace().map(|n| {
            n.parse::<f32>()
                .unwrap_or_else(|_| panic!("bad oklch component {n:?} in {value:?}"))
        });
        let l = components
            .next()
            .unwrap_or_else(|| panic!("missing L in {value:?}"));
        let c = components
            .next()
            .unwrap_or_else(|| panic!("missing C in {value:?}"));
        let h = components
            .next()
            .unwrap_or_else(|| panic!("missing H in {value:?}"));
        let alpha = match alpha_part {
            Some(pct) => {
                pct.strip_suffix('%')
                    .unwrap_or_else(|| panic!("expected a percent alpha in {value:?}"))
                    .parse::<f32>()
                    .unwrap_or_else(|_| panic!("bad alpha percent in {value:?}"))
                    / 100.0
            }
            None => 1.0,
        };
        Oklch::with_alpha(l, c, h, alpha)
    }

    /// Every `--name: oklch(...)` custom property declared directly in
    /// `block` (one per line in `tokens.css` today). Non-color lines
    /// (`--radius*: calc(...)`, the multi-line `--font-sans`) are skipped.
    fn oklch_vars(block: &str) -> Vec<(&str, Oklch)> {
        block
            .lines()
            .filter_map(|line| {
                let line = line.trim();
                let rest = line.strip_prefix("--")?;
                let (name, value) = rest.split_once(':')?;
                let value = value.trim().trim_end_matches(';').trim();
                if !value.starts_with("oklch(") {
                    return None;
                }
                Some((name.trim(), parse_oklch(value)))
            })
            .collect()
    }

    /// Asserts `tokens` (as produced by `ColorTokens::light()`/`dark()`)
    /// matches `block` exactly, in both directions: every `tokens.css`
    /// color variable in the block has an equal-valued field (catching a
    /// value that silently drifted), and every declared field has a
    /// matching variable in the block (catching a field with no real
    /// `tokens.css` backing, or a renamed/removed variable).
    fn assert_matches_pinned_block(tokens: &ColorTokens, block: &str, block_name: &str) {
        let vars = oklch_vars(block);

        for (css_name, css_value) in &vars {
            // A popover's colours have no field of their own: a modal panel
            // is painted with the card's, so the two must stay equal.
            let css_name = match *css_name {
                "popover" => "card",
                "popover-foreground" => "card-foreground",
                name => name,
            };
            let (field_name, _) = COLOR_TOKEN_FIELDS
                .iter()
                .find(|(_, name)| *name == css_name)
                .unwrap_or_else(|| {
                    panic!(
                        "tokens.css's {block_name} block defines --{css_name}, \
                         which no ColorTokens field maps to"
                    )
                });
            let field_value = tokens.get(field_name).unwrap();
            assert_eq!(
                field_value, *css_value,
                "ColorTokens::{block_name}().{field_name} drifted from tokens.css's --{css_name}"
            );
        }

        for (field_name, css_name) in COLOR_TOKEN_FIELDS {
            assert!(
                vars.iter().any(|(name, _)| name == css_name),
                "ColorTokens field {field_name} has no matching --{css_name} \
                 in tokens.css's {block_name} block"
            );
        }
    }

    #[test]
    fn light_matches_pinned_tokens_css_root_block() {
        let css = include_str!("../../../examples/shadcn-parity/tokens.css");
        let root = extract_block(css, ":root");
        assert_matches_pinned_block(&ColorTokens::light(), root, "light");
    }

    #[test]
    fn dark_matches_pinned_tokens_css_dark_block() {
        let css = include_str!("../../../examples/shadcn-parity/tokens.css");
        let dark = extract_block(css, ".dark");
        assert_matches_pinned_block(&ColorTokens::dark(), dark, "dark");
    }

    // --- mikui-conformance (#591) consumer ---------------------------------
    //
    // Re-runs the same two drift tests above as a `mikui_conformance::Report`
    // checked through `KnownGaps`, so this crate's own ad hoc pin/extract/
    // compare pattern (the two tests above) is also exercised through the
    // shared harness — proving its `Oracle`/`Report`/`KnownGaps` types fit a
    // real pinned external oracle (`tokens.css`), not only
    // `mikui-graphics::conformance`'s own extraction coverage (see that crate's
    // `tests/conformance_known_gaps.rs`).

    #[test]
    fn light_and_dark_tokens_as_a_mikui_conformance_report_has_no_known_gaps() {
        use mikui_conformance::{CaseResult, KnownGaps, Oracle, Report};

        let css = include_str!("../../../examples/shadcn-parity/tokens.css");
        let mut cases = Vec::new();
        for (block_name, selector, tokens) in [
            ("light", ":root", ColorTokens::light()),
            ("dark", ".dark", ColorTokens::dark()),
        ] {
            let block = extract_block(css, selector);
            let vars = oklch_vars(block);
            for (field_name, css_name) in COLOR_TOKEN_FIELDS {
                let case_id = format!("{block_name}.{field_name}");
                match vars.iter().find(|(name, _)| name == css_name) {
                    Some((_, css_value)) => {
                        let field_value = tokens.get(field_name).unwrap();
                        if field_value == *css_value {
                            cases.push(CaseResult::pass(case_id));
                        } else {
                            cases.push(CaseResult::fail(
                                case_id,
                                format!(
                                    "ColorTokens::{block_name}().{field_name} = {field_value:?}, \
                                     tokens.css --{css_name} = {css_value:?}"
                                ),
                            ));
                        }
                    }
                    None => cases.push(CaseResult::fail(
                        case_id,
                        format!("no --{css_name} found in tokens.css's {block_name} block"),
                    )),
                }
            }
        }

        let report = Report::new(
            Oracle {
                id: "shadcn-ui-tokens",
                version: "shadcn-ui/ui@0e5b2e621a9ee4cf6a604bbe6c5c0d5b70561eb4",
                source: "examples/shadcn-parity/tokens.css",
            },
            cases,
        );
        // No known gaps: every ColorTokens field is expected to match
        // tokens.css exactly, same as the two drift tests above.
        if let Err(err) = KnownGaps::new([]).check(&report) {
            panic!("{err}\n\nfull coverage table:\n{}", report.coverage_table());
        }
    }
}
