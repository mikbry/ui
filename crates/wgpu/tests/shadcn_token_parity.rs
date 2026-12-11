//! #407: systematic `WgpuTheme` geometry-token vs shadcn ground-truth check.
//!
//! The ground truth is `examples/shadcn-parity/oracle/web-report.json`'s
//! `shadcn_raw` — the committed `getComputedStyle()` snapshot #406's
//! `compare-computed-styles.mjs --export` captures from the pinned shadcn
//! reference, the same single JSON source `examples/shadcn-parity`'s own
//! color conformance harness reads. No second hand-transcribed copy of the
//! numbers lives here; refreshing the JSON re-checks every row below.
//!
//! `WgpuTheme` never produces CSS, and its radii are semantic tiers
//! (`radius_card`, `radius_compact`, ...) rather than `--radius-md/lg/xl`
//! scale steps, so [`MAPPING`] spells out once which shadcn target + CSS
//! property each theme field answers to. Colors are covered by
//! `examples/shadcn-parity/src/conformance.rs`; this file covers geometry
//! (corner radius, border width, padding, fixed heights), which both
//! themes must share (shadcn's geometry scale doesn't vary light/dark).
//!
//! Rows whose theme value intentionally or knowingly differs are listed in
//! [`KNOWN_GAPS`] with a reason; a gap that starts passing fails the test
//! until its entry is removed (same anti-rot discipline as
//! `conformance_known_gaps.rs`).

use mikui_wgpu::theme::{BadgeSize, BadgeVariant, ButtonSize, ButtonVariant, WgpuTheme};
use serde_json::Value;

const REPORT: &str = include_str!("../../../examples/shadcn-parity/oracle/web-report.json");

/// One checked (theme field ↔ shadcn target/property) pair.
struct Row {
    /// Stable id: `<target>.<theme field>`.
    id: &'static str,
    /// `shadcn_raw` target key.
    target: &'static str,
    /// Computed-style property on that target.
    prop: &'static str,
    /// Resolves the `WgpuTheme` value, in px.
    theme: fn(&WgpuTheme) -> f32,
}

const MAPPING: &[Row] = &[
    // Button (default size): `radius_card` answers shadcn's `rounded-md`
    // (= --radius-md, 8px), `button_height`/`button_padding_x` answer h-9/px-4.
    Row {
        id: "button-default.radius",
        target: "button-default",
        prop: "borderTopLeftRadius",
        theme: |t| {
            t.button_style(ButtonVariant::Default, ButtonSize::Default)
                .corner_radius
        },
    },
    Row {
        id: "button-default.height",
        target: "button-default",
        prop: "height",
        theme: |t| t.tokens.spacing.button_height,
    },
    Row {
        id: "button-default.padding-x",
        target: "button-default",
        prop: "paddingLeft",
        theme: |t| t.tokens.spacing.button_padding_x,
    },
    Row {
        id: "button-outline.border-width",
        target: "button-outline",
        prop: "borderTopWidth",
        theme: |t| {
            t.button_style(ButtonVariant::Outline, ButtonSize::Default)
                .stroke_width
        },
    },
    Row {
        id: "button-outline.radius",
        target: "button-outline",
        prop: "borderTopLeftRadius",
        theme: |t| {
            t.button_style(ButtonVariant::Outline, ButtonSize::Default)
                .corner_radius
        },
    },
    // Input.
    Row {
        id: "input-default.radius",
        target: "input-default",
        prop: "borderTopLeftRadius",
        theme: |t| t.input(false).corner_radius,
    },
    Row {
        id: "input-default.border-width",
        target: "input-default",
        prop: "borderTopWidth",
        theme: |t| t.input(false).stroke_width,
    },
    Row {
        id: "input-default.height",
        target: "input-default",
        prop: "height",
        theme: |t| t.tokens.spacing.input_height,
    },
    Row {
        id: "input-default.padding-x",
        target: "input-default",
        prop: "paddingLeft",
        theme: |t| t.input(false).padding.left,
    },
    Row {
        id: "input-default.padding-y",
        target: "input-default",
        prop: "paddingTop",
        theme: |t| t.input(false).padding.top,
    },
    // Card.
    Row {
        id: "card.radius",
        target: "card",
        prop: "borderTopLeftRadius",
        theme: |t| t.card_elevated().corner_radius,
    },
    Row {
        id: "card.border-width",
        target: "card",
        prop: "borderTopWidth",
        theme: |t| t.card_elevated().stroke_width,
    },
    // Badge (default variant, default size).
    Row {
        id: "badge-default.radius",
        target: "badge-default",
        prop: "borderTopLeftRadius",
        theme: |t| {
            t.badge_style(BadgeVariant::Default, BadgeSize::Default)
                .corner_radius
        },
    },
    Row {
        id: "badge-default.padding-x",
        target: "badge-default",
        prop: "paddingLeft",
        theme: |t| {
            t.badge_style(BadgeVariant::Default, BadgeSize::Default)
                .padding
                .left
        },
    },
    Row {
        id: "badge-default.padding-y",
        target: "badge-default",
        prop: "paddingTop",
        theme: |t| {
            t.badge_style(BadgeVariant::Default, BadgeSize::Default)
                .padding
                .top
        },
    },
    Row {
        id: "badge-outline.border-width",
        target: "badge-outline",
        prop: "borderTopWidth",
        theme: |t| {
            t.badge_style(BadgeVariant::Outline, BadgeSize::Default)
                .stroke_width
        },
    },
];

/// Known theme-vs-shadcn geometry deviations, each with its reason.
const KNOWN_GAPS: &[(&str, &str)] = &[
    (
        "button-outline.radius",
        "button_style's Outline arm floors the radius at radius_relaxed (10px) via `.max(..)`; shadcn's outline button is rounded-md (8px).",
    ),
    (
        "input-default.radius",
        "InputStyle::corner_radius resolves radius_compact (6px); shadcn's Input is rounded-md (8px = radius_card).",
    ),
    (
        "input-default.padding-x",
        "InputStyle::padding.left is 13px; shadcn's px-3 is 12px (the extra 1px is the border folded into padding).",
    ),
    (
        "input-default.padding-y",
        "InputStyle::padding.top is 8px; shadcn's py-1 is 4px. Fixed input_height (36px) is what actually sizes the box.",
    ),
    (
        "card.radius",
        "CardStyle::corner_radius is radius_card (8px); shadcn's Card is rounded-xl (14px = radius_panel).",
    ),
    (
        "badge-default.radius",
        "BadgeStyle uses radius_compact (6px); shadcn's Badge is rounded-full (a pill, computed as 3.35544e+07px).",
    ),
];

fn px(v: &str) -> f32 {
    v.strip_suffix("px")
        .unwrap_or_else(|| panic!("not a px value: {v:?}"))
        .parse()
        .unwrap_or_else(|_| panic!("unparseable px value: {v:?}"))
}

/// Every mismatching row id across both themes at the desktop viewport.
fn mismatches() -> Vec<String> {
    let report: Value = serde_json::from_str(REPORT).expect("web-report.json parses");
    let raw = &report["shadcn_raw"];
    let mut out = Vec::new();
    for (scheme, theme) in [("light", WgpuTheme::light()), ("dark", WgpuTheme::dark())] {
        let combo = &raw[format!("{scheme}-desktop-button")];
        let input_combo = &raw[format!("{scheme}-desktop-input")];
        for row in MAPPING {
            let v = combo
                .get(row.target)
                .or_else(|| input_combo.get(row.target))
                .unwrap_or_else(|| panic!("{scheme}: target {} missing from fixture", row.target))
                .get(row.prop)
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("{scheme}: {}.{} missing", row.target, row.prop));
            let want = px(v);
            let got = (row.theme)(&theme);
            if (want - got).abs() > 0.01 {
                out.push(format!("{scheme}:{} theme={got} shadcn={want}", row.id));
            }
        }
    }
    out
}

#[test]
fn wgpu_theme_geometry_matches_shadcn_ground_truth() {
    let found = mismatches();
    let gap_ids: Vec<&str> = KNOWN_GAPS.iter().map(|(id, _)| *id).collect();
    let is_gap = |m: &str| {
        gap_ids
            .iter()
            .any(|g| m.split(':').nth(1).is_some_and(|r| r.starts_with(g)))
    };
    let unexpected: Vec<String> = found.iter().filter(|m| !is_gap(m)).cloned().collect();
    assert!(
        unexpected.is_empty(),
        "WgpuTheme drifted from shadcn:\n{}",
        unexpected.join("\n")
    );
    for g in &gap_ids {
        assert!(
            found
                .iter()
                .any(|m| m.split(':').nth(1).is_some_and(|r| r.starts_with(g))),
            "stale known gap {g}: now matches shadcn, remove it from KNOWN_GAPS"
        );
    }
}

#[test]
fn mapping_ids_are_unique() {
    let mut ids: Vec<_> = MAPPING.iter().map(|r| r.id).collect();
    ids.sort_unstable();
    let n = ids.len();
    ids.dedup();
    assert_eq!(n, ids.len());
}
