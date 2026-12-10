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
//! Each case below asserts one `NodeSnapshot::theme` field is resolved (a
//! pass) or left unset (a tracked gap) — checked per field, not via
//! `theme.is_some()` as a whole, so a future partial implementation can't
//! silently mark an unrelated still-unresolved field as covered. The three
//! `hover:`/`active:`/`focus:` cases are fixed fails rather than a
//! computed check: `conformance_snapshot` takes no interaction-state
//! parameter at all today, so there is nothing to extract and compare yet
//! — the case exists so the gap is enumerable in the report rather than
//! simply absent from it. If a future change resolves one of the gaps
//! listed here, this test fails with a "stale known gaps" error until the
//! corresponding entry is removed from `known_gaps()` below — #591's
//! anti-silent-rot half, same discipline as pretext's own known-failing-
//! case list. See `crates/style/src/tokens.rs`'s
//! `light_and_dark_tokens_as_a_mikui_conformance_report_has_no_known_gaps`
//! for this crate's other consumer, which does pin a real external oracle
//! (`examples/shadcn-parity/tokens.css`).

use mikui_conformance::{CaseResult, KnownGaps, Oracle, Report};
use mikui_core::components::{Button, Card, Mikui, Text as CoreText, TextField, View};
use mikui_core::headless::{ButtonVariant, TextVariant};
use mikui_layout::Size as LayoutSize;
use mikui_runtime::snapshot::KindSnapshot;
use mikui_text::BitmapTextSystem;
use mikui_wgpu::conformance::conformance_snapshot;
use mikui_wgpu::theme::WgpuTheme;
use mikui_wgpu::walker::WgpuLeafMeasure;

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
            cases.push(if node.theme.is_some() {
                CaseResult::pass(case_id)
            } else {
                CaseResult::fail(
                    case_id,
                    format!("Button {label:?} (disabled={disabled}) has no theme attached"),
                )
            });
            if !*disabled {
                // `conformance_snapshot` has no interaction-state parameter
                // to drive at all, so these can never be *computed* from
                // the fixture — a fixed fail, not a dynamic check, until
                // the API grows one to actually query.
                for state in ["hover", "active", "focus"] {
                    cases.push(CaseResult::fail(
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
            cases.push(if node.theme.is_some() {
                CaseResult::pass("card.theme")
            } else {
                CaseResult::fail("card.theme", "Card has no theme attached")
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
        .any(|c| c.case_id == "button.enabled.theme" && c.passed));
    assert!(report
        .cases
        .iter()
        .any(|c| c.case_id == "card.theme" && c.passed));
}
