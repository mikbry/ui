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

use mikui_core::components::{Badge, Button, Mikui};
use mikui_core::headless::ButtonVariant as CoreButtonVariant;
use mikui_core::prelude::BadgeVariant as CoreBadgeVariant;
use mikui_runtime::style::ResolvedStyle;
use mikui_wgpu::theme::{BadgeSize, BadgeVariant, ButtonSize, ButtonVariant, WgpuTheme};
use mikui_wgpu::types::{Primitive, Quad, Text};
use mikui_wgpu::walker::WgpuLeafMeasure;
use mikui_wgpu::{walk_app_tree, BlendSpace, Size, WalkOptions, WgpuRendererRegistry};
use serde_json::Value;
use std::collections::HashMap;

const REPORT: &str = include_str!("../../../examples/shadcn-parity/oracle/web-report.json");

/// Pseudo-properties: shadcn's outer-edge-to-content inset (padding + border,
/// CSS border-box) / its effective vertical inset after centering the text in
/// the fixed-height box. Theme closures for these rows must return the same
/// quantity, not a raw padding field.
const INSET_X: &str = "@inset-x";
/// Right-hand counterpart of [`INSET_X`] (padding-right + border-right).
const INSET_X_RIGHT: &str = "@inset-x-right";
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

/// The default badge's *reserved* (layout) height, measured through
/// `WgpuLeafMeasure::measure_custom` — what `walk_app_tree` sizes a `Badge`
/// node with. Compared against the painted rect in
/// `badge_layout_and_paint_agree`, since `BadgeRenderer` computes its own.
fn badge_measured_height(t: &WgpuTheme) -> f32 {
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

fn core_badge_variant(v: BadgeVariant) -> CoreBadgeVariant {
    match v {
        BadgeVariant::Default => CoreBadgeVariant::Default,
        BadgeVariant::Secondary => CoreBadgeVariant::Secondary,
        BadgeVariant::Destructive => CoreBadgeVariant::Destructive,
        BadgeVariant::Outline => CoreBadgeVariant::Outline,
        BadgeVariant::Ghost => CoreBadgeVariant::Ghost,
        BadgeVariant::Link => CoreBadgeVariant::Link,
        other => panic!("unmapped badge variant {other:?}"),
    }
}

/// What the real renderer paints for a badge: walks a one-badge tree through
/// `walk_app_tree` and returns the emitted fill `Quad` and label `Text`, so
/// the parity rows below measure *painted* geometry (the renderer computes
/// its own rect, independent of layout's reserved size).
fn paint_badge(t: &WgpuTheme, variant: BadgeVariant) -> (Quad, Text) {
    let text_system = mikui_text::BitmapTextSystem::new();
    let registry = WgpuRendererRegistry::with_defaults();
    let app = Mikui::new().child(Badge::new("New").variant(core_badge_variant(variant)));
    let options = WalkOptions {
        viewport: Size::new(1280.0, 800.0),
        theme: *t,
        text_system: &text_system,
        slug_font_id: None,
        slug_font_id_bold: None,
        slug_font_id_medium: None,
        caret_visible: true,
        focus_ring_fade_delta: 1.0,
        scroll_offsets: &HashMap::new(),
        hovered_node: None,
        armed_node: None,
        focused_node: None,
        root_backdrop: None,
        blend_space: BlendSpace::Linear,
    };
    let out = walk_app_tree(app.tree(), &registry, &options).expect("walk");
    let quad = out
        .scene
        .primitives
        .iter()
        .find_map(|p| match p {
            Primitive::Quad(q) => Some(*q),
            _ => None,
        })
        .expect("badge paints a fill quad");
    let text = out
        .scene
        .primitives
        .iter()
        .find_map(|p| match p {
            Primitive::Text(x) => Some(x.clone()),
            _ => None,
        })
        .expect("badge paints a label");
    (quad, text)
}

/// Label long enough to stay clear of `measure_button`'s minimum-width floor.
const LONG_LABEL: &str = "A deliberately long button label";

/// The fill `Quad` and label `Text` the real renderer paints for a button.
fn paint_button_with(t: &WgpuTheme, variant: CoreButtonVariant, label: &str) -> (Quad, Text) {
    let text_system = mikui_text::BitmapTextSystem::new();
    let registry = WgpuRendererRegistry::with_defaults();
    let app = Mikui::new().child(Button::new(label).variant(variant));
    let options = WalkOptions {
        viewport: Size::new(1280.0, 800.0),
        theme: *t,
        text_system: &text_system,
        slug_font_id: None,
        slug_font_id_bold: None,
        slug_font_id_medium: None,
        caret_visible: true,
        focus_ring_fade_delta: 1.0,
        scroll_offsets: &HashMap::new(),
        hovered_node: None,
        armed_node: None,
        focused_node: None,
        root_backdrop: None,
        blend_space: BlendSpace::Linear,
    };
    let out = walk_app_tree(app.tree(), &registry, &options).expect("walk");
    let quad = out
        .scene
        .primitives
        .iter()
        .find_map(|p| match p {
            Primitive::Quad(q) => Some(*q),
            _ => None,
        })
        .expect("button paints a fill quad");
    let text = out
        .scene
        .primitives
        .iter()
        .find_map(|p| match p {
            Primitive::Text(x) => Some(x.clone()),
            _ => None,
        })
        .expect("button paints a label");
    (quad, text)
}

fn paint_button(t: &WgpuTheme, variant: CoreButtonVariant) -> Quad {
    paint_button_with(t, variant, "Button").0
}

/// Rendered (ink-advance) width of `text`, measured with the same text
/// system and size/line-height the painted label uses — independent of
/// `measure_button`.
fn rendered_label_width(text: &Text) -> f32 {
    use mikui_text::{
        FontId, HintingMode, LayoutSpec, TextAlign as TA, TextSystem, VariationSettings,
    };
    let text_system = mikui_text::BitmapTextSystem::new();
    let spec = LayoutSpec {
        font_id: FontId::BITMAP,
        font_generation: 0,
        font_size_px: text.style.font_size_px,
        line_height_px: text.style.line_height_px.max(text.style.font_size_px),
        align: TA::Start,
        max_lines: None,
        hinting: HintingMode::None,
        variations: VariationSettings::empty(),
        synthesis_flags: 0,
    };
    text_system
        .layout(&text.content, &spec, None)
        .iter()
        .map(|run| {
            run.origin_x_px
                + run
                    .glyphs
                    .iter()
                    .map(|g| g.x_px + g.x_advance_px)
                    .fold(0.0_f32, f32::max)
        })
        .fold(0.0_f32, f32::max)
}

/// Left and right insets between a painted box and its label's ink, derived
/// from the emitted label rect, its `align`, and the rendered label width —
/// independently per side, so moving the label (e.g. Center -> Start) shows
/// up even when the total unused width is unchanged.
fn label_insets(
    quad: mikui_wgpu::types::Rect,
    text: mikui_wgpu::types::Rect,
    align: mikui_wgpu::types::TextAlign,
    label_w: f32,
) -> (f32, f32) {
    use mikui_wgpu::types::TextAlign;
    let free = (text.size.width - label_w).max(0.0);
    let ink_x = text.origin.x
        + match align {
            TextAlign::Start => 0.0,
            TextAlign::Center => free / 2.0,
            TextAlign::End => free,
        };
    (
        ink_x - quad.origin.x,
        (quad.origin.x + quad.size.width) - (ink_x + label_w),
    )
}

/// (left, right) horizontal insets of a painted button's label. Uses a long
/// label so the minimum-width floor never masks the padding.
fn button_insets(t: &WgpuTheme, variant: CoreButtonVariant) -> (f32, f32) {
    let (q, text) = paint_button_with(t, variant, LONG_LABEL);
    label_insets(
        q.rect,
        text.rect,
        text.style.align,
        rendered_label_width(&text),
    )
}

/// A painted quad's effective corner radius: clamped to half the *shorter*
/// side, exactly as `tessellation::clamp_corner_radii` does.
fn painted_effective_radius(q: &Quad) -> f32 {
    effective_radius(
        q.corner_radii.top_left,
        q.rect.size.width.min(q.rect.size.height),
    )
}

/// (left, right) ink insets of the default badge's label inside its painted rect.
fn badge_insets(t: &WgpuTheme) -> (f32, f32) {
    let (q, x) = paint_badge(t, BadgeVariant::Default);
    label_insets(q.rect, x.rect, x.style.align, rendered_label_width(&x))
}

/// Painted effective corner radius of `variant`'s badge.
fn badge_radius(t: &WgpuTheme, variant: BadgeVariant) -> f32 {
    let (q, _) = paint_badge(t, variant);
    painted_effective_radius(&q)
}

/// Painted height of the default badge.
fn badge_painted_height(t: &WgpuTheme) -> f32 {
    paint_badge(t, BadgeVariant::Default).0.rect.size.height
}

const MAPPING: &[Row] = &[
    // Button (default size): `radius_card` answers shadcn's `rounded-md`
    // (= --radius-md, 8px), `button_height`/`button_padding_x` answer h-9/px-4.
    Row {
        id: "button-default.radius",
        target: "button-default",
        prop: "borderTopLeftRadius",
        theme: |t| painted_effective_radius(&paint_button(t, CoreButtonVariant::Primary)),
    },
    Row {
        id: "button-default.height",
        target: "button-default",
        prop: "height",
        theme: |t| paint_button(t, CoreButtonVariant::Primary).rect.size.height,
    },
    Row {
        id: "button-default.inset-x",
        target: "button-default",
        prop: INSET_X,
        theme: |t| button_insets(t, CoreButtonVariant::Primary).0,
    },
    Row {
        id: "button-default.inset-x-right",
        target: "button-default",
        prop: INSET_X_RIGHT,
        theme: |t| button_insets(t, CoreButtonVariant::Primary).1,
    },
    Row {
        id: "button-outline.inset-x",
        target: "button-outline",
        prop: INSET_X,
        // Layout reserves `button_padding_x` per side for every variant
        // (walker.rs `measure_button`); the outline border is not extra space.
        theme: |t| button_insets(t, CoreButtonVariant::Outline).0,
    },
    Row {
        id: "button-outline.inset-x-right",
        target: "button-outline",
        prop: INSET_X_RIGHT,
        theme: |t| button_insets(t, CoreButtonVariant::Outline).1,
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
        theme: badge_painted_height,
    },
    Row {
        id: "badge-default.inset-x",
        target: "badge-default",
        prop: INSET_X,
        // Painted label origin relative to the painted badge rect.
        // Left/right ink insets from the emitted label bounds + alignment.
        theme: |t| badge_insets(t).0,
    },
    Row {
        id: "badge-default.inset-x-right",
        target: "badge-default",
        prop: INSET_X_RIGHT,
        theme: |t| badge_insets(t).1,
    },
    Row {
        id: "badge-default.inset-y",
        target: "badge-default",
        prop: INSET_Y,
        theme: |t| {
            let (q, x) = paint_badge(t, BadgeVariant::Default);
            x.rect.origin.y - q.rect.origin.y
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
    Gap { id: "button-outline.inset-x-right", theme_px: 16.0, shadcn_px: 17.0,
        reason: "Right-hand side of the same border-box gap as button-outline.inset-x." },
    Gap { id: "button-outline.inset-x", theme_px: 16.0, shadcn_px: 17.0,
        reason: "shadcn reserves 16px padding + 1px border per side on the outline button; walker.rs measure_button adds only button_padding_x (16px) around the label for every variant." },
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
    Gap { id: "badge-default.inset-x", theme_px: 8.3, shadcn_px: 9.0,
        reason: "shadcn's badge has a 1px (transparent) border inside its 8px padding; the native label's painted ink sits 8px + half the ceil() rounding slack (~0.3px) from the edge, stroke is not layout space." },
    Gap { id: "badge-default.inset-x-right", theme_px: 8.3, shadcn_px: 9.0,
        reason: "Right-hand side of badge-default.inset-x." },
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
        INSET_X_RIGHT => get("paddingRight") + get("borderRightWidth"),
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

// Regression: layout reserves a badge height via `measure_custom`, but
// `BadgeRenderer` computes its own painted rect. The parity rows read the
// painted quad/label, and this pins layout and paint to the same height so
// neither can drift alone.
#[test]
fn badge_layout_and_paint_agree() {
    for t in [WgpuTheme::light(), WgpuTheme::dark()] {
        assert_eq!(badge_measured_height(&t), badge_painted_height(&t));
        let (q, x) = paint_badge(&t, BadgeVariant::Default);
        // Label rect is vertically centered in the painted badge rect.
        let top = x.rect.origin.y - q.rect.origin.y;
        let bottom =
            (q.rect.origin.y + q.rect.size.height) - (x.rect.origin.y + x.rect.size.height);
        assert!((top - bottom).abs() < 0.01, "{top} vs {bottom}");
    }
    let p = problems(&[m("light", "badge-default.height", 23.0, 22.0)], &[]);
    assert_eq!(p.len(), 1, "{p:?}");
}

// Regression: the Button inset rows measure the left and right gap between
// the painted box and the label's emitted bounds/alignment independently. A
// centered label has equal sides; an `align: Start` label (same total unused
// width) has a left inset of 0 and a right inset of everything — which the
// old "unused width / 2" derivation could not tell apart. Also: past the
// min-width floor, inset is label-independent and a +4px widening shifts it.
#[test]
fn button_insets_follow_the_emitted_label_position_and_alignment() {
    use mikui_wgpu::types::{Point as P, Rect as R, Size as S, TextAlign};
    let t = WgpuTheme::light();
    let (q, text) = paint_button_with(&t, CoreButtonVariant::Primary, LONG_LABEL);
    let label = rendered_label_width(&text);
    assert_eq!(text.style.align, TextAlign::Center, "render_button centers");
    let (l, r) = button_insets(&t, CoreButtonVariant::Primary);
    assert!((l - r).abs() < 0.01 && l > 0.0, "{l} vs {r}");
    assert!((q.rect.size.width - (label + l + r)).abs() < 0.01);

    // Synthetic: same box and label, Start vs End vs Center alignment.
    let quad = R::new(P::new(0.0, 0.0), S::new(100.0, 36.0));
    let rect = R::new(P::new(0.0, 0.0), S::new(100.0, 20.0));
    assert_eq!(
        label_insets(quad, rect, TextAlign::Center, 60.0),
        (20.0, 20.0)
    );
    assert_eq!(
        label_insets(quad, rect, TextAlign::Start, 60.0),
        (0.0, 40.0)
    );
    assert_eq!(label_insets(quad, rect, TextAlign::End, 60.0), (40.0, 0.0));

    // Label-independent past the floor.
    let (l2, r2) = {
        let (q2, t2) = paint_button_with(
            &t,
            CoreButtonVariant::Primary,
            "Another much longer label here",
        );
        label_insets(q2.rect, t2.rect, t2.style.align, rendered_label_width(&t2))
    };
    assert!((l - l2).abs() < 0.01 && (r - r2).abs() < 0.01);
    // A +4px widening reads as a 2px larger inset per side and is flagged.
    let p = problems(&[m("light", "button-default.inset-x", l + 2.0, l)], &[]);
    assert_eq!(p.len(), 1, "{p:?}");
}

// Regression: wgpu clamps a corner radius to half the *shorter* side, so a
// badge narrower than tall must not be credited with the pill's height-only
// 11px radius.
#[test]
fn painted_radius_clamps_to_the_shorter_side() {
    use mikui_wgpu::types::{CornerRadii, Point as P, Rect as R, Size as S};
    let narrow = Quad {
        rect: R::new(P::new(0.0, 0.0), S::new(10.0, 22.0)),
        fill: WgpuTheme::light().tokens.surface,
        corner_radii: CornerRadii::all(1000.0),
        stroke: None,
    };
    assert_eq!(painted_effective_radius(&narrow), 5.0);
    assert!(!close(painted_effective_radius(&narrow), 11.0));
    let wide = Quad {
        rect: R::new(P::new(0.0, 0.0), S::new(60.0, 22.0)),
        ..narrow
    };
    assert_eq!(painted_effective_radius(&wide), 11.0);
}
