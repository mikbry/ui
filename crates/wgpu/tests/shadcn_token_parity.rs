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

use mikui_runtime::style::ResolvedStyle;
use mikui_wgpu::theme::{BadgeSize, BadgeVariant, ButtonSize, ButtonVariant, WgpuTheme};
use mikui_wgpu::walker::WgpuLeafMeasure;
use serde_json::Value;

const REPORT: &str = include_str!("../../../examples/shadcn-parity/oracle/web-report.json");

/// Pseudo-properties: shadcn's outer-edge-to-content inset (padding + border,
/// CSS border-box) / its effective vertical inset after centering the text in
/// the fixed-height box. Theme closures for these rows must return the same
/// quantity, not a raw padding field.
const INSET_X: &str = "@inset-x";
const INSET_Y: &str = "@inset-y";
/// Effective top-left corner radius: the CSS value scaled/clamped to half the
/// shorter side (CSS Backgrounds 3 corner-overlap; wgpu clamps the same way),
/// so `rounded-full`'s 3.35544e+07px and a native 11px on a 22px-tall badge
/// are the same pill. shadcn side clamps to `height / 2` (every row using
/// this is at least as wide as tall).
const RADIUS_EFFECTIVE: &str = "@radius-effective";

/// A radius clamped to half the shorter side, as both CSS and wgpu paint it.
fn effective_radius(radius: f32, shorter_side: f32) -> f32 {
    // `f32::min` returns the non-NaN operand and clamps +inf to the bound, so
    // an invalid radius would otherwise masquerade as a valid pill. Propagate
    // NaN instead; `close` then rejects it.
    if !radius.is_finite() || !shorter_side.is_finite() {
        return f32::NAN;
    }
    radius.min(shorter_side / 2.0)
}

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

/// The default badge's laid-out height, measured through the real layout
/// path (`WgpuLeafMeasure::measure_custom`, what `walk_app_tree` sizes a
/// `Badge` node with) rather than re-deriving walker.rs's formula here.
fn badge_layout_height(t: &WgpuTheme) -> f32 {
    use mikui_layout::LeafMeasure;
    let text_system = mikui_text::BitmapTextSystem::new();
    let measure = WgpuLeafMeasure {
        theme: t,
        text_system: &text_system,
        slug_font_id: None,
        slug_font_id_bold: None,
        slug_font_id_medium: None,
        viewport_width: 1280.0,
    };
    measure
        .measure_custom(
            "badge",
            &serde_json::json!({ "label": "New" }),
            &ResolvedStyle::default(),
            None,
        )
        .size
        .height
}

/// Effective corner radius of `variant`'s badge at the measured height.
fn badge_radius(t: &WgpuTheme, variant: BadgeVariant) -> f32 {
    effective_radius(
        t.badge_style(variant, BadgeSize::Default).corner_radius,
        badge_layout_height(t),
    )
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
        id: "button-default.inset-x",
        target: "button-default",
        prop: INSET_X,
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
        id: "input-default.inset-x",
        target: "input-default",
        prop: INSET_X,
        theme: |t| t.input(false).padding.left,
    },
    Row {
        id: "input-default.inset-y",
        target: "input-default",
        prop: INSET_Y,
        // Text is vertically centered in the fixed-height box, so the
        // effective inset is (height - line height) / 2, not `padding.top`.
        // The renderer positions text/caret with `rect.inset(style.padding)`
        // (text_field.rs), so the resolved `padding.top` is the real inset.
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
        prop: RADIUS_EFFECTIVE,
        theme: |t| badge_radius(t, BadgeVariant::Default),
    },
    Row {
        id: "badge-secondary.radius",
        target: "badge-secondary",
        prop: RADIUS_EFFECTIVE,
        theme: |t| badge_radius(t, BadgeVariant::Secondary),
    },
    Row {
        id: "badge-destructive.radius",
        target: "badge-destructive",
        prop: RADIUS_EFFECTIVE,
        theme: |t| badge_radius(t, BadgeVariant::Destructive),
    },
    Row {
        id: "badge-outline.radius",
        target: "badge-outline",
        prop: RADIUS_EFFECTIVE,
        theme: |t| badge_radius(t, BadgeVariant::Outline),
    },
    Row {
        id: "badge-ghost.radius",
        target: "badge-ghost",
        prop: RADIUS_EFFECTIVE,
        theme: |t| badge_radius(t, BadgeVariant::Ghost),
    },
    Row {
        id: "badge-link.radius",
        target: "badge-link",
        prop: RADIUS_EFFECTIVE,
        theme: |t| badge_radius(t, BadgeVariant::Link),
    },
    Row {
        id: "badge-default.height",
        target: "badge-default",
        prop: "height",
        // walker.rs: ceil(line_height + padding.top + padding.bottom). Checked
        // directly — a taller label line grows the badge while leaving the
        // centered inset and the effective radius unchanged.
        theme: |t| badge_layout_height(t),
    },
    Row {
        id: "badge-default.inset-x",
        target: "badge-default",
        prop: INSET_X,
        theme: |t| {
            let b = t.badge_style(BadgeVariant::Default, BadgeSize::Default);
            // badge.rs offsets the label by `padding.left`; stroke width is
            // not layout space there.
            b.padding.left
        },
    },
    Row {
        id: "badge-default.inset-y",
        target: "badge-default",
        prop: INSET_Y,
        theme: |t| {
            let lh = t
                .badge_style(BadgeVariant::Default, BadgeSize::Default)
                .label_style
                .line_height_px;
            (badge_layout_height(t) - lh) / 2.0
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

/// One known deviation, pinned exactly: the row must mismatch in *each*
/// theme with precisely these values, so growing, shrinking or partially
/// fixing the gap fails the test instead of hiding behind the id.
struct Gap {
    id: &'static str,
    theme_px: f32,
    shadcn_px: f32,
    reason: &'static str,
}

const KNOWN_GAPS: &[Gap] = &[
    Gap { id: "badge-secondary.radius", theme_px: 6.0, shadcn_px: 11.0,
        reason: "BadgeStyle uses radius_compact (6px); shadcn's Badge is rounded-full (effective 11px on the 22px badge)." },
    Gap { id: "badge-destructive.radius", theme_px: 6.0, shadcn_px: 11.0,
        reason: "BadgeStyle uses radius_compact (6px); shadcn's Badge is rounded-full (effective 11px on the 22px badge)." },
    Gap { id: "badge-outline.radius", theme_px: 6.0, shadcn_px: 11.0,
        reason: "BadgeStyle uses radius_compact (6px); the outline border therefore draws a rounded rect, not a pill; shadcn's Badge is rounded-full (effective 11px on the 22px badge)." },
    Gap { id: "badge-ghost.radius", theme_px: 6.0, shadcn_px: 11.0,
        reason: "BadgeStyle uses radius_compact (6px); shadcn's Badge is rounded-full (effective 11px on the 22px badge)." },
    Gap { id: "badge-link.radius", theme_px: 0.0, shadcn_px: 11.0,
        reason: "BadgeVariant::Link resolves a square 0px corner; shadcn's Badge is rounded-full (effective 11px on the 22px badge)." },
    Gap { id: "button-outline.radius", theme_px: 10.0, shadcn_px: 8.0,
        reason: "button_style's Outline arm floors the radius at radius_relaxed (10px) via `.max(..)`; shadcn's outline button is rounded-md (8px)." },
    Gap { id: "input-default.radius", theme_px: 6.0, shadcn_px: 8.0,
        reason: "InputStyle::corner_radius resolves radius_compact (6px); shadcn's Input is rounded-md (8px = radius_card)." },
    Gap { id: "card.radius", theme_px: 8.0, shadcn_px: 14.0,
        reason: "CardStyle::corner_radius is radius_card (8px); shadcn's Card is rounded-xl (14px = radius_panel)." },
    Gap { id: "badge-default.radius", theme_px: 6.0, shadcn_px: 11.0,
        reason: "BadgeStyle uses radius_compact (6px); shadcn's Badge is rounded-full (computed 3.35544e+07px, effective 11px = half the 22px height, a pill); compared by effective radius." },
    Gap { id: "badge-default.inset-x", theme_px: 8.0, shadcn_px: 9.0,
        reason: "shadcn badge has a 1px (transparent) border inside its 8px padding; badge.rs offsets the label by padding.left alone (8px), stroke is not layout space." },
    Gap { id: "badge-default.inset-y", theme_px: 2.0, shadcn_px: 3.0,
        reason: "Same as inset-x: shadcn centers the label in a 22px box with 1px border + 2px padding (3px); the theme lays out ceil(line + 2*padding) and centers (2px)." },
];

/// One measured (theme, row) pair.
#[derive(Debug, Clone, PartialEq)]
struct Measured {
    scheme: &'static str,
    id: &'static str,
    theme_px: f32,
    shadcn_px: f32,
}

const EPS: f32 = 0.01;

fn close(a: f32, b: f32) -> bool {
    // Infinity/NaN would otherwise satisfy any tolerance (inf - x <= inf).
    if !a.is_finite() || !b.is_finite() {
        return false;
    }
    // Relative for the pill radius (3.35544e+07), absolute otherwise.
    (a - b).abs() <= EPS.max(a.abs().max(b.abs()) * 1e-6)
}

/// Problems with `measured` against `gaps`: a mismatch with no gap, a gap
/// whose measured values differ from the pinned ones (either theme), or a
/// gap that no longer mismatches (stale).
fn problems(measured: &[Measured], gaps: &[Gap]) -> Vec<String> {
    let mut out = Vec::new();
    for m in measured {
        let mismatch = !close(m.theme_px, m.shadcn_px);
        match gaps.iter().find(|g| g.id == m.id) {
            None if mismatch => out.push(format!(
                "{}:{} theme={} shadcn={} (no known gap)",
                m.scheme, m.id, m.theme_px, m.shadcn_px
            )),
            Some(_) if !mismatch => out.push(format!(
                "{}:{} stale known gap: now matches shadcn ({}), remove it from KNOWN_GAPS",
                m.scheme, m.id, m.theme_px
            )),
            Some(g) if !close(m.theme_px, g.theme_px) || !close(m.shadcn_px, g.shadcn_px) => out
                .push(format!(
                    "{}:{} gap changed: theme={} shadcn={}, pinned theme={} shadcn={} ({})",
                    m.scheme, m.id, m.theme_px, m.shadcn_px, g.theme_px, g.shadcn_px, g.reason
                )),
            _ => {}
        }
    }
    for g in gaps {
        for scheme in ["light", "dark"] {
            if !measured.iter().any(|m| m.id == g.id && m.scheme == scheme) {
                out.push(format!("{scheme}:{} known gap has no mapping row", g.id));
            }
        }
    }
    out
}

fn px(v: &str) -> f32 {
    let n: f32 = v
        .strip_suffix("px")
        .unwrap_or_else(|| panic!("not a px value: {v:?}"))
        .parse()
        .unwrap_or_else(|_| panic!("unparseable px value: {v:?}"));
    assert!(n.is_finite(), "non-finite px value: {v:?}");
    n
}

fn shadcn_px(props: &Value, prop: &str, ctx: &str) -> f32 {
    let get = |k: &str| {
        px(props
            .get(k)
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("{ctx}: {k} missing")))
    };
    match prop {
        INSET_X => get("paddingLeft") + get("borderLeftWidth"),
        INSET_Y => (get("height") - get("lineHeight")) / 2.0,
        RADIUS_EFFECTIVE => effective_radius(get("borderTopLeftRadius"), get("height")),
        _ => get(prop),
    }
}

/// Every (theme, row) measurement at the desktop viewport.
fn measure() -> Vec<Measured> {
    let report: Value = serde_json::from_str(REPORT).expect("web-report.json parses");
    let raw = &report["shadcn_raw"];
    let mut out = Vec::new();
    for (scheme, theme) in [("light", WgpuTheme::light()), ("dark", WgpuTheme::dark())] {
        let combo = &raw[format!("{scheme}-desktop-button")];
        let input_combo = &raw[format!("{scheme}-desktop-input")];
        for row in MAPPING {
            let props = combo
                .get(row.target)
                .or_else(|| input_combo.get(row.target))
                .unwrap_or_else(|| panic!("{scheme}: target {} missing from fixture", row.target));
            out.push(Measured {
                scheme,
                id: row.id,
                theme_px: (row.theme)(&theme),
                shadcn_px: shadcn_px(props, row.prop, &format!("{scheme}:{}", row.target)),
            });
        }
    }
    out
}

#[test]
fn wgpu_theme_geometry_matches_shadcn_ground_truth() {
    let p = problems(&measure(), KNOWN_GAPS);
    assert!(p.is_empty(), "WgpuTheme vs shadcn:\n{}", p.join("\n"));
}

#[test]
fn mapping_ids_are_unique() {
    let mut ids: Vec<_> = MAPPING.iter().map(|r| r.id).collect();
    ids.sort_unstable();
    let n = ids.len();
    ids.dedup();
    assert_eq!(n, ids.len());
}

fn m(scheme: &'static str, id: &'static str, theme_px: f32, shadcn_px: f32) -> Measured {
    Measured {
        scheme,
        id,
        theme_px,
        shadcn_px,
    }
}

const OUTLINE: Gap = Gap {
    id: "r",
    theme_px: 10.0,
    shadcn_px: 8.0,
    reason: "test",
};

// Regression: a gap pinned by id alone let the deviation grow unboundedly.
#[test]
fn gap_growing_is_reported() {
    let ms = [m("light", "r", 100.0, 8.0), m("dark", "r", 10.0, 8.0)];
    let p = problems(&ms, &[OUTLINE]);
    assert_eq!(p.len(), 1, "{p:?}");
    assert!(p[0].starts_with("light:r gap changed"), "{p:?}");
}

// Regression: fixing one theme only used to keep the gap "active" for both.
#[test]
fn gap_fixed_in_one_theme_is_reported_stale() {
    let ms = [m("light", "r", 8.0, 8.0), m("dark", "r", 10.0, 8.0)];
    let p = problems(&ms, &[OUTLINE]);
    assert_eq!(p.len(), 1, "{p:?}");
    assert!(p[0].starts_with("light:r stale"), "{p:?}");
}

#[test]
fn unlisted_mismatch_and_exact_gap() {
    assert_eq!(
        problems(&[m("light", "x", 1.0, 2.0), m("dark", "x", 1.0, 2.0)], &[]).len(),
        2
    );
    let ok = [m("light", "r", 10.0, 8.0), m("dark", "r", 10.0, 8.0)];
    assert!(problems(&ok, &[OUTLINE]).is_empty());
}

// Regression: padding rows compared a border-box inset against a bare
// padding. Synthetic computed styles (not the live oracle) so a fixture
// refresh can't break the arithmetic check: x = padding + border, y =
// (height - line height) / 2.
#[test]
fn inset_pseudo_props_use_border_box_arithmetic() {
    let props = serde_json::json!({
        "paddingLeft": "7px", "borderLeftWidth": "2px",
        "height": "30px", "lineHeight": "10px",
    });
    assert_eq!(shadcn_px(&props, INSET_X, "t"), 9.0);
    assert_eq!(shadcn_px(&props, INSET_Y, "t"), 10.0);
    assert!(!close(7.0, shadcn_px(&props, INSET_X, "t")));
}

// Regression: infinity used to satisfy any tolerance (both the difference
// and the scaled epsilon became infinite), hiding a 36 -> inf regression.
#[test]
fn non_finite_values_never_match() {
    for bad in [f32::INFINITY, f32::NEG_INFINITY, f32::NAN] {
        assert!(!close(bad, 36.0) && !close(36.0, bad) && !close(bad, bad));
        let p = problems(&[m("light", "h", bad, 36.0)], &[]);
        assert_eq!(p.len(), 1, "{p:?}");
    }
}

// Regression: Chrome serializes `rounded-full` as 3.35544e+07px, but CSS
// (and wgpu) clamp to half the shorter side, so an 11px native radius on a
// 22px-tall badge is the same pill and must compare equal.
#[test]
fn pill_radius_compares_by_effective_value() {
    let props = serde_json::json!({ "borderTopLeftRadius": "33554400px", "height": "22px" });
    let want = shadcn_px(&props, RADIUS_EFFECTIVE, "t");
    assert_eq!(want, 11.0);
    assert!(close(effective_radius(11.0, 22.0), want));
    assert!(close(effective_radius(1000.0, 22.0), want));
    assert!(!close(effective_radius(6.0, 22.0), want));
}

// Regression: `f32::min` turned NaN/inf radii into a valid-looking 11px pill.
#[test]
fn invalid_radius_never_becomes_a_pill() {
    for bad in [f32::INFINITY, f32::NEG_INFINITY, f32::NAN] {
        assert!(effective_radius(bad, 22.0).is_nan());
        assert!(effective_radius(11.0, bad).is_nan());
        assert!(!close(effective_radius(bad, 22.0), 11.0));
    }
    assert_eq!(effective_radius(1000.0, 22.0), 11.0);
}

// Regression: the height row measures through `WgpuLeafMeasure` (the real
// layout path), not a copy of walker.rs's formula, so a pixel added anywhere
// in that path moves the parity row. Here: the measurer's own `height` prop
// override is the one input the helper must not hand it, and the label text
// must not change the height.
#[test]
fn badge_height_comes_from_the_layout_measurer() {
    use mikui_layout::LeafMeasure;
    let t = WgpuTheme::light();
    let text_system = mikui_text::BitmapTextSystem::new();
    let measure = WgpuLeafMeasure {
        theme: &t,
        text_system: &text_system,
        slug_font_id: None,
        slug_font_id_bold: None,
        slug_font_id_medium: None,
        viewport_width: 1280.0,
    };
    let h = |props: serde_json::Value| {
        measure
            .measure_custom("badge", &props, &ResolvedStyle::default(), None)
            .size
            .height
    };
    assert_eq!(
        badge_layout_height(&t),
        h(serde_json::json!({"label": "New"}))
    );
    assert_eq!(
        h(serde_json::json!({"label": "New"})),
        h(serde_json::json!({"label": "Destructive"}))
    );
    assert_ne!(
        badge_layout_height(&t),
        h(serde_json::json!({"label": "New", "height": 99.0}))
    );
    let p = problems(&[m("light", "badge-default.height", 23.0, 22.0)], &[]);
    assert_eq!(p.len(), 1, "{p:?}");
}
