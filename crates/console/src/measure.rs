//! Console's own [`mikui_layout::LeafMeasure`] implementation (#274
//! review round 8).
//!
//! Issue #274's column-sizing acceptance criterion requires `Table`
//! column widths to come from the shared layout engine (F1) on *every*
//! backend, so `mikui-graphics`, `mkui-web`, and `mkui-console` all agree —
//! not from three independent, potentially-diverging algorithms. Unlike
//! `mikui-graphics` (which already gets this for free: `Table` is just
//! another node in the tree `mikui_layout::compute_layout` walks), the
//! console backend has no nested-box layout pass of its own at all — it
//! flattens the whole tree into printable lines directly (see
//! `components.rs`'s own module doc) — so there's no `TableCell` rect to
//! read a width out of. `push_table_lines` instead calls
//! `mikui_layout::table_column_widths` directly, with this measurer
//! standing in for `mikui-graphics`'s real glyph-shaping one.
//!
//! A terminal has no pixels — every width `mikui-layout` deals in is in
//! some abstract unit this crate gets to define. [`COLUMN_PX`] fixes
//! that unit at 8 "pixels" per terminal column, chosen to match
//! `mikui-layout`'s own test fixture (`FakeMeasure`'s 8px-per-character
//! convention) purely so a cross-backend test comparing the two can use
//! clean integer arithmetic rather than fighting a mismatched scale —
//! there is no real typographic reason for 8 specifically, since a
//! terminal's own cell grid has no font metrics to match in the first
//! place. Every `w-*`/`max-w-*`/`gap-*`/`p-*` Tailwind-scale class
//! becomes real columns through this exact same conversion (`mikui-
//! layout`'s own `TAILWIND_UNIT_PX = 4.0` times this scale), the same
//! way it becomes real device pixels for `mikui-graphics`/`mkui-web` — a
//! `w-20` cell (80px = `20 * 4.0`) asks for `80.0 / 8.0 = 10` columns.

use mikui_layout::{LeafMeasure, Measured, Size};
use mikui_runtime::{ButtonVariant, ResolvedStyle, TextVariant};

use crate::components::sanitize_cell_text;
use crate::terminal_text::display_width;

/// Pixels-per-terminal-column scale — see this module's own doc for why
/// 8 specifically. `pub(crate)` so `components.rs`'s own `push_table_
/// lines` can convert `mikui_layout::table_column_widths`'s returned
/// pixel widths back down to real terminal columns with the exact same
/// constant this measurer used to report them in the first place.
pub(crate) const COLUMN_PX: f32 = 8.0;

/// Zero-sized — this measurer carries no state of its own; every method
/// is a pure function of its arguments, same as the computation it
/// stands in for (`display_width` et al. are themselves stateless).
pub(crate) struct ConsoleMeasure;

impl LeafMeasure for ConsoleMeasure {
    fn is_character_grid(&self) -> bool {
        true
    }

    // `max_width_px` is always `None` on every call path `mikui-layout`
    // uses for column-width negotiation (`natural_width`/`min_content_
    // width`'s `Text` arms never ask this measurer to *wrap* — the
    // latter splits on whitespace itself and measures each word as its
    // own never-wrapped string) — this measurer ignores it rather than
    // implementing a wrapping behavior no caller in this path exercises
    // (console table cells don't wrap at all; see `fit_to_width`'s own
    // doc).
    //
    // `content` is measured through `sanitize_cell_text` first (#274
    // review round 8) — a raw embedded control character (e.g. `\n`)
    // has no display width of its own. Each replacement space uses one column
    // in the text `push_table_lines` prints. Measuring the unsanitized
    // original undercounted a multiline cell's width and could truncate
    // text during rendering.
    fn measure_text(
        &self,
        content: &str,
        _variant: TextVariant,
        _style: &ResolvedStyle,
        _max_width_px: Option<f32>,
    ) -> Measured {
        Measured::new(
            display_width(&sanitize_cell_text(content)) as f32 * COLUMN_PX,
            COLUMN_PX,
        )
    }

    // Mirrors `cell_display_text`'s own `NodeKind::Button` arm (`"[{label}]"`)
    // exactly — a `Button` inside a `Table` cell is one of the two
    // deliberate exceptions `cell_display_text`'s own doc comment calls
    // out (next to `TextField`) that keep their simpler bracketed
    // degradation rather than routing through `custom_node_plain_text`,
    // since neither is a `Custom` node in the first place.
    fn measure_button(
        &self,
        label: &str,
        _variant: ButtonVariant,
        _style: &ResolvedStyle,
        _max_width_px: Option<f32>,
    ) -> Measured {
        Measured::new(
            display_width(&sanitize_cell_text(&format!("[{label}]"))) as f32 * COLUMN_PX,
            COLUMN_PX,
        )
    }

    // Mirrors `cell_display_text`'s own `NodeKind::TextField` arm exactly.
    fn measure_text_field(
        &self,
        value: &str,
        placeholder: &str,
        _style: &ResolvedStyle,
        _max_width_px: Option<f32>,
    ) -> Measured {
        let text = if value.is_empty() { placeholder } else { value };
        Measured::new(
            display_width(&sanitize_cell_text(text)) as f32 * COLUMN_PX,
            COLUMN_PX,
        )
    }

    // Routes through the exact same `custom_node_plain_text` helper
    // `cell_display_text`'s own `NodeKind::Custom` arm calls — the two
    // can't drift the way review round 8's `MenuList` finding did (a
    // mismatch between what gets *rendered* and what gets *measured* is
    // the same class of bug whether it shows up as a blank cell or as a
    // too-narrow column). An unrecognized `type_name` measures as
    // nothing — matching `cell_display_text`'s own fallback for one in
    // spirit (a plain, non-text `Custom` node contributes no guaranteed
    // width of its own on any backend; see `LeafMeasure::measure_
    // custom`'s own default doc), rather than guessing at the width of
    // whatever its *children* (if any) would otherwise contribute,
    // which this measurer has no access to from `type_name`/`props`
    // alone — `mikui-layout` never recurses into a `Custom` node's
    // children on this measurer's behalf (see `LeafMeasure::measure_
    // custom`'s own doc on this crate having no extension registry).
    fn measure_custom(
        &self,
        type_name: &str,
        props: &serde_json::Value,
        _style: &ResolvedStyle,
        _max_width_px: Option<f32>,
    ) -> Measured {
        let Some(text) = crate::components::custom_node_plain_text(type_name, props) else {
            return Measured::default();
        };
        Measured::new(
            display_width(&sanitize_cell_text(&text)) as f32 * COLUMN_PX,
            COLUMN_PX,
        )
    }

    fn measure_view_alternative(
        &self,
        tree: &mikui_runtime::AppTree,
        id: mikui_runtime::NodeId,
    ) -> Option<f32> {
        if crate::components::is_tabs_list(tree, id) {
            return Some(0.0);
        }
        crate::components::slider_text(tree, id).map(|text| display_width(&text) as f32 * COLUMN_PX)
    }

    fn measure_image_alt(&self, alt: &str) -> Option<f32> {
        Some(display_width(&sanitize_cell_text(alt)) as f32 * COLUMN_PX)
    }

    // `mikui-layout`'s own `natural_width`/`min_content_width` read an
    // `Image`'s *real* decoded pixel dimensions by default — a terminal
    // has no pixels to paint, so it substitutes the exact `"[image
    // WxH]"` text stub `cell_display_text`'s own `NodeKind::Image` arm
    // prints, measured the same way everything else in this impl is
    // (#274 review round 8 — this was the F1 blind spot a content-width
    // floor used to paper over in `push_table_lines`; the floor is gone,
    // this override is what replaced it at the source).
    // An `Icon` element is its fallback glyph (#1199): the glyph's display
    // width in cells (one for an ordinary character), one row high, whatever
    // `size` says in pixels.
    fn measure_icon(&self, _size: u32, fallback: char) -> Size {
        Size::new(
            display_width(&crate::components::icon_glyph(fallback)) as f32 * COLUMN_PX,
            COLUMN_PX,
        )
    }

    fn measure_image(&self, width: u32, height: u32, _style: &ResolvedStyle) -> f32 {
        display_width(&format!("[image {width}x{height}]")) as f32 * COLUMN_PX
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_icon_measures_one_cell_wide_and_one_row_high_whatever_its_size() {
        for size in [16, 24, 96] {
            assert_eq!(
                ConsoleMeasure.measure_icon(size, '\u{2713}'),
                Size::new(COLUMN_PX, COLUMN_PX)
            );
        }
        assert_eq!(
            ConsoleMeasure.measure_icon(16, '\u{1F600}').width,
            2.0 * COLUMN_PX,
            "a wide glyph is two cells"
        );
    }
}
