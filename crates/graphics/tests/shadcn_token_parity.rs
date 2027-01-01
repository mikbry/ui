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
use mikui_graphics::scene::{Primitive, Quad, Text};
use mikui_graphics::theme::{BadgeSize, BadgeVariant, ButtonSize, ButtonVariant, WgpuTheme};
use mikui_graphics::types::{Point, Rect};
use mikui_graphics::walker::WgpuLeafMeasure;
use mikui_graphics::{
    tessellate_primitives, walk_app_tree, BlendSpace, Size, WalkOptions, WgpuRendererRegistry,
};
use mikui_runtime::style::ResolvedStyle;
use mikui_text::{
    BitmapTextSystem, FontId, FontQuery, GlyphCacheKey, GlyphImage, LayoutRun, LayoutSpec,
    TextError, TextSystem,
};
use serde_json::Value;
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

const REPORT: &str = include_str!("../../../examples/shadcn-parity/oracle/web-report.json");

/// Pseudo-properties: shadcn's outer-edge-to-content inset (padding + border,
/// CSS border-box) / its effective vertical inset after centering the text in
/// the fixed-height box. Theme closures for these rows must return the same
/// quantity, not a raw padding field.
const INSET_X: &str = "@inset-x";
/// Right-hand counterpart of [`INSET_X`] (padding-right + border-right).
const INSET_X_RIGHT: &str = "@inset-x-right";
const INSET_Y: &str = "@inset-y";
/// Bottom counterpart of [`INSET_Y`]: shadcn's line box is centered, so the
/// same `(height - line-height) / 2`.
const INSET_Y_BOTTOM: &str = "@inset-y-bottom";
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

thread_local! {
    /// Viewport width (px) used by the painted and resolved rows during measurement.
    static VIEWPORT_W: std::cell::Cell<f32> = const { std::cell::Cell::new(1280.0) };
}

fn vp() -> f32 {
    VIEWPORT_W.with(|c| c.get())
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
    let text_system = BitmapTextSystem::new();
    let measure = WgpuLeafMeasure {
        theme: t,
        text_system: &text_system,
        slug_font_id: None,
        slug_font_id_bold: None,
        slug_font_id_medium: None,
        viewport_width: vp(),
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
/// `walk_app_tree` and returns chrome bounds, effective radius, and label.
/// Painted geometry comes from the actual Quad or vector contour, independently
/// of layout's reserved size. Ghost/Link retain only configured geometry.
fn paint_badge(t: &WgpuTheme, variant: BadgeVariant) -> (Rect, f32, Text) {
    let text_system = BitmapTextSystem::new();
    let registry = WgpuRendererRegistry::with_defaults();
    let app = Mikui::new().child(Badge::new("New").variant(core_badge_variant(variant)));
    let options = WalkOptions {
        viewport: Size::new(vp(), 800.0),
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
    let text = out
        .scene
        .primitives
        .iter()
        .find_map(|p| match p {
            Primitive::Text(x) => Some(x.clone()),
            _ => None,
        })
        .expect("badge paints a label");
    let geometry = out.scene.primitives.iter().find_map(|p| match p {
        Primitive::Quad(q) => Some((q.rect, painted_effective_radius(q))),
        #[cfg(feature = "slug")]
        Primitive::VectorPath(path) => {
            let bounds = path.path.bounds;
            let rect = Rect::new(
                Point::new(
                    path.origin_px[0] + bounds.min.x * path.scale_px_per_unit,
                    path.origin_px[1] - bounds.max.y * path.scale_px_per_unit,
                ),
                Size::new(
                    (bounds.max.x - bounds.min.x) * path.scale_px_per_unit,
                    (bounds.max.y - bounds.min.y) * path.scale_px_per_unit,
                ),
            );
            // Read the outer contour's top-left tangent, not the theme token:
            // a hard-coded or incorrectly clamped painted radius must fail.
            let Some(mikui_vector::PathCommand::MoveTo(tangent)) = path.path.commands.first()
            else {
                panic!("badge outer contour starts with MoveTo")
            };
            Some((rect, (tangent.x - bounds.min.x) * path.scale_px_per_unit))
        }
        _ => None,
    });
    let (rect, radius) = geometry.unwrap_or_else(|| {
        // Slug elides fully transparent Ghost/Link chrome. Preserve the old
        // configured-radius rows and assert that neither paints a silhouette.
        assert!(matches!(variant, BadgeVariant::Ghost | BadgeVariant::Link));
        assert_eq!(out.scene.primitives.len(), 1);
        let style = t.badge_style(variant, BadgeSize::Default);
        assert_eq!(style.fill.a, 0.0);
        assert_eq!(style.stroke_width, 0.0);
        let rect = Rect::new(
            Point::new(
                text.rect.origin.x - style.padding.left,
                text.rect.origin.y - style.padding.top,
            ),
            Size::new(
                text.rect.size.width + style.padding.left + style.padding.right,
                text.rect.size.height + style.padding.top + style.padding.bottom,
            ),
        );
        (
            rect,
            effective_radius(style.corner_radius, rect.size.width.min(rect.size.height)),
        )
    });
    (rect, radius, text)
}

/// A label past `measure_button`'s minimum-width floor.
const LONG_LABEL: &str = "A deliberately long button title";

/// The fill `Quad` and label `Text` the real renderer paints for a button.
fn paint_button_with(t: &WgpuTheme, variant: CoreButtonVariant, label: &str) -> (Quad, Text) {
    let text_system = BitmapTextSystem::new();
    let registry = WgpuRendererRegistry::with_defaults();
    let app = Mikui::new().child(Button::new(label).variant(variant));
    let options = WalkOptions {
        viewport: Size::new(vp(), 800.0),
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

/// Bounds of the full-coverage bitmap cells, excluding the faint fringe.
fn label_ink_bounds(text: &Text) -> Rect {
    // Keep snap rounding below the oracle's subpixel tolerance.
    let triangles = tessellate_primitives(
        &[Primitive::Text(text.clone())],
        &BitmapTextSystem::new(),
        1024.0,
    );
    let mut min = Point::new(f32::INFINITY, f32::INFINITY);
    let mut max = Point::new(f32::NEG_INFINITY, f32::NEG_INFINITY);
    for p in triangles
        .iter()
        .filter(|t| t.color == text.style.color)
        .flat_map(|t| t.points)
    {
        assert!(
            p.x.is_finite() && p.y.is_finite(),
            "invalid label vertex {p:?}"
        );
        min.x = min.x.min(p.x);
        min.y = min.y.min(p.y);
        max.x = max.x.max(p.x);
        max.y = max.y.max(p.y);
    }
    assert!(
        min.x.is_finite(),
        "label paints no bitmap cells: {:?}",
        text.content
    );
    Rect::new(min, Size::new(max.x - min.x, max.y - min.y))
}

/// Captures the line height and positioned runs the tessellator uses for a label.
#[derive(Default)]
struct RecordingBitmapTextSystem {
    bitmap: BitmapTextSystem,
    layout: Mutex<Option<(f32, Vec<LayoutRun>)>>,
}

impl TextSystem for RecordingBitmapTextSystem {
    fn resolve_font(&self, query: &FontQuery) -> Option<FontId> {
        self.bitmap.resolve_font(query)
    }

    fn register_font_bytes(&self, bytes: Arc<[u8]>, index: u32) -> Result<FontId, TextError> {
        self.bitmap.register_font_bytes(bytes, index)
    }

    fn layout(&self, text: &str, spec: &LayoutSpec, max_width_px: Option<f32>) -> Vec<LayoutRun> {
        let runs = self.bitmap.layout(text, spec, max_width_px);
        *self.layout.lock().unwrap() = Some((spec.line_height_px, runs.clone()));
        runs
    }

    fn rasterize(&self, key: GlyphCacheKey) -> Result<GlyphImage, TextError> {
        self.bitmap.rasterize(key)
    }

    fn families(&self) -> Vec<String> {
        self.bitmap.families()
    }
}

/// CSS-comparable single-line bounds in scene coordinates.
fn label_line_box(text: &Text) -> Rect {
    let system = RecordingBitmapTextSystem::default();
    tessellate_primitives(&[Primitive::Text(text.clone())], &system, 1.0);
    let (line_height, runs) = system
        .layout
        .into_inner()
        .unwrap()
        .expect("tessellator lays out the label");
    let [run] = runs.as_slice() else {
        panic!(
            "expected one line for {:?}, got {}",
            text.content,
            runs.len()
        );
    };
    let first = run.glyphs.first().expect("label has glyphs");
    let last = run.glyphs.last().expect("label has glyphs");
    let left = text.rect.origin.x + run.origin_x_px + first.x_px;
    let width = last.x_px + last.x_advance_px - first.x_px;
    let half_leading = (line_height - run.line_ascent_px - run.line_descent_px).max(0.0) / 2.0;
    let top = text.rect.origin.y + run.line_y_baseline_px - run.line_ascent_px - half_leading;
    Rect::new(Point::new(left, top), Size::new(width, line_height))
}

/// Left and right insets from a painted box to its label's line box.
fn label_insets(quad: Rect, line: Rect) -> (f32, f32) {
    (
        line.origin.x - quad.origin.x,
        quad.width_end() - line.width_end(),
    )
}

/// Top and bottom insets from a painted box to its label's line box.
fn label_box_insets(quad: Rect, text: &Text) -> (f32, f32) {
    let line = label_line_box(text);
    (
        line.origin.y - quad.origin.y,
        quad.height_end() - line.height_end(),
    )
}

/// (left, right) horizontal insets of a painted button's label. Uses a long
/// label so the minimum-width floor never masks the padding.
fn button_insets(t: &WgpuTheme, variant: CoreButtonVariant) -> (f32, f32) {
    let (q, text) = paint_button_with(t, variant, LONG_LABEL);
    label_insets(q.rect, label_line_box(&text))
}

/// (top, bottom) vertical insets of a painted button's label box.
fn button_insets_y(t: &WgpuTheme, variant: CoreButtonVariant) -> (f32, f32) {
    let (q, text) = paint_button_with(t, variant, "Button");
    label_box_insets(q.rect, &text)
}

/// A painted quad's effective corner radius: clamped to half the *shorter*
/// side, exactly as `tessellation::clamp_corner_radii` does.
fn painted_effective_radius(q: &Quad) -> f32 {
    // Validate every dimension before `min` (f32::min swallows a NaN operand).
    let (w, h) = (q.rect.size.width, q.rect.size.height);
    if !w.is_finite() || !h.is_finite() {
        return f32::NAN;
    }
    effective_radius(q.corner_radii.top_left, w.min(h))
}

/// (left, right) line box insets of the default badge's label.
fn badge_insets(t: &WgpuTheme) -> (f32, f32) {
    let (rect, _, text) = paint_badge(t, BadgeVariant::Default);
    label_insets(rect, label_line_box(&text))
}

/// (top, bottom) line box insets of the default badge's label.
fn badge_insets_y(t: &WgpuTheme) -> (f32, f32) {
    let (rect, _, text) = paint_badge(t, BadgeVariant::Default);
    label_box_insets(rect, &text)
}

/// Painted effective radius, or the configured radius for invisible chrome.
fn badge_radius(t: &WgpuTheme, variant: BadgeVariant) -> f32 {
    paint_badge(t, variant).1
}

/// Painted height of the default badge.
fn badge_painted_height(t: &WgpuTheme) -> f32 {
    paint_badge(t, BadgeVariant::Default).0.size.height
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
        id: "button-outline.height",
        target: "button-outline",
        prop: "height",
        theme: |t| paint_button(t, CoreButtonVariant::Outline).rect.size.height,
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
        id: "button-default.inset-y",
        target: "button-default",
        prop: INSET_Y,
        theme: |t| button_insets_y(t, CoreButtonVariant::Primary).0,
    },
    Row {
        id: "button-default.inset-y-bottom",
        target: "button-default",
        prop: INSET_Y_BOTTOM,
        theme: |t| button_insets_y(t, CoreButtonVariant::Primary).1,
    },
    Row {
        id: "button-outline.inset-y",
        target: "button-outline",
        prop: INSET_Y,
        theme: |t| button_insets_y(t, CoreButtonVariant::Outline).0,
    },
    Row {
        id: "button-outline.inset-y-bottom",
        target: "button-outline",
        prop: INSET_Y_BOTTOM,
        theme: |t| button_insets_y(t, CoreButtonVariant::Outline).1,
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
        theme: |t| painted_effective_radius(&paint_button(t, CoreButtonVariant::Outline)),
    },
    // Input.
    Row {
        id: "input-default.radius",
        target: "input-default",
        prop: "borderTopLeftRadius",
        theme: |t| t.input_for_viewport(false, vp()).corner_radius,
    },
    Row {
        id: "input-default.border-width",
        target: "input-default",
        prop: "borderTopWidth",
        theme: |t| t.input_for_viewport(false, vp()).stroke_width,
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
        theme: |t| t.input_for_viewport(false, vp()).padding.left,
    },
    Row {
        id: "input-default.inset-y",
        target: "input-default",
        prop: INSET_Y,
        // The renderer positions text/caret with `rect.inset(style.padding)`
        // (text_field.rs), so the resolved `padding.top` is the real inset.
        theme: |t| t.input_for_viewport(false, vp()).padding.top,
    },
    Row {
        id: "input-default.inset-x-right",
        target: "input-default",
        prop: INSET_X_RIGHT,
        theme: |t| t.input_for_viewport(false, vp()).padding.right,
    },
    Row {
        id: "input-default.inset-y-bottom",
        target: "input-default",
        prop: INSET_Y_BOTTOM,
        theme: |t| t.input_for_viewport(false, vp()).padding.bottom,
    },
    // Card.
    Row {
        id: "card.radius",
        target: "card",
        prop: "borderTopLeftRadius",
        theme: |t| t.card_elevated().corner_radius,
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
        theme: |t| badge_insets_y(t).0,
    },
    Row {
        id: "badge-default.inset-y-bottom",
        target: "badge-default",
        prop: INSET_Y_BOTTOM,
        theme: |t| badge_insets_y(t).1,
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
    Gap { id: "button-default.inset-x", theme_px: 16.4, shadcn_px: 16.0,
        reason: "Bitmap text lane (BitmapTextSystem, what walk_app_tree uses here) centers a label by (width - line_width)/2 with line_width measured through the LAST glyph's cell width, not its advance, so the line box sits 0.4px right of true center: 16.4px left vs shadcn's 16px." },
    Gap { id: "button-default.inset-x-right", theme_px: 15.6, shadcn_px: 16.0,
        reason: "Right-hand side of button-default.inset-x (15.6px)." },
    Gap { id: "button-outline.inset-x-right", theme_px: 15.6, shadcn_px: 17.0,
        reason: "Right-hand side of button-outline.inset-x." },
    Gap { id: "button-outline.inset-x", theme_px: 16.4, shadcn_px: 17.0,
        reason: "shadcn reserves 16px padding + 1px border per side on the outline button; measure_button adds only button_padding_x (16px) per side for every variant. The painted line-box inset is 16.4px left / 15.6px right because the bitmap text lane centers by the last glyph's cell width (see button-default.inset-x)." },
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
    Gap { id: "badge-default.radius", theme_px: 6.0, shadcn_px: 11.0,
        reason: "BadgeStyle uses radius_compact (6px); shadcn's Badge is rounded-full (computed 3.35544e+07px, effective 11px = half the 22px height, a pill); compared by effective radius." },
    Gap { id: "badge-default.inset-x", theme_px: 8.7, shadcn_px: 9.0,
        reason: "shadcn's badge has a 1px (transparent) border inside its 8px padding; the native label's line box sits 8px + the ceil() slack, shifted by the bitmap lane's cell-width centering (8.7px left / 7.9px right)." },
    Gap { id: "badge-default.inset-x-right", theme_px: 7.9, shadcn_px: 9.0,
        reason: "Right-hand side of badge-default.inset-x." },
    Gap { id: "badge-default.inset-y-bottom", theme_px: 2.0, shadcn_px: 3.0,
        reason: "Bottom side of badge-default.inset-y: the native label's line box sits 2px from the bottom edge; shadcn's is 1px border + 2px padding." },
    Gap { id: "badge-default.inset-y", theme_px: 2.0, shadcn_px: 3.0,
        reason: "Same as inset-x: shadcn centers the label in a 22px box with 1px border + 2px padding (3px); the theme lays out ceil(line + 2*padding) and centers (2px)." },
];

/// A row whose theme value depends on the viewport width (responsive
/// resolvers like `input_for_viewport`): checked at every captured width.
struct VpRow {
    id: &'static str,
    target: &'static str,
    prop: &'static str,
    theme: fn(&WgpuTheme, f32) -> f32,
}

const VP_MAPPING: &[VpRow] = &[
    VpRow {
        id: "input-default.vp-font-size",
        target: "input-default",
        prop: "fontSize",
        theme: |t, w| t.input_for_viewport(false, w).text_style.font_size_px,
    },
    VpRow {
        id: "input-default.vp-line-height",
        target: "input-default",
        prop: "lineHeight",
        theme: |t, w| t.input_for_viewport(false, w).text_style.line_height_px,
    },
];

/// One measured (theme, row) pair.
#[derive(Debug, Clone, PartialEq)]
struct Measured {
    scheme: &'static str,
    id: Cow<'static, str>,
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

/// A viewport-specific gap takes precedence over the shared gap for a row.
fn gap_for<'a>(gaps: &'a [Gap], id: &str) -> Option<&'a Gap> {
    gaps.iter().find(|g| g.id == id).or_else(|| {
        id.split_once('@')
            .and_then(|(base, _)| gaps.iter().find(|g| g.id == base))
    })
}

/// Problems with `measured` against `gaps`: a mismatch with no gap, a gap
/// whose measured values differ from the pinned ones (either theme), or a
/// gap that no longer mismatches (stale).
fn problems(measured: &[Measured], gaps: &[Gap]) -> Vec<String> {
    let mut out = Vec::new();
    for m in measured {
        let mismatch = !close(m.theme_px, m.shadcn_px);
        match gap_for(gaps, &m.id) {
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
            if !measured.iter().any(|m| {
                m.scheme == scheme && gap_for(gaps, &m.id).is_some_and(|matched| matched.id == g.id)
            }) {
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
        INSET_Y | INSET_Y_BOTTOM => {
            // Each side: its own padding + border, plus half of the content
            // box's free space around the line box (negative if the line
            // overflows it). Symmetric boxes reduce to (height - line) / 2;
            // asymmetric padding moves the line box, and so the insets.
            let (pad_t, pad_b) = (get("paddingTop"), get("paddingBottom"));
            let (bw_t, bw_b) = (get("borderTopWidth"), get("borderBottomWidth"));
            let content = get("height") - pad_t - pad_b - bw_t - bw_b;
            let half = (content - get("lineHeight")) / 2.0;
            if prop == INSET_Y {
                pad_t + bw_t + half
            } else {
                pad_b + bw_b + half
            }
        }
        RADIUS_EFFECTIVE => effective_radius(get("borderTopLeftRadius"), get("height")),
        _ => get(prop),
    }
}

fn capture_viewports(report: &Value) -> Vec<(&str, f32)> {
    let viewports = report["oracle"]["viewports"]
        .as_array()
        .filter(|viewports| !viewports.is_empty())
        .expect("oracle.viewports must be a nonempty array");
    viewports
        .iter()
        .map(|viewport| {
            let name = viewport["name"]
                .as_str()
                .filter(|name| !name.is_empty())
                .expect("capture viewport needs a name");
            let width = viewport["width"]
                .as_u64()
                .and_then(|width| u32::try_from(width).ok())
                .filter(|&width| width > 0)
                .unwrap_or_else(|| panic!("capture viewport {name} needs a positive pixel width"));
            (name, width as f32)
        })
        .collect()
}

fn measurement_id(row_id: &'static str, viewport: &str) -> Cow<'static, str> {
    if viewport == "desktop" {
        Cow::Borrowed(row_id)
    } else {
        Cow::Owned(format!("{row_id}@{viewport}"))
    }
}

fn measure() -> Vec<Measured> {
    let report: Value = serde_json::from_str(REPORT).expect("web-report.json parses");
    measure_report(&report)
}

fn for_each_capture(
    report: &Value,
    mut visit: impl FnMut(
        &'static str,
        &str,
        f32,
        &serde_json::Map<String, Value>,
        &serde_json::Map<String, Value>,
    ),
) {
    let viewports = capture_viewports(report);
    let raw = report["shadcn_raw"]
        .as_object()
        .expect("shadcn_raw must be an object");
    let mut checked = HashSet::new();
    for scheme in ["light", "dark"] {
        for &(name, width) in &viewports {
            let mut capture = |focus| {
                let key = format!("{scheme}-{name}-{focus}");
                let entry = raw
                    .get(&key)
                    .and_then(Value::as_object)
                    .unwrap_or_else(|| panic!("missing shadcn_raw capture: {key}"));
                assert!(checked.insert(key), "duplicate capture viewport: {name}");
                entry
            };
            visit(scheme, name, width, capture("button"), capture("input"));
        }
    }
    for key in raw.keys() {
        assert!(checked.contains(key), "orphan shadcn_raw capture: {key}");
    }
}

/// Every (theme, row) measurement at each viewport declared by the capture.
fn measure_report(report: &Value) -> Vec<Measured> {
    struct Reset(f32);
    impl Drop for Reset {
        fn drop(&mut self) {
            VIEWPORT_W.with(|c| c.set(self.0));
        }
    }
    let _reset = Reset(vp());
    let light = WgpuTheme::light();
    let dark = WgpuTheme::dark();
    let mut out = Vec::new();
    for_each_capture(report, |scheme, name, width, combo, input_combo| {
        let theme = if scheme == "light" { &light } else { &dark };
        VIEWPORT_W.with(|c| c.set(width));
        for row in MAPPING {
            let props = combo
                .get(row.target)
                .or_else(|| input_combo.get(row.target))
                .unwrap_or_else(|| {
                    panic!(
                        "{scheme}-{name}: target {} missing from fixture",
                        row.target
                    )
                });
            out.push(Measured {
                scheme,
                id: measurement_id(row.id, name),
                theme_px: (row.theme)(theme),
                shadcn_px: shadcn_px(props, row.prop, &format!("{scheme}-{name}:{}", row.target)),
            });
        }
        for row in VP_MAPPING {
            let props = input_combo.get(row.target).unwrap_or_else(|| {
                panic!(
                    "{scheme}-{name}: target {} missing from fixture",
                    row.target
                )
            });
            out.push(Measured {
                scheme,
                id: measurement_id(row.id, name),
                theme_px: (row.theme)(theme, width),
                shadcn_px: shadcn_px(props, row.prop, &format!("{scheme}-{name}:{}", row.target)),
            });
        }
    });
    out
}

#[test]
fn wgpu_theme_geometry_matches_shadcn_ground_truth() {
    let p = problems(&measure(), KNOWN_GAPS);
    assert!(p.is_empty(), "WgpuTheme vs shadcn:\n{}", p.join("\n"));
}

/// Not a row: the captured page gave the Card a 1 px border, and the measured
/// surface (`measured::shadcn_nova::card`) has a ring outside the box instead.
#[test]
fn the_card_has_no_border_inside_its_box() {
    for theme in [WgpuTheme::light(), WgpuTheme::dark()] {
        assert_eq!(theme.card_elevated().stroke_width, 0.0);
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

fn m(scheme: &'static str, id: &'static str, theme_px: f32, shadcn_px: f32) -> Measured {
    Measured {
        scheme,
        id: Cow::Borrowed(id),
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
        "paddingTop": "0px", "paddingBottom": "0px",
        "borderTopWidth": "0px", "borderBottomWidth": "0px",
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
        let (top, bottom) = badge_insets_y(&t);
        assert!((top - bottom).abs() < 0.01, "{top} vs {bottom}");
    }
    let p = problems(&[m("light", "badge-default.height", 23.0, 22.0)], &[]);
    assert_eq!(p.len(), 1, "{p:?}");
}

// Regression: label placement comes from the renderer's own bounded text
// layout (its alignment arithmetic, incl. the bitmap lane's glyph-cell-width
// centering), per side, against the same line-box boundary the browser's
// padding + border ends at; and vertical placement is checked too. Start vs
// Center vs End must produce different extents for the same rect.
#[test]
fn button_label_placement_follows_the_renderer_layout() {
    use mikui_graphics::types::TextAlign;
    let t = WgpuTheme::light();
    let (q, text) = paint_button_with(&t, CoreButtonVariant::Primary, LONG_LABEL);
    assert_eq!(text.style.align, TextAlign::Center, "render_button centers");
    let line = label_line_box(&text);
    let (l, r) = label_insets(q.rect, line);
    // Bitmap lane centers by glyph-cell width, so sides may differ by a
    // sub-pixel sliver — but a centered label never differs by more.
    assert!((l - r).abs() < 1.0 && l > 0.0, "{l} vs {r}");

    let mut start = text.clone();
    start.style.align = TextAlign::Start;
    let mut end = text.clone();
    end.style.align = TextAlign::End;
    let start_line = label_line_box(&start);
    let end_line = label_line_box(&end);
    assert!(
        close(start_line.origin.x, text.rect.origin.x),
        "Start hugs the left edge"
    );
    assert!(
        line.origin.x > start_line.origin.x && end_line.origin.x > line.origin.x,
        "Start < Center < End"
    );
    assert!((end_line.width_end() - text.rect.width_end()).abs() < 1.0);
    assert!(
        start_line.width_end() < line.width_end() && line.width_end() < end_line.width_end() + 0.01
    );
    // A start-aligned label would put (nearly) all free width on the right.
    let (sl, sr) = label_insets(q.rect, start_line);
    assert!(sl < 0.01 && sr > 1.5 * l, "{sl} / {sr}");

    // Vertical: the label's line box is centered in the button.
    let (top, bottom) = label_box_insets(q.rect, &text);
    assert!(
        (top - bottom).abs() < 0.01 && top > 0.0,
        "{top} vs {bottom}"
    );
    let mut moved = text.clone();
    moved.rect.origin.y += 3.0;
    let (mt, mb) = label_box_insets(q.rect, &moved);
    assert!((mt - top - 3.0).abs() < 0.01 && (bottom - mb - 3.0).abs() < 0.01);

    // Periods leave blank cells at both horizontal edges and above the ink.
    let (q2, t2) = paint_button_with(
        &t,
        CoreButtonVariant::Primary,
        "................................",
    );
    let (l2, r2) = label_insets(q2.rect, label_line_box(&t2));
    assert!(close(l, l2) && close(r, r2), "{l}, {r} vs {l2}, {r2}");
    let (top2, bottom2) = label_box_insets(q2.rect, &t2);
    assert!(
        close(top, top2) && close(bottom, bottom2),
        "{top2} vs {bottom2}"
    );
    // A +4px widening reads as a 2px larger inset and is flagged.
    let p = problems(&[m("light", "button-default.inset-x", l + 2.0, l)], &[]);
    assert_eq!(p.len(), 1, "{p:?}");
}

// Regression: wgpu clamps a corner radius to half the *shorter* side, so a
// badge narrower than tall must not be credited with the pill's height-only
// 11px radius.
#[test]
fn painted_radius_clamps_to_the_shorter_side() {
    use mikui_graphics::types::{CornerRadii, Point as P, Rect as R, Size as S};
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

// Regression: the oracle's input line height is responsive (20px desktop,
// 24px narrow), so the expected vertical inset moves from 8px to 6px; the
// responsive resolver is checked at both captured widths, not just desktop.
#[test]
fn input_rows_cover_every_captured_viewport() {
    let report: Value = serde_json::from_str(REPORT).unwrap();
    let raw = &report["shadcn_raw"];
    let top = |combo: &str| shadcn_px(&raw[combo]["input-default"], INSET_Y, combo);
    // Whatever the fixture says, the two widths must be measured separately.
    let ms = measure();
    for id in ["input-default.inset-y", "input-default.inset-y@narrow"] {
        assert!(
            ms.iter().any(|m| m.id == id && m.scheme == "light"),
            "{id} missing"
        );
    }
    let d = ms
        .iter()
        .find(|m| m.id == "input-default.inset-y" && m.scheme == "light")
        .unwrap();
    let n = ms
        .iter()
        .find(|m| m.id == "input-default.inset-y@narrow" && m.scheme == "light")
        .unwrap();
    assert_eq!(d.shadcn_px, top("light-desktop-input"));
    assert_eq!(n.shadcn_px, top("light-narrow-input"));
}

// Regression: top/bottom insets use each side's own padding + border plus
// half the content box's free space, so moving 2px of padding from bottom to
// top moves the expected insets (the old `(height - line) / 2` for both
// could not see it).
#[test]
fn asymmetric_padding_moves_the_expected_insets() {
    let sym = serde_json::json!({
        "paddingTop": "8px", "paddingBottom": "8px",
        "borderTopWidth": "0px", "borderBottomWidth": "0px",
        "height": "36px", "lineHeight": "20px",
    });
    assert_eq!(shadcn_px(&sym, INSET_Y, "t"), 8.0);
    assert_eq!(shadcn_px(&sym, INSET_Y_BOTTOM, "t"), 8.0);
    let asym = serde_json::json!({
        "paddingTop": "10px", "paddingBottom": "6px",
        "borderTopWidth": "0px", "borderBottomWidth": "0px",
        "height": "36px", "lineHeight": "20px",
    });
    assert_eq!(shadcn_px(&asym, INSET_Y, "t"), 10.0);
    assert_eq!(shadcn_px(&asym, INSET_Y_BOTTOM, "t"), 6.0);
    // Borders count on their own side; an overflowing line box (content
    // smaller than the line) shares the overflow evenly.
    let bordered = serde_json::json!({
        "paddingTop": "8px", "paddingBottom": "8px",
        "borderTopWidth": "1px", "borderBottomWidth": "1px",
        "height": "36px", "lineHeight": "20px",
    });
    assert_eq!(shadcn_px(&bordered, INSET_Y, "t"), 8.0);
    assert_eq!(shadcn_px(&bordered, INSET_Y_BOTTOM, "t"), 8.0);
}

fn synthetic_capture_report() -> Value {
    serde_json::json!({
        "oracle": {
            "viewports": [
                { "name": "desktop", "width": 1200 },
                { "name": "compact", "width": 400 }
            ]
        },
        "shadcn_raw": {
            "light-desktop-button": { "id": 1 },
            "light-desktop-input": { "id": 2 },
            "light-compact-button": { "id": 3 },
            "light-compact-input": { "id": 4 },
            "dark-desktop-button": { "id": 5 },
            "dark-desktop-input": { "id": 6 },
            "dark-compact-button": { "id": 7 },
            "dark-compact-input": { "id": 8 }
        }
    })
}

#[test]
fn captures_visit_every_declared_viewport_in_both_schemes() {
    let report = synthetic_capture_report();
    let mut visited = Vec::new();
    for_each_capture(&report, |scheme, name, width, button, input| {
        visited.push((
            scheme,
            name.to_owned(),
            width,
            button["id"].as_u64().unwrap(),
            input["id"].as_u64().unwrap(),
        ));
    });
    assert_eq!(
        visited,
        [
            ("light", "desktop".to_owned(), 1200.0, 1, 2),
            ("light", "compact".to_owned(), 400.0, 3, 4),
            ("dark", "desktop".to_owned(), 1200.0, 5, 6),
            ("dark", "compact".to_owned(), 400.0, 7, 8),
        ]
    );
}

#[test]
fn viewport_gap_reports_a_changed_deviation() {
    // A narrow-only deviation needs its own pinned entry: a desktop gap only
    // covers the narrow twin when the values are identical.
    let g = [Gap {
        id: "r",
        theme_px: 10.0,
        shadcn_px: 8.0,
        reason: "t",
    }];
    let ok = [m("light", "r", 10.0, 8.0), m("dark", "r", 10.0, 8.0)];
    assert!(problems(&ok, &g).is_empty());
    let narrow = [
        m("light", "r", 10.0, 8.0),
        m("dark", "r", 10.0, 8.0),
        m("light", "r@narrow", 10.0, 9.0),
        m("dark", "r@narrow", 10.0, 8.0),
    ];
    let p = problems(&narrow, &g);
    assert_eq!(p.len(), 1, "{p:?}");
    assert!(p[0].starts_with("light:r@narrow gap changed"), "{p:?}");
}

#[test]
#[should_panic(expected = "orphan shadcn_raw capture: light-undeclared-button")]
fn orphan_capture_is_rejected() {
    let mut report = synthetic_capture_report();
    report["shadcn_raw"]["light-undeclared-button"] = serde_json::json!({});
    for_each_capture(&report, |_, _, _, _, _| {});
}

// Regression: `width.min(height)` used to swallow a NaN width (f32::min
// returns the other operand), yielding a finite radius that could match the
// oracle.
#[test]
fn invalid_painted_dimensions_never_yield_a_finite_radius() {
    use mikui_graphics::types::{CornerRadii, Point as P, Rect as R, Size as S};
    let base = Quad {
        rect: R::new(P::new(0.0, 0.0), S::new(60.0, 22.0)),
        fill: WgpuTheme::light().tokens.surface,
        corner_radii: CornerRadii::all(1000.0),
        stroke: None,
    };
    assert_eq!(painted_effective_radius(&base), 11.0);
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let w = Quad {
            rect: R::new(P::new(0.0, 0.0), S::new(bad, 22.0)),
            ..base
        };
        let h = Quad {
            rect: R::new(P::new(0.0, 0.0), S::new(60.0, bad)),
            ..base
        };
        assert!(painted_effective_radius(&w).is_nan(), "width {bad}");
        assert!(painted_effective_radius(&h).is_nan(), "height {bad}");
        assert!(!close(painted_effective_radius(&w), 11.0));
    }
}

// Regression: the right and bottom insets are mapped for every box this
// suite checks the left/top of (Input, Button, Badge), at every width/theme
// via `MAPPING`'s measure loop — a change to `InputStyle.padding.right` or
// `.bottom` (the editable box / caret clip boundary) fails a row.
#[test]
fn right_and_bottom_insets_are_mapped_for_every_checked_box() {
    let ids: Vec<_> = MAPPING.iter().map(|r| r.id).collect();
    for left_top in [
        "input-default.inset-x",
        "input-default.inset-y",
        "button-default.inset-x",
        "button-default.inset-y",
        "button-outline.inset-x",
        "button-outline.inset-y",
        "badge-default.inset-x",
        "badge-default.inset-y",
    ] {
        let right_bottom = if left_top.ends_with("inset-x") {
            format!("{left_top}-right")
        } else {
            format!("{left_top}-bottom")
        };
        assert!(ids.contains(&left_top), "{left_top} unmapped");
        assert!(
            ids.contains(&right_bottom.as_str()),
            "{right_bottom} unmapped"
        );
    }
    // The measured table carries them at both widths in both themes.
    let ms = measure();
    for id in [
        "input-default.inset-x-right",
        "input-default.inset-y-bottom@narrow",
    ] {
        for scheme in ["light", "dark"] {
            assert!(
                ms.iter().any(|m| m.scheme == scheme && m.id == id),
                "{scheme}:{id}"
            );
        }
    }
}

// The same narrow button label paints an ellipsized line at its normal
// height and wraps when given more room vertically.
#[test]
fn constrained_label_tessellates_at_the_expected_position() {
    let t = WgpuTheme::light();
    let (_, mut text) = paint_button_with(&t, CoreButtonVariant::Primary, LONG_LABEL);
    text.rect.size.width = 90.0;
    let ink = label_ink_bounds(&text);
    // At 90px, "A deliberate..." occupies 86.2px of centered cells.
    // Its last dot leaves one blank pixel at the right edge of its cell.
    assert!(close(ink.origin.x - text.rect.origin.x, 1.9), "{ink:?}");
    assert!(close(ink.width_end() - text.rect.origin.x, 87.1), "{ink:?}");
    // The full 7px ink height is centered in the single-line rect.
    let vertical_margin = (text.rect.size.height - 7.0) / 2.0;
    assert!(
        close(ink.origin.y - text.rect.origin.y, vertical_margin),
        "{ink:?}"
    );
    assert!(
        close(text.rect.height_end() - ink.height_end(), vertical_margin),
        "{ink:?}"
    );

    let one_line_bottom = text.rect.height_end();
    let mut tall = text;
    tall.rect.size.height = tall.style.line_height_px * 4.0;
    let wrapped = label_ink_bounds(&tall);
    assert!(wrapped.height_end() > one_line_bottom, "{wrapped:?}");
    assert!(
        wrapped.height_end() <= tall.rect.height_end() + EPS,
        "{wrapped:?}"
    );
    assert!(wrapped.origin.x >= tall.rect.origin.x - EPS, "{wrapped:?}");
    assert!(
        wrapped.width_end() <= tall.rect.width_end() + EPS,
        "{wrapped:?}"
    );
}
