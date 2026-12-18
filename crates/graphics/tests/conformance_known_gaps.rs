//! A `mikui-conformance` (#591) consumer that tracks
//! `mikui_graphics::conformance::conformance_snapshot` (#577, extended #589)'s
//! own *extraction coverage* — not an external-oracle comparison;
//! `conformance_snapshot` resolves theme values against `mikui-graphics`'s own
//! `WgpuTheme`, so there is no outside ground truth here to pin, only "does
//! this node kind's theme get attached at all". It turns `conformance.rs`'s
//! own module doc's prose gap list into a [`mikui_conformance::KnownGaps`]
//! manifest that's actually checked, instead of only documented.
//!
//! Each case below checks the *specific* `NodeSnapshot::theme` fields
//! `conformance.rs` actually promises for that node kind (not
//! `theme.is_some()` as a whole, which an empty-but-`Some`
//! `ResolvedTheme` would satisfy vacuously), so a future partial
//! implementation can't silently mark a still-unresolved field as
//! covered. `button.focus.theme` is the one remaining
//! [`mikui_conformance::Outcome::Unsupported`] case — not a gap #589 left
//! open, but a real ceiling: `render_button` paints no `focus:` color
//! override at all (only a focus *ring*, outside
//! [`mikui_runtime::snapshot::ResolvedTheme`]'s own fields — see
//! `crates/graphics/src/conformance.rs`'s "Interaction state" doc section), so
//! there is nothing for this builder to extract and compare there,
//! regardless of what interaction state a caller opts in. An `Unsupported`
//! case is exempt from stale-gap detection (see that type's docs). If a
//! future change resolves one of the `Fail`-outcome gaps listed here, this
//! test fails with a "stale known gaps" error until the corresponding
//! entry is removed from `known_gaps()` below — #591's anti-silent-rot
//! half, same discipline as pretext's own known-failing-case list. See
//! `crates/style/src/tokens.rs`'s
//! `light_and_dark_tokens_as_a_mikui_conformance_report_has_no_known_gaps`
//! for this crate's other consumer, which does pin a real external oracle
//! (`examples/shadcn-parity/tokens.css`).

use mikui_conformance::{CaseResult, KnownGaps, Oracle, Outcome, Report};
use mikui_core::components::{Button, Card, Mikui, Text as CoreText, TextField, View};
use mikui_core::headless::{ButtonVariant, TextVariant};
use mikui_graphics::conformance::{conformance_snapshot, ConformanceInteractionState};
use mikui_graphics::theme::WgpuTheme;
use mikui_graphics::walker::WgpuLeafMeasure;
use mikui_layout::Size as LayoutSize;
use mikui_runtime::snapshot::{KindSnapshot, ResolvedTheme};
use mikui_runtime::NodeKind;
use mikui_text::BitmapTextSystem;

/// A `Button`'s full theme, as `conformance_snapshot` attaches it today
/// (#589: enabled *and* disabled): fill, border, text color, and label font
/// size all set together (see `crates/graphics/src/conformance.rs`). Checked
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

/// A `TextField`'s full theme (#589): fill, border, text color, and font
/// size all set together — the same shape as [`button_theme_is_complete`],
/// checked field-by-field for the same reason.
fn text_field_theme_is_complete(theme: Option<ResolvedTheme>) -> bool {
    theme.is_some_and(|t| {
        t.fill.is_some()
            && t.border.is_some()
            && t.text.is_some()
            && t.placeholder.is_some()
            && t.font_size_px.is_some()
    })
}

fn sample_app() -> Mikui {
    Mikui::new().child(
        View::new()
            .class("flex items-center justify-between px-4 h-16")
            .child(CoreText::new("miklabs/ui").variant(TextVariant::Heading2))
            .child(
                Button::new("GitHub")
                    .variant(ButtonVariant::Ghost)
                    .class("hover:bg-accent active:text-foreground"),
            )
            .child(Button::new("Disabled").disabled(true))
            .child(Card::new().class("p-6"))
            .child(TextField::new("placeholder")),
    )
}

/// `conformance.rs`'s own module doc's remaining gap list, as a checked
/// manifest.
fn known_gaps() -> KnownGaps {
    KnownGaps::new([(
        "button.focus.theme",
        "render_button paints no focus: color override at all — only a focus ring, which \
         mikui_runtime::snapshot::ResolvedTheme has no field for — so there is nothing for \
         conformance_snapshot to extract and compare here, regardless of interaction-state \
         opt-in (#589)",
    )])
}

/// `button_id`/`github_button_id` let the hover/active cases below name the
/// exact node `ConformanceInteractionState` should opt in for — found once,
/// up front, rather than re-walking the tree per case.
fn find_button_id(app: &Mikui, label: &str) -> mikui_runtime::NodeId {
    app.tree()
        .nodes()
        .find(|node| matches!(&node.kind, NodeKind::Button(b) if b.label == label))
        .unwrap_or_else(|| panic!("fixture has a Button labeled {label:?}"))
        .id
}

fn build_report() -> Report {
    let app = sample_app();
    let github_button_id = find_button_id(&app, "GitHub");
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

    let mut idle_snapshot = conformance_snapshot(
        app.tree(),
        LayoutSize::new(800.0, 600.0),
        &measure,
        ConformanceInteractionState::default(),
    );
    // #589: one `ConformanceInteractionState` per call (see
    // `conformance.rs`'s "Interaction state" doc section) — a second,
    // hovered-only snapshot of the same tree is how `button.hover.theme`
    // below actually gets a real `hover:`/built-in-active-fallback color to
    // compare, instead of staying `Unsupported` forever.
    let mut hovered_snapshot = conformance_snapshot(
        app.tree(),
        LayoutSize::new(800.0, 600.0),
        &measure,
        ConformanceInteractionState {
            hovered_node: Some(github_button_id),
            ..ConformanceInteractionState::default()
        },
    );
    let mut armed_snapshot = conformance_snapshot(
        app.tree(),
        LayoutSize::new(800.0, 600.0),
        &measure,
        ConformanceInteractionState {
            armed_node: Some(github_button_id),
            ..ConformanceInteractionState::default()
        },
    );

    let idle_github_theme = {
        let mut found = None;
        idle_snapshot.for_each_node_mut(&mut |node| {
            if let KindSnapshot::Button { label, .. } = &node.kind {
                if label == "GitHub" {
                    found = node.theme;
                }
            }
        });
        found
    };

    let mut cases = Vec::new();
    idle_snapshot.for_each_node_mut(&mut |node| match &node.kind {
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
            // `button.focus.theme`: see this file's own module doc and
            // `known_gaps()` above for why this stays `Unsupported` rather
            // than becoming a computed pass/fail.
            if !*disabled {
                cases.push(CaseResult::unsupported(
                    "button.focus.theme",
                    format!(
                        "render_button paints no focus: color override to extract for Button \
                         {label:?} — only a focus ring, outside ResolvedTheme's own fields"
                    ),
                ));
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
            cases.push(if text_field_theme_is_complete(node.theme) {
                CaseResult::pass("text_field.theme")
            } else {
                CaseResult::fail(
                    "text_field.theme",
                    format!("TextField theme is incomplete: {:?}", node.theme),
                )
            });
        }
        _ => {}
    });

    let hover_theme = {
        let mut found = None;
        hovered_snapshot.for_each_node_mut(&mut |node| {
            if let KindSnapshot::Button { label, .. } = &node.kind {
                if label == "GitHub" {
                    found = node.theme;
                }
            }
        });
        found
    };
    // Complete-but-unchanged would also be satisfied by an idle snapshot
    // (an idle Button's theme is complete too) — require `hover:bg-accent`
    // to have actually repainted the fill, not just left a complete-looking
    // theme in place, so this case can't pass vacuously.
    cases.push(
        if button_theme_is_complete(hover_theme)
            && hover_theme.and_then(|t| t.fill) != idle_github_theme.and_then(|t| t.fill)
        {
            CaseResult::pass("button.hover.theme")
        } else {
            CaseResult::fail(
                "button.hover.theme",
                format!(
                    "hovered Button theme is incomplete or unchanged from idle: \
                     hovered={hover_theme:?} idle={idle_github_theme:?}"
                ),
            )
        },
    );

    let active_theme = {
        let mut found = None;
        armed_snapshot.for_each_node_mut(&mut |node| {
            if let KindSnapshot::Button { label, .. } = &node.kind {
                if label == "GitHub" {
                    found = node.theme;
                }
            }
        });
        found
    };
    // Same vacuous-pass guard as `button.hover.theme` above, for
    // `active:text-foreground`'s label color instead of the fill.
    cases.push(
        if button_theme_is_complete(active_theme)
            && active_theme.and_then(|t| t.text) != idle_github_theme.and_then(|t| t.text)
        {
            CaseResult::pass("button.active.theme")
        } else {
            CaseResult::fail(
                "button.active.theme",
                format!(
                    "armed Button theme is incomplete or unchanged from idle: \
                     armed={active_theme:?} idle={idle_github_theme:?}"
                ),
            )
        },
    );

    Report::new(
        Oracle {
            id: "wgpu-conformance-snapshot-coverage",
            version: "mikui-graphics WgpuTheme::default()",
            source: "crates/graphics/src/conformance.rs",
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
    // case failing — these are expected to pass outright.
    let report = build_report();
    for case_id in [
        "button.enabled.theme",
        "card.theme",
        "button.disabled.theme",
        "text.color",
        "text_field.theme",
        "button.hover.theme",
        "button.active.theme",
    ] {
        assert!(
            report
                .cases
                .iter()
                .any(|c| c.case_id == case_id && c.outcome == Outcome::Pass),
            "{case_id} should pass outright — full coverage table:\n{}",
            report.coverage_table()
        );
    }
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
    assert!(!text_field_theme_is_complete(empty));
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
        placeholder: None,
        font_size_px: Some(14.0),
    });
    assert!(!button_theme_is_complete(missing_text));

    let full = Some(ResolvedTheme {
        fill: Some(swatch),
        border: Some(swatch),
        text: Some(swatch),
        placeholder: None,
        font_size_px: Some(14.0),
    });
    assert!(button_theme_is_complete(full));
    // Card only ever claims fill + border, regardless of text/font_size_px.
    assert!(card_theme_is_complete(full));
}
