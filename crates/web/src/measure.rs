//! Web's own [`mikui_layout::LeafMeasure`] implementation (#274 review
//! round 8).
//!
//! Issue #274's column-sizing acceptance criterion requires `Table`
//! column widths to come from the shared layout engine (F1) on every
//! backend, so `mikui-graphics`, `mikui-web`, and `mikui-console` all agree.
//! The plain DOM path (`render.rs`'s `render_tree`, not the opt-in
//! `webgpu` `<canvas>` feature, which already gets F1 for free via
//! `mikui-graphics`'s own `EmbeddedRenderer`) emits a real `<table>` and
//! otherwise leans on the browser's own native table-layout algorithm —
//! this measurer exists only to feed F1 a *consistent* basis for each
//! column before that algorithm sees it, by computing an estimated pixel
//! width the same way `mikui-graphics`'s real glyph-shaping measurer would,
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

use mikui_layout::{
    compute_layout_with_viewport, table_column_widths, LeafMeasure, Measured, Size,
};
use mikui_runtime::style::TextSize;
use mikui_runtime::{AppTree, ButtonVariant, NodeId, NodeKind, ResolvedStyle, TextVariant};
use mikui_style::measured::shadcn_nova::switch;

pub(crate) const DEFAULT_ROOT_FONT_SIZE_PX: f32 = 16.0;

/// Font size (CSS px) this measurer assumes for a given `Text`/`Button`
/// variant, mirroring (not sharing — `mikui-graphics`'s own `text_font_size_
/// px` is `pub(crate)` to that crate) the same class-driven size table
/// `mikui-graphics`'s real measurer uses, so the two backends' column widths
/// stay in the same ballpark even though this one never shapes a real
/// glyph.
fn font_size_px(style: &ResolvedStyle) -> f32 {
    match style.text_size {
        Some(TextSize::Sm) => 14.0,
        Some(TextSize::Lg) => 18.0,
        Some(TextSize::Xl3) => 30.0,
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
    let advances: f32 = content
        .chars()
        .map(|ch| match ch {
            // A single wide glyph can fill nearly a full em.
            'M' | 'W' => 1.0,
            _ => AVG_CHAR_ADVANCE,
        })
        .sum();
    advances * font_size_px
}

struct WebMeasure {
    root_font_size: f32,
    /// The least size assumed for text without one: the DOM gives it the size
    /// of a container around it, which only plain text has in its style.
    container_font_size: f32,
}

impl WebMeasure {
    fn font_size_px(&self, style: &ResolvedStyle) -> f32 {
        font_size_px(style) * (self.root_font_size / DEFAULT_ROOT_FONT_SIZE_PX)
    }

    fn inherited_font_size_px(&self, style: &ResolvedStyle) -> f32 {
        let own = self.font_size_px(style);
        if style.text_size.is_some() {
            return own;
        }
        own.max(self.container_font_size * (self.root_font_size / DEFAULT_ROOT_FONT_SIZE_PX))
    }
}

/// The largest size that a container at or below `id` gives to what is in it.
fn container_font_size(tree: &AppTree, id: NodeId) -> f32 {
    let Some(node) = tree.get(id) else { return 0.0 };
    let own = match node.kind {
        NodeKind::View(_) | NodeKind::Card(_) | NodeKind::ScrollArea(_)
            if node.resolved.text_size.is_some() =>
        {
            font_size_px(&node.resolved)
        }
        _ => 0.0,
    };
    let below = node.children.iter();
    below.fold(own, |most, &child| {
        most.max(container_font_size(tree, child))
    })
}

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
        let fs = self.inherited_font_size_px(style);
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
        let fs = self.font_size_px(style);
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
        let fs = self.font_size_px(style);
        let text = if value.is_empty() { placeholder } else { value };
        Measured::new(estimate_width_px(text, fs) + 24.0, fs * 1.2 + 16.0)
    }

    fn custom_container_insets(&self, node: &mikui_runtime::Node) -> Option<mikui_layout::Insets> {
        matches!(&node.kind, mikui_runtime::NodeKind::Custom { type_name, .. } if type_name == "toggle_group").then(mikui_layout::Insets::default)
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
        let fs = self.inherited_font_size_px(style);
        match type_name {
            "kbd" | "kbd_group" => {
                use mikui_core::components::kbd;
                let scale = self.root_font_size / DEFAULT_ROOT_FONT_SIZE_PX;
                let between = kbd::separator(props)
                    .map_or(4.0 * scale, |s| 8.0 * scale + estimate_width_px(s, fs));
                let width = kbd::labels(props)
                    .enumerate()
                    .map(|(index, key)| {
                        (estimate_width_px(key, 12.0) + 8.0).max(20.0) * scale
                            + if index == 0 { 0.0 } else { between }
                    })
                    .sum::<f32>();
                Measured::new(width, if width > 0.0 { 20.0 * scale } else { 0.0 })
            }
            "badge" if props["nova"] == true => {
                let label = props["label"].as_str().unwrap_or("badge");
                let details = serde_json::from_value::<mikui_runtime::ButtonDetails>(
                    props["details"].clone(),
                )
                .unwrap_or_default();
                let scale = self.root_font_size / DEFAULT_ROOT_FONT_SIZE_PX;
                let adornments = usize::from(details.has_start()) + usize::from(details.has_end());
                Measured::new(
                    (estimate_width_px(label, 12.0) + 18.0 + 14.0 * adornments as f32) * scale,
                    20.0 * scale,
                )
            }
            // Mirrors `render_badge`'s `<span>` + `label` text.
            "badge" => {
                let label = props
                    .get("label")
                    .and_then(|v| v.as_str())
                    .unwrap_or("badge");
                Measured::new(estimate_width_px(label, fs) + 16.0, fs * 1.4 + 4.0)
            }
            "toggle_button" => {
                let scale = self.root_font_size / DEFAULT_ROOT_FONT_SIZE_PX;
                let label = props["label"].as_str().unwrap_or_default();
                Measured::new(
                    (estimate_width_px(label, 14.0) + 24.0).max(36.0) * scale,
                    36.0 * scale,
                )
            }
            // Mirrors `render_toggle`'s control, whose size the stylesheet
            // gives in pixels, with the `label` text after it.
            "toggle" => {
                let size = if props["size"] == "sm" {
                    switch::Size::Sm
                } else {
                    switch::Size::Default
                };
                let (width, height) = (switch::root_width(size), switch::root_height(size));
                match props["label"].as_str().filter(|label| !label.is_empty()) {
                    // The gap of the `.toggle` wrapper is 8px.
                    Some(label) => Measured::new(
                        width + 8.0 + estimate_width_px(label, fs),
                        (fs * 1.4 + 4.0).max(height),
                    ),
                    None => Measured::new(width, height),
                }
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

    fn table_cell_padding(&self) -> f32 {
        // The default .table-cell and .table-head recipes use 0.5rem per side.
        self.root_font_size * 0.5
    }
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
/// `ResizeObserver`), via [`table_column_pixel_widths_with_root_width`]
/// below — this function is the pre-attachment special case of that one,
/// where the whole tree's own root has no real, better-than-`viewport_
/// width` measurement available yet (see that function's own doc for why
/// a real post-attachment measurement, once one exists, must be kept
/// separate from `viewport_width` rather than substituted for it —
/// review round 10).
///
/// Mirrors `mikui-graphics`'s own entry point exactly: runs the *whole* tree
/// through `compute_layout` (picking up every ancestor's padding and
/// `w-*`/`max-w-*` class the same way `mikui-graphics`'s real layout pass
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
    table_column_pixel_widths_with_root_width(tree, viewport_width, table_id, viewport_width)
}

/// [`table_column_pixel_widths`], but with the whole tree's own root
/// available width (`root_width`) supplied separately from the real
/// viewport width (`viewport_width`, which `sm:`/`md:` breakpoints
/// resolve against, #473) — the general form; `table_column_pixel_
/// widths` is just this function called with `root_width ==
/// viewport_width`, the only option before a `Table` is attached to the
/// real DOM (there is nothing else to measure yet).
///
/// #274 review round 10: once a `Table` is attached, `render.rs` has a
/// real, already-correct measurement of the whole AppTree's own root
/// element's available width (everything the tree itself cannot see —
/// the host page's own layout around it — already resolved exactly
/// once, by the real browser). An *earlier* round-10 attempt instead
/// measured the table's own immediate DOM *parent* and fed that in as
/// `root_width` directly — wrong whenever that parent is itself inside
/// the tree (not the tree's own outer boundary): a tree-internal
/// ancestor's padding/`max-width` class would then get applied twice,
/// once by the real DOM producing that measurement, and again by this
/// function's own `compute_layout` walking the tree from its root
/// (reproduced: a `px-8`-padded outer container plus an unpadded inner
/// wrapper around a 336px-wide real slot settled on two 136px columns
/// instead of ~168px, `336 - 64` from reapplying `px-8` a second time).
/// Measuring at the tree's own outer boundary instead means `compute_
/// layout`'s walk still resolves every tree-internal ancestor exactly
/// once, same as the pre-attachment case, just against a real number
/// instead of a guess.
pub fn table_column_pixel_widths_with_root_width(
    tree: &AppTree,
    viewport_width: f32,
    table_id: NodeId,
    root_width: f32,
) -> Vec<f32> {
    table_column_pixel_widths_for_document(
        tree,
        viewport_width,
        table_id,
        root_width,
        DEFAULT_ROOT_FONT_SIZE_PX,
    )
}

pub(crate) fn table_column_pixel_widths_for_document(
    tree: &AppTree,
    viewport_width: f32,
    table_id: NodeId,
    root_width: f32,
    root_font_size: f32,
) -> Vec<f32> {
    let measure = WebMeasure {
        root_font_size,
        container_font_size: container_font_size(tree, table_id),
    };
    let layout = compute_layout_with_viewport(
        tree,
        Size::new(root_width, UNCONSTRAINED_HEIGHT_PX),
        viewport_width,
        &measure,
    );
    let Some(table_rect) = layout.get(table_id) else {
        return Vec::new();
    };
    table_column_widths(
        tree,
        &measure,
        viewport_width,
        table_id,
        table_rect.size.width,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikui_core::components::{Mikui, Table, TableCell, TableRow as CoreTableRow, Text};
    use mikui_layout::compute_layout;

    #[test]
    fn kbd_measures_caps_gaps_and_unboxed_separators() {
        let measure = WebMeasure {
            root_font_size: 16.0,
            container_font_size: 0.0,
        };
        let style = ResolvedStyle::default();
        let chord = |props| measure.measure_custom("kbd_group", &props, &style, None);
        let one = measure.measure_custom("kbd", &serde_json::json!({"label": "B"}), &style, None);
        assert_eq!(one, Measured::new(20.0, 20.0));
        assert_eq!(
            chord(serde_json::json!({"keys": ["⌘", "B"]})),
            Measured::new(44.0, 20.0)
        );
        assert!(
            chord(serde_json::json!({"keys": ["Ctrl", "B"], "separator":"+"}))
                .size
                .width
                > 52.0
        );
    }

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
            &WebMeasure {
                root_font_size: DEFAULT_ROOT_FONT_SIZE_PX,
                container_font_size: 0.0,
            },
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

    /// #274 review round 10: proves `table_column_pixel_widths_with_
    /// root_width`'s `root_width` and `viewport_width` really are two
    /// independent inputs, not one value used twice under a different
    /// name. A naive "measure the real DOM, feed it back in as the
    /// *whole tree's* own root width" fix would still double-count a
    /// tree-internal ancestor's `px-8`: `compute_layout` would apply
    /// `px-8` once more on top of a `root_width` that (if it came from
    /// a real measurement taken *inside* that padded ancestor) already
    /// reflects it. This test instead exercises the two parameters
    /// directly: holding `viewport_width` fixed and varying only
    /// `root_width` must move the result exactly as `compute_layout`
    /// itself would for an *unconstrained* table at that root width —
    /// i.e. `root_width` must reach the table with the `px-8` ancestor's
    /// own padding subtracted exactly once (by `compute_layout`'s own
    /// walk), never twice.
    #[test]
    fn table_column_pixel_widths_with_root_width_applies_an_ancestors_padding_exactly_once() {
        use mikui_core::components::View;

        let app = Mikui::new().child(
            View::new().class("px-8").child(
                Table::new().row(
                    CoreTableRow::new()
                        .cell(TableCell::new().class("flex-1").child(Text::new("A")))
                        .cell(TableCell::new().class("flex-1").child(Text::new("B"))),
                ),
            ),
        );
        let (tree, _registry) = app.into_parts();
        let view_id = tree.get(tree.root()).expect("root must exist").children[0];
        let table_id = tree.get(view_id).expect("view must exist").children[0];

        // `px-8` = 32px each side (`mikui-layout`'s own Tailwind unit) —
        // a 400px root leaves the `View` exactly 336px of content width
        // for the `Table` to negotiate its two `flex-1` columns within.
        let viewport_width = 1024.0;
        let root_width = 400.0;
        let widths =
            table_column_pixel_widths_with_root_width(&tree, viewport_width, table_id, root_width);
        let total: f32 = widths.iter().sum();

        assert!(
            (330.0..=340.0).contains(&total),
            "a 400px root with a px-8 (32px/side) ancestor must leave the \
             table ~336px once, not ~272px from applying px-8 twice \
             (336 - 64) — got {total}px: {widths:?}"
        );

        // Same tree, same `root_width`, but a *narrower* real viewport —
        // breakpoint resolution (none of this table's classes are
        // responsive, so nothing should actually change) must not be
        // the thing moving `total`; `root_width` alone drives sizing.
        let widths_narrow_viewport =
            table_column_pixel_widths_with_root_width(&tree, 500.0, table_id, root_width);
        let total_narrow_viewport: f32 = widths_narrow_viewport.iter().sum();
        assert!(
            (total - total_narrow_viewport).abs() < 1.0,
            "sizing must track `root_width`, not `viewport_width` — got \
             {total}px at a 1024px viewport vs {total_narrow_viewport}px \
             at a 500px viewport, both with the same 400px root_width"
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

    #[test]
    fn a_sized_container_in_a_cell_widens_the_column_for_text_without_a_size() {
        use mikui_core::components::View;
        use mikui_runtime::TextVariant;
        let widths = |class: &str, variant| {
            let content = Text::new("Quarterly revenue").variant(variant);
            let cell = TableCell::new().child(View::new().class(class).child(content));
            let row = CoreTableRow::new().cell(cell).cell(TableCell::text("x"));
            let app = Mikui::new().child(Table::new().row(row));
            let tree = app.tree();
            let table = tree
                .nodes()
                .find(|node| matches!(node.kind, NodeKind::Table(_)))
                .unwrap();
            table_column_pixel_widths(tree, 600.0, table.id)
        };
        for variant in [TextVariant::Caption, TextVariant::Label] {
            assert!(widths("text-xl", variant)[0] > widths("", variant)[0]);
        }
    }
}
