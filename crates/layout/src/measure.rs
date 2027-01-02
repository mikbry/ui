//! The callback contract between this crate and a text/leaf measurer.
//!
//! `mikui-layout` never shapes a glyph itself — per the issue #63 decision to
//! keep renderer/device/text-stack concerns out of the layout engine, every
//! leaf's intrinsic content size (a `Text` run, a `Button` label, a
//! `Custom` extension node) comes from a caller-supplied [`LeafMeasure`]
//! implementation instead. A backend wires this to `mikui-text` (see the
//! `canonical_showcase_layout_with_real_bitmap_text_system` test for a
//! worked example using `mikui_text::BitmapTextSystem`); this crate's own
//! tests use a deterministic fake so layout assertions don't depend on glyph
//! metrics.
//!
//! Button sizing (label width/height) deliberately goes through this same
//! callback rather than a hardcoded constant — button height/padding are
//! theme data, not a layout-engine concern.

use mikui_runtime::{ButtonVariant, NodeId, ResolvedStyle, TextFieldProps, TextProps, TextVariant};

use crate::geometry::{Insets, Size};

/// Intrinsic content size reported by a [`LeafMeasure`] call.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Measured {
    pub size: Size,
}

impl Measured {
    pub fn new(width_px: f32, height_px: f32) -> Self {
        Self {
            size: Size::new(width_px, height_px),
        }
    }
}

/// Caller-supplied leaf sizing. One call site per [`mikui_runtime::NodeKind`]
/// leaf variant (`Root` and `View` are never leaves — they're laid out by
/// the flex engine itself).
///
/// `max_width_px: None` asks for the leaf's **max-content** size — e.g. text
/// as if it never wraps — used when this crate needs a leaf's intrinsic
/// width to size a `flex`-row parent before any wrapping-at-final-width
/// pass. `Some(w)` asks for the size once wrapped/constrained to `w`.
pub trait LeafMeasure {
    /// Measure a `Text` node's content.
    fn measure_text(
        &self,
        content: &str,
        variant: TextVariant,
        style: &ResolvedStyle,
        max_width_px: Option<f32>,
    ) -> Measured;

    /// Measure a specific plain Text node. Backends with prepared geometry
    /// can match its node ID. Other backends use their normal text metrics.
    fn measure_text_leaf(
        &self,
        tree: &mikui_runtime::AppTree,
        id: mikui_runtime::NodeId,
        text: &mikui_runtime::TextProps,
        style: &ResolvedStyle,
        max_width_px: Option<f32>,
    ) -> Measured {
        let _ = tree;
        self.measure_text_node(id, text, style, max_width_px)
    }

    fn measure_text_node(
        &self,
        _id: NodeId,
        text: &TextProps,
        style: &ResolvedStyle,
        max_width_px: Option<f32>,
    ) -> Measured {
        self.measure_text(&text.content, text.variant, style, max_width_px)
    }

    /// The narrower width to wrap a text leaf at, inside the `width_px` it
    /// was offered, as for balanced lines; `None` wraps at the offered width.
    /// The leaf's box, its height and its line count do not change.
    fn balanced_wrap_width(
        &self,
        _tree: &mikui_runtime::AppTree,
        _id: NodeId,
        _text: &TextProps,
        _style: &ResolvedStyle,
        _width_px: f32,
    ) -> Option<f32> {
        None
    }

    /// Measure parsed inline text. Backends can use the plain projection.
    fn measure_rich_text(
        &self,
        text: &mikui_runtime::rich_text::RichText,
        variant: TextVariant,
        style: &ResolvedStyle,
        max_width_px: Option<f32>,
    ) -> Measured {
        self.measure_text(text.as_str(), variant, style, max_width_px)
    }

    /// Measure the parsed inline text of a specific node, for backends that
    /// read its resolved element properties.
    fn measure_rich_text_leaf(
        &self,
        tree: &mikui_runtime::AppTree,
        id: mikui_runtime::NodeId,
        text: &mikui_runtime::rich_text::RichText,
        variant: TextVariant,
        style: &ResolvedStyle,
        max_width_px: Option<f32>,
    ) -> Measured {
        let _ = (tree, id);
        self.measure_rich_text(text, variant, style, max_width_px)
    }

    /// The width of the widest unbreakable word in parsed inline text.
    fn min_content_rich_text_width(
        &self,
        text: &mikui_runtime::rich_text::RichText,
        variant: TextVariant,
        style: &ResolvedStyle,
    ) -> f32 {
        text.as_str()
            .split_whitespace()
            .map(|word| self.measure_text(word, variant, style, None).size.width)
            .fold(0.0, f32::max)
    }

    /// Measure a `Button` node's label.
    fn measure_button(
        &self,
        label: &str,
        variant: ButtonVariant,
        style: &ResolvedStyle,
        max_width_px: Option<f32>,
    ) -> Measured;

    /// Measure a Button with its optional size and inline adornments.
    fn measure_button_node(
        &self,
        button: &mikui_runtime::ButtonProps,
        style: &ResolvedStyle,
        max_width_px: Option<f32>,
    ) -> Measured {
        self.measure_button(&button.label, button.variant, style, max_width_px)
    }

    /// The size of an Input Group's action that its group draws its own way,
    /// or `None` for the row's usual size.
    fn input_group_action(
        &self,
        _tree: &mikui_runtime::AppTree,
        _node: &mikui_runtime::Node,
    ) -> Option<Measured> {
        None
    }

    /// How much narrower a node is for the border its Button Group takes from
    /// it. `0.0` for a renderer that draws no such border.
    fn joined_border(
        &self,
        _tree: &mikui_runtime::AppTree,
        _id: mikui_runtime::NodeId,
        _viewport_width: f32,
    ) -> f32 {
        0.0
    }

    /// Measure a `TextField` node (#312). Unlike [`Self::measure_button`],
    /// a text field's width is normally container-driven (it stretches to
    /// fill its row, like a real `<input>`), not content-driven — callers
    /// typically only care about the returned height when `max_width_px`
    /// is `Some`. `value`/`placeholder` are both handed over (rather than
    /// just whichever currently renders) so a measurer that *does* want a
    /// content-driven max-content width (`max_width_px: None`, sizing a Row
    /// container's flex-basis) can size against whichever is wider.
    fn measure_text_field(
        &self,
        value: &str,
        placeholder: &str,
        style: &ResolvedStyle,
        max_width_px: Option<f32>,
    ) -> Measured;

    /// The max-content measure of a text field, for a host whose field has
    /// text of its own, which `style` does not tell.
    fn measure_text_field_leaf(
        &self,
        tree: &mikui_runtime::AppTree,
        id: NodeId,
        value: &str,
        placeholder: &str,
        style: &ResolvedStyle,
    ) -> Measured {
        let _ = (tree, id);
        self.measure_text_field(value, placeholder, style, None)
    }

    /// The narrowest a text field may shrink to, for a backend whose field
    /// cannot go below its content. `None` leaves the layout's own floor.
    fn text_field_min_width(&self, _field: &TextFieldProps, _style: &ResolvedStyle) -> Option<f32> {
        None
    }

    /// Measure a `Custom` extension node. `mikui-layout` has no registry for
    /// these — it knows only `type_name` + the opaque `props` JSON payload
    /// the tree already carries. The default contributes zero size, which
    /// is correct for a node this measurer doesn't recognise: it still
    /// participates in flow (unless [`LeafMeasure::is_overlay`] says
    /// otherwise) but reserves no space of its own.
    fn measure_custom(
        &self,
        type_name: &str,
        props: &serde_json::Value,
        style: &ResolvedStyle,
        max_width_px: Option<f32>,
    ) -> Measured {
        let _ = (type_name, props, style, max_width_px);
        Measured::default()
    }

    /// Allow a host to measure a leaf from typed presentation values.
    /// Hosts without such values retain their existing measurement path.
    fn measure_custom_leaf(
        &self,
        tree: &mikui_runtime::AppTree,
        id: NodeId,
        type_name: &str,
        props: &serde_json::Value,
        style: &ResolvedStyle,
        max_width_px: Option<f32>,
    ) -> Measured {
        let _ = (tree, id);
        self.measure_custom(type_name, props, style, max_width_px)
    }

    /// Intrinsic block height of a text editor, including its insets. Only
    /// nodes opting into content-based sizing use this callback.
    fn measure_text_content_height(
        &self,
        _tree: &mikui_runtime::AppTree,
        _node: &mikui_runtime::Node,
        _viewport_width: f32,
        _width: f32,
    ) -> Option<f32> {
        None
    }

    /// Opt a custom node into ordinary flex layout for its children.
    /// The returned insets are finite, nonnegative logical pixels added to
    /// the node's class padding on each edge.
    /// Return `Some(Insets::default())` to use class padding alone, or
    /// `None` to size the node with [`Self::measure_custom`].
    /// This may be queried multiple times per layout pass and should return
    /// the same value for the same node. Overlays are excluded before layout.
    fn custom_container_insets(&self, _node: &mikui_runtime::Node) -> Option<Insets> {
        None
    }

    /// Whether a `Custom` leaf's painter draws at the box layout gives it.
    /// The others draw at their own width, so their box keeps it too.
    fn paints_allotted_width(&self, type_name: &str, props: &serde_json::Value) -> bool {
        match type_name {
            "alert" | "breadcrumb" | "input_otp" | "kbd" | "kbd_group" | "segmented_select"
            | "toggle" => false,
            "badge" => props["nova"] == true,
            _ => true,
        }
    }

    /// Whether a `Custom` node floats over the flow entirely — the
    /// `mikui-graphics` walker's `tooltip` / overlay-`badge` concept
    /// (`walker.rs::is_flow_excluded`), generalised: this crate has no
    /// built-in notion of either, so a measurer that cares opts a
    /// `type_name` out of flow here. Default: nothing is an overlay. An
    /// overlay node contributes no size, consumes no gap, and gets no rect
    /// in the [`crate::LayoutResult`] — a future renderer places it itself.
    fn is_overlay(&self, type_name: &str, props: &serde_json::Value) -> bool {
        let _ = (type_name, props);
        false
    }

    /// An `Image`'s own width (#274 review round 8), for backends whose
    /// rendered representation of an image isn't its real decoded pixel
    /// dimensions — a terminal, which has no pixels to paint, substitutes
    /// a `"[image WxH]"` text stub instead (see `mikui-console`'s
    /// `ConsoleMeasure`). Default: the real `width` unchanged — every
    /// backend that *does* paint real image pixels (`mikui-graphics`,
    /// `mikui-web`) needs no override at all, since `width` is already
    /// correct for them. A default method (rather than, say, folding
    /// this into `natural_width`/`min_content_width`'s `NodeKind::Image`
    /// arm as a new required parameter) is additive — it can't break an
    /// existing `LeafMeasure` implementor's build the way adding a
    /// required parameter to an existing *public function* did (#274
    /// review round 7's `walk_tree` finding).
    fn measure_image(&self, width: u32, height: u32, style: &ResolvedStyle) -> f32 {
        let _ = (height, style);
        width as f32
    }

    /// Intrinsic size of an `Icon` element (#1199) of side `size` logical
    /// pixels. The default is the square `size × size` box; a backend that
    /// draws the icon as something else overrides it (Console: the display
    /// width of `fallback`, one row high). A default method for the same
    /// additive reason as [`LeafMeasure::measure_image`].
    fn measure_icon(&self, size: u32, fallback: char) -> Size {
        let _ = fallback;
        Size::new(size as f32, size as f32)
    }

    /// Intrinsic width when the backend displays alternative text in place
    /// of an image. Returning `None` keeps the image's own sizing rules.
    fn measure_image_alt(&self, _alt: &str) -> Option<f32> {
        None
    }

    /// Intrinsic width when the backend shows text in place of a `View` and
    /// its children. Returning `None` keeps the view's own sizing.
    fn measure_view_alternative(&self, _tree: &mikui_runtime::AppTree, _id: NodeId) -> Option<f32> {
        None
    }

    /// Extra padding (px) a [`mikui_runtime::NodeKind::ScrollArea`] box
    /// gets on every side, on top of whatever `padding`/`padding_x`/
    /// `padding_y` class it was given — this crate has no border/padding-
    /// box concept of its own (every other box is laid out and clipped
    /// flush with its full, un-inset rect), so a `ScrollArea`'s own
    /// painted border (a renderer-side concern, invisible to this crate)
    /// would otherwise get its content positioned and sized against the
    /// *outer* box rather than the space actually left inside the
    /// border — the #513 review round 9 bug. Returning the renderer's
    /// own border stroke width here folds that one, renderer-specific
    /// case into the padding math every other container arm already
    /// does, instead of teaching this crate a general border concept.
    /// Default `0.0`: every other measurer (every test fake in this
    /// crate) is unaffected.
    fn scroll_area_inset(&self) -> f32 {
        0.0
    }

    /// For a backend whose own sheet pads cells: its padding in pixels per
    /// inline side, in place of the Table's default. `0.0` keeps the default.
    fn table_cell_padding(&self) -> f32 {
        0.0
    }

    /// Whether widths are whole characters. A `Table` then keeps each column
    /// at its content instead of sharing its width out as a browser does.
    fn is_character_grid(&self) -> bool {
        false
    }
}
