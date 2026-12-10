//! A `mikui-conformance` (#591) consumer that tracks
//! `mikui_wgpu::conformance::conformance_snapshot` (#577)'s own *extraction
//! coverage* — not an external-oracle comparison; `conformance_snapshot`
//! resolves theme values against `mikui-wgpu`'s own `WgpuTheme`, so there
//! is no outside ground truth here to pin, only "does this node kind's
//! theme get attached at all". It turns `conformance.rs`'s own module
//! doc's prose gap list — "`TextField` (idle or otherwise), every
//! `hover:`/`active:`/`focus:` override, and `Text`/`TextField` color" —
//! into a [`mikui_conformance::KnownGaps`] manifest that's actually
//! checked, instead of only documented.
//!
//! Each case below checks the *specific* `NodeSnapshot::theme` fields
//! `conformance.rs` actually promises for that node kind (not
//! `theme.is_some()` as a whole, which an empty-but-`Some`
//! `ResolvedTheme` would satisfy vacuously), so a future partial
//! implementation can't silently mark a still-unresolved field as
//! covered. The three `hover:`/`active:`/`focus:` cases are
//! [`mikui_conformance::Outcome::Unsupported`], not a computed pass/fail:
//! `conformance_snapshot` takes no interaction-state parameter at all
//! today, so there is nothing here to extract and compare — the case
//! exists so the gap is enumerable in the report rather than simply
//! absent from it, without pretending `known_gaps().check` can
//! auto-detect when one of them has actually been implemented (an
//! `Unsupported` case is exempt from stale-gap detection; see that type's
//! docs). If a future change resolves one of the `Fail`-outcome gaps
//! listed here, this test fails with a "stale known gaps" error until the
//! corresponding entry is removed from `known_gaps()` below — #591's
//! anti-silent-rot half, same discipline as pretext's own known-failing-
//! case list. See `crates/style/src/tokens.rs`'s
//! `light_and_dark_tokens_as_a_mikui_conformance_report_has_no_known_gaps`
//! for this crate's other consumer, which does pin a real external oracle
//! (`examples/shadcn-parity/tokens.css`).

use mikui_conformance::{CaseResult, KnownGaps, Oracle, Outcome, Report};
use mikui_core::components::{Button, Card, Mikui, Text as CoreText, TextField, View};
use mikui_core::headless::{ButtonVariant, TextVariant};
use mikui_layout::Size as LayoutSize;
use mikui_runtime::snapshot::{KindSnapshot, ResolvedTheme};
use mikui_text::BitmapTextSystem;
use mikui_wgpu::conformance::conformance_snapshot;
use mikui_wgpu::theme::WgpuTheme;
use mikui_wgpu::walker::WgpuLeafMeasure;

/// A `Button`'s full idle theme, as `conformance_snapshot` attaches it for
/// an *enabled* button today: fill, border, text color, and label font
/// size all set together (see `crates/wgpu/src/conformance.rs`). Checked
/// field-by-field, not via `theme.is_some()`, so a `ResolvedTheme` with
/// every field cleared (still `Some`, just empty) does not vacuously count
/// as complete.
fn button_theme_is_complete(theme: Option<ResolvedTheme>) -> bool {
    theme.is_some_and(|t| {
        t.fill.is_some() && t.border.is_some() && t.text.is_some() && t.font_size_px.is_some()
    })
}

/// A `Card`'s idle theme, as `conformance_snapshot` attaches it today:
/// fill + border (it has no text/font_size_px at all — see
/// `conformance.rs`). Checked field-by-field for the same reason as
/// [`button_theme_is_complete`].
fn card_theme_is_complete(theme: Option<ResolvedTheme>) -> bool {
    theme.is_some_and(|t| t.fill.is_some() && t.border.is_some())
}

fn sample_app() -> Mikui {
    Mikui::new().child(
        View::new()
            .class("flex items-center justify-between px-4 h-16")
            .child(CoreText::new("miklabs/ui").variant(TextVariant::Heading2))
            .child(Button::new("GitHub").variant(ButtonVariant::Ghost))
            .child(Button::new("Disabled").disabled(true))
            .child(Card::new().class("p-6"))
            .child(TextField::new("placeholder")),
    )
}

/// `conformance.rs`'s own module doc's gap list (#577), as a checked
/// manifest. The reason string is what a `GapCheckError` surfaces if a
/// gap goes stale.
fn known_gaps() -> KnownGaps {
    KnownGaps::new([
        (
            "button.disabled.theme",
            "disabled Button's real idle look is dimmed/composited against \
             its ambient backdrop — conformance_snapshot tracks no ancestor \
             state (#577)",
        ),
        (
            "button.hover.theme",
            "conformance_snapshot takes no interaction-state parameter at \
             all, so a hover: class override can never be computed from it \
             today (#577)",
        ),
        (
            "button.active.theme",
            "conformance_snapshot takes no interaction-state parameter at \
             all, so an active: class override can never be computed from \
             it today (#577)",
        ),
        (
            "button.focus.theme",
            "conformance_snapshot takes no interaction-state parameter at \
             all, so a focus: class override can never be computed from it \
             today (#577)",
        ),
        (
            "text.color",
            "Text color depends on ambient ancestor foreground inheritance \
             — conformance_snapshot's flat per-node callback has none (#577)",
        ),
        (
            "text_field.idle_colors",
            "TextField idle fill/border colors are not attached at all yet \
             — tracked as a follow-up in conformance.rs's own module doc \
             (#577)",
        ),
        (
            "text_field.color",
            "TextField text color is not attached at all yet — tracked as \
             a follow-up in conformance.rs's own module doc (#577)",
        ),
    ])
}

fn build_report() -> Report {
    let app = sample_app();
    let text_system = BitmapTextSystem::new();
    let theme = WgpuTheme::default();
    let measure = WgpuLeafMeasure {
        theme: &theme,
        text_system: &text_system,
        slug_font_id: None,
        slug_font_id_bold: None,
        slug_font_id_medium: None,
        viewport_width: 800.0,
    };
    let mut snapshot = conformance_snapshot(app.tree(), LayoutSize::new(800.0, 600.0), &measure);

    let mut cases = Vec::new();
    snapshot.for_each_node_mut(&mut |node| match &node.kind {
        KindSnapshot::Button {
            label, disabled, ..
        } => {
            let case_id = if *disabled {
                "button.disabled.theme"
            } else {
                "button.enabled.theme"
            };
            cases.push(if button_theme_is_complete(node.theme) {
                CaseResult::pass(case_id)
            } else {
                CaseResult::fail(
                    case_id,
                    format!(
                        "Button {label:?} (disabled={disabled}) theme is \
                         incomplete: {:?}",
                        node.theme
                    ),
                )
            });
            if !*disabled {
                // `conformance_snapshot` has no interaction-state parameter
                // to drive at all, so there is nothing to extract and
                // compare for these yet — `Outcome::Unsupported`, not a
                // computed pass/fail, and exempt from stale-gap detection
                // (see this file's module doc and `Outcome::Unsupported`'s
                // own docs).
                for state in ["hover", "active", "focus"] {
                    cases.push(CaseResult::unsupported(
                        format!("button.{state}.theme"),
                        format!(
                            "conformance_snapshot has no interaction-state \
                             parameter to compute a {state}: override for \
                             Button {label:?}"
                        ),
                    ));
                }
            }
        }
        KindSnapshot::Card => {
            cases.push(if card_theme_is_complete(node.theme) {
                CaseResult::pass("card.theme")
            } else {
                CaseResult::fail(
                    "card.theme",
                    format!("Card theme is incomplete: {:?}", node.theme),
                )
            });
        }
        KindSnapshot::Text { content, .. } => {
            let has_color = node.theme.is_some_and(|t| t.text.is_some());
            cases.push(if has_color {
                CaseResult::pass("text.color")
            } else {
                CaseResult::fail(
                    "text.color",
                    format!("Text {content:?} has no resolved color"),
                )
            });
        }
        KindSnapshot::TextField { .. } => {
            // Checked field-by-field, not via `theme.is_some()` as a whole:
            // a future partial implementation that attaches only one field
            // (e.g. font size) must not silently mark the other, still-
            // unresolved fields as covered.
            let idle_colors = node
                .theme
                .is_some_and(|t| t.fill.is_some() && t.border.is_some());
            cases.push(if idle_colors {
                CaseResult::pass("text_field.idle_colors")
            } else {
                CaseResult::fail(
                    "text_field.idle_colors",
                    "TextField has no idle fill/border theme attached",
                )
            });

            let has_color = node.theme.is_some_and(|t| t.text.is_some());
            cases.push(if has_color {
                CaseResult::pass("text_field.color")
            } else {
                CaseResult::fail("text_field.color", "TextField has no resolved text color")
            });
        }
        _ => {}
    });

    Report::new(
        Oracle {
            id: "wgpu-conformance-snapshot-coverage",
            version: "mikui-wgpu WgpuTheme::default()",
            source: "crates/wgpu/src/conformance.rs",
        },
        cases,
    )
}

#[test]
fn conformance_snapshot_matches_its_own_documented_known_gaps() {
    let report = build_report();
    if let Err(err) = known_gaps().check(&report) {
        panic!("{err}\n\nfull coverage table:\n{}", report.coverage_table());
    }
}

#[test]
fn an_enabled_buttons_theme_and_a_cards_theme_are_not_known_gaps() {
    // Sanity check that the manifest isn't vacuously satisfied by every
    // case failing — these two are expected to pass outright.
    let report = build_report();
    assert!(report
        .cases
        .iter()
        .any(|c| c.case_id == "button.enabled.theme" && c.outcome == Outcome::Pass));
    assert!(report
        .cases
        .iter()
        .any(|c| c.case_id == "card.theme" && c.outcome == Outcome::Pass));
}

#[test]
fn a_button_theme_with_every_field_cleared_is_not_considered_complete() {
    // Regression guard for the real bug this replaced: `theme.is_some()`
    // alone is satisfied by an empty-but-`Some` `ResolvedTheme`, which
    // would let a partially-implemented disabled-Button theme resolver
    // show up as "complete" even with every field still unset.
    let empty = Some(ResolvedTheme::default());
    assert!(!button_theme_is_complete(empty));
    assert!(!card_theme_is_complete(empty));
}

#[test]
fn a_button_theme_missing_just_one_field_is_not_considered_complete() {
    use mikui_runtime::snapshot::Rgba;
    let swatch = Rgba {
        r: 0,
        g: 0,
        b: 0,
        a: 255,
    };
    let missing_text = Some(ResolvedTheme {
        fill: Some(swatch),
        border: Some(swatch),
        text: None,
        font_size_px: Some(14.0),
    });
    assert!(!button_theme_is_complete(missing_text));

    let full = Some(ResolvedTheme {
        fill: Some(swatch),
        border: Some(swatch),
        text: Some(swatch),
        font_size_px: Some(14.0),
    });
    assert!(button_theme_is_complete(full));
    // Card only ever claims fill + border, regardless of text/font_size_px.
    assert!(card_theme_is_complete(full));
}
