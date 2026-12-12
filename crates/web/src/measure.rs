//! Web's own [`mikui_layout::LeafMeasure`] implementation (#274 review
//! round 8).
//!
//! Issue #274's column-sizing acceptance criterion requires `Table`
//! column widths to come from the shared layout engine (F1) on every
//! backend, so `mikui-wgpu`, `mikui-web`, and `mikui-console` all agree.
//! The plain DOM path (`render.rs`'s `render_tree`, not the opt-in
//! `webgpu` `<canvas>` feature, which already gets F1 for free via
//! `mikui-wgpu`'s own `EmbeddedRenderer`) emits a real `<table>` and
//! otherwise leans on the browser's own native table-layout algorithm —
//! this measurer exists only to feed F1 a *consistent* basis for each
//! column before that algorithm sees it, by computing an estimated pixel
//! width the same way `mikui-wgpu`'s real glyph-shaping measurer would,
//! just heuristically (no font ever actually loads or shapes on this
//! path — `render.rs` emits text nodes straight into the DOM, and the
//! browser's own font stack paints them).
//!
//! The heuristic deliberately **errs wide**: an *underestimate* here
//! would compute a column narrower than its real rendered content,
//! which under the `table-layout: fixed` + explicit `<col>` widths
//! `render.rs` emits reintroduces review round 7's overlap bug in the
//! browser (text spilling into the next column) — an *overestimate*
//! just leaves a column a little wider than it strictly needed to be,
//! which `styles.css`'s own `overflow: hidden; text-overflow: ellipsis`
//! backstop (see its `.table-cell`/`.table-head` recipe) also covers
//! either way.

use mikui_layout::{compute_layout, table_column_widths, LeafMeasure, Measured, Size};
use mikui_runtime::style::TextSize;
use mikui_runtime::{AppTree, ButtonVariant, NodeId, ResolvedStyle, TextVariant};

/// Font size (CSS px) this measurer assumes for a given `Text`/`Button`
/// variant, mirroring (not sharing — `mikui-wgpu`'s own `text_font_size_
/// px` is `pub(crate)` to that crate) the same class-driven size table
/// `mikui-wgpu`'s real measurer uses, so the two backends' column widths
/// stay in the same ballpark even though this one never shapes a real
/// glyph.
fn font_size_px(style: &ResolvedStyle) -> f32 {
    match style.text_size {
        Some(TextSize::Sm) => 14.0,
        Some(TextSize::Xl) => 20.0,
        Some(TextSize::Xl2) => 24.0,
        Some(TextSize::Xl4) => 36.0,
        // `TextSize` is `#[non_exhaustive]`; a future variant and the
        // ordinary no-class case both fall back to the body size.
        _ => 16.0,
    }
}

/// Conservative average per-character advance width, as a fraction of
/// `font_size_px`. Real proportional sans-serif fonts average closer to
/// 0.5, but this measurer has no real glyph metrics at all — 0.62 errs
/// wide on purpose (see this module's own doc on why an overestimate is
/// the safe direction), and is cheap insurance against a column that
/// looked wide enough with real metrics overflowing once the browser's
/// own font substitutes something slightly wider.
const AVG_CHAR_ADVANCE: f32 = 0.62;

fn estimate_width_px(content: &str, font_size_px: f32) -> f32 {
    // `.chars().count()`, not a grapheme-cluster count (`mikui-console`'s
    // own `display_width` does that instead) — a combining mark or
    // multi-codepoint emoji counting as more than one "character" here
    // only ever makes this estimate wider, never narrower, which is the
    // safe direction for this measurer (see this module's own doc).
    content.chars().count() as f32 * font_size_px * AVG_CHAR_ADVANCE
}

/// Zero-sized — stateless, same as `mikui-console`'s own `ConsoleMeasure`.
pub(crate) struct WebMeasure;

impl LeafMeasure for WebMeasure {
    // `max_width_px` is always `None` on every call path `mikui-layout`
    // uses for column-width negotiation (see `mikui-console`'s own
    // `ConsoleMeasure::measure_text` doc for why) — ignored for the same
    // reason.
    fn measure_text(
        &self,
        content: &str,
        _variant: TextVariant,
        style: &ResolvedStyle,
        _max_width_px: Option<f32>,
    ) -> Measured {
        let fs = font_size_px(style);
        Measured::new(estimate_width_px(content, fs), fs * 1.2)
    }

    // Mirrors `render.rs`'s own `<button>` rendering: the label is the
    // button's full visible text content, no extra bracketing (unlike
    // `mikui-console`'s `"[{label}]"` stub, which exists only because a
    // terminal has no other way to distinguish a button from plain
    // text).
    fn measure_button(
        &self,
        label: &str,
        _variant: ButtonVariant,
        style: &ResolvedStyle,
        _max_width_px: Option<f32>,
    ) -> Measured {
        let fs = font_size_px(style);
        // Real `<button>` chrome (padding, border) that a bare character
        // count can't see — padded a fixed 24px (12 each side), a
        // conservative stand-in for shadcn's own default button padding.
        Measured::new(estimate_width_px(label, fs) + 24.0, fs * 1.2 + 16.0)
    }

    fn measure_text_field(
        &self,
        value: &str,
        placeholder: &str,
        style: &ResolvedStyle,
        _max_width_px: Option<f32>,
    ) -> Measured {
        let fs = font_size_px(style);
        let text = if value.is_empty() { placeholder } else { value };
        Measured::new(estimate_width_px(text, fs) + 24.0, fs * 1.2 + 16.0)
    }

    // #274 review round 8 adversarial follow-up (same class of bug as
    // the review's own `MenuList` finding — measuring and rendering
    // drifting apart): `render.rs` hard-wires real, non-zero-width DOM
    // rendering for `"badge"`/`"toggle"`/`"slider"`/`"segmented_select"`
    // (`render_badge`/`render_toggle`/`render_slider`/`render_
    // segmented_select`) — reporting zero width for any of these,
    // the way the unconditional default this override replaces did,
    // would hand F1 a column basis of 0px for a cell that actually
    // paints real content. Under `table-layout: fixed`'s explicit
    // `<col>` widths (this round's own fix), that zero becomes the
    // column's *real* rendered width, not just a wrong measurement —
    // clipping the badge/switch/slider/button-group down to nothing.
    // `"menu_list"` and any other `type_name` fall through to the
    // zero default below unchanged: `WebRendererRegistry::with_
    // defaults()` registers no renderer for `"menu_list"` at all (a
    // pre-existing gap, not something this round's Table fix
    // introduces) — zero is still the right answer for a type this
    // backend doesn't actually paint anything for.
    fn measure_custom(
        &self,
        type_name: &str,
        props: &serde_json::Value,
        style: &ResolvedStyle,
        _max_width_px: Option<f32>,
    ) -> Measured {
        let fs = font_size_px(style);
        match type_name {
            // Mirrors `render_badge`'s `<span>` + `label` text.
            "badge" => {
                let label = props
                    .get("label")
                    .and_then(|v| v.as_str())
                    .unwrap_or("badge");
                Measured::new(estimate_width_px(label, fs) + 16.0, fs * 1.4 + 4.0)
            }
            // Mirrors `render_toggle`'s `<input type="checkbox"
            // role="switch">` + optional `label` text. shadcn's own
            // switch track is a fixed `2.25rem` (36px) regardless of
            // content — not text-driven at all, unlike everything
            // else this measurer estimates.
            "toggle" => {
                const SWITCH_WIDTH_PX: f32 = 36.0;
                let label = props.get("label").and_then(|v| v.as_str()).unwrap_or("");
                let label_width = if label.is_empty() {
                    0.0
                } else {
                    estimate_width_px(label, fs) + 8.0
                };
                Measured::new(SWITCH_WIDTH_PX + label_width, fs * 1.4 + 4.0)
            }
            // Mirrors `render_slider`'s track. A slider's width is
            // conventionally container-driven (stretches to fill its
            // row), not content-driven — there is no label/value text
            // to measure at all, so this is a fixed, conservative
            // stand-in rather than an estimate of anything.
            "slider" => Measured::new(120.0, fs * 1.4 + 8.0),
            // Mirrors `render_segmented_select`'s one `<button>` per
            // `options` entry.
            "segmented_select" => {
                let options: Vec<String> = props
                    .get("options")
                    .and_then(|v| serde_json::from_value(v.clone()).ok())
                    .unwrap_or_default();
                let width = options
                    .iter()
                    .map(|opt| estimate_width_px(opt, fs) + 20.0)
                    .sum();
                Measured::new(width, fs * 1.4 + 16.0)
            }
            // No extension registry on this backend (same as `mikui-
            // console`'s own `measure_custom` doc) — an unrecognized
            // `Custom` node contributes no guaranteed width of its own.
            _ => Measured::default(),
        }
    }

    // The real decoded pixel width is exactly right here — `render.rs`
    // paints the real image, unlike `mikui-console`'s text-stub
    // substitution — so the default `LeafMeasure::measure_image` (real
    // `width`, unchanged) already does the right thing; no override
    // needed.
}

/// A box tall enough that no plausible table ever needs more vertical
/// space than this to compute its own width — `compute_layout` needs
/// *some* finite height to run, but this function only ever reads the
/// resulting width back out.
const UNCONSTRAINED_HEIGHT_PX: f32 = 10_000.0;

/// The pure half of #274 review round 8's Web column-sizing fix — no
/// `web_sys`, so it compiles and is testable on a plain native target,
/// not just `wasm32`. `render.rs`'s `apply_table_plan` is the only
/// caller (from both a `Table`'s initial mount and its own
/// `ResizeObserver`); as of #274 review round 9 it supplies
/// `viewport_width` from the table's own real parent element's
/// `client_width`, falling back to `window().inner_width()` only when no
/// parent exists yet (the very first, pre-attachment call) — see that
/// function's own doc for why `window().inner_width()` alone, this
/// function's round-8 source, isn't enough on its own.
///
/// Mirrors `mikui-wgpu`'s own entry point exactly: runs the *whole* tree
/// through `compute_layout` (picking up every ancestor's padding and
/// `w-*`/`max-w-*` class the same way `mikui-wgpu`'s real layout pass
/// does, rather than assuming the table owns the full viewport width
/// itself) with `WebMeasure` standing in for a real glyph-shaping
/// measurer, reads the `Table` node's own settled rect width back out,
/// then calls [`table_column_widths`] against that — the same shared F1
/// entry point `mikui-console`'s `push_table_lines` calls. Returns an
/// empty `Vec` if `table_id` doesn't resolve to a live `Table` node
/// (mirrors `table_column_widths`'s own empty-`Vec` contract).
///
/// `pub` (not `pub(crate)`) so `crates/web/tests/table_cells.rs`'s own
/// wasm browser test can assert the `<colgroup>` `render.rs` actually
/// emits matches this function's output exactly, not just that some
/// `<col>` width is present.
pub fn table_column_pixel_widths(
    tree: &AppTree,
    viewport_width: f32,
    table_id: NodeId,
) -> Vec<f32> {
    let layout = compute_layout(
        tree,
        Size::new(viewport_width, UNCONSTRAINED_HEIGHT_PX),
        &WebMeasure,
    );
    let Some(table_rect) = layout.get(table_id) else {
        return Vec::new();
    };
    table_column_widths(
        tree,
        &WebMeasure,
        viewport_width,
        table_id,
        table_rect.size.width,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_core::components::{Mikui, Table, TableCell, TableRow as CoreTableRow, Text};

    /// #274 review round 8: `table_column_pixel_widths` is the pure half
    /// of Web's column-sizing fix, deliberately kept free of `web_sys`
    /// so this can run natively — no browser/wasm needed. Checked
    /// against an independent `compute_layout` run over the *same*
    /// tree/measure/viewport, reading each cell's own settled rect
    /// width back out directly — this exercises the function's genuine
    /// extra step (deriving `available_width` from the table's own
    /// settled rect, rather than assuming the table owns the full
    /// viewport) rather than being a tautology against itself (see this
    /// test's own doc on `resolve_table_column_widths` wasm test below
    /// for the complementary DOM-side check).
    #[test]
    fn table_column_pixel_widths_agrees_with_compute_layouts_own_cell_rects() {
        let app = Mikui::new().child(
            Table::new().row(
                CoreTableRow::new()
                    .cell(TableCell::new().child(Text::new("a long first column of text")))
                    .cell(TableCell::new().child(Text::new("short"))),
            ),
        );
        let (tree, _registry) = app.into_parts();
        let table_id = tree.get(tree.root()).expect("root must exist").children[0];

        let viewport_width = 800.0;
        let via_pixel_widths = table_column_pixel_widths(&tree, viewport_width, table_id);

        let layout = compute_layout(
            &tree,
            Size::new(viewport_width, UNCONSTRAINED_HEIGHT_PX),
            &WebMeasure,
        );
        let table_node = tree.get(table_id).expect("table must exist");
        let section_id = table_node.children[0];
        let row_id = tree.get(section_id).expect("section must exist").children[0];
        let row_node = tree.get(row_id).expect("row must exist");
        let via_compute_layout: Vec<f32> = row_node
            .children
            .iter()
            .map(|&cell_id| layout.get(cell_id).unwrap().size.width)
            .collect();

        assert_eq!(
            via_pixel_widths, via_compute_layout,
            "table_column_pixel_widths must return exactly the pixel \
             widths compute_layout's own layout_table arm settles on, \
             given the identical measurer and viewport"
        );
    }

    /// Regression guard for the derivation step itself: if
    /// `table_column_pixel_widths` were to pass `viewport_width`
    /// straight through as `available_width` (skipping the
    /// `compute_layout`-derived table rect entirely), this table — no
    /// width class of its own, but nested in a `max-w-40` ancestor —
    /// would settle on columns sized against the full viewport instead
    /// of the ~160px its ancestor actually constrains it to. The table
    /// above has no `w-*`/`max-w-*` of its own, so this specifically
    /// exercises the ancestor-constrained case `table_box_and_budget`'s
    /// own class-driven clamp can't short-circuit — unlike a `max-w-*`
    /// directly on the table, which `table_box_and_budget` reads from
    /// the node's own style regardless of whatever `available_width`
    /// this function derives, masking exactly this class of bug.
    #[test]
    fn table_column_pixel_widths_respects_an_ancestors_narrower_max_width() {
        use mikui_core::components::View;

        let app = Mikui::new().child(
            View::new().class("max-w-40").child(
                Table::new().row(
                    CoreTableRow::new()
                        .cell(TableCell::new().child(Text::new("a long first column of text")))
                        .cell(TableCell::new().child(Text::new("a long second column of text"))),
                ),
            ),
        );
        let (tree, _registry) = app.into_parts();
        let view_id = tree.get(tree.root()).expect("root must exist").children[0];
        let table_id = tree.get(view_id).expect("view must exist").children[0];

        let viewport_width = 800.0;
        let widths = table_column_pixel_widths(&tree, viewport_width, table_id);
        let total: f32 = widths.iter().sum();

        // `max-w-40` = 160px (`40 * 4.0`, `mikui-layout`'s own Tailwind
        // unit) — well under the 800px viewport, so a correct derivation
        // (reading the table's own settled rect, which inherits its
        // ancestor's ceiling) keeps the columns' own total near that
        // ceiling, not the full viewport.
        assert!(
            total <= 160.0 + 1.0,
            "columns must stay within the ancestor's max-w-40 ceiling \
             (160px), not the full {viewport_width}px viewport — got a \
             total of {total}px: {widths:?}"
        );
    }

    /// #274 review round 8 adversarial follow-up: `render_badge`/
    /// `render_toggle`/`render_slider`/`render_segmented_select` all
    /// paint real, non-zero-width DOM content — unlike the generic
    /// `Custom` fallback's zero, which `WebMeasure::measure_custom`
    /// used to report unconditionally. Under this round's own `table-
    /// layout: fixed` + explicit `<col>` widths, a zero-width column
    /// basis becomes the column's *actual* rendered width, visually
    /// clipping whichever of these sits in it — the same "what gets
    /// measured must match what gets rendered" class of bug as the
    /// review's own `MenuList` finding, just for a different set of
    /// node types.
    #[test]
    fn a_table_cell_holding_a_badge_toggle_slider_or_segmented_select_gets_a_nonzero_column_width()
    {
        use mikui_core::components::{Badge, SegmentedSelect, Slider, Toggle};

        let app = Mikui::new().child(
            Table::new().row(
                CoreTableRow::new()
                    .cell(TableCell::new().child(Badge::new("Active")))
                    .cell(TableCell::new().child(Toggle::new().label("Enabled")))
                    .cell(TableCell::new().child(Slider::new()))
                    .cell(TableCell::new().child(SegmentedSelect::new().option("A").option("B"))),
            ),
        );
        let (tree, _registry) = app.into_parts();
        let table_id = tree.get(tree.root()).expect("root must exist").children[0];

        let widths = table_column_pixel_widths(&tree, 800.0, table_id);
        assert_eq!(widths.len(), 4, "expected one column per cell");
        for (i, width) in widths.iter().enumerate() {
            assert!(
                *width > 1.0,
                "column {i} (badge/toggle/slider/segmented_select) must get \
                 a real non-zero width, got {width}px: {widths:?}"
            );
        }
    }
}
