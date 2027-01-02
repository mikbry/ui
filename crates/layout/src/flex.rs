//! The flex algorithm itself: direction (row/column), wrap, grow/shrink,
//! justify/align, gap, and min/max — an explicit `w-*`/`h-*` size, and a
//! `max-w-4xl`/`max-w-*` clamp (#380 generalized the latter beyond the
//! single `max-w-4xl` literal; no T1 token sets an explicit min, but the
//! clamp mechanism itself is generic).
//!
//! ## Model
//!
//! Every [`mikui_runtime::NodeKind::View`] (and the synthetic `Root`, and
//! [`mikui_runtime::NodeKind::Card`] — #270's card chrome is a container,
//! not a leaf, and [`mikui_runtime::NodeKind::ScrollArea`] — #328's
//! viewport-clipping chrome is likewise a container) is a flex container.
//! `resolved.flex_column`, or the absence of `resolved.flex`
//! entirely (ordinary tailwind block flow — children stack one per line),
//! both mean **Column**; `resolved.flex` without `flex-col` means **Row**.
//! This mirrors real Tailwind: a plain block element's children already
//! stack vertically, which is exactly column-flex with `align-items:
//! stretch` — there is no separate "block" code path.
//!
//! `Text` / `Button` / `Custom` are always leaves; their size comes from
//! [`crate::LeafMeasure`], never computed here.
//!
//! ## Two measurement calls per subtree, not one
//!
//! A container's own box width is always exactly what its parent hands it
//! (ordinary block "fill the available width" behaviour, same as the
//! `mikui-graphics` walker's current model) — **except** when sizing a Row
//! container's children, where each child's *main-axis* (width) flex basis
//! must default to its own max-content (shrink-to-fit) size, not the full
//! available width (otherwise `justify-between`'s two flex groups would
//! both stretch to the container width and the AC #1 header assertion in
//! `canonical_showcase_layout_lays_out_the_tree` would be meaningless). That
//! basis comes from `natural_width`, a width-only sibling of
//! `layout_container`/`layout_subtree` that answers "how wide would this
//! subtree be if nothing wrapped and nothing stretched" without building a
//! full `ComputedNode`. Column basis sizing has no equivalent shortcut —
//! block height is *always* content-derived (there's no "max-content
//! height" in CSS) — so a Column container's basis pass is a full
//! `layout_container` call with `avail_height: None`.
//!
//! `min_content_width` (#338) is `natural_width`'s other sibling: the width
//! at which the widest unbreakable run of content — a whitespace-separated
//! word, for `Text` — still fits, narrower than max-content whenever text
//! is involved. It exists purely to give `layout_row_children`'s shrink
//! pass a non-zero floor (the row/width analogue of #328's column/height
//! natural-height floor), never to size anything's basis.
//!
//! ## Named tolerances and gaps (per issue #63's "own the stack" discipline)
//!
//! - **`flex-shrink` only ever shrinks `View`/`Card`/`ScrollArea`
//!   children** (collectively, every container kind — see
//!   `is_container`). A `Text` leaf shrinks by re-wrapping (handled
//!   naturally — it's re-measured at its final width); a `Button`/
//!   `Custom` leaf has no re-flow mechanism this engine can drive, so it
//!   never participates in the shrink pool. An overflowing line with no
//!   shrinkable children simply overflows (matches ordinary CSS
//!   `flex-shrink` behaviour when nothing *can* shrink enough). On the
//!   **column** (height) axis specifically, a plain `View`/`Card`'s
//!   floor is its own natural height (#328) — it never actually shrinks
//!   there, so in practice only a `ScrollArea` (floor `0.0`) absorbs
//!   column shrink at all; see `distribute_main_axis`'s doc comment. On
//!   the **row** (width) axis, a plain `View`/`Card`'s floor is its own
//!   min-content width (#338, `min_content_width`) — it can still shrink,
//!   just never narrower than its widest unbreakable content run — with
//!   the same `ScrollArea` (floor `0.0`) exception as the column axis.
//!   `shrink-0` (#374) opts a `ScrollArea` out of the zero floor on both
//!   axes, giving it the same never-shrinks-below-natural-height floor
//!   every other container already has — see `ChildPlan::shrink_to_zero`'s
//!   own doc for when a caller needs this (an explicit-height `ScrollArea`
//!   competing against unshrinkable siblings in a too-short viewport can
//!   otherwise be squeezed all the way to a zero-height, unreachable box).
//! - **`align-items: stretch` is a no-op on `Text`/`Button`/`Custom`
//!   leaves.** Only a `View`/`Root` child is re-measured at the line's/
//!   column's cross size; a leaf's content box can't stretch without
//!   clipping or distorting its own measured content. A `Separator` is the
//!   exception: without a size of its own it takes its parent's width when
//!   horizontal and its line's height when vertical, for every alignment.
//!   A Row with `items-start` stretches nothing; a Column does not read it.
//! - **`margin-top`/`margin-bottom` (`mt-2`, `mb-*`) only apply within a
//!   Column-direction container.** They're vertical margins; no T1 token
//!   sets a horizontal margin, and no Row-direction container in the
//!   showcase token set has a margin-bearing child, so the Row path does
//!   not thread them at all. Verify: `grep -n "mb-\|mt-2" examples/showcase-common/src/lib.rs`
//!   names only Column-direction ancestors.
//! - **`mt-auto` only absorbs free space within a Column-direction
//!   container** (the vertical main axis) — matching real flexbox, where an
//!   auto margin only absorbs space along the main axis. `flex-grow` is
//!   resolved first; `mt-auto` only sees whatever free space, if any,
//!   `flex-grow` left behind.
//! - **`flex-wrap` has no effect in a Column-direction container.**
//!   Wrapping requires a definite bound on the axis being wrapped; a
//!   column's main axis (height) is usually `auto`, and no showcase token
//!   combines `flex-wrap` with `flex-col`. Only Row direction buckets into
//!   lines.
//! - **`container` contributes no width constraint by itself** — it parses
//!   (Tier 1) but, absent a breakpoint system (explicitly out of scope,
//!   issue #63), has the same effect as ordinary block width: 100% of the
//!   available width. Only `max-w-4xl` actually clamps.
//! - **An explicit `h-*` on a Row container does not stretch cross-align
//!   children to fill it** — align-stretch only fills the content-derived
//!   line height. Not exercised by the showcase (the one `h-16` row uses
//!   `items-center`, not the stretch default).
//! - **A `View` with `flex-grow` inside a Row never inherits that row's
//!   `h-*`/avail-height as a vertical growth budget.** Growth only crosses
//!   from a container into its *same-axis* children; a Row's height is the
//!   cross axis for its direct children, never their main axis.
//! - **`Custom` nodes have no registry here.** A `Custom` leaf's size comes
//!   from [`crate::LeafMeasure::measure_custom`] (default: zero); one that
//!   [`crate::LeafMeasure::is_overlay`] reports `true` for is dropped from
//!   flow entirely, along with everything under it — this crate has no
//!   registry to recurse into an opaque extension node's children safely.

mod input_group;
mod measured_row;

use mikui_runtime::view_geometry as geometry;
use mikui_style::modal::HeaderAlign;
use std::collections::{HashMap, HashSet};

use mikui_runtime::conversation::{
    AttachmentOrientation, AttachmentSize, BubbleVariant, ConversationSlot as Slot, MessageAlign,
    ReactionSide,
};
use mikui_runtime::{AppTree, ImageProps, Node, NodeId, NodeKind, ResolvedStyle};

use mikui_runtime::view_geometry::ElementAttributes;

use crate::geometry::{Insets, Point, Rect, Size};
use crate::measure::LeafMeasure;
use crate::table_box::{self, CellPadding, PassGuard};
use mikui_style::measured::shadcn_nova::table_cell::CAPTION_MARGIN;

/// Tailwind's spacing scale: 1 unit = 0.25rem = 4px at the standard 16px
/// root font size. Every numeric `ResolvedStyle` field (padding, margin,
/// gap, height, width, max-width — #380) is a raw Tailwind tick and
/// multiplies by this to land in logical pixels — same scale the
/// `mikui-graphics` walker uses today (`TAILWIND_UNIT_PX` in `walker.rs`), kept
/// here as its own constant so this crate has zero dependency on that one.
const TAILWIND_UNIT_PX: f32 = 4.0;

/// `max-w-4xl` = `56rem` at the standard 16px root = 896px. The one named
/// (non-numeric) max-width literal — see [`max_width_px`] for how it
/// combines with the generic numeric `max-w-*` scale (#380).
const MAX_W_4XL_PX: f32 = 896.0;
/// `ResolvedStyle::width_fraction` for the whole parent.
const FULL_SHARE: u8 = 60;
/// `aspect-video`, width over height.
const VIDEO_ASPECT: f32 = 16.0 / 9.0;
/// Rounding slack when shares are added up to fill a wrapping line.
const WRAP_EPSILON_PX: f32 = 0.01;

/// Slack added when a `Text` leaf's own padding (#432) is subtracted back
/// out of an `avail_width` to recover the width its content gets measured
/// against. `avail_width` here is frequently itself `content_width +
/// pad_x * 2.0` one or more additions removed (a Row hands back exactly
/// the padded basis `natural_width` computed for this same leaf) — f32
/// addition then subtraction of the same operand is not always its own
/// exact inverse, so without slack the recovered width can land a hair
/// below the real content width and force an unwanted wrap even though
/// the row has ample room. 0.05px is far above realistic f32 rounding
/// error at UI magnitudes and far below anything a layout would ever need
/// to render differently.
///
/// `pub` (#439 review round 3): `mikui-graphics`'s `render_text` needs this
/// exact value to *replay* the `Text` arm's own formula against the leaf's
/// stored `avail_width` (see that arm's doc comment), rather than
/// independently reconstructing something close to it and hoping the two
/// roundings agree.
pub const WIDTH_RECOVERY_EPSILON_PX: f32 = 0.05;

/// A `TextField`'s row-axis min-content floor (#342 review follow-up to
/// #338). Unlike `Text`/`Button`, a `TextField` is a viewport onto its
/// value, not an atomic token — `measure_text_field`'s own doc comment
/// (`crate::measure::LeafMeasure::measure_text_field`) confirms it fills
/// exactly whatever width it's asked for, same as a real `<input>`, with
/// no dependency on `value`/`placeholder` once a width is given. So its
/// min-content width must not be its full (potentially very long) value's
/// width the way `min_content_width`'s other leaf arms use their own
/// max-content size — that would make a `TextField` refuse to shrink at
/// all, pushing siblings out of a Row that would otherwise fit. A small
/// fixed floor (enough for a handful of characters, matching
/// `mikui-graphics/src/walker.rs`'s `BUTTON_MIN_WIDTH_PX`'s role for buttons)
/// keeps the field visible and usable without holding a Row hostage to
/// one field's content length.
const TEXT_FIELD_MIN_WIDTH_PX: f32 = 64.0;

/// The output of [`crate::compute_layout`]: absolute border-box rects keyed
/// by [`NodeId`]. A hidden subtree (`resolved.hidden`), and any subtree
/// rooted at a [`crate::LeafMeasure::is_overlay`] node, has no entry at all
/// — neither the node itself nor anything under it.
///
/// `NodeId` has no `Ord`, so this does not expose a sorted view. [`Self::iter`]
/// walks a pre-order [`Vec`] captured during the same walk that built the
/// map, giving deterministic (parent-before-children, source-sibling-order)
/// iteration without requiring one.
#[derive(Debug, Default)]
pub struct LayoutResult {
    order: Vec<NodeId>,
    rtl: HashSet<NodeId>,
    rects: HashMap<NodeId, Rect>,
    text_content_widths: HashMap<NodeId, f32>,
    text_wrap_widths: HashMap<NodeId, f32>,
    text_aligns: HashMap<NodeId, HeaderAlign>,
    table_texts: HashMap<NodeId, table_box::TextFill>,
    table_lines: HashMap<NodeId, Vec<table_box::TableRowLines>>,
    text_clips: HashMap<NodeId, NodeId>,
    custom_content_offsets: HashMap<NodeId, Point>,
}

impl LayoutResult {
    /// Effective inline flow used for placement and text painting.
    pub fn is_rtl(&self, id: NodeId) -> bool {
        self.rtl.contains(&id)
    }

    /// The computed border-box rect for `id`, or `None` if `id` was hidden,
    /// inside a dropped overlay subtree, or never visited.
    pub fn get(&self, id: NodeId) -> Option<Rect> {
        self.rects.get(&id).copied()
    }

    /// For a `Text` leaf (`id`), the exact width its content was measured
    /// against during layout — `WIDTH_RECOVERY_EPSILON_PX` already folded
    /// in, *before* padding grew the leaf's own reported [`Self::get`] box
    /// back out (#439 review round 4). A render backend needs this exact
    /// value, not a reconstruction: the leaf's own box width is whatever
    /// the measurer reported for that input (see the `Text` arm's own doc
    /// comment — a measurer that echoes its width argument, like
    /// `mikui-graphics`'s production one, still reports `avail_width` back
    /// out), so it is no longer always recoverable by subtracting padding
    /// back out of `get(id)`'s width the way it was before that fix.
    /// `None` for anything that isn't a `Text` leaf, or one hidden/dropped
    /// from this layout.
    pub fn text_content_width_px(&self, id: NodeId) -> Option<f32> {
        self.text_content_widths.get(&id).copied()
    }

    /// The narrower width a balanced `Text` leaf is wrapped at, inside
    /// [`Self::text_content_width_px`]. Its lines are still aligned in the
    /// full width.
    pub fn text_wrap_width_px(&self, id: NodeId) -> Option<f32> {
        self.text_wrap_widths.get(&id).copied()
    }

    /// The alignment a modal's header gives a text leaf, in place of the
    /// leaf's own classes.
    pub fn text_align(&self, id: NodeId) -> Option<HeaderAlign> {
        self.text_aligns.get(&id).copied()
    }

    /// The style the text `id` was measured with, to paint it with: `style`,
    /// and in a Table what the text inherits there.
    pub fn text_style<'a>(
        &self,
        id: NodeId,
        style: &'a ResolvedStyle,
    ) -> std::borrow::Cow<'a, ResolvedStyle> {
        self.table_texts
            .get(&id)
            .map_or(std::borrow::Cow::Borrowed(style), |fill| {
                std::borrow::Cow::Owned(fill.apply(style))
            })
    }

    /// The lines of the visible rows of the table `id`, in order. Empty for
    /// any other node and on a character grid.
    pub fn table_row_lines(&self, id: NodeId) -> &[table_box::TableRowLines] {
        self.table_lines.get(&id).map_or(&[], Vec::as_slice)
    }

    /// The Table cell whose box clips the text `id`: a line that does not wrap
    /// and is wider than the inside of a cell that cannot widen for it. Also
    /// set for the cell and every node between the two.
    pub fn text_clip_cell(&self, id: NodeId) -> Option<NodeId> {
        self.text_clips.get(&id).copied()
    }

    /// The resolved content origin of an opted-in custom container.
    /// Includes class padding, renderer insets, and any translation applied
    /// to the container's border box.
    pub fn custom_content_origin(&self, id: NodeId) -> Option<Point> {
        let offset = *self.custom_content_offsets.get(&id)?;
        Some(self.get(id)?.origin + offset)
    }

    /// Every laid-out node, pre-order (a node always precedes its
    /// descendants; siblings keep their source order).
    pub fn iter(&self) -> impl Iterator<Item = (NodeId, Rect)> + '_ {
        self.order.iter().map(move |id| (*id, self.rects[id]))
    }

    pub fn len(&self) -> usize {
        self.order.len()
    }

    pub fn is_empty(&self) -> bool {
        self.order.is_empty()
    }

    /// Place leaf children of a backend-measured composite. The parent
    /// already reserves their space. Supply the visible children in tree order.
    pub fn insert_leaf_children(
        &mut self,
        parent: NodeId,
        children: impl IntoIterator<Item = (NodeId, Rect)>,
    ) {
        let Some(parent_index) = self.order.iter().position(|&id| id == parent) else {
            return;
        };
        let rtl = self.is_rtl(parent);
        let ids = children.into_iter().filter_map(|(id, rect)| {
            use std::collections::hash_map::Entry;
            let Entry::Vacant(entry) = self.rects.entry(id) else {
                return None;
            };
            entry.insert(rect);
            if rtl {
                self.rtl.insert(id);
            }
            Some(id)
        });
        self.order.splice(parent_index + 1..parent_index + 1, ids);
    }

    /// Lay out an out-of-flow View at absolute, definite bounds.
    ///
    /// The caller supplies and clips those bounds. Descendant layout, including
    /// direction, padding, and flex distribution, uses the ordinary elements.
    pub fn insert_fixed(
        &mut self,
        tree: &AppTree,
        measure: &dyn LeafMeasure,
        viewport_width: f32,
        id: NodeId,
        bounds: Rect,
    ) {
        let _pass = PassGuard::new();
        self.insert_fixed_subtree(
            LayoutTree::Read(tree),
            measure,
            viewport_width,
            id,
            bounds,
            true,
        )
        .expect("read-only layout cannot build rows");
    }

    /// As [`Self::insert_fixed`], for a panel that has just been hidden and is
    /// painted while it goes: the panel's own `hidden` is not read.
    pub fn insert_leaving(
        &mut self,
        tree: &AppTree,
        measure: &dyn LeafMeasure,
        viewport_width: f32,
        id: NodeId,
        bounds: Rect,
    ) {
        let _pass = PassGuard::new();
        let parent = tree.get(id).and_then(|node| node.parent);
        if !is_out_of_flow(tree, id)
            || parent.is_some_and(|parent| tree.is_hidden_at_viewport(parent, viewport_width))
        {
            return;
        }
        self.insert_fixed_subtree(
            LayoutTree::Read(tree),
            measure,
            viewport_width,
            id,
            bounds,
            false,
        )
        .expect("read-only layout cannot build rows");
        // The panel takes the bounds it had, whatever its own size says.
        if let Some(rect) = self.rects.get_mut(&id) {
            *rect = bounds;
        }
    }

    /// Insert a fixed View and materialize the visible rows of nested collections.
    pub fn insert_windowed_fixed(
        &mut self,
        tree: &mut AppTree,
        measure: &dyn LeafMeasure,
        viewport_width: f32,
        offsets: &HashMap<NodeId, f32>,
        id: NodeId,
        bounds: Rect,
    ) -> Result<(), mikui_runtime::ClassParseError> {
        let _pass = PassGuard::new();
        self.insert_fixed_subtree(
            LayoutTree::Write(tree, offsets),
            measure,
            viewport_width,
            id,
            bounds,
            true,
        )
    }

    fn insert_fixed_subtree(
        &mut self,
        mut source: LayoutTree<'_>,
        measure: &dyn LeafMeasure,
        viewport_width: f32,
        id: NodeId,
        bounds: Rect,
        marked: bool,
    ) -> Result<(), mikui_runtime::ClassParseError> {
        let tree = source.tree();
        if self.rects.contains_key(&id)
            || tree.get(id).is_none()
            || (marked
                && (!is_out_of_flow(tree, id) || tree.is_hidden_at_viewport(id, viewport_width)))
            || ![
                bounds.origin.x,
                bounds.origin.y,
                bounds.size.width,
                bounds.size.height,
            ]
            .iter()
            .all(|coordinate| coordinate.is_finite())
            || bounds.size.width <= 0.0
            || bounds.size.height <= 0.0
        {
            return Ok(());
        }
        let mut computed = layout_subtree_inner(
            tree,
            measure,
            viewport_width,
            id,
            bounds.size.width,
            Some(bounds.size.height),
            true,
            true,
        );
        // Fixed roots reserve the requested border box even when intrinsic
        // width or max-height is set on the element.
        if marked {
            computed.size = bounds.size;
        }
        if tree.has_windowed_rows() {
            expand_windows(&mut source, measure, viewport_width, id, &mut computed)?;
        }
        let tree = source.tree();
        flatten(
            tree,
            id,
            &computed,
            bounds.origin,
            tree.direction(id) == mikui_runtime::Direction::Rtl,
            self,
        );
        self.center_spaced_text(tree, viewport_width, id);
        Ok(())
    }

    /// Apply [`geometry::SpacingAt::center_text`] below `root`.
    fn center_spaced_text(&mut self, tree: &AppTree, viewport_width: f32, root: NodeId) {
        let mut pending = vec![root];
        while let Some(node) = pending.pop().and_then(|id| tree.get(id)) {
            pending.extend(&node.children);
            if tree
                .presentation::<geometry::Spacing>(node.id)
                .is_some_and(|spacing| spacing.at(viewport_width).center_text)
            {
                for &child in &node.children {
                    self.text_aligns.insert(child, HeaderAlign::Center);
                }
            }
        }
    }

    /// Measure a single-child overlay outside page flow. Record the panel's
    /// visible bounds as well as its body so accessibility can walk the same
    /// subtree. The trigger immediately precedes the panel in source order.
    pub fn insert_overlay(
        &mut self,
        tree: &AppTree,
        measure: &dyn LeafMeasure,
        viewport_width: f32,
        (trigger, panel): (NodeId, NodeId),
        width: f32,
        place: impl FnOnce(Size) -> Rect,
    ) {
        let _pass = PassGuard::new();
        let Some(index) = self.order.iter().position(|&id| id == trigger) else {
            return;
        };
        let Some(node) = tree.get(panel) else { return };
        let &[body] = node.children.as_slice() else {
            return;
        };
        if self.rects.contains_key(&panel) {
            return;
        }
        let computed =
            layout_subtree_forced_width(tree, measure, viewport_width, body, width, None);
        let rect = place(computed.size);
        let start = self.order.len();
        self.order.push(panel);
        self.rects.insert(panel, rect);
        let rtl = tree.direction(panel) == mikui_runtime::Direction::Rtl;
        if rtl {
            self.rtl.insert(panel);
        }
        flatten(tree, body, &computed, rect.origin, rtl, self);
        self.rects.insert(body, rect);
        self.order[index + 1..].rotate_left(start - index - 1);
    }

    /// Place a modal Alert Dialog out of flow, retaining its real title,
    /// description and control geometry for paint and input, from
    /// [`mikui_style::modal::ALERT_DIALOG`]. Returns panel bounds and the
    /// footer's top edge in scene coordinates.
    pub fn insert_alert_dialog(
        &mut self,
        tree: &AppTree,
        measure: &dyn LeafMeasure,
        viewport_width: f32,
        panel: NodeId,
        visible: Rect,
    ) -> Option<(Rect, f32)> {
        let _pass = PassGuard::new();
        let panel_node = tree.get(panel)?;
        let [title, description, cancel, action, extra @ ..] = panel_node.children.as_slice()
        else {
            return None;
        };
        let recipe = mikui_style::modal::ALERT_DIALOG;
        let small = tree.presentation::<geometry::EqualActions>(panel).is_some();
        let wide = recipe.wide(small, viewport_width);
        let width = visible.size.width.min(if wide {
            recipe.panel.wide_width
        } else {
            recipe.panel.narrow_width
        });
        let inset = recipe.panel.padding;
        let inner = (width - 2.0 * inset).max(0.0);
        let measure_node =
            |id, width| layout_subtree_forced_width(tree, measure, viewport_width, id, width, None);
        // All positions are left-to-right; `flatten` mirrors them.
        let mut y = inset;
        let mut children = Vec::new();
        let mut column = 0.0;
        let mut media_bottom = inset;
        for &id in extra {
            if tree.presentation::<geometry::CenterInline>(id).is_some() {
                let media = measure_node(id, recipe.media_size);
                let size = media.size;
                if wide {
                    column = size.width + recipe.media_column_gap;
                    media_bottom = inset + size.height;
                    children.push((id, Point::new(inset, inset), media));
                } else {
                    children.push((id, Point::new((width - size.width) * 0.5, y), media));
                    y += size.height + recipe.media_gap;
                }
            }
        }
        let text_width = (inner - column).max(0.0);
        let title_node = measure_node(*title, text_width);
        let description_node = measure_node(*description, text_width);
        let title_height = title_node.size.height;
        children.push((*title, Point::new(inset + column, y), title_node));
        y += title_height + recipe.title_gap;
        let description_height = description_node.size.height;
        children.push((
            *description,
            Point::new(inset + column, y),
            description_node,
        ));
        y += description_height;
        let footer = y.max(media_bottom) + recipe.footer_gap;
        let button_y = footer + recipe.footer_border + inset;
        let gap = recipe.button_gap;
        let button_width = if small {
            (inner - gap).max(0.0) * 0.5
        } else {
            inner
        };
        let mut cancel_node = measure_node(*cancel, button_width);
        let mut action_node = measure_node(*action, button_width);
        let height = if small || wide {
            if small {
                cancel_node.size.width = button_width;
                action_node.size.width = button_width;
            }
            let buttons_width = cancel_node.size.width + action_node.size.width + gap;
            // A wide footer has its row at the end side.
            let cancel_x = if wide {
                width - inset - buttons_width
            } else {
                inset
            };
            let action_x = cancel_x + cancel_node.size.width + gap;
            let height = cancel_node.size.height.max(action_node.size.height);
            children.push((*cancel, Point::new(cancel_x, button_y), cancel_node));
            children.push((*action, Point::new(action_x, button_y), action_node));
            height
        } else {
            cancel_node.size.width = inner;
            action_node.size.width = inner;
            let cancel_y = button_y + action_node.size.height + gap;
            let height = cancel_node.size.height + action_node.size.height + gap;
            children.push((*cancel, Point::new(inset, cancel_y), cancel_node));
            children.push((*action, Point::new(inset, button_y), action_node));
            height
        };
        let height = button_y + height + inset;
        let origin = Point::new(
            visible.origin.x + (visible.size.width - width).max(0.0) * 0.5,
            visible.origin.y + (visible.size.height - height).max(0.0) * 0.5,
        );
        // Flatten in tree order even where the responsive footer reverses its visual order.
        children.sort_by_key(|(id, _, _)| panel_node.children.iter().position(|child| child == id));
        let computed = ComputedNode {
            size: Size::new(width, height),
            children,
            text_content_width: None,
            text_wrap_width: None,
            custom_content_offset: None,
        };
        let rtl = tree.direction(panel) == mikui_runtime::Direction::Rtl;
        let align = recipe.header_align(small, viewport_width);
        self.text_aligns.insert(*title, align);
        self.text_aligns.insert(*description, align);
        flatten(tree, panel, &computed, origin, rtl, self);
        Some((Rect::new(origin, computed.size), origin.y + footer))
    }

    /// Lay out a retained generic modal against the host's visible region.
    /// A ScrollArea body receives a definite height while footer controls
    /// keep their ordinary size and stay outside that viewport.
    pub fn insert_dialog(
        &mut self,
        tree: &AppTree,
        measure: &dyn LeafMeasure,
        viewport_width: f32,
        panel: NodeId,
        visible: Rect,
    ) -> Option<(Rect, Option<f32>)> {
        let _pass = PassGuard::new();
        let node = tree.get(panel)?;
        let [title, description, body, footer, tail @ ..] = node.children.as_slice() else {
            return None;
        };
        let recipe = mikui_style::modal::DIALOG;
        let inset = recipe.frame.panel.padding;
        let mut width = (visible.size.width - 2.0 * inset).max(0.0);
        if viewport_width >= recipe.frame.panel.wide_from {
            width = width.min(
                tree.presentation::<geometry::InlineLimit>(panel)
                    .map_or(recipe.default_width, |limit| limit.0 as f32),
            );
        }
        let inner = (width - 2.0 * inset).max(0.0);
        let max_height = (visible.size.height - 2.0 * inset).max(0.0);
        if inner <= 0.0 || max_height <= 0.0 {
            return None;
        }
        let forced_width =
            |id, width| layout_subtree_forced_width(tree, measure, viewport_width, id, width, None);
        // All positions are left-to-right; `flatten` mirrors them.
        let mut y = inset;
        let mut children = Vec::new();
        let heading = forced_width(*title, inner);
        let heading_height = heading.size.height;
        children.push((*title, Point::new(inset, y), heading));
        y += heading_height;
        if !tree.get(*description)?.resolved.hidden {
            y += recipe.title_gap;
            let description_layout = forced_width(*description, inner);
            let height = description_layout.size.height;
            children.push((*description, Point::new(inset, y), description_layout));
            y += height;
        }
        let footer_node = tree.get(*footer)?;
        let mut footer_children = Vec::new();
        let gap = recipe.button_gap;
        for &button in &footer_node.children {
            let computed = forced_width(button, inner);
            footer_children.push((button, Point::new(inset, 0.0), computed));
        }
        // The footer spans the panel: its border, then its padding around
        // the buttons.
        let buttons_top = recipe.frame.footer_border + inset;
        let buttons_height = if viewport_width >= recipe.frame.panel.wide_from {
            let total = footer_children
                .iter()
                .map(|(_, _, child)| child.size.width)
                .sum::<f32>()
                + gap * footer_children.len().saturating_sub(1) as f32;
            let mut x = if tree.presentation::<geometry::AlignStart>(*footer).is_some() {
                inset
            } else {
                (width - inset - total).max(inset)
            };
            for (_, position, child) in &mut footer_children {
                *position = Point::new(x, buttons_top);
                x += child.size.width + gap;
            }
            footer_children
                .iter()
                .map(|(_, _, child)| child.size.height)
                .fold(0.0, f32::max)
        } else {
            let mut height = 0.0;
            for (_, position, child) in footer_children.iter_mut().rev() {
                position.y = buttons_top + height;
                child.size.width = inner;
                height += child.size.height + gap;
            }
            (height - gap).max(0.0)
        };
        let footer_height = if footer_children.is_empty() {
            0.0
        } else {
            buttons_top + buttons_height + inset
        };
        if !tree.get(*body)?.children.is_empty() {
            y += recipe.gap;
            // A scrolling body spans the panel and pads its own content.
            let scrolls = matches!(tree.get(*body)?.kind, NodeKind::ScrollArea(_));
            let body_layout = if scrolls {
                let below = if footer_children.is_empty() {
                    inset
                } else {
                    recipe.gap + footer_height
                };
                let height = (max_height - y - below)
                    .max(0.0)
                    .min(visible.size.height * 0.5)
                    .min(forced_width(*body, width).size.height);
                layout_subtree_forced_height(tree, measure, viewport_width, *body, width, height)
            } else {
                forced_width(*body, inner)
            };
            let height = body_layout.size.height;
            let x = if scrolls { 0.0 } else { inset };
            children.push((*body, Point::new(x, y), body_layout));
            y += height;
        }
        let footer_top = if footer_children.is_empty() {
            y += inset;
            None
        } else {
            let top = y + recipe.gap;
            let mut computed = ComputedNode::leaf(Size::new(width, footer_height));
            computed.children = footer_children;
            children.push((*footer, Point::new(0.0, top), computed));
            y = top + footer_height;
            Some(top)
        };
        if let Some(&close) = tail.first() {
            let computed = forced_width(close, recipe.close_size);
            children.push((
                close,
                Point::new(
                    width - recipe.close_inset - recipe.close_size,
                    recipe.close_inset,
                ),
                computed,
            ));
        }
        let height = y.min(max_height);
        let origin = Point::new(
            visible.origin.x + (visible.size.width - width) * 0.5,
            visible.origin.y + (visible.size.height - height) * 0.5,
        );
        let mut computed = ComputedNode::leaf(Size::new(width, height));
        computed.children = children;
        let rtl = tree.direction(panel) == mikui_runtime::Direction::Rtl;
        let align = mikui_style::modal::HeaderAlign::Start;
        self.text_aligns.insert(*title, align);
        self.text_aligns.insert(*description, align);
        flatten(tree, panel, &computed, origin, rtl, self);
        Some((
            Rect::new(origin, computed.size),
            footer_top.map(|footer| origin.y + footer),
        ))
    }

    /// Shift `id`'s already-computed rect by `offset`, if it has one.
    /// `compute_layout` itself has no notion of scroll offset — a
    /// `ScrollArea`'s live offset is host-side view state (#328), applied
    /// as a pure post-layout viewport transform: a backend calls this
    /// once per visible descendant of a scrolled `ScrollArea`, after
    /// `compute_layout` and before painting/hit-testing against the
    /// result, so position, painted pixels, and hit-test rects all stay
    /// in agreement with no separate offset bookkeeping needed downstream.
    pub fn translate(&mut self, id: NodeId, offset: Point) {
        if let Some(rect) = self.rects.get_mut(&id) {
            rect.origin = rect.origin + offset;
        }
    }
}

/// Entry point. `viewport` is the definite size the root box is laid out
/// against — the root's height is treated as definite (not content-driven)
/// so a top-level `flex-1` chain (page shell → main content) actually grows
/// to fill it, matching the canonical showcase tree's intent.
///
/// Assumes the root's own *available width* and the real *viewport width*
/// (what `sm:`/`md:` resolve against, #473) are the same number — true for
/// every caller except `mikui-web`'s own re-entrant, post-attachment
/// re-layout (#274 review round 10), which has a real, already-measured
/// root available width that can differ from the real window's own
/// `innerWidth`; see [`compute_layout_with_viewport`] for that case.
pub fn compute_layout(tree: &AppTree, viewport: Size, measure: &dyn LeafMeasure) -> LayoutResult {
    compute_layout_with_viewport(tree, viewport, viewport.width, measure)
}

/// Intrinsic inline size used to shrink-wrap an out-of-flow subtree.
pub fn measure_fixed_width(
    tree: &AppTree,
    measure: &dyn LeafMeasure,
    viewport_width: f32,
    root: NodeId,
) -> f32 {
    let _pass = PassGuard::new();
    natural_width(tree, measure, viewport_width, root)
}

/// Intrinsic height of a fixed subtree at a definite width. A caller can use
/// this before supplying its final, viewport-constrained rectangle.
pub fn measure_fixed_height(
    tree: &AppTree,
    measure: &dyn LeafMeasure,
    viewport_width: f32,
    root: NodeId,
    width: f32,
) -> f32 {
    let _pass = PassGuard::new();
    layout_subtree_inner(
        tree,
        measure,
        viewport_width,
        root,
        width,
        None,
        true,
        false,
    )
    .size
    .height
}

/// Same as [`compute_layout`], except the root's own available width
/// (`root.width`, narrows as layout descends into children) and the real
/// viewport width (`viewport_width`, threaded unchanged into every `sm:`/
/// `md:` breakpoint resolution, #473) are supplied separately instead of
/// being assumed to be the same number.
///
/// #274 review round 10: `mikui-web` needs exactly this split for its
/// post-attachment re-layout — once a `Table` is attached, the real DOM
/// already knows its true available width (an already-measured, real
/// browser box, reflecting every real ancestor's padding/`max-width`
/// correctly, once), which is **not** the same as the real window's
/// `innerWidth` whenever anything between the table and the window
/// narrows it. Feeding that measurement in as `viewport.width` too (as a
/// single shared `compute_layout` call necessarily would) re-resolves
/// `sm:`/`md:` against the *narrowed* number instead of the real
/// viewport, hiding a `hidden md:block` cell whenever its container (not
/// the window) is under the breakpoint.
pub fn compute_layout_with_viewport(
    tree: &AppTree,
    root: Size,
    viewport_width: f32,
    measure: &dyn LeafMeasure,
) -> LayoutResult {
    layout_tree(LayoutTree::Read(tree), root, viewport_width, measure, None)
        .expect("read-only layout cannot build rows")
}

/// Resolve flex viewports before materializing their fixed-height rows.
/// When the tree is retained in a `RefCell`, use
/// [`mikui_runtime::tree::Retired::with_borrow`] and pass the scoped tree
/// so discarded row handlers can re-enter the owner after the walk.
pub fn compute_windowed_layout(
    tree: &mut AppTree,
    viewport: Size,
    measure: &dyn LeafMeasure,
    offsets: &HashMap<NodeId, f32>,
) -> Result<LayoutResult, mikui_runtime::ClassParseError> {
    compute_windowed_layout_with_overlay(tree, viewport, measure, offsets, None)
}

/// Resolve the main tree and one out-of-flow overlay in the same viewport.
/// The overlay must be excluded from ordinary flow by the measurer.
pub fn compute_windowed_layout_with_overlay(
    tree: &mut AppTree,
    viewport: Size,
    measure: &dyn LeafMeasure,
    offsets: &HashMap<NodeId, f32>,
    overlay: Option<(NodeId, Rect)>,
) -> Result<LayoutResult, mikui_runtime::ClassParseError> {
    layout_tree(
        LayoutTree::Write(tree, offsets),
        viewport,
        viewport.width,
        measure,
        overlay,
    )
}

enum LayoutTree<'a> {
    Read(&'a AppTree),
    Write(&'a mut AppTree, &'a HashMap<NodeId, f32>),
}

impl LayoutTree<'_> {
    fn tree(&self) -> &AppTree {
        match self {
            Self::Read(tree) => tree,
            Self::Write(tree, _) => tree,
        }
    }
}

fn layout_tree(
    mut source: LayoutTree<'_>,
    root: Size,
    viewport_width: f32,
    measure: &dyn LeafMeasure,
    overlay: Option<(NodeId, Rect)>,
) -> Result<LayoutResult, mikui_runtime::ClassParseError> {
    let _pass = PassGuard::new();
    let root_id = source.tree().root();
    let viewport_width = viewport_width.max(0.0);
    let mut computed = layout_subtree(
        source.tree(),
        measure,
        viewport_width,
        root_id,
        root.width.max(0.0),
        Some(root.height.max(0.0)),
    );
    if source.tree().has_windowed_rows() {
        expand_windows(&mut source, measure, viewport_width, root_id, &mut computed)?;
    }
    let mut result = LayoutResult::default();
    // The synthetic Root never gets a rect of its own — same precedent as
    // the `mikui-graphics` walker, which starts painting from `root.children`.
    for (child_id, origin, child) in &computed.children {
        flatten(source.tree(), *child_id, child, *origin, false, &mut result);
    }
    if let Some((id, rect)) = overlay {
        result.insert_fixed_subtree(source, measure, viewport_width, id, rect, false)?;
    }
    Ok(result)
}

fn expand_windows(
    source: &mut LayoutTree<'_>,
    measure: &dyn LeafMeasure,
    viewport_width: f32,
    id: NodeId,
    computed: &mut ComputedNode,
) -> Result<(), mikui_runtime::ClassParseError> {
    if let Some(spec) = source.tree().windowed_rows(id) {
        let node = source.tree().get(id).expect("live layout node");
        let inset = scroll_area_inset_px(source.tree(), node, measure);
        let x = inset + padding_x_px(&node.resolved);
        let padding_y = padding_y_px(&node.resolved);
        let viewport_height = (computed.size.height - 2.0 * inset).max(0.0);
        if let LayoutTree::Write(tree, offsets) = source {
            let offset = offsets.get(&id).copied().unwrap_or_default();
            let (range, _) = spec.window(
                offset.into(),
                viewport_height.into(),
                padding_y.into(),
                padding_y.into(),
            );
            // A retained renderer supplies the outer scope for the entire walk.
            mikui_runtime::tree::Retired::default()
                .scope(tree)
                .sync_windowed_rows(id, range)?;
        }

        let tree = source.tree();
        let width = (computed.size.width - 2.0 * x).max(0.0);
        let height = spec.row_height.get() as f32;
        computed.children = tree
            .mounted_windowed_rows(id)
            .iter()
            .map(|&(index, row)| {
                let top = inset + padding_y + spec.row_top(index) as f32;
                let child = layout_subtree_inner(
                    tree,
                    measure,
                    viewport_width,
                    row,
                    width,
                    Some(height),
                    true,
                    true,
                );
                (row, Point::new(x, top), child)
            })
            .collect();
    }
    for (child_id, _, child) in &mut computed.children {
        expand_windows(source, measure, viewport_width, *child_id, child)?;
    }
    Ok(())
}

/// Logical scroll extent of a windowed area, including its content padding.
pub fn windowed_content_height(tree: &AppTree, id: NodeId) -> Option<f32> {
    let spec = tree.windowed_rows(id)?;
    let node = tree.get(id)?;
    Some((spec.content_height() + 2.0 * f64::from(padding_y_px(&node.resolved))) as f32)
}

fn flatten(
    tree: &AppTree,
    id: NodeId,
    computed: &ComputedNode,
    origin: Point,
    inherited_rtl: bool,
    out: &mut LayoutResult,
) {
    let rtl = tree
        .local_direction(id)
        .map_or(inherited_rtl, |dir| dir == mikui_runtime::Direction::Rtl);
    if rtl {
        out.rtl.insert(id);
    }
    // A wrapper without a box takes its child's, so that a renderer still
    // reaches the child through it.
    let mut wrappers = Vec::new();
    let mut above = tree.get(id).and_then(|node| node.parent);
    while let Some(wrapper) = above.filter(|&at| is_contents(tree, at)) {
        wrappers.push(wrapper);
        above = tree.get(wrapper).and_then(|node| node.parent);
    }
    for wrapper in wrappers.into_iter().rev() {
        if let std::collections::hash_map::Entry::Vacant(slot) = out.rects.entry(wrapper) {
            slot.insert(Rect::new(origin, computed.size));
            out.order.push(wrapper);
        }
    }
    out.order.push(id);
    out.rects.insert(id, Rect::new(origin, computed.size));
    if let Some(fill) = table_box::text_fill(tree, id) {
        out.table_texts.insert(id, fill);
    }
    if let Some(lines) = table_box::row_lines(tree, id) {
        out.table_lines.insert(id, lines);
    }
    if let Some(w) = computed.text_content_width {
        out.text_content_widths.insert(id, w);
    }
    if let Some(w) = computed.text_wrap_width {
        out.text_wrap_widths.insert(id, w);
    }
    if let Some(offset) = computed.custom_content_offset {
        out.custom_content_offsets.insert(id, offset);
    }
    if table_box::holds_its_width(tree, id) {
        note_text_clips(tree, id, computed, &mut out.text_clips);
    }
    for (child_id, rel_origin, child) in &computed.children {
        // Resolve logical x once, after wrapping, shrink and alignment.
        // The parent places the child even when that child starts a new
        // scope. Custom renderers retain their own physical content insets.
        let mut offset = *rel_origin;
        if rtl && computed.custom_content_offset.is_none() {
            offset.x = computed.size.width - offset.x - child.size.width;
        }
        flatten(tree, *child_id, child, origin + offset, rtl, out);
    }
}

/// Fill [`LayoutResult::text_clip_cell`] for the cell `cell`.
fn note_text_clips(
    tree: &AppTree,
    cell: NodeId,
    computed: &ComputedNode,
    clips: &mut HashMap<NodeId, NodeId>,
) {
    let Some(node) = tree.get(cell) else {
        return;
    };
    let (start, end) = inline_padding(tree, node, &node.resolved);
    let inner = computed.size.width - start - end + 2.0 * WIDTH_RECOVERY_EPSILON_PX;
    let mut pending: Vec<_> = computed.children.iter().map(|c| (c.0, &c.2)).collect();
    while let Some((id, child)) = pending.pop() {
        let Some(node) = tree.get(id) else {
            continue;
        };
        // A nested table's cells are noted for themselves.
        if matches!(node.kind, NodeKind::Table(_)) {
            continue;
        }
        pending.extend(child.children.iter().map(|c| (c.0, &c.2)));
        let Some(line) = child.text_content_width else {
            continue;
        };
        if table_box::unwrapped(tree, id) && line + 2.0 * leaf_padding_px(&node.resolved).0 > inner
        {
            let mut at = Some(id);
            while let Some(on_path) = at {
                clips.insert(on_path, cell);
                at = (on_path != cell)
                    .then(|| tree.get(on_path).and_then(|n| n.parent))
                    .flatten();
            }
        }
    }
}

/// A fully laid-out subtree: its own border-box size, plus each visible
/// child's position *relative to this node's own origin* and that child's
/// own [`ComputedNode`]. Keeping positions relative (rather than writing
/// absolute rects immediately) means the row/column arrangement math — the
/// expensive part — runs exactly once per node; [`flatten`] only ever adds
/// origins on its way down.
struct ComputedNode {
    size: Size,
    children: Vec<(NodeId, Point, ComputedNode)>,
    /// Set only by the `Text` arm (#439 review round 4): the exact width
    /// its content was measured against, threaded through [`flatten`] into
    /// [`LayoutResult::text_content_width_px`] alongside (not instead of)
    /// `size` — `size` stays whatever the measurer reported for that
    /// input, not `avail_width` substituted directly.
    text_content_width: Option<f32>,
    text_wrap_width: Option<f32>,
    custom_content_offset: Option<Point>,
}

impl ComputedNode {
    fn leaf(size: Size) -> Self {
        Self {
            size,
            children: Vec::new(),
            text_content_width: None,
            text_wrap_width: None,
            custom_content_offset: None,
        }
    }

    fn text_leaf(size: Size, content_width: f32) -> Self {
        Self {
            size,
            children: Vec::new(),
            text_content_width: Some(content_width),
            text_wrap_width: None,
            custom_content_offset: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Direction {
    Row,
    Column,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Justify {
    Start,
    Center,
    Between,
    /// `justify-around` (#295): CSS space-around — every child gets equal
    /// space on both sides, so the gap between children ends up twice the
    /// gap at the row/column's own edges.
    Around,
    /// `justify-evenly` (#295): CSS space-evenly — every gap, including the
    /// two edges, is equal.
    Evenly,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Align {
    Stretch,
    Center,
}

fn direction(kind: &NodeKind, style: &ResolvedStyle) -> Direction {
    if style.flex_column {
        Direction::Column
    } else if style.flex || matches!(kind, NodeKind::TableRow(_)) {
        // #274: a `TableRow`'s cells lay out side by side intrinsically —
        // same shadcn-equivalent-of-`<tr>` default a real `<table>` gets
        // for free from the browser's own `display: table-row`, without
        // `mikui-core`'s builder needing to force a `flex` class into the
        // row's class string (that would also leak into `mikui-web`'s DOM
        // output, turning a real `<tr>` into a flex container and losing
        // native `display: table-row` semantics there).
        Direction::Row
    } else {
        // Ordinary block flow: children stack one per line, same as a
        // column flex container with the default stretch cross-alignment.
        Direction::Column
    }
}

fn justify(style: &ResolvedStyle) -> Justify {
    if style.justify_center {
        Justify::Center
    } else if style.justify_between {
        Justify::Between
    } else if style.justify_around {
        Justify::Around
    } else if style.justify_evenly {
        Justify::Evenly
    } else {
        Justify::Start
    }
}

fn align(style: &ResolvedStyle) -> Align {
    if style.items_center {
        Align::Center
    } else {
        Align::Stretch
    }
}

fn gap_px(style: &ResolvedStyle, dir: Direction) -> f32 {
    let units = style
        .gap
        .or(match dir {
            Direction::Row => style.space_x,
            Direction::Column => style.space_y,
        })
        .unwrap_or(0);
    let distance = (units as f32 + if style.gap_half { 0.5 } else { 0.0 }) * TAILWIND_UNIT_PX;
    if dir == Direction::Row && style.gap.is_none() && style.space_x_negative {
        -distance
    } else {
        distance
    }
}

/// Gap between in-flow children of a column, in logical pixels.
pub fn column_gap_px(style: &ResolvedStyle) -> f32 {
    gap_px(style, Direction::Column)
}

fn padding_x_px(style: &ResolvedStyle) -> f32 {
    style
        .padding_x
        .or(style.padding)
        .map(|n| n as f32 * TAILWIND_UNIT_PX)
        .unwrap_or(0.0)
}

fn padding_y_px(style: &ResolvedStyle) -> f32 {
    style
        .padding_y
        .or(style.padding)
        .map(|n| n as f32 * TAILWIND_UNIT_PX)
        .unwrap_or(0.0)
}

/// `(padding_x_px, padding_y_px)` for a leaf that resolves its own padding
/// directly rather than through `layout_container` (#432) — `Text` today.
/// `pub` so a backend's own leaf renderer (e.g. `mikui-graphics`'s `render_text`)
/// can inset the same amount this crate already baked into the leaf's
/// computed box size, rather than re-deriving the Tailwind-unit conversion
/// from scratch and risking the two drifting apart.
pub fn leaf_padding_px(style: &ResolvedStyle) -> (f32, f32) {
    (padding_x_px(style), padding_y_px(style))
}

/// The width of a `border-t` or `border-b` line.
const LINE_PX: f32 = 1.0;

/// A `ScrollArea`'s own border width (a renderer-side concern this crate
/// otherwise knows nothing about), `0.0` for every other node kind — see
/// `LeafMeasure::scroll_area_inset`'s own doc comment for why this gets
/// folded into padding rather than taught as a general border concept.
/// Every ScrollArea sizing computation must add this on top of
/// `padding_x_px`/`padding_y_px` the same way `layout_container` does
/// (#513 review round 9); factored out here so `natural_width` and
/// `min_content_width`'s own ScrollArea arms (#513 review round 11) stay
/// byte-for-byte consistent with it instead of risking a third, slightly
/// different inline copy.
fn scroll_area_inset_px(tree: &AppTree, node: &Node, measure: &dyn LeafMeasure) -> f32 {
    let bordered = tree
        .presentation::<mikui_runtime::view_geometry::Unbordered>(node.id)
        .is_none();
    if bordered && matches!(node.kind, NodeKind::ScrollArea(_)) {
        measure.scroll_area_inset()
    } else {
        0.0
    }
}

fn intrinsic_horizontal_padding_px(
    tree: &AppTree,
    node: &Node,
    style: &ResolvedStyle,
    measure: &dyn LeafMeasure,
    custom_insets: Option<Insets>,
    viewport_width: f32,
) -> f32 {
    let (start, end) = inline_padding(tree, node, style);
    let border = scroll_area_inset_px(tree, node, measure);
    let insets = custom_insets.unwrap_or_default();
    let extra = tree
        .presentation::<mikui_runtime::view_geometry::ContentInsets>(node.id)
        .map_or(0., |insets| insets.inline)
        + tree
            .presentation::<geometry::Spacing>(node.id)
            .map_or(0., |spacing| spacing.at(viewport_width).inline);
    (start + border + insets.left + extra) + (end + border + insets.right + extra)
}

/// The width `w-full` / `w-a/b` asks for in a parent whose inner width is
/// `inner`. Only a parent calls this, so a share is never taken twice.
fn share_width(style: &ResolvedStyle, inner: f32) -> Option<f32> {
    style
        .width_fraction
        .map(|sixtieths| inner * f32::from(sixtieths) / f32::from(FULL_SHARE))
}

fn partial_share(style: &ResolvedStyle) -> bool {
    style.width_fraction.is_some_and(|share| share < FULL_SHARE)
}

/// A skeleton's width property is an inline style in the DOM, which beats its
/// classes; only growing along a row overrides it.
fn has_width_property(kind: &NodeKind) -> bool {
    matches!(kind, NodeKind::Custom { type_name, props }
        if type_name == "skeleton" && props["width"].is_number())
}

fn is_skeleton(node: &Node) -> bool {
    matches!(&node.kind, NodeKind::Custom { type_name, .. } if type_name == "skeleton")
}

/// Whether a `Separator` stands upright, for a measurer whose painter fills the
/// box it is given. `None` for every other node.
fn upright_separator(node: &Node, measure: &dyn LeafMeasure) -> Option<bool> {
    match &node.kind {
        NodeKind::Custom { type_name, props }
            if type_name == "separator"
                && measure.paints_allotted_width(type_name, props)
                && measure.custom_container_insets(node).is_none() =>
        {
            Some(props["orientation"] == "vertical")
        }
        _ => None,
    }
}

/// A horizontal separator with no pixel width of its own is as wide as its
/// parent makes it, and adds nothing to a parent sized by its content.
fn flat_rule(node: &Node, style: &ResolvedStyle, measure: &dyn LeafMeasure) -> bool {
    upright_separator(node, measure) == Some(false)
        && style.width.is_none()
        && !matches!(&node.kind, NodeKind::Custom { props, .. } if props["width"].is_number())
}

/// As `align-self: stretch` does: a vertical separator with no height of its own
/// has the height of its row, and adds none to it. A column gives it none.
fn fills_line(node: &Node, style: &ResolvedStyle, measure: &dyn LeafMeasure) -> bool {
    upright_separator(node, measure) == Some(true)
        && style.height.is_none()
        && !matches!(&node.kind, NodeKind::Custom { props, .. } if props["height"].is_number())
}

/// A vertical separator's own `max-h-*` in px, infinite without one.
fn separator_cap(node: &Node, viewport_width: f32, measure: &dyn LeafMeasure) -> f32 {
    node.resolved
        .at_viewport(viewport_width)
        .max_height
        .filter(|_| upright_separator(node, measure) == Some(true))
        .map_or(f32::INFINITY, |limit| limit as f32 * TAILWIND_UNIT_PX)
}

/// A Table with no width of its own is `w-full`, as the reference's is. On a
/// character grid it is as wide as its content.
fn fills_as_table(node: &Node, viewport_width: f32, measure: &dyn LeafMeasure) -> bool {
    let style = node.resolved.at_viewport(viewport_width);
    matches!(node.kind, NodeKind::Table(_))
        && !measure.is_character_grid()
        && style.width.is_none()
        && style.width_fraction.is_none()
        && !class_has_token(node, "w-max")
}

/// The share of `inner` a child asks for. A horizontal separator without a
/// width of any kind is `w-full`.
fn asked_width(
    node: &Node,
    style: &ResolvedStyle,
    inner: f32,
    measure: &dyn LeafMeasure,
) -> Option<f32> {
    share_width(style, inner).or_else(|| flat_rule(node, style, measure).then_some(inner))
}

/// A `Button`'s `w-*`, within its `max-w-*`, as a browser sizes it. `None`
/// leaves it as wide as its content, or as the side of a square one.
fn authored_button_width(tree: &AppTree, node: &Node, viewport_width: f32) -> Option<f32> {
    if square_side(tree, node, viewport_width).is_some() {
        return None;
    }
    let style = &node.resolved.at_viewport(viewport_width);
    explicit_width_px(style).map(|width| max_width_px(style).map_or(width, |max| width.min(max)))
}

/// Whether a leaf takes the width its parent allots, instead of its measured
/// width: a custom leaf that grows or asks for a share, a text, button or
/// field that asks for part of its parent (`w-full` keeps its own rules there),
/// and an image with a share that no alternative text replaces.
fn takes_allotted_width(node: &Node, style: &ResolvedStyle, measure: &dyn LeafMeasure) -> bool {
    match &node.kind {
        NodeKind::Custom { type_name, props } => {
            measure.custom_container_insets(node).is_none()
                && measure.paints_allotted_width(type_name, props)
                && (style.flex_grow
                    || flat_rule(node, style, measure)
                    || (style.width_fraction.is_some() && !has_width_property(&node.kind)))
        }
        NodeKind::Text(_) | NodeKind::Button(_) | NodeKind::TextField(_) => partial_share(style),
        NodeKind::Image(image) => {
            style.width_fraction.is_some()
                && image
                    .alt
                    .as_deref()
                    .and_then(|alt| measure.measure_image_alt(alt))
                    .is_none()
        }
        _ => false,
    }
}

fn share_is_custom(node: &Node, viewport_width: f32) -> bool {
    matches!(node.kind, NodeKind::Custom { .. })
        && node
            .resolved
            .at_viewport(viewport_width)
            .width_fraction
            .is_some()
}

/// `max-w-*` also clamps the leaves whose width is only a box, as it does a
/// container. Text-bearing leaves keep their measured width.
fn cap_bare_leaf(type_name: &str, width: f32, style: &ResolvedStyle) -> f32 {
    match type_name {
        "skeleton" | "slider" => max_width_px(style).map_or(width, |max| width.min(max)),
        _ => width,
    }
}

fn container_cap(tree: &AppTree, id: NodeId, style: &ResolvedStyle) -> Option<f32> {
    view_geometry::for_node(tree, id)
        .max_width
        .map(|px| px as f32)
        .or_else(|| max_width_px(style))
}

fn margin_top_px(style: &ResolvedStyle) -> f32 {
    style
        .margin_top
        .map(|n| n as f32 * TAILWIND_UNIT_PX)
        .unwrap_or(0.0)
}

fn margin_bottom_px(style: &ResolvedStyle) -> f32 {
    style
        .margin_bottom
        .map(|n| n as f32 * TAILWIND_UNIT_PX)
        .unwrap_or(0.0)
}

/// `h-*` as an explicit pixel height, or `None` for `h-auto` / unset (both
/// mean "content-driven" — [`ResolvedStyle::height_auto`] only matters in
/// that it additionally opts out of an *inherited* definite height from an
/// ancestor's `flex-grow`, handled in `layout_container`). `pub` for the
/// same reason [`leaf_padding_px`] is (#580/#598 review follow-up) — a
/// `LeafMeasure::measure_custom` implementor (e.g. `mikui-graphics`'s
/// `"slider"` arm) that wants a class-driven override to win over its own
/// intrinsic/prop default, the same way every built-in container already
/// does via `layout_container`, needs this exact conversion rather than
/// re-deriving the Tailwind-unit scale from scratch.
pub fn explicit_height_px(style: &ResolvedStyle) -> Option<f32> {
    style.height.map(|n| n as f32 * TAILWIND_UNIT_PX)
}

/// `w-*` as an explicit pixel width, or `None` for unset — #380's width
/// analogue of [`explicit_height_px`], `pub` for the same reason.  Unlike
/// height there is no `w-auto` token to distinguish from "not set"; a
/// container with no `w-*` class is always content/parent-driven.
pub fn explicit_width_px(style: &ResolvedStyle) -> Option<f32> {
    style.width.map(|n| n as f32 * TAILWIND_UNIT_PX)
}

/// The effective max-width clamp (#380): the smaller of the named
/// `max-w-4xl` literal and the generic numeric `max-w-*` scale, when either
/// (or both) are set on `style`. `None` when neither is present.
pub fn max_width_px(style: &ResolvedStyle) -> Option<f32> {
    let named = style.max_w_4xl.then_some(MAX_W_4XL_PX);
    let scale = style.max_width.map(|n| n as f32 * TAILWIND_UNIT_PX);
    match (named, scale) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (Some(a), None) => Some(a),
        (None, Some(b)) => Some(b),
        (None, None) => None,
    }
}

fn custom_container_insets(node: &Node, measure: &dyn LeafMeasure) -> Option<Insets> {
    let NodeKind::Custom { .. } = node.kind else {
        return None;
    };
    measure.custom_container_insets(node)
}

fn is_container(node: &Node, measure: &dyn LeafMeasure) -> bool {
    match node.kind {
        NodeKind::View(_)
        | NodeKind::Card(_)
        | NodeKind::Root
        | NodeKind::ScrollArea(_)
        | NodeKind::Table(_)
        | NodeKind::TableSection(_)
        | NodeKind::TableRow(_)
        | NodeKind::TableCell(_)
        | NodeKind::TableCaption(_) => true,
        NodeKind::Custom { .. } => measure.custom_container_insets(node).is_some(),
        _ => false,
    }
}

/// Whether `id` is a `ScrollArea` (#328) — the one container kind whose
/// shrink floor is zero rather than its own natural height on the column
/// axis, or its own min-content width on the row axis (#338; see
/// [`ChildPlan::shrink_to_zero`], [`layout_column_children`] and
/// [`layout_row_children`]): it exists specifically to absorb overflow its
/// box can't fit, not to protect its content's minimum size the way a plain
/// `View`/`Card` does.
fn is_scroll_area(tree: &AppTree, id: NodeId) -> bool {
    matches!(tree.get(id).map(|n| &n.kind), Some(NodeKind::ScrollArea(_)))
}

fn is_out_of_flow(tree: &AppTree, id: NodeId) -> bool {
    tree.presentation::<mikui_runtime::view_geometry::OutOfFlow>(id)
        .is_some()
}

/// Whether `id` participates in normal flow. Hidden nodes and overlays
/// make no contribution to the box, gap, or flex basis.
///
/// `viewport_width` (#473) resolves `node.resolved.hidden` against any
/// `sm:`/`md:` override (see [`ResolvedStyle::at_viewport`]) — a node
/// hidden by default but shown again at/above a breakpoint
/// (`hidden sm:block`) gets a rect once the viewport is wide enough, the
/// same way `mikui-graphics`'s `WgpuTheme::input_for_viewport` (#437) already
/// makes `Input`'s font size agree with the real viewport.
fn is_visible(tree: &AppTree, measure: &dyn LeafMeasure, viewport_width: f32, id: NodeId) -> bool {
    let Some(node) = tree.get(id) else {
        return false;
    };
    if is_out_of_flow(tree, id)
        || tree.is_node_hidden_at(node, viewport_width)
        || mikui_runtime::view_geometry::FollowChildVisibility::source(tree, id)
            .is_some_and(|child| child.at_viewport(viewport_width).hidden)
        || node.class.conversation()
            == Some(mikui_runtime::conversation::ConversationSlot::AttachmentTrigger)
    {
        return false;
    }
    if let NodeKind::Custom { type_name, props } = &node.kind {
        if measure.is_overlay(type_name, props) {
            return false;
        }
    }
    true
}

fn visible_children(
    tree: &AppTree,
    measure: &dyn LeafMeasure,
    viewport_width: f32,
    node: &Node,
) -> Vec<NodeId> {
    // Windowed content has no intrinsic contribution to its viewport.
    // It is placed once its final flex box is known.
    if tree.windowed_rows(node.id).is_some() {
        return Vec::new();
    }
    let mut children = Vec::with_capacity(node.children.len());
    for &id in &node.children {
        if !is_visible(tree, measure, viewport_width, id) {
            continue;
        }
        match tree.get(id).filter(|_| is_contents(tree, id)) {
            Some(wrapper) => {
                children.extend(visible_children(tree, measure, viewport_width, wrapper));
            }
            None => children.push(id),
        }
    }
    children
}

fn is_contents(tree: &AppTree, id: NodeId) -> bool {
    tree.presentation::<mikui_runtime::view_geometry::Contents>(id)
        .is_some()
}

fn measure_node_text(
    tree: &AppTree,
    id: NodeId,
    measure: &dyn LeafMeasure,
    text: &mikui_runtime::TextProps,
    style: &ResolvedStyle,
    width: Option<f32>,
) -> crate::Measured {
    let style = &*table_box::text_style(tree, id, style);
    match tree.rich_text(id) {
        Some(rich) => measure.measure_rich_text_leaf(tree, id, rich, text.variant, style, width),
        None => measure.measure_text_leaf(tree, id, text, style, width),
    }
}

/// Use the same alternative for both intrinsic passes and the final box.
/// A pixel crop width does not size replacement text. Its enclosing frame
/// and any max-width still bound the text.
fn image_width(
    measure: &dyn LeafMeasure,
    image: &ImageProps,
    style: &ResolvedStyle,
    available: Option<f32>,
) -> f32 {
    if let Some(width) = image
        .alt
        .as_deref()
        .and_then(|alt| measure.measure_image_alt(alt))
    {
        let width = max_width_px(style).map_or(width, |max| width.min(max));
        return available.map_or(width, |space| width.min(space.max(0.0)));
    }
    if let Some(space) = available {
        if style.flex_grow {
            return space.max(0.0);
        }
        return explicit_width_px(style).unwrap_or(image.width as f32);
    }
    explicit_width_px(style)
        .unwrap_or_else(|| measure.measure_image(image.width, image.height, style))
}

// Conversation slots opt into fit-content sizing and breakable text.
// Keep these decisions local so ordinary Views retain their intrinsic floors.
fn media_size(tree: &AppTree, node: &Node) -> f32 {
    match node
        .parent
        .and_then(|id| tree.get(id))
        .and_then(|n| n.class.conversation())
    {
        Some(Slot::Attachment(_, _, AttachmentOrientation::Vertical)) => 104.0,
        Some(Slot::Attachment(_, AttachmentSize::Sm, _)) => 32.0,
        Some(Slot::Attachment(_, AttachmentSize::Xs, _)) => 28.0,
        _ => 40.0,
    }
}

fn end_aligned(tree: &AppTree, parent: &Node, child: &Node) -> bool {
    match child.class.conversation() {
        Some(Slot::MessageAvatar) => {
            return parent.class.conversation() == Some(Slot::Message(MessageAlign::End));
        }
        Some(Slot::BubbleReactions(_, align)) => return align == MessageAlign::End,
        Some(Slot::Bubble(_, MessageAlign::End)) => return true,
        None => return false,
        _ => {}
    }
    let mut at = Some(parent);
    while let Some(node) = at {
        match node.class.conversation() {
            Some(Slot::MessageContent(align)) => return align == MessageAlign::End,
            Some(Slot::Bubble(_, MessageAlign::End)) => return true,
            Some(Slot::BubbleGroup | Slot::Bubble(..)) => {
                at = node.parent.and_then(|id| tree.get(id))
            }
            _ => break,
        }
    }
    false
}

/// Max-content (shrink-to-fit, never-wrapped) width of `id`'s subtree. Used
/// only to compute a Row container's children's flex basis — see the
/// module docs' "Two measurement calls per subtree" section for why this
/// has no Column-direction analogue.
fn natural_width(
    tree: &AppTree,
    measure: &dyn LeafMeasure,
    viewport_width: f32,
    id: NodeId,
) -> f32 {
    let Some(node) = tree.get(id) else {
        return 0.0;
    };
    match node.class.conversation() {
        Some(Slot::MessageAvatar) => return 32.0,
        Some(Slot::AttachmentMedia { .. }) => return media_size(tree, node),
        Some(Slot::Attachment(_, _, AttachmentOrientation::Vertical)) => return 120.0,
        _ => {}
    }
    // The reference takes content out of flow: it cannot set the frame's
    // intrinsic width (notably in a flex row).
    if matches!(&node.kind, NodeKind::View(p) if p.aspect_ratio.is_some()) {
        let width = explicit_width_px(&node.resolved).unwrap_or(0.0);
        return container_cap(tree, id, &node.resolved).map_or(width, |max| width.min(max));
    }
    if let Some(side) = square_side(tree, node, viewport_width) {
        return side;
    }
    if tree.presentation::<geometry::LayeredBox>(node.id).is_some()
        && matches!(node.kind, NodeKind::View(_))
    {
        return layer_size(node).width;
    }
    if matches!(node.kind, NodeKind::View(_)) {
        if let Some(width) = measure.measure_view_alternative(tree, node.id) {
            return width;
        }
    }
    let custom_insets = custom_container_insets(node, measure);
    match &node.kind {
        // #274 review round 4 (P1): a `Table`'s own intrinsic width must
        // come from the same per-column negotiation `layout_table` uses,
        // not the generic "widest single row" formula the arm below
        // would otherwise give it — see `TableColumnPlan`'s own doc.
        NodeKind::Table(_) => table_natural_width(tree, measure, viewport_width, node),
        NodeKind::Custom { type_name, props } if custom_insets.is_none() => {
            let style = node.resolved.at_viewport(viewport_width);
            if flat_rule(node, &style, measure) {
                return 0.0;
            }
            let width = measure
                .measure_custom_leaf(tree, node.id, type_name, props, &style, None)
                .size
                .width;
            cap_bare_leaf(type_name, width, &style)
        }
        NodeKind::Root
        | NodeKind::View(_)
        | NodeKind::Card(_)
        | NodeKind::ScrollArea(_)
        | NodeKind::TableSection(_)
        | NodeKind::TableRow(_)
        | NodeKind::TableCell(_)
        | NodeKind::TableCaption(_)
        | NodeKind::Custom { .. } => {
            let resolved = node.resolved.at_viewport(viewport_width);
            let style = resolved.as_ref();
            // An explicit `w-*` (#380) is this box's basis outright — same
            // as an explicit `h-*` on the column/height axis, it replaces
            // the content-derived sum below rather than feeding into it.
            if let Some(w) = explicit_width_px(style) {
                return match container_cap(tree, id, style) {
                    Some(max) => w.min(max),
                    None => w,
                };
            }
            box_natural_width(tree, measure, viewport_width, node)
        }
        // #432: a `Text` leaf's own `px-*`/`p-*` padding (see `leaf_padding_px`)
        // widens its box the same way a container's does — this is a basis
        // query (no `avail_width` to measure against), so the padding adds
        // on top of the intrinsic (never-wrapped) content width, same shape
        // as the container arm above's `inner + padding`.
        NodeKind::Text(t) => {
            let pad_x = padding_x_px(&node.resolved);
            measure_node_text(tree, id, measure, t, &node.resolved, None)
                .size
                .width
                + pad_x * 2.0
        }
        NodeKind::Button(b) => {
            authored_button_width(tree, node, viewport_width).unwrap_or_else(|| {
                button_layout_size(tree, node, b, measure, viewport_width, None).width
            })
        }
        NodeKind::TextField(f) => {
            measure
                .measure_text_field_leaf(tree, node.id, &f.value, &f.placeholder, &node.resolved)
                .size
                .width
                - measure.joined_border(tree, id, viewport_width)
        }
        NodeKind::Image(img) => image_width(measure, img, &node.resolved, None),
        NodeKind::Icon(icon) => measure.measure_icon(icon.size, icon.fallback).width,
    }
}

/// [`natural_width`] of a box from its content alone, its own `w-*` aside.
fn box_natural_width(
    tree: &AppTree,
    measure: &dyn LeafMeasure,
    viewport_width: f32,
    node: &Node,
) -> f32 {
    let id = node.id;
    let custom_insets = custom_container_insets(node, measure);
    let resolved = node.resolved.at_viewport(viewport_width);
    let style = resolved.as_ref();
    // #513 review round 11: a `ScrollArea`'s own border inset must
    // widen its auto-width basis the same way `layout_container`
    // already widens its final box — otherwise an auto-width
    // ScrollArea's intrinsic contribution to a Row parent stays at
    // its children's un-inset width, and the border clips into
    // content final layout correctly left room for.
    let geometry = view_geometry::for_node(tree, id);
    let padding =
        intrinsic_horizontal_padding_px(tree, node, style, measure, custom_insets, viewport_width);
    let kids = visible_children(tree, measure, viewport_width, node);
    // #473: `sm:flex-row` and the like resolve against `viewport_width`.
    let dir = direction(&node.kind, style);
    let inner = match dir {
        Direction::Row => {
            let gap = geometry
                .gap
                .map_or_else(|| gap_px(style, Direction::Row), |px| px as f32);
            let sum: f32 = kids
                .iter()
                .map(|id| natural_width(tree, measure, viewport_width, *id))
                .sum();
            sum + gap * kids.len().saturating_sub(1) as f32
        }
        Direction::Column => kids
            .iter()
            .map(|id| natural_width(tree, measure, viewport_width, *id))
            .fold(0.0_f32, f32::max),
    };
    let mut width = inner + padding;
    if matches!(node.class.conversation(), Some(Slot::Attachment(..))) {
        width = width.max(160.0);
    }
    if let Some(max) = container_cap(tree, id, style) {
        width = width.min(max);
    }
    width
}

/// A Column-direction child's contribution to its *parent's* min-content
/// width (#380 review follow-up) — distinct from [`min_content_width`]'s
/// own return value, which is a node's floor as a shrinking row flex item
/// of *its own* parent. A Column's cross axis never shrinks a *container*
/// child below an explicit `w-*` (see `layout_container`'s stretch-override
/// precedence), so that explicit width (clamped by `max-w-*`) is exactly
/// how much space the parent must reserve for it — not the smaller,
/// automatic-minimum-size value `min_content_width` would return for a
/// node with little or no content of its own. Gated on [`is_container`]:
/// `natural_width`/`layout_container` honor `w-*` for containers. A leaf
/// always renders at its own measured size regardless of any `w-*` class it
/// happens to carry, so reading it here for a leaf would floor the parent
/// at a width wider than the leaf ever actually occupies.
fn column_child_min_width_contribution(
    tree: &AppTree,
    measure: &dyn LeafMeasure,
    viewport_width: f32,
    id: NodeId,
) -> f32 {
    if let Some(node) = tree.get(id).filter(|node| is_container(node, measure)) {
        let resolved = node.resolved.at_viewport(viewport_width);
        let style = resolved.as_ref();
        if let Some(w) = explicit_width_px(style) {
            return match container_cap(tree, id, style) {
                Some(max) => w.min(max),
                None => w,
            };
        }
    }
    min_content_width(tree, measure, viewport_width, id)
}

/// A Row-direction child's contribution to its *parent's* min-content width
/// when that parent is itself being asked to shrink (#380 review
/// follow-up) — the Row-direction counterpart to
/// [`column_child_min_width_contribution`]. A plain child shrinks like any
/// other row flex item, so its contribution is its own automatic-minimum-
/// size floor ([`min_content_width`], recursed). A `shrink-0` child never
/// shrinks at all (real CSS `flex-shrink: 0`), so it always contributes its
/// own natural (un-shrunk) basis width instead — mirroring
/// `layout_row_children`'s own `line_min` computation, which this function
/// exists to keep nested recursion consistent with. A `ScrollArea` with no
/// `shrink-0` (#328/#374) exists purely to absorb overflow, so it
/// contributes `0.0`, the same floor `line_min` gives it directly.
fn row_child_min_width_contribution(
    tree: &AppTree,
    measure: &dyn LeafMeasure,
    viewport_width: f32,
    id: NodeId,
) -> f32 {
    let Some(style) = tree.get(id).map(|n| &n.resolved) else {
        return 0.0;
    };
    if style.shrink_0 {
        natural_width(tree, measure, viewport_width, id)
    } else if is_scroll_area(tree, id) {
        0.0
    } else {
        min_content_width(tree, measure, viewport_width, id)
    }
}

/// [`min_content_width`] of a box from its content alone, its own `w-*` and
/// `max-w-*` aside.
fn box_min_content_width(
    tree: &AppTree,
    measure: &dyn LeafMeasure,
    viewport_width: f32,
    node: &Node,
) -> f32 {
    let id = node.id;
    let custom_insets = custom_container_insets(node, measure);
    let resolved = node.resolved.at_viewport(viewport_width);
    let style = resolved.as_ref();
    // #513 review round 11: same ScrollArea border-inset widening
    // as `natural_width`'s matching arm — a ScrollArea's shrink
    // floor must leave room for its own border too.
    let padding =
        intrinsic_horizontal_padding_px(tree, node, style, measure, custom_insets, viewport_width);
    let kids = visible_children(tree, measure, viewport_width, node);
    // #473: resolve direction against `viewport_width` — see
    // `natural_width`'s matching comment.
    let dir = direction(
        &node.kind,
        node.resolved.at_viewport(viewport_width).as_ref(),
    );
    let inner = match dir {
        // `flex-wrap` changes a Row's own min-content contribution:
        // with it, a line break can always fall between any two
        // children, so the narrowest this box can get is bounded
        // only by its single widest child (every other child drops
        // onto its own line) — same as the Column case below, not
        // a sum. Without it, nothing may drop to a new line, so
        // every child's own floor adds up, same as `natural_width`.
        // Either way each child's contribution goes through
        // `row_child_min_width_contribution` rather than plain
        // `min_content_width`, so a `shrink-0` grandchild's
        // never-shrinks floor and a `ScrollArea`'s zero floor stay
        // consistent with `layout_row_children`'s own `line_min`
        // computation at every nesting depth, not just the top one.
        Direction::Row if style.flex_wrap => kids
            .iter()
            .map(|id| row_child_min_width_contribution(tree, measure, viewport_width, *id))
            .fold(0.0_f32, f32::max),
        Direction::Row => {
            let gap = view_geometry::for_node(tree, id)
                .gap
                .map_or_else(|| gap_px(style, Direction::Row), |px| px as f32);
            let sum: f32 = kids
                .iter()
                .map(|id| row_child_min_width_contribution(tree, measure, viewport_width, *id))
                .sum();
            sum + gap * kids.len().saturating_sub(1) as f32
        }
        // A Column's cross axis never shrinks a child below its own
        // explicit `w-*` (`layout_container`'s stretch-override
        // precedence: the non-forced path always lets an explicit
        // width win over whatever the column offers) — so each
        // child's *contribution* to the wrapper's own min-content
        // floor is its real rendered width, not the automatic-
        // minimum-size formula below (that formula only applies to
        // a node's own main-axis shrink, which a Column's cross
        // axis never performs on its children). Using the shrink
        // floor here instead let a `w-80` grandchild's contribution
        // collapse to its empty content floor (0) while it still
        // rendered at 320px, letting the column's own wrapper agree
        // to shrink narrower than content it couldn't actually
        // compress — the #380 review's sibling-overlap regression.
        Direction::Column => kids
            .iter()
            .map(|id| column_child_min_width_contribution(tree, measure, viewport_width, *id))
            .fold(0.0_f32, f32::max),
    };
    inner + padding
}

/// Min-content width of `id`'s subtree: the width at which the widest
/// *unbreakable* run of content still fits — for `Text`, a single
/// whitespace-separated word, since wrapping can break a line between
/// words but never inside one. Used as the row (width) axis's per-child
/// shrink floor in `layout_row_children`'s `distribute_main_axis` call
/// (#338) — the width analogue of a plain `View`/`Card`'s natural-height
/// floor on the column axis (#328); never used to size a basis. This is
/// `id`'s own floor as a node being shrunk by *its own* parent — when
/// recursing into a child purely to compute *this* node's contribution to
/// its own parent's floor, use [`row_child_min_width_contribution`] (Row
/// children) or [`column_child_min_width_contribution`] (Column children)
/// instead, not this function directly; see those two functions' docs for
/// why the floor and the contribution aren't always the same value (#380
/// review follow-up).
///
/// Mirrors [`natural_width`]'s recursion shape exactly, with three
/// differences: the `Text` leaf case measures each word in isolation and
/// takes the widest instead of measuring the whole (never-wrapped) string;
/// the `Direction::Row` container case sums each child's *min-content*
/// width rather than its max-content width (a row's own min-content width
/// is still the sum of its children's, laid out side by side — only each
/// child's own contribution shrinks); and `TextField` floors at
/// [`TEXT_FIELD_MIN_WIDTH_PX`] rather than its own max-content width (see
/// that constant's doc comment — a text field is a viewport onto its
/// value, not an atomic token, so it can shrink much narrower than its
/// content). Every other leaf kind (`Button`, `Custom`, `Image`) has no
/// re-flow mechanism this engine can drive, so — same as `natural_width`
/// — its min-content width equals its max-content width: its own
/// intrinsic/unwrapped size.
fn min_content_width(
    tree: &AppTree,
    measure: &dyn LeafMeasure,
    viewport_width: f32,
    id: NodeId,
) -> f32 {
    let Some(node) = tree.get(id) else {
        return 0.0;
    };
    if input_group::row(node) || node.class.conversation().is_some() {
        return 0.0;
    }
    if matches!(&node.kind, NodeKind::View(p) if p.aspect_ratio.is_some()) {
        return 0.0;
    }
    if matches!(node.kind, NodeKind::View(_)) {
        if let Some(width) = measure.measure_view_alternative(tree, node.id) {
            return width;
        }
    }
    let custom_insets = custom_container_insets(node, measure);
    match &node.kind {
        // #274 review round 4 (P1): same reasoning as `natural_width`'s
        // matching split arm.
        NodeKind::Table(_) => table_min_content_width(tree, measure, viewport_width, node),
        NodeKind::Custom { type_name, props } if custom_insets.is_none() => {
            let style = node.resolved.at_viewport(viewport_width);
            if flat_rule(node, &style, measure) {
                return 0.0;
            }
            let width = measure
                .measure_custom_leaf(tree, node.id, type_name, props, &style, None)
                .size
                .width;
            cap_bare_leaf(type_name, width, &style)
        }
        NodeKind::Root
        | NodeKind::View(_)
        | NodeKind::Card(_)
        | NodeKind::ScrollArea(_)
        | NodeKind::TableSection(_)
        | NodeKind::TableRow(_)
        | NodeKind::TableCell(_)
        | NodeKind::TableCaption(_)
        | NodeKind::Custom { .. } => {
            let resolved = node.resolved.at_viewport(viewport_width);
            let style = resolved.as_ref();
            let mut width = box_min_content_width(tree, measure, viewport_width, node);
            // #380: CSS's automatic-minimum-size rule for a flex item with a
            // definite main size — the floor is the *smaller* of its own
            // specified size and its content-based minimum, not the
            // specified size outright. An explicit `w-*` narrower than this
            // content floor (e.g. a `TextField` row forced to wrap) commits
            // to not shrinking past it; a `w-*` wider than the content floor
            // leaves the content floor as the real shrink limit. This is
            // `id`'s own floor as a row flex item being asked to shrink by
            // its *own* parent — unrelated to the Column-child contribution
            // rule above, which is about what `id`'s children force onto
            // `id` itself, not what `id` forces onto its own row parent.
            if let Some(w) = explicit_width_px(style) {
                width = width.min(w);
            }
            if let Some(max) = container_cap(tree, id, style) {
                width = width.min(max);
            }
            width
        }
        NodeKind::Image(img) => image_width(measure, img, &node.resolved, None),
        NodeKind::Icon(icon) => measure.measure_icon(icon.size, icon.fallback).width,
        // #432: same `pad_x * 2.0` addition as `natural_width`'s `Text` arm
        // — the widest unbreakable word still carries the leaf's own
        // padding on top, same as a container's min-content floor does.
        NodeKind::Text(t) => {
            let pad_x = padding_x_px(&node.resolved);
            let style = &*table_box::text_style(tree, id, &node.resolved);
            if table_box::unwrapped(tree, id) {
                return measure_node_text(tree, id, measure, t, &node.resolved, None)
                    .size
                    .width
                    + pad_x * 2.0;
            }
            if let Some(text) = tree.rich_text(id) {
                return measure.min_content_rich_text_width(text, t.variant, style) + pad_x * 2.0;
            }
            t.content
                .split_whitespace()
                .map(|word| {
                    measure
                        .measure_text(word, t.variant, style, None)
                        .size
                        .width
                })
                .fold(0.0_f32, f32::max)
                + pad_x * 2.0
        }
        NodeKind::Button(b) => {
            authored_button_width(tree, node, viewport_width).unwrap_or_else(|| {
                button_layout_size(tree, node, b, measure, viewport_width, None).width
            })
        }
        // See `TEXT_FIELD_MIN_WIDTH_PX`'s doc comment: a text field fills
        // whatever width it's given, so its floor is a small fixed
        // minimum, not its (potentially much wider) value/placeholder
        // content width.
        NodeKind::TextField(field) => measure
            .text_field_min_width(field, &node.resolved)
            .unwrap_or(TEXT_FIELD_MIN_WIDTH_PX),
    }
}

/// Lay out `id` as a box given `avail_width` (its definite slot unless its
/// own `w-*` overrides it — see [`layout_container`] — modulo `max-w-*`)
/// and `avail_height` (`Some` only when an ancestor has a definite
/// main-size budget to hand down for `flex-grow`/`mt-auto` resolution;
/// `None` means ordinary content-driven auto height).
fn layout_subtree(
    tree: &AppTree,
    measure: &dyn LeafMeasure,
    viewport_width: f32,
    id: NodeId,
    avail_width: f32,
    avail_height: Option<f32>,
) -> ComputedNode {
    layout_subtree_inner(
        tree,
        measure,
        viewport_width,
        id,
        avail_width,
        avail_height,
        false,
        false,
    )
}

/// Like `layout_subtree`, but when `force_height` is true and
/// `avail_height` is `Some`, it wins outright over this node's own
/// explicit `h-*` class — used only by `layout_column_children`'s
/// re-resolve pass (#341), where `avail_height` is not an ambient budget
/// the child may ignore but the parent's flex algorithm's own already-
/// final decision for this child's main size.
fn layout_subtree_forced_height(
    tree: &AppTree,
    measure: &dyn LeafMeasure,
    viewport_width: f32,
    id: NodeId,
    avail_width: f32,
    height: f32,
) -> ComputedNode {
    layout_subtree_inner(
        tree,
        measure,
        viewport_width,
        id,
        avail_width,
        Some(height),
        false,
        true,
    )
}

/// Like `layout_subtree`, but `avail_width` wins outright over this node's
/// own explicit `w-*` class (#380) — the row (width/main-axis) analogue of
/// [`layout_subtree_forced_height`]: used only by `layout_row_children`,
/// where `avail_width` is not an ambient offer the child may refuse but the
/// row's own flex algorithm's already-final decision (`distribute_main_axis`)
/// for this child's main size.
fn layout_subtree_forced_width(
    tree: &AppTree,
    measure: &dyn LeafMeasure,
    viewport_width: f32,
    id: NodeId,
    width: f32,
    avail_height: Option<f32>,
) -> ComputedNode {
    layout_subtree_inner(
        tree,
        measure,
        viewport_width,
        id,
        width,
        avail_height,
        true,
        false,
    )
}

fn text_content_height(
    tree: &AppTree,
    measure: &dyn LeafMeasure,
    viewport_width: f32,
    node: &Node,
    width: f32,
) -> Option<f32> {
    let style = tree.presentation::<mikui_runtime::view_geometry::TextContentHeight>(node.id)?;
    if explicit_height_px(&node.resolved).is_some() {
        return None;
    }
    let content = measure.measure_text_content_height(tree, node, viewport_width, width);
    Some(content.unwrap_or_default().max(style.minimum as f32))
}

#[allow(clippy::too_many_arguments)] // #473 added `viewport_width`; every argument is load-bearing layout state, same escape hatch `mikui-graphics`'s `pointer::text_field_caret_hit` (#437) already uses for the same reason.
fn layout_subtree_inner(
    tree: &AppTree,
    measure: &dyn LeafMeasure,
    viewport_width: f32,
    id: NodeId,
    avail_width: f32,
    avail_height: Option<f32>,
    force_width: bool,
    force_height: bool,
) -> ComputedNode {
    let Some(node) = tree.get(id) else {
        return ComputedNode::leaf(Size::ZERO);
    };
    let avail_width = if matches!(node.kind, NodeKind::Table(_))
        && node
            .parent
            .and_then(|id| tree.get(id))
            .is_some_and(|parent| parent.class.scrolls_horizontally())
    {
        avail_width.max(table_natural_width(tree, measure, viewport_width, node))
    } else {
        avail_width
    };
    if matches!(
        node.class.conversation(),
        Some(Slot::AttachmentMedia { .. })
    ) {
        let side = media_size(tree, node).min(avail_width.max(0.0));
        let mut tile = ComputedNode::leaf(Size::new(side, side));
        if let Some(&child) = node.children.first() {
            let item = layout_subtree(tree, measure, viewport_width, child, side, None);
            let at = Point::new(
                (side - item.size.width) / 2.0,
                (side - item.size.height) / 2.0,
            );
            tile.children.push((child, at, item));
        }
        return tile;
    }
    if tree.presentation::<geometry::LayeredBox>(node.id).is_some()
        && matches!(node.kind, NodeKind::View(_))
    {
        return layout_layers(tree, measure, node);
    }
    let custom_insets = custom_container_insets(node, measure);
    let fill_width = || {
        let geometry = view_geometry::for_node(tree, id);
        geometry.full_width.then(|| {
            let limit = geometry.max_width.map_or(f32::INFINITY, |px| px as f32);
            avail_width.clamp(0.0, limit)
        })
    };
    match &node.kind {
        // #274 review round 3: a `Table`'s cells need their column widths
        // negotiated *once*, across every row, not independently per row
        // the way an ordinary Row-direction container's children are —
        // see `layout_table`'s own doc comment for why `layout_container`
        // alone (every other container's path, including this arm until
        // now) can't give that guarantee. `TableSection`/`TableRow`/
        // `TableCell` stay on the generic path below: `layout_table`
        // walks and lays out a `Table`'s entire subtree itself, so those
        // three kinds are only ever reached directly here if one is
        // somehow laid out without a `Table` ancestor (not how
        // `mikui-core`'s builder wires a tree, but still a safe fallback).
        NodeKind::Table(_) => layout_table(
            tree,
            measure,
            viewport_width,
            node,
            avail_width,
            avail_height,
            force_width,
            force_height,
        ),
        NodeKind::Custom { type_name, props } if custom_insets.is_none() => {
            let fill = fill_width();
            let resolved = node.resolved.at_viewport(viewport_width);
            let style = resolved.as_ref();
            let m = measure.measure_custom_leaf(
                tree,
                node.id,
                type_name,
                props,
                style,
                Some(fill.unwrap_or_else(|| avail_width.max(0.0))),
            );
            // Field controls can have a preferred width wider than their
            // column. Constrain both paint and hit-testing to the allocation.
            let mut size = m.size;
            size.width = cap_bare_leaf(type_name, size.width, style);
            if let Some(width) = fill {
                size.width = width;
            } else if force_width && takes_allotted_width(node, style, measure) {
                let width = avail_width.max(0.0);
                size.width = container_cap(tree, id, style).map_or(width, |max| width.min(max));
            } else if tree.field_slot(node.id) == Some(mikui_runtime::FieldSlot::Control) {
                size.width = size.width.min(avail_width.max(0.0));
            }
            if let Some(height) =
                text_content_height(tree, measure, viewport_width, node, size.width)
            {
                size.height = height;
            }
            if fills_line(node, style, measure) {
                // A growing column passes the height down; a row sets it on its
                // finished line.
                size.height = avail_height.filter(|_| force_height).unwrap_or(0.0);
            }
            // Only a skeleton keeps the token; an authored height wins.
            if style.aspect_video
                && explicit_height_px(style).is_none()
                && !props["height"].is_number()
            {
                // A column that grew the box has already decided.
                size.height = avail_height
                    .filter(|_| force_height)
                    .unwrap_or(size.width / VIDEO_ASPECT);
            }
            size.height = size
                .height
                .min(separator_cap(node, viewport_width, measure));
            ComputedNode::leaf(size)
        }
        NodeKind::Root
        | NodeKind::View(_)
        | NodeKind::Card(_)
        | NodeKind::ScrollArea(_)
        | NodeKind::TableSection(_)
        | NodeKind::TableRow(_)
        | NodeKind::TableCell(_)
        | NodeKind::TableCaption(_)
        | NodeKind::Custom { .. } => layout_container(
            tree,
            measure,
            viewport_width,
            node,
            avail_width,
            avail_height,
            force_width,
            force_height,
            custom_insets,
        ),
        // #432: `px-*`/`py-*`/`p-*` on a bare `Text` leaf — previously only
        // `layout_container` (View/Card/Root/ScrollArea) resolved either
        // axis of padding. The content is measured against the padding-
        // shrunk width (mirroring `layout_container`'s own `inner_width`),
        // then both axes grow the leaf's own box back out by the padding —
        // a render-side render_text (`mikui-graphics`) insets by the same
        // `leaf_padding_px` amount to recover the content's own rect.
        //
        // #439 review round 4: this leaf's own reported box *width* must
        // stay `m.size.width + pad_x * 2.0` — whatever the measurer reports
        // for the given `inner_avail_width`, not `avail_width` substituted
        // directly. With `mikui_layout`'s own test measurer (`FakeMeasure`,
        // which does a real shrink-to-fit when content fits its offered
        // width), that keeps a non-growing `Text` leaf at its own content
        // width instead of stretching under an `Align::Stretch` column —
        // round 3's `box_width = avail_width.max(pad_x * 2.0)` discarded
        // `m.size.width` entirely, breaking that for every `Text` leaf
        // regardless of the measurer: a plain two-letter `Text::new("hi")`
        // under an ordinary stretch column reported a box as wide as the
        // whole column instead of its own ~16px content width (confirmed
        // against `FakeMeasure`; see `text_without_flex_grow_keeps_its_
        // content_width_under_a_stretch_aligned_column` in `lib.rs`'s
        // tests). `mikui-graphics`'s own production measurer (`WgpuLeafMeasure`)
        // instead *echoes* `max_width_px` back whenever given one — by
        // design, documented on `measure_text_inner`, since `text-center`
        // depends on a Text leaf's box spanning the width it's offered —
        // so this arm reporting `m.size.width + pad_x * 2.0` still ends up
        // spanning `avail_width` there too, same as it always has; that
        // divergence between the two measurers' "fits" semantics is
        // pre-existing and out of scope here.
        //
        // What round 3 was actually trying to fix — giving `render_text` an
        // exact value to recover the measured width from without a lossy
        // round trip — still needs solving, just not by hijacking what this
        // arm reports as its own box size, since that's also read by every
        // ancestor's own sizing/alignment decisions (`Align::Center`'s
        // `min()`, a Row's free-space distribution, …). Hand `render_text`
        // the exact `inner_avail_width` through a side channel instead
        // (`ComputedNode::text_leaf` / `LayoutResult::text_content_width_px`).
        NodeKind::Text(t) => {
            let style = &node.resolved;
            let (pad_x, pad_y) = leaf_padding_px(style);
            let inner_avail_width =
                (square_side(tree, node, viewport_width).unwrap_or(avail_width) - pad_x * 2.0
                    + WIDTH_RECOVERY_EPSILON_PX)
                    .max(0.0);
            let one_line = table_box::unwrapped(tree, id);
            let wrap_at = (!one_line).then_some(inner_avail_width);
            let mut m = measure_node_text(tree, id, measure, t, style, wrap_at);
            // Never narrower than the line, so that the painter does not wrap it.
            let inner_avail_width = if one_line {
                let line = m.size.width + WIDTH_RECOVERY_EPSILON_PX;
                let width = if inner_avail_width.is_finite() {
                    inner_avail_width.max(line)
                } else {
                    line
                };
                // A box spans what it is offered, as a wrapped one does.
                m.size.width = m.size.width.max(width - WIDTH_RECOVERY_EPSILON_PX);
                width
            } else {
                inner_avail_width
            };
            let height = if matches!(
                node.class.conversation(),
                Some(Slot::AttachmentTitle | Slot::AttachmentDescription)
            ) {
                measure_node_text(tree, id, measure, t, style, None)
                    .size
                    .height
            } else {
                m.size.height
            };
            let mut size = Size::new(m.size.width + pad_x * 2.0, height + pad_y * 2.0);
            if force_width
                && takes_allotted_width(node, &style.at_viewport(viewport_width), measure)
            {
                size.width = avail_width.max(0.0);
            }
            if node.class.conversation().is_some() {
                size.width = size.width.min(avail_width.max(0.0));
                if node.class.conversation() == Some(Slot::MessageAvatar) {
                    size = Size::new(avail_width.min(32.0), 32.0);
                }
            }
            let mut computed = ComputedNode::text_leaf(size, inner_avail_width);
            if !one_line {
                let style = &table_box::text_style(tree, id, style);
                computed.text_wrap_width =
                    measure.balanced_wrap_width(tree, id, t, style, inner_avail_width);
            }
            computed
        }
        NodeKind::Button(b) => {
            let intrinsic = button_layout_size(
                tree,
                node,
                b,
                measure,
                viewport_width,
                Some(avail_width.max(0.0)),
            );
            let mut size = intrinsic;
            if let Some(width) = authored_button_width(tree, node, viewport_width) {
                size.width = width;
            }
            if node.class.conversation().is_some() {
                size.width = size.width.min(avail_width.max(0.0));
            }
            let style = node.resolved.at_viewport(viewport_width);
            if view_geometry::for_node(tree, id).full_width
                || style.width_fraction == Some(60)
                // One that also grows keeps the space its row allots.
                || (style.flex_grow && class_has_token(node, "w-full"))
                || (force_width && takes_allotted_width(node, &style, measure))
                // An equal share is painted whole, as CSS does a flex item.
                || (force_width && tree.presentation::<geometry::EqualShare>(id).is_some())
            {
                size.width = avail_width.max(0.0);
            }
            let mut button = ComputedNode::leaf(size);
            let end_content = button_end_content(tree, node, measure, viewport_width);
            if let Some(avatar) = button_layer(tree, node) {
                let content = layout_layers(tree, measure, avatar);
                let trailing_width = end_content.map_or(0.0, |(end, width)| {
                    width + end.gap as f32 - end.padding_reduction as f32
                });
                let origin = Point::new(
                    (size.width - trailing_width - content.size.width) / 2.0,
                    (size.height - content.size.height) / 2.0,
                );
                button.children.push((avatar.id, origin, content));
            }
            if let Some((end, width)) = end_content {
                let content = layout_subtree_inner(
                    tree,
                    measure,
                    viewport_width,
                    end.child,
                    width,
                    None,
                    true,
                    false,
                );
                let free = size.width - intrinsic.width;
                let offset = if node.resolved.justify_between {
                    0.0
                } else if class_has_token(node, "justify-start") {
                    free
                } else {
                    free / 2.0
                };
                let origin = Point::new(
                    size.width - (end.padding + end.border) as f32 - content.size.width - offset,
                    (size.height - content.size.height) / 2.0,
                );
                button.children.push((end.child, origin, content));
            }
            button
        }
        NodeKind::TextField(f) => {
            let style = node.resolved.at_viewport(viewport_width);
            let fill = fill_width().or_else(|| {
                (force_width && takes_allotted_width(node, &style, measure))
                    .then(|| avail_width.max(0.0))
            });
            let m = measure.measure_text_field(
                &f.value,
                &f.placeholder,
                &node.resolved,
                Some(fill.unwrap_or_else(|| avail_width.max(0.0))),
            );
            ComputedNode::leaf(Size::new(
                fill.unwrap_or(m.size.width),
                view_geometry::for_node(tree, id)
                    .height
                    .map(|h| h as f32)
                    .or_else(|| explicit_height_px(&node.resolved))
                    .unwrap_or(m.size.height),
            ))
        }
        NodeKind::Image(img) => {
            // A direct image in an AspectRatio occupies the same forced
            // rectangle as the overlaid View, independent of intrinsic size.
            if force_width
                && force_height
                && node.parent.and_then(|id| tree.get(id)).is_some_and(
                    |p| matches!(&p.kind, NodeKind::View(v) if v.aspect_ratio.is_some()),
                )
            {
                return ComputedNode::leaf(Size::new(
                    avail_width,
                    avail_height.unwrap_or_default(),
                ));
            }
            let style = node.resolved.at_viewport(viewport_width);
            let width = if !takes_allotted_width(node, &style, measure) {
                image_width(measure, img, &node.resolved, Some(avail_width))
            } else if force_width {
                // The row or column has already taken the share, and capped it.
                avail_width.max(0.0)
            } else {
                let share = share_width(&style, avail_width.max(0.0)).unwrap_or_default();
                max_width_px(&style).map_or(share, |max| share.min(max))
            };
            let height = explicit_height_px(&node.resolved).unwrap_or(img.height as f32);
            ComputedNode::leaf(Size::new(width, height))
        }
        // #1199: a fixed square leaf. The renderer's own measure answers only
        // where a box of `size` px is not what it draws (Console: one cell).
        NodeKind::Icon(icon) => ComputedNode::leaf(measure.measure_icon(icon.size, icon.fallback)),
    }
}

fn class_has_token(node: &Node, token: &str) -> bool {
    node.class
        .raw()
        .split_whitespace()
        .any(|class| class == token)
}

fn button_layer<'a>(tree: &'a AppTree, node: &Node) -> Option<&'a Node> {
    tree.get(*node.children.first()?).filter(|child| {
        tree.presentation::<geometry::LayeredBox>(child.id)
            .is_some()
    })
}

fn layer_size(node: &Node) -> Size {
    let width = explicit_width_px(&node.resolved).unwrap_or(32.0);
    let height = explicit_height_px(&node.resolved).unwrap_or(width);
    Size::new(width, height)
}

fn square_side(tree: &AppTree, node: &Node, viewport_width: f32) -> Option<f32> {
    let side = tree.presentation::<geometry::Square>(node.id)?.0;
    let wide = tree
        .presentation::<geometry::WideSquare>(node.id)
        .filter(|wide| viewport_width >= wide.from);
    Some(wide.map_or(side, |wide| wide.side) as f32)
}

fn button_end_content<'a>(
    tree: &'a AppTree,
    node: &Node,
    measure: &dyn LeafMeasure,
    viewport_width: f32,
) -> Option<(&'a mikui_runtime::view_geometry::InlineEndContent, f32)> {
    let end = tree.presentation::<mikui_runtime::view_geometry::InlineEndContent>(node.id)?;
    if tree.get(end.child)?.parent != Some(node.id)
        || tree.is_hidden_at_viewport(end.child, viewport_width)
    {
        return None;
    }
    let width = natural_width(tree, measure, viewport_width, end.child);
    Some((end, width))
}

fn button_layout_size(
    tree: &AppTree,
    node: &Node,
    button: &mikui_runtime::ButtonProps,
    measure: &dyn LeafMeasure,
    viewport_width: f32,
    width: Option<f32>,
) -> Size {
    if let Some(side) = square_side(tree, node, viewport_width) {
        return Size::new(side, side);
    }
    let mut size = measure
        .measure_button_node(button, &node.resolved, width)
        .size;
    if let Some(height) = view_geometry::for_node(tree, node.id).height {
        size.height = height as f32;
    }
    if let Some(avatar) = button_layer(tree, node).map(layer_size) {
        size.width = size.width.max(avatar.width);
        size.height = size.height.max(avatar.height);
    }
    if let Some((end, content)) = button_end_content(tree, node, measure, viewport_width) {
        size.width =
            (size.width + content + end.gap as f32 - end.padding_reduction as f32).max(0.0);
    }
    size.width -= measure.joined_border(tree, node.id, viewport_width);
    size
}

fn centered_icon(
    size: Size,
    icon: &mikui_runtime::IconProps,
    measure: &dyn LeafMeasure,
) -> (Point, ComputedNode) {
    let icon_box = measure.measure_icon(icon.size, icon.fallback);
    (
        Point::new(
            (size.width - icon_box.width) / 2.0,
            (size.height - icon_box.height) / 2.0,
        ),
        ComputedNode::leaf(icon_box),
    )
}

fn layout_layers(tree: &AppTree, measure: &dyn LeafMeasure, avatar: &Node) -> ComputedNode {
    let size = layer_size(avatar);
    let mut layout = ComputedNode::leaf(size);
    for child in avatar.children.iter().filter_map(|&id| tree.get(id)) {
        let (origin, face) = match (
            &child.kind,
            tree.presentation::<geometry::CornerAdornment>(child.id),
        ) {
            (NodeKind::View(_), Some(corner)) => {
                let side = corner.0 as f32;
                let badge_size = Size::new(side, side);
                let mut badge = ComputedNode::leaf(badge_size);
                if let Some(icon_node) = child.children.first().and_then(|&id| tree.get(id)) {
                    if let NodeKind::Icon(icon) = &icon_node.kind {
                        let (origin, computed) = centered_icon(badge_size, icon, measure);
                        badge.children.push((icon_node.id, origin, computed));
                    }
                }
                let x = if tree.direction(avatar.id) == mikui_runtime::Direction::Rtl {
                    0.0
                } else {
                    size.width - side
                };
                (Point::new(x, size.height - side), badge)
            }
            (NodeKind::Icon(icon), _) => centered_icon(size, icon, measure),
            (NodeKind::Text(_), _) => (
                Point::new(0.0, 0.0),
                ComputedNode::text_leaf(size, size.width),
            ),
            _ => (Point::new(0.0, 0.0), ComputedNode::leaf(size)),
        };
        layout.children.push((child.id, origin, face));
    }
    layout
}

/// A container's own padding, without added insets.
struct OwnPadding {
    start: f32,
    end: f32,
    top: f32,
    bottom: f32,
}

/// `border` is added to each side. `limit` is the most a symmetric inline
/// padding may take with its border.
fn own_padding(
    tree: &AppTree,
    node: &Node,
    style: &ResolvedStyle,
    border: f32,
    limit: f32,
) -> OwnPadding {
    let geometry = view_geometry::for_node(tree, node.id);
    let cell = cell_default(tree, node);
    let (start, end) = inline_padding(tree, node, style);
    let (start, end) = if tree
        .presentation::<mikui_runtime::view_geometry::InlinePadding>(node.id)
        .is_some()
    {
        (start + border, end + border)
    } else {
        ((start + border).min(limit), (end + border).min(limit))
    };
    let block = |explicit: Option<u32>, default: f32| {
        explicit.map_or_else(
            || {
                geometry.padding.map_or_else(
                    || {
                        style
                            .padding_y
                            .or(style.padding)
                            .map_or(default, |value| value as f32 * TAILWIND_UNIT_PX)
                    },
                    |px| px as f32,
                )
            },
            |value| value as f32 * TAILWIND_UNIT_PX,
        ) + border
    };
    OwnPadding {
        start,
        end,
        top: block(style.padding_top, cell.top),
        bottom: block(style.padding_bottom, cell.bottom),
    }
}

/// A Table cell's default padding; nothing for any other node.
fn cell_default(tree: &AppTree, node: &Node) -> CellPadding {
    if !matches!(node.kind, NodeKind::TableCell(_)) {
        return CellPadding::default();
    }
    table_box::default_padding(tree, node.id).unwrap_or_default()
}

/// A node's own inline-start and inline-end padding.
fn inline_padding(tree: &AppTree, node: &Node, style: &ResolvedStyle) -> (f32, f32) {
    if let Some(edges) = tree.presentation::<mikui_runtime::view_geometry::InlinePadding>(node.id) {
        return (edges.start as f32, edges.end as f32);
    }
    let geometry = view_geometry::for_node(tree, node.id);
    if let Some(px) = geometry.padding_inline.or(geometry.padding) {
        return (px as f32, px as f32);
    }
    if let Some(value) = style.padding_x.or(style.padding) {
        let px = value as f32 * TAILWIND_UNIT_PX;
        return (px, px);
    }
    let cell = cell_default(tree, node);
    (cell.start, cell.end)
}

/// The inline-end and bottom padding of a node, without its border. A scroll
/// range adds them after the area's direct children.
pub fn end_padding_px(tree: &AppTree, id: NodeId, viewport_width: f32) -> (f32, f32) {
    let Some(node) = tree.get(id) else {
        return (0.0, 0.0);
    };
    let style = node.resolved.at_viewport(viewport_width);
    let padding = own_padding(tree, node, style.as_ref(), 0.0, f32::INFINITY);
    (padding.end, padding.bottom)
}

#[allow(clippy::too_many_arguments)] // #473 added `viewport_width`; see `layout_subtree_inner`'s matching allow.
fn layout_container(
    tree: &AppTree,
    measure: &dyn LeafMeasure,
    viewport_width: f32,
    node: &Node,
    avail_width: f32,
    avail_height: Option<f32>,
    force_width: bool,
    force_height: bool,
    custom_insets: Option<Insets>,
) -> ComputedNode {
    let resolved = node.resolved.at_viewport(viewport_width);
    let style = resolved.as_ref();
    // `aspect-video`: the ratio gives the least height, and taller content
    // grows the box. A height the caller or a class decided wins.
    if style.aspect_video
        && !force_height
        && explicit_height_px(style).is_none()
        && view_geometry::for_node(tree, node.id).height.is_none()
    {
        let at = |height| {
            layout_container(
                tree,
                measure,
                viewport_width,
                node,
                avail_width,
                height,
                force_width,
                true,
                custom_insets,
            )
        };
        let content = at(None);
        let limit = style
            .max_height
            .map_or(f32::INFINITY, |limit| limit as f32 * TAILWIND_UNIT_PX);
        let ratio = (content.size.width / VIDEO_ASPECT).min(limit);
        return if content.size.height < ratio {
            at(Some(ratio))
        } else {
            content
        };
    }
    let fixed = force_width && force_height && is_out_of_flow(tree, node.id);
    let geometry = view_geometry::for_node(tree, node.id);
    let scroll_area_inset = scroll_area_inset_px(tree, node, measure);
    let limit = if node.class.conversation().is_some() {
        avail_width.max(0.0) / 2.0
    } else {
        f32::INFINITY
    };
    let padding = own_padding(tree, node, style, scroll_area_inset, limit);
    let mut insets = custom_insets.unwrap_or_default();
    // A border line takes a pixel of its own, outside the padding.
    if matches!(node.kind, NodeKind::View(_)) && !style.border {
        insets.top += if style.border_top { LINE_PX } else { 0.0 };
        insets.bottom += if style.border_bottom { LINE_PX } else { 0.0 };
    }
    if let Some(extra) = tree.presentation::<mikui_runtime::view_geometry::ContentInsets>(node.id) {
        insets.left += extra.inline;
        insets.right += extra.inline;
        insets.top += extra.top;
        insets.bottom += extra.bottom;
    }
    let spacing = tree
        .presentation::<geometry::Spacing>(node.id)
        .map(|spacing| *spacing.at(viewport_width));
    if let Some(extra) = spacing {
        insets.left += extra.inline;
        insets.right += extra.inline;
        insets.top += extra.top;
        insets.bottom += extra.bottom;
    }
    let OwnPadding {
        start,
        end,
        top: padding_top,
        bottom: padding_bottom,
    } = padding;
    let content_offset = Point::new(start + insets.left, padding_top + insets.top);
    let horizontal_padding = content_offset.x + (end + insets.right);
    let vertical_padding = content_offset.y + (padding_bottom + insets.bottom);

    // Width's own definite-size precedence (#380) mirrors height's below:
    // an explicit `w-*` wins outright over whatever `avail_width` merely
    // offers (e.g. a Column's stretch alignment handing every child its
    // own full `inner_width`). When `force_width` is set, the caller has
    // already resolved the width using flex allocation or a sizing cap.
    // A square View is a cell of exactly its side, as a square control is.
    let square = square_side(tree, node, viewport_width);
    let mut box_width = if let Some(side) = square {
        side
    } else if force_width {
        avail_width.max(0.0)
    } else {
        explicit_width_px(style).unwrap_or_else(|| avail_width.max(0.0))
    };
    if !fixed {
        if let Some(max) = container_cap(tree, node.id, style) {
            box_width = box_width.min(max);
        }
    }
    let inner_width = (box_width - horizontal_padding).max(0.0);

    if input_group::row(node) {
        return input_group::layout(tree, measure, viewport_width, node, box_width);
    }
    // Ratio frames reserve space from their final, constrained width, never
    // their children's natural height or a parent's cross-axis stretch.
    let ratio_height = match &node.kind {
        NodeKind::View(props) => props.aspect_ratio.map(|r| r.height_for_width(box_width)),
        _ => None,
    };
    if let Some(at) = spacing {
        let height = at.ratio.map(|ratio| box_width / ratio).or(at.height);
        if let Some(height) = height {
            // A column that already decided the height wins, as below.
            let height = avail_height.filter(|_| force_height).unwrap_or(height);
            return ComputedNode::leaf(Size::new(box_width, height));
        }
    }
    if let Some(height) = ratio_height {
        let children = visible_children(tree, measure, viewport_width, node)
            .into_iter()
            .map(|id| {
                let child = layout_subtree_inner(
                    tree,
                    measure,
                    viewport_width,
                    id,
                    box_width,
                    Some(height),
                    true,
                    true,
                );
                (id, Point::new(0.0, 0.0), child)
            })
            .collect();
        return ComputedNode {
            size: Size::new(box_width, height),
            children,
            text_content_width: None,
            text_wrap_width: None,
            custom_content_offset: None,
        };
    }

    // The definite main-size budget THIS box resolves to, if any: an
    // explicit `h-*` wins outright; `h-auto` opts out of whatever the
    // parent offered; otherwise an inherited `avail_height` (this node is
    // itself a `flex-grow` target, or the root call) passes through.
    //
    // `force_height` (#341) is the one exception: the caller — only
    // `layout_column_children`'s re-resolve pass — has already decided
    // this node's final main size via its own flex algorithm, so
    // `avail_height` must win outright over `explicit` instead of the
    // other way around; everything downstream (the budget this box hands
    // its own children below) then derives from that forced size too.
    let explicit = square
        .or(geometry.height.map(|px| px as f32))
        .or_else(|| explicit_height_px(style));
    // `max-h-*` limits the height before the children are placed in it.
    let max_height = style
        .max_height
        .filter(|_| !fixed)
        .map_or(f32::INFINITY, |limit| limit as f32 * TAILWIND_UNIT_PX);
    let definite_target = if force_height {
        avail_height
    } else {
        explicit.or(if style.height_auto {
            None
        } else {
            avail_height
        })
    }
    .map(|h| h.min(max_height));

    // Older Field snapshots can retain the slot without the layout presentation.
    let responsive_width = tree
        .presentation::<mikui_runtime::view_geometry::ResponsiveRow>(node.id)
        .map(|responsive| responsive.min_width as f32)
        .or_else(|| {
            matches!(
                tree.field_slot(node.id),
                Some(mikui_runtime::FieldSlot::Field {
                    orientation: mikui_runtime::FieldOrientation::Responsive,
                    ..
                })
            )
            .then_some(448.0)
        });
    let dir = if let Some(min_width) = responsive_width {
        if inner_width >= min_width {
            Direction::Row
        } else {
            Direction::Column
        }
    } else {
        direction(
            &node.kind,
            node.resolved.at_viewport(viewport_width).as_ref(),
        )
    };
    let dir = match node.class.conversation() {
        Some(Slot::Message(_) | Slot::Marker(_)) if inner_width < 80.0 => Direction::Column,
        _ => dir,
    };
    let attachment_actions = if matches!(
        node.class.conversation(),
        Some(Slot::Attachment(_, _, AttachmentOrientation::Vertical))
    ) && node.children.iter().any(|id| {
        tree.get(*id).is_some_and(|node| {
            matches!(
                node.class.conversation(),
                Some(Slot::AttachmentMedia { .. })
            )
        })
    }) {
        node.children.iter().copied().find(|id| {
            tree.get(*id)
                .is_some_and(|node| node.class.conversation() == Some(Slot::AttachmentActions))
        })
    } else {
        None
    };
    let (mut children, mut content_height) = if geometry.equal_children {
        view_geometry::equal_children(
            tree,
            measure,
            viewport_width,
            node,
            dir,
            inner_width,
            definite_target.map(|h| (h - vertical_padding).max(0.0)),
        )
    } else {
        match dir {
            Direction::Row => {
                // An explicit `h-*` is a definite cross size for a *single*
                // wrapped line — align-items (stretch or center) resolves
                // against it instead of the content-derived line height, which
                // is what makes `items-center` on an `h-16` row actually center
                // within the full 64px band. Distributing an explicit height
                // across several wrapped lines (`align-content`) is not
                // implemented (untested by the showcase token set, which never
                // combines `h-*` with `flex-wrap`); with more than one line
                // this falls back to content-derived per-line heights.
                //
                // `force_height` (#341 round 3) is the same exception as
                // `definite_target` above, applied here too: when
                // `layout_column_children`'s re-resolve pass has already
                // decided this row-direction box's own final height (e.g. a
                // row-flex `ScrollArea.h-16` shrunk to 36px by a sibling), the
                // forced `avail_height` must win over `explicit` for the
                // row's own cross-axis stretch budget too — otherwise a
                // `flex-1` child inside it stretches against the stale 64px
                // even though the row's own box correctly shrank to 36px
                // (`definite_target`, used below for `own_height`, already
                // gets this right; only this children-facing override didn't).
                let cross_override = if force_height { avail_height } else { explicit }
                    .map(|h| (h.min(max_height) - vertical_padding).max(0.0));
                let (children, size) = layout_row_children(
                    tree,
                    measure,
                    viewport_width,
                    node,
                    inner_width,
                    cross_override,
                    (max_height - vertical_padding).max(0.0),
                );
                (children, size.height)
            }
            Direction::Column => {
                let budget = definite_target.map(|h| (h - vertical_padding).max(0.0));
                let (children, size) = layout_column_children(
                    tree,
                    measure,
                    viewport_width,
                    node,
                    inner_width,
                    budget,
                    attachment_actions,
                );
                (children, size.height)
            }
        }
    };

    if let Some(id) = attachment_actions {
        let width = natural_width(tree, measure, viewport_width, id).min(inner_width);
        let actions = layout_subtree_forced_width(tree, measure, viewport_width, id, width, None);
        let x = (inner_width - width - 4.0).max(0.0);
        children.push((id, Point::new(x, 4.0), actions));
    }

    // Fit connected controls, including wrapped controls, on the cross
    // axis. A separator spans what the controls take and does not set it.
    if is_button_group(node) {
        let vertical = dir == Direction::Column;
        let cross = children
            .iter()
            .filter(|(id, _, _)| {
                matches!(
                    tree.get(*id).map(|n| &n.kind),
                    Some(NodeKind::Button(_) | NodeKind::View(_))
                )
            })
            .map(|(id, _, child)| {
                if vertical {
                    member_width(tree, *id, child)
                } else {
                    child.size.height
                }
            })
            .fold(0.0_f32, f32::max);
        if vertical {
            if style.width.is_none() && !partial_share(style) {
                box_width = cross + horizontal_padding;
            }
        } else {
            // A height from outside, as an outer group gives, reaches the
            // controls too.
            content_height =
                definite_target.map_or(cross, |height| (height - vertical_padding).max(cross));
            if style.width.is_none() && !partial_share(style) {
                box_width = children
                    .iter()
                    .map(|(_, origin, child)| origin.x + child.size.width)
                    .fold(0.0_f32, f32::max)
                    + horizontal_padding;
            }
        }
        for (id, origin, child) in &mut children {
            if vertical {
                origin.x = 0.0;
                // An inner group keeps its own width.
                if !tree.get(*id).is_some_and(is_button_group) {
                    child.size.width = (box_width - horizontal_padding).max(0.0);
                }
            } else {
                origin.y = 0.0;
                // As in CSS, a Button with a size keeps its own height.
                let node = tree.get(*id).expect("visible child must exist");
                if !has_size(node) {
                    child.size.height =
                        content_height.min(separator_cap(node, viewport_width, measure));
                }
            }
            fill_trigger(tree, *id, child, vertical);
        }
    }

    for (_, origin, _) in children.iter_mut() {
        *origin = *origin + content_offset;
    }

    let height = definite_target
        .unwrap_or(content_height + vertical_padding)
        .max(geometry.min_height.map_or(0.0, |px| px as f32));
    let own_height = height.min(max_height);

    // A row may learn its height only here, from `min-h-*` or its equal
    // columns: its vertical separators follow. The lines of a wrapping row and
    // a button group have set theirs.
    let inner_height = (own_height - vertical_padding).max(0.0);
    let in_group = is_button_group(node);
    for (id, _, computed) in &mut children {
        let child = tree.get(*id).expect("visible child must exist");
        if dir == Direction::Column
            || style.flex_wrap
            || in_group
            || !fills_line(child, &child.resolved.at_viewport(viewport_width), measure)
        {
            continue;
        }
        let cap = separator_cap(child, viewport_width, measure);
        computed.size.height = inner_height.min(cap);
    }

    // A whole-file trigger is out of flow but needs a real layout frame
    // for focus, hit testing and accessibility, including inside scroll areas.
    if matches!(node.class.conversation(), Some(Slot::Attachment(..))) {
        for &id in &node.children {
            if tree.get(id).is_some_and(|child| {
                child.class.conversation() == Some(Slot::AttachmentTrigger)
                    && !child.resolved.at_viewport(viewport_width).hidden
            }) {
                children.push((
                    id,
                    Point::new(0.0, 0.0),
                    ComputedNode::leaf(Size::new(box_width, own_height)),
                ));
            }
        }
    }

    let size = Size::new(box_width, own_height);
    place_along(tree, viewport_width, node, size, &mut children);

    ComputedNode {
        size,
        children,
        text_content_width: None,
        text_wrap_width: None,
        custom_content_offset: custom_insets.map(|_| content_offset),
    }
}

fn is_button_group(node: &Node) -> bool {
    matches!(&node.kind, NodeKind::View(props) if props.button_group.is_some())
}

/// A View member that is no group, such as a popup around its trigger.
fn is_wrapper(tree: &AppTree, id: NodeId) -> bool {
    tree.get(id)
        .is_some_and(|node| matches!(node.kind, NodeKind::View(_)) && !is_button_group(node))
}

/// The width a member asks of a vertical group. A wrapper asks for its
/// Button's, not for all the room it was offered.
fn member_width(tree: &AppTree, id: NodeId, computed: &ComputedNode) -> f32 {
    computed
        .children
        .iter()
        .filter(|(child, _, _)| {
            is_wrapper(tree, id)
                && matches!(tree.get(*child).map(|n| &n.kind), Some(NodeKind::Button(_)))
        })
        .map(|(_, _, child)| child.size.width)
        .reduce(f32::max)
        .unwrap_or(computed.size.width)
}

/// A wrapper's Button takes the wrapper's place as a direct Button does.
fn fill_trigger(tree: &AppTree, member: NodeId, computed: &mut ComputedNode, vertical: bool) {
    if !is_wrapper(tree, member) {
        return;
    }
    let size = computed.size;
    for (id, origin, child) in &mut computed.children {
        let Some(node) = tree.get(*id) else { continue };
        if !matches!(node.kind, NodeKind::Button(_)) {
            continue;
        }
        if vertical {
            origin.x = 0.0;
            child.size.width = size.width;
        } else if !has_size(node) {
            child.size.height = size.height;
        }
    }
}

fn has_size(node: &Node) -> bool {
    matches!(&node.kind, NodeKind::Button(button)
        if button.details.as_ref().is_some_and(|details| details.size.is_some()))
}

/// Place the [`geometry::Along`] children against the parent's finished box,
/// those [`geometry::OnTop`] last. [`flatten`] mirrors them right to left.
/// Such a child has no content of its own.
fn place_along(
    tree: &AppTree,
    viewport_width: f32,
    node: &Node,
    size: Size,
    children: &mut Vec<(NodeId, Point, ComputedNode)>,
) {
    let on_top = |id| {
        tree.presentation::<geometry::OnTop>(id)
            .is_some_and(|top| top.0)
    };
    let mut placed: Vec<_> = node
        .children
        .iter()
        .filter_map(|&id| {
            let along = *tree.presentation::<geometry::Along>(id)?;
            let child = tree.get(id)?;
            (is_out_of_flow(tree, id) && !tree.is_node_hidden_at(child, viewport_width))
                .then_some((id, along))
        })
        .collect();
    placed.sort_by_key(|&(id, _)| on_top(id));
    for (id, along) in placed {
        let (at, box_size) = if along.vertical {
            let (start, length) = along.extent(size.height);
            (
                Point::new(
                    (size.width - along.across) / 2.,
                    size.height - start - length,
                ),
                Size::new(along.across, length),
            )
        } else {
            let (start, length) = along.extent(size.width);
            (
                Point::new(start, (size.height - along.across) / 2.),
                Size::new(length, along.across),
            )
        };
        children.push((id, at, ComputedNode::leaf(box_size)));
    }
}

/// #274 review round 3: a `Table`'s own layout pass — the one node kind
/// `layout_container` can no longer handle unmodified. Every other
/// container lays each child out independently; a `Table`'s columns can't
/// work that way, because `layout_row_children` (what every `TableRow`
/// used to go through, same as any other Row-direction box) resolves each
/// row's own children purely from that row's own content, with no
/// knowledge of any sibling row. Two matching rows that use the *exact*
/// same column classes (`flex-1`, or a shared `w-*`) still land on
/// different column widths the moment the table has to grow or shrink,
/// because growth/shrink is distributed from each row's own basis and
/// min-content floor, and those differ whenever the rows' own cell content
/// differs — reproduced directly against this crate's own `FakeMeasure`
/// (`flex-1` cells on a 600px table: `Name`/`Status` header row left the
/// second column at x=292; `Ada Lovelace`/`Active` body row left it at
/// x=324) and confirmed as the review's own P1 finding.
///
/// This is not a per-backend concern to patch around (`mikui-graphics`'s
/// walker and `mikui-web`'s DOM renderer both just read whatever rect this
/// crate hands back) and not a new bespoke table-layout algorithm either
/// (issue #274's AC #2) — it reuses this module's own `natural_width`,
/// `min_content_width`, and `distribute_main_axis`, exactly as
/// `layout_row_children` does, just run *once per column, across every
/// row* instead of once per row. Negotiating this centrally is the only
/// way to satisfy both of F1's existing growth/shrink primitives *and*
/// the cross-row consistency a real `<table>` element's own native
/// column-sync layout algorithm gives for free (which is also why
/// `mikui-web`'s real `<table>`/`<td>` DOM output never needed this fix —
/// only the two backends without a native table layout algorithm did).
///
/// `TableSection`/`TableRow` stay laid out as plain vertical stacks here —
/// neither carries flex/grow/shrink classes in any current fixture or
/// test, so this intentionally doesn't replicate `layout_column_children`'s
/// full generality (margin, `mt-auto`, `items-center`, …) for them; only
/// each row's own *cells* need the column-width negotiation this function
/// adds. A `TableCell`'s own interior content still lays out through the
/// ordinary generic path once its column width is decided — only the
/// width each cell is forced to is table-specific.
struct TableRowInfo {
    id: NodeId,
    /// Each visible cell with its first column and its number of columns.
    cells: Vec<(NodeId, usize, usize)>,
}

impl TableRowInfo {
    /// The cell that takes column `j` and no other.
    fn single(&self, j: usize) -> Option<NodeId> {
        let found = self
            .cells
            .iter()
            .find(|&&(_, first, span)| first == j && span == 1);
        found.map(|&(cell, ..)| cell)
    }
}

/// The cells over several columns, those over the fewest first, which is the
/// order a browser gives them their width in.
fn spanning_cells(section_rows: &[(NodeId, Vec<TableRowInfo>)]) -> Vec<(NodeId, usize, usize)> {
    let rows = section_rows.iter().flat_map(|(_, rows)| rows);
    let mut cells: Vec<_> = rows
        .flat_map(|row| &row.cells)
        .filter(|&&(.., span)| span > 1)
        .copied()
        .collect();
    cells.sort_by_key(|&(.., span)| span);
    cells
}

/// Every row's cells, plus each column's negotiated *inputs* — basis
/// (natural width), grow flag, and max-width ceiling — aggregated once
/// across every row. Shared by [`layout_table`] (which also runs
/// [`distribute_main_axis`] against this to get final widths) and
/// [`table_natural_width`]/[`table_min_content_width`] (which only need
/// the *unconstrained* total, no `distribute_main_axis` call at all) —
/// #274 review round 4's P1: those two intrinsic-size queries used to run
/// through the generic container formula (widest single *row*, since a
/// `TableRow`'s own natural width is a plain sum of its own cells) while
/// final layout summed the widest *column* across every row — two
/// different numbers whenever a row's wide cell and another row's wide
/// cell don't share a column index, so an ancestor could hand this table
/// less room than its own columns actually need and the rendered columns
/// would overlap whatever sits next to it. Building both queries from
/// this same per-column aggregation is what keeps them equal by
/// construction instead of by two formulas happening to agree.
///
/// `sec_pad_x`/`row_pad_x` are also aggregated as a *max* across every
/// section/row (#274 review round 4's P2): column widths are negotiated
/// once, against one shared budget, so that budget must already have
/// enough padding subtracted out for the most-padded row/section, the
/// same reasoning `col_gap` (below) already uses for its own max-across-
/// rows aggregation — a less-padded row just ends up with a little
/// unused space on its own side rather than any row's columns
/// overflowing the table's own box.
struct TableColumnPlan {
    section_rows: Vec<(NodeId, Vec<TableRowInfo>)>,
    /// Shown under the sections, and part of no column.
    caption: Option<NodeId>,
    max_cols: usize,
    col_gap: f32,
    sec_pad_x: f32,
    row_pad_x: f32,
    basis: Vec<f32>,
    grow: Vec<bool>,
    ceiling: Vec<f32>,
    /// `Some` when the columns follow a browser's automatic table layout:
    /// no cell is `flex-1` or `max-w-*`. `basis` is then each column's
    /// written width, or its content on one line.
    automatic: Option<Vec<AutomaticColumn>>,
}

#[derive(Clone, Copy, Default)]
struct AutomaticColumn {
    /// The widest `w-*` among the column's cells.
    written: Option<f32>,
    /// The widest of its `shrink-0` cells, which neither wrap nor give up a
    /// written width.
    unshrunk: f32,
    /// Its narrowest, where the plan already had to find it.
    narrowest: Option<f32>,
}

fn table_column_plan(
    tree: &AppTree,
    measure: &dyn LeafMeasure,
    viewport_width: f32,
    node: &Node,
) -> TableColumnPlan {
    let mut sections = visible_children(tree, measure, viewport_width, node);
    let caption = sections.iter().copied().find(|&id| is_caption(tree, id));
    sections.retain(|&id| !is_caption(tree, id));
    // A character grid has no room for it.
    let caption = caption.filter(|_| !measure.is_character_grid());
    let section_rows: Vec<(NodeId, Vec<TableRowInfo>)> = sections
        .iter()
        .map(|&sec_id| {
            let sec_node = tree.get(sec_id).expect("visible section must exist");
            let rows = visible_children(tree, measure, viewport_width, sec_node)
                .into_iter()
                .map(|row_id| {
                    let row_node = tree.get(row_id).expect("visible row must exist");
                    let cells = visible_children(tree, measure, viewport_width, row_node);
                    let cells = mikui_runtime::table_row_columns(tree, &cells).collect();
                    TableRowInfo { id: row_id, cells }
                })
                .collect();
            (sec_id, rows)
        })
        .collect();

    let all_rows: Vec<&TableRowInfo> = section_rows
        .iter()
        .flat_map(|(_, rows)| rows.iter())
        .collect();

    let max_cols = all_rows
        .iter()
        .filter_map(|r| r.cells.last())
        .map(|&(_, first, span)| first + span)
        .max()
        .unwrap_or(0);

    // Every row shares one column-width table, so it only makes sense to
    // negotiate one shared gap too — the max across rows errs toward more
    // breathing room rather than silently clipping a wider row's own gap.
    let col_gap = all_rows
        .iter()
        .map(|r| {
            let row = tree.get(r.id).expect("row must exist");
            gap_px(&row.resolved.at_viewport(viewport_width), Direction::Row)
        })
        .fold(0.0_f32, f32::max);

    let sec_pad_x = sections
        .iter()
        .map(|&sec_id| padding_x_px(&tree.get(sec_id).expect("section must exist").resolved))
        .fold(0.0_f32, f32::max);
    let row_pad_x = all_rows
        .iter()
        .map(|r| padding_x_px(&tree.get(r.id).expect("row must exist").resolved))
        .fold(0.0_f32, f32::max);

    let follows_browser = !measure.is_character_grid()
        && all_rows
            .iter()
            .flat_map(|r| &r.cells)
            .all(|&(cell, ..)| leaves_width_to_the_table(tree, cell));
    for &(section, ref rows) in &section_rows {
        for row in rows {
            // A cell's own default beats a `whitespace-normal` above it.
            let nowrap = follows_browser
                || inherited_nowrap(tree, viewport_width, [row.id, section, node.id]) == Some(true);
            for &(cell, ..) in &row.cells {
                let above = Some([row.id, section, node.id]);
                table_box::note_cell(tree, measure, viewport_width, cell, nowrap, above);
            }
        }
    }
    if follows_browser {
        let (basis, columns) = automatic_columns(
            tree,
            measure,
            viewport_width,
            &section_rows,
            max_cols,
            col_gap,
        );
        return TableColumnPlan {
            section_rows,
            caption,
            max_cols,
            col_gap,
            sec_pad_x,
            row_pad_x,
            basis,
            grow: vec![false; max_cols],
            ceiling: vec![f32::INFINITY; max_cols],
            automatic: Some(columns),
        };
    }

    let mut basis = vec![0.0_f32; max_cols];
    let mut grow = vec![false; max_cols];
    let mut ceiling = vec![f32::INFINITY; max_cols];
    // A cell over several columns asks for nothing here.
    for row in &all_rows {
        for &(cell_id, j, span) in &row.cells {
            if span > 1 {
                continue;
            }
            let w = natural_width(tree, measure, viewport_width, cell_id);
            basis[j] = basis[j].max(w);
            let cell_style = &tree.get(cell_id).expect("cell must exist").resolved;
            grow[j] |= cell_style.flex_grow;
            if let Some(m) = max_width_px(cell_style) {
                ceiling[j] = ceiling[j].min(m);
            }
        }
    }
    // #274 review round 5: `distribute_main_axis` only ever consults
    // `ceiling` while handing out *extra* free space to growers — it
    // never re-examines a column's starting `basis` against its own
    // ceiling. A column whose widest cell sets an explicit `w-*` (basis)
    // while another row's *same* column sets a tighter `max-w-*`
    // (ceiling) therefore kept its raw, unclamped basis as the column's
    // resolved width — e.g. `w-20` (basis 80) next to `max-w-10`
    // (ceiling 40) resolved the whole column at 80, which the `max-w-10`
    // cell then had to silently re-clamp back down to 40 for *itself*
    // inside `layout_container`'s own `force_width` path, desyncing that
    // one cell's rendered box from the column width every other cell (and
    // `row_width`'s own accounting) used. Clamping `basis` to `ceiling`
    // here — once, for every consumer (`layout_table`, `table_natural_width`,
    // `table_min_content_width` alike) — means the column's resolved width
    // can never conflict with a narrower `max-w-*` cell to begin with.
    //
    // #274 review round 6 found that clamp alone went too far for a
    // `shrink-0` cell. Round 7 found it's not just `shrink-0`: *any*
    // cell's own `min_content_width` — not just an explicitly-`shrink-0`
    // one's full basis — is a floor the column can't be forced below
    // either, since ordinary unbreakable text (no spaces to wrap on) has
    // exactly the same "can't shrink past this" contract `shrink-0` makes
    // explicit, just without the class. A `max-w-10` cell's 40px ceiling
    // in one row must not drag a *different* row's plain (non-`shrink-0`)
    // 80px-of-unbreakable-text cell in the same column down to 40, which
    // would overflow that text straight into the next column despite
    // `layout_table`'s own box-model accounting staying internally
    // consistent (cell forced to 40, next column starting at x=40 — the
    // overlap is the *unwrapped text* spilling past its own forced-narrow
    // box, not a bookkeeping error). `column_content_floor` is a full
    // recursive subtree walk per cell, so only pay for it where a
    // conflict can actually exist — a column whose ceiling already
    // covers its own basis has nothing to widen.
    for j in 0..max_cols {
        if ceiling[j] >= basis[j] {
            continue;
        }
        let floor = column_content_floor(tree, measure, viewport_width, &section_rows, j);
        basis[j] = basis[j].min(ceiling[j].max(floor));
    }

    TableColumnPlan {
        section_rows,
        caption,
        max_cols,
        col_gap,
        sec_pad_x,
        row_pad_x,
        basis,
        grow,
        ceiling,
        automatic: None,
    }
}

fn is_caption(tree: &AppTree, id: NodeId) -> bool {
    tree.get(id)
        .is_some_and(|node| matches!(node.kind, NodeKind::TableCaption(_)))
}

fn leaves_width_to_the_table(tree: &AppTree, cell: NodeId) -> bool {
    let style = &tree.get(cell).expect("cell must exist").resolved;
    !style.flex_grow && max_width_px(style).is_none()
}

/// The nearest `whitespace-*` among `above`, from the row up.
fn inherited_nowrap(tree: &AppTree, viewport_width: f32, above: [NodeId; 3]) -> Option<bool> {
    above.into_iter().find_map(|id| {
        tree.get(id)?
            .resolved
            .at_viewport(viewport_width)
            .whitespace_nowrap
    })
}

/// Every column's preferred width, and what [`automatic_widths`] needs.
fn automatic_columns(
    tree: &AppTree,
    measure: &dyn LeafMeasure,
    viewport_width: f32,
    section_rows: &[(NodeId, Vec<TableRowInfo>)],
    max_cols: usize,
    col_gap: f32,
) -> (Vec<f32>, Vec<AutomaticColumn>) {
    let mut content = vec![0.0_f32; max_cols];
    let mut columns = vec![AutomaticColumn::default(); max_cols];
    for row in section_rows.iter().flat_map(|(_, rows)| rows) {
        for &(cell_id, j, span) in &row.cells {
            if span > 1 {
                continue;
            }
            let node = tree.get(cell_id).expect("cell must exist");
            let style = node.resolved.at_viewport(viewport_width);
            let width = box_natural_width(tree, measure, viewport_width, node);
            content[j] = content[j].max(width);
            let written = explicit_width_px(&style);
            if style.shrink_0 {
                columns[j].unshrunk = columns[j].unshrunk.max(width).max(written.unwrap_or(0.0));
            }
            if let Some(w) = written {
                columns[j].written = Some(columns[j].written.map_or(w, |old| old.max(w)));
            }
        }
    }
    let mut basis: Vec<f32> = (0..max_cols)
        .map(|j| match columns[j].written {
            None => content[j],
            Some(w) if w >= content[j] => w,
            // A written width is never below the column's narrowest.
            Some(w) => {
                let narrowest =
                    automatic_narrowest(tree, measure, viewport_width, section_rows, j, columns[j]);
                columns[j].narrowest = Some(narrowest);
                w.max(narrowest)
            }
        })
        .collect();
    for (cell_id, first, span) in spanning_cells(section_rows) {
        let node = tree.get(cell_id).expect("cell must exist");
        let written = explicit_width_px(&node.resolved.at_viewport(viewport_width));
        let width = box_natural_width(tree, measure, viewport_width, node);
        let asked = width.max(written.unwrap_or(0.0)) - col_gap * (span - 1) as f32;
        let range = first..first + span;
        if asked > basis[range.clone()].iter().sum() {
            let shares = shared_widths(&basis[range.clone()], &columns[range.clone()], asked);
            for (width, share) in basis[range].iter_mut().zip(shares) {
                *width = width.max(share);
            }
        }
    }
    (basis, columns)
}

/// The narrowest a column gets: its longest unbreakable content and padding,
/// whatever width its cells write, and no less than its `shrink-0` cells.
fn automatic_narrowest(
    tree: &AppTree,
    measure: &dyn LeafMeasure,
    viewport_width: f32,
    section_rows: &[(NodeId, Vec<TableRowInfo>)],
    j: usize,
    column: AutomaticColumn,
) -> f32 {
    column.narrowest.unwrap_or_else(|| {
        section_rows
            .iter()
            .flat_map(|(_, rows)| rows)
            .filter_map(|row| row.single(j))
            .map(|cell_id| tree.get(cell_id).expect("cell must exist"))
            .filter(|node| !node.resolved.at_viewport(viewport_width).shrink_0)
            .map(|node| box_min_content_width(tree, measure, viewport_width, node))
            .fold(column.unshrunk, f32::max)
    })
}

/// A browser's column widths for `available` pixels of cells.
fn automatic_widths(
    tree: &AppTree,
    measure: &dyn LeafMeasure,
    viewport_width: f32,
    plan: &TableColumnPlan,
    columns: &[AutomaticColumn],
    available: f32,
) -> Vec<f32> {
    let preferred = &plan.basis;
    if available >= preferred.iter().sum() {
        return shared_widths(preferred, columns, available);
    }
    let narrowest = table_column_floor(tree, measure, viewport_width, plan);
    between_widths(&narrowest, preferred, columns, available)
}

/// The widths where `available` is no less than the preferred ones: written
/// columns keep theirs and the others share the rest, unless every column is
/// written.
fn shared_widths(preferred: &[f32], columns: &[AutomaticColumn], available: f32) -> Vec<f32> {
    let total: f32 = preferred.iter().sum();
    let all_written = columns.iter().all(|c| c.written.is_some());
    let shares = |c: &AutomaticColumn| all_written || c.written.is_none();
    let sharing: Vec<usize> = (0..columns.len())
        .filter(|&j| shares(&columns[j]))
        .collect();
    let weight: f32 = sharing.iter().map(|&j| preferred[j]).sum();
    let rest = available - (total - weight);
    let mut widths = preferred.to_vec();
    for &j in &sharing {
        widths[j] = if weight > 0.0 {
            rest * preferred[j] / weight
        } else {
            rest / sharing.len() as f32
        };
    }
    widths
}

/// The widths where `available` is less than the preferred ones.
fn between_widths(
    narrowest: &[f32],
    preferred: &[f32],
    columns: &[AutomaticColumn],
    available: f32,
) -> Vec<f32> {
    let total: f32 = preferred.iter().sum();
    let least: f32 = narrowest.iter().sum();
    if available <= least {
        return narrowest.to_vec();
    }
    // The written columns reach their width first, then the others grow.
    let first: Vec<f32> = (0..columns.len())
        .map(|j| {
            if columns[j].written.is_some() {
                preferred[j]
            } else {
                narrowest[j]
            }
        })
        .collect();
    let middle: f32 = first.iter().sum();
    let (from, to, from_total, to_total) = if available >= middle {
        (&first[..], preferred, middle, total)
    } else {
        (narrowest, &first[..], least, middle)
    };
    // `from_total <= available < to_total`, so the divisor is positive.
    let share = (available - from_total) / (to_total - from_total);
    from.iter()
        .zip(to)
        .map(|(&from, &to)| from + (to - from) * share)
        .collect()
}

/// One column's shrink floor (#274 review round 4's P2): a cell's own
/// `min_content_width`, *unless* it's `shrink-0` (#374), in which case it
/// must never shrink below its own basis at all — the same distinction
/// `layout_row_children`'s `line_min` computation already draws for an
/// ordinary row's children, just aggregated as a column's own max across
/// every row the cell could appear in, same as `basis`/`ceiling` above.
/// Factored out to one column at a time (#274 review round 7) so
/// `table_column_plan`'s own basis-vs-ceiling conflict check below can
/// pay for this (a full recursive subtree walk per cell, same "not worth
/// it otherwise" discipline `layout_row_children` already follows) only
/// for a column that actually has a conflict, while `table_column_floor`
/// below still walks every column unconditionally for its own caller
/// (`resolve_table_column_widths`, once a table is actually shrinking).
fn column_content_floor(
    tree: &AppTree,
    measure: &dyn LeafMeasure,
    viewport_width: f32,
    section_rows: &[(NodeId, Vec<TableRowInfo>)],
    j: usize,
) -> f32 {
    section_rows
        .iter()
        .flat_map(|(_, rows)| rows.iter())
        .filter_map(|row| row.single(j))
        .map(|cell_id| {
            let cell_style = &tree.get(cell_id).expect("cell must exist").resolved;
            if cell_style.shrink_0 {
                natural_width(tree, measure, viewport_width, cell_id)
            } else {
                min_content_width(tree, measure, viewport_width, cell_id)
            }
        })
        .fold(0.0_f32, f32::max)
}

/// Every column's shrink floor — see [`column_content_floor`]'s own doc.
/// Only called once a table is actually shrinking (`layout_row_children`'s
/// own discipline: `min_content_width` is a full recursive subtree walk,
/// not worth paying for otherwise).
fn table_column_floor(
    tree: &AppTree,
    measure: &dyn LeafMeasure,
    viewport_width: f32,
    plan: &TableColumnPlan,
) -> Vec<f32> {
    let rows = &plan.section_rows;
    let mut floor: Vec<f32> = (0..plan.max_cols)
        .map(|j| match &plan.automatic {
            Some(columns) => {
                automatic_narrowest(tree, measure, viewport_width, rows, j, columns[j])
            }
            None => column_content_floor(tree, measure, viewport_width, rows, j),
        })
        .collect();
    let Some(columns) = &plan.automatic else {
        return floor;
    };
    for (cell_id, first, span) in spanning_cells(rows) {
        let node = tree.get(cell_id).expect("cell must exist");
        let style = node.resolved.at_viewport(viewport_width);
        let narrowest = if style.shrink_0 {
            let width = box_natural_width(tree, measure, viewport_width, node);
            width.max(explicit_width_px(&style).unwrap_or(0.0))
        } else {
            box_min_content_width(tree, measure, viewport_width, node)
        };
        let asked = narrowest - plan.col_gap * (span - 1) as f32;
        let range = first..first + span;
        if asked > floor[range.clone()].iter().sum() {
            let preferred = &plan.basis[range.clone()];
            let shares = if asked >= preferred.iter().sum() {
                shared_widths(preferred, &columns[range.clone()], asked)
            } else {
                between_widths(
                    &floor[range.clone()],
                    preferred,
                    &columns[range.clone()],
                    asked,
                )
            };
            for (width, share) in floor[range].iter_mut().zip(shares) {
                *width = width.max(share);
            }
        }
    }
    floor
}

/// Resolves a `Table`'s own outer box width down to the per-column
/// negotiation budget — shared by [`layout_table`] and the public
/// [`table_column_widths`] below, so the two entry points can never
/// disagree about the box-model math in between (padding, max-width
/// clamp) the way two independently-written copies of it eventually
/// would. `force_width`/`avail_width` carry exactly the same meaning
/// [`layout_table`]'s own parameters of the same name do: `force_width:
/// true` means an ancestor is dictating this table's box width outright
/// (its own `w-*` class, if any, is overridden); `false` means
/// `avail_width` is only a fallback for a table with no `w-*` of its
/// own. A `max-w-*` class still clamps the result either way.
fn table_box_and_budget(
    tree: &AppTree,
    measure: &dyn LeafMeasure,
    viewport_width: f32,
    node: &Node,
    avail_width: f32,
    force_width: bool,
) -> (f32, TableColumnPlan, f32) {
    let style = &node.resolved;
    let pad_x = padding_x_px(style);
    // A square View is a cell of exactly its side, as a square control is.
    let square = square_side(tree, node, viewport_width);
    let mut box_width = if let Some(side) = square {
        side
    } else if force_width {
        avail_width.max(0.0)
    } else {
        explicit_width_px(style).unwrap_or_else(|| avail_width.max(0.0))
    };
    if let Some(max) = max_width_px(style) {
        box_width = box_width.min(max);
    }
    let inner_width = (box_width - pad_x * 2.0).max(0.0);

    let plan = table_column_plan(tree, measure, viewport_width, node);
    // #274 review round 4's P2: the budget columns are negotiated against
    // must already have room for the most-padded section/row carved out
    // of it — `plan.sec_pad_x`/`plan.row_pad_x` are a max across every
    // section/row, same conservative aggregation `plan.col_gap` already
    // uses, so no row's own padding is ever double-counted (once here,
    // implicitly again were a per-row budget used instead).
    //
    // #274 review round 5: that same shared `plan.sec_pad_x`/`row_pad_x`
    // must also be what *placement* insets every section/row's own cells
    // by below, not each section's/row's own actual padding — negotiating
    // columns against the conservative (max-across-rows) padding but then
    // starting a less-padded row's cursor from its own smaller inset
    // handed that row "free" extra space the negotiation never accounted
    // for, shifting its columns relative to every other row's (e.g. a
    // lone `px-4` row's second column landing 16px to the right of every
    // other row's). Same reasoning already applied to `col_gap` above.
    let budget = (inner_width - plan.sec_pad_x * 2.0 - plan.row_pad_x * 2.0).max(0.0);
    (box_width, plan, budget)
}

/// Final per-column pixel widths for the `Table` at `table_id`, given its
/// own already-resolved outer box width (#274 review round 8's "route
/// column width distribution for ALL backends through the shared layout
/// engine" decision — see the "Column sizing across backends" heading in
/// PR #667 for the full design). `mikui-graphics` never calls this directly —
/// it gets the same numbers for free out of [`crate::compute_layout`]'s
/// own `layout_table` arm, which now calls `table_box_and_budget`
/// internally too, so the two can't disagree by construction. `mkui-web`/
/// `mkui-console` have no nested-box layout pass of their own to read a
/// `TableCell`'s already-computed rect out of — they call this directly
/// instead, each with their own [`LeafMeasure`] (a DOM text-measurement
/// heuristic / terminal character counting) and their own notion of what
/// a "pixel" even means (a real device pixel / one terminal column).
///
/// `available_width` is this table's own outer box width, already
/// decided by the caller the way an ancestor flex container would decide
/// it for any other child (equivalent to `layout_table`'s own
/// `force_width: true` case) — this function never grows/shrinks the
/// *table's own* box, only negotiates its columns inside whatever box
/// it's given. A `Table`'s own explicit `max-w-*` class, if any, still
/// clamps `available_width` exactly the way `layout_table` itself
/// would.
///
/// Returns an empty `Vec` if `table_id` doesn't name a live `Table` node,
/// or the table has no columns at all.
pub fn table_column_widths(
    tree: &AppTree,
    measure: &dyn LeafMeasure,
    viewport_width: f32,
    table_id: NodeId,
    available_width: f32,
) -> Vec<f32> {
    let _pass = PassGuard::new();
    let Some(node) = tree.get(table_id) else {
        return Vec::new();
    };
    if !matches!(node.kind, NodeKind::Table(_)) {
        return Vec::new();
    }
    let (_, plan, budget) =
        table_box_and_budget(tree, measure, viewport_width, node, available_width, true);
    resolve_table_column_widths(tree, measure, viewport_width, &plan, budget)
}

/// Lay out one visible cell at its negotiated [column width](table_column_widths).
/// Rects are relative to the cell. This uses the same forced-width placement
/// as a full table, including local max-width and inner padding constraints.
pub fn table_cell_layout(
    tree: &AppTree,
    measure: &dyn LeafMeasure,
    viewport_width: f32,
    cell_id: NodeId,
    column_width: f32,
) -> LayoutResult {
    let _pass = PassGuard::new();
    let mut result = LayoutResult::default();
    if matches!(
        tree.get(cell_id).map(|n| &n.kind),
        Some(NodeKind::TableCell(_))
    ) {
        note_lone_cell(tree, measure, viewport_width, cell_id);
        let cell =
            layout_subtree_forced_width(tree, measure, viewport_width, cell_id, column_width, None);
        flatten(
            tree,
            cell_id,
            &cell,
            Point::ZERO,
            tree.direction(cell_id) == mikui_runtime::Direction::Rtl,
            &mut result,
        );
    }
    result
}

/// [`table_box::note_cell`] for a cell laid out without its table's plan.
fn note_lone_cell(tree: &AppTree, measure: &dyn LeafMeasure, viewport_width: f32, cell: NodeId) {
    if measure.is_character_grid() {
        return;
    }
    let parent = |id: NodeId| tree.get(id).and_then(|node| node.parent);
    let above = parent(cell).and_then(|row| {
        let section = parent(row)?;
        Some([row, section, parent(section)?])
    });
    let follows_browser = above.is_none_or(|[_, _, table]| {
        let children = |id: NodeId| tree.get(id).map_or(&[][..], |node| &node.children[..]);
        children(table)
            .iter()
            .filter(|&&section| !is_caption(tree, section))
            .flat_map(|&section| children(section))
            .flat_map(|&row| children(row))
            .all(|&cell| leaves_width_to_the_table(tree, cell))
    });
    let nowrap = follows_browser
        || above.and_then(|above| inherited_nowrap(tree, viewport_width, above)) == Some(true);
    table_box::note_cell(tree, measure, viewport_width, cell, nowrap, above);
}

/// Resolves the `Table` at `table_id`'s own outer box width — the step
/// [`table_column_widths`]'s own doc says its caller must already have
/// done before calling it, and the step `mkui-console`'s round-8 fix
/// (#274 review round 9) skipped, passing its ambient terminal budget
/// straight through as if it were already this value. A `w-20` table on
/// an 80-column terminal negotiated its columns against the full 80
/// columns instead of 20, because nothing upstream of
/// `table_column_widths` ever consulted the table's own `w-*` class.
///
/// `offered` is however much outer space an ancestor is offering this
/// table, the same number a real flex container would shrink/grow a
/// child's basis against — `Some` when the caller knows one (every
/// width-aware caller does), `None` for a caller with no notion of
/// outer space at all (`mkui-console`'s legacy, width-unaware
/// [`crate` consumer calling through `walk_tree`], degrading to this
/// table's own intrinsic/shrink-to-fit width instead). Unlike
/// [`table_column_widths`]'s own `force_width: true` contract, `Some`
/// here still honors the table's own explicit `w-*` class — clamped to
/// `offered` so a wider-than-available explicit width still degrades
/// sensibly rather than overflowing whatever physical budget `offered`
/// represents (issue #274's AC #3).
///
/// Returns `0.0` if `table_id` doesn't name a live `Table` node.
pub fn table_outer_width(
    tree: &AppTree,
    measure: &dyn LeafMeasure,
    viewport_width: f32,
    table_id: NodeId,
    offered: Option<f32>,
) -> f32 {
    let _pass = PassGuard::new();
    let Some(node) = tree.get(table_id) else {
        return 0.0;
    };
    if !matches!(node.kind, NodeKind::Table(_)) {
        return 0.0;
    }
    match offered {
        None => table_natural_width(tree, measure, viewport_width, node),
        Some(offered) => {
            let style = &node.resolved;
            let mut width = explicit_width_px(style)
                .map(|w| w.min(offered))
                .unwrap_or_else(|| offered.max(0.0));
            if let Some(max) = max_width_px(style) {
                width = width.min(max);
            }
            width
        }
    }
}

/// The column widths [`layout_table`] would settle on, given `budget`
/// pixels to distribute (already the table's own content width *minus*
/// `plan`'s aggregated section/row padding — the caller's job, since
/// [`table_natural_width`] and [`layout_table`] derive `budget`
/// differently: the former has no `avail_width` to shrink against at
/// all, so it always resolves at `free == 0`, every column exactly at
/// its own basis).
fn resolve_table_column_widths(
    tree: &AppTree,
    measure: &dyn LeafMeasure,
    viewport_width: f32,
    plan: &TableColumnPlan,
    budget: f32,
) -> Vec<f32> {
    if plan.max_cols == 0 {
        return Vec::new();
    }

    let gaps_total = plan.col_gap * plan.max_cols.saturating_sub(1) as f32;
    if let Some(columns) = &plan.automatic {
        let available = (budget - gaps_total).max(0.0);
        return automatic_widths(tree, measure, viewport_width, plan, columns, available);
    }
    let free = budget - plan.basis.iter().sum::<f32>() - gaps_total;

    let floor = if free < 0.0 {
        table_column_floor(tree, measure, viewport_width, plan)
    } else {
        vec![0.0_f32; plan.max_cols]
    };

    let all_rows: Vec<&TableRowInfo> = plan
        .section_rows
        .iter()
        .flat_map(|(_, rows)| rows.iter())
        .collect();

    // One synthetic `ChildPlan` per column: `id` is never read by
    // `distribute_main_axis` itself, so any real cell id in that column
    // is a safe placeholder. Every column is `is_view` (a `TableCell` is
    // always a container, see `is_container`), so every column is
    // eligible to shrink, matching a real row's own cells — the actual
    // shrink *floor* each column gets is `floor` above, not this flag.
    let col_plans: Vec<ChildPlan> = (0..plan.max_cols)
        .map(|j| {
            // A column may have no cell of its own, only part of a wider one.
            let placeholder = all_rows
                .iter()
                .find_map(|r| r.cells.first())
                .map(|&(cell, ..)| cell)
                .expect("a table with columns has a cell");
            ChildPlan {
                id: placeholder,
                is_view: true,
                allotted: false,
                shrink_to_zero: false,
                shrink_0: false,
                grow: u16::from(plan.grow[j]),
                mt_auto: false,
                mx_auto: false,
            }
        })
        .collect();

    let mut widths = plan.basis.clone();
    distribute_main_axis(&col_plans, &mut widths, &floor, &plan.ceiling, free);
    widths
}

/// A `Table`'s intrinsic (shrink-to-fit) width — see [`TableColumnPlan`]'s
/// own doc for why this must stay derived from the exact same per-column
/// aggregation [`layout_table`] negotiates from, not the generic
/// container formula every other container arm uses.
fn table_natural_width(
    tree: &AppTree,
    measure: &dyn LeafMeasure,
    viewport_width: f32,
    node: &Node,
) -> f32 {
    let style = &node.resolved;
    if let Some(w) = explicit_width_px(style) {
        return match max_width_px(style) {
            Some(max) => w.min(max),
            None => w,
        };
    }
    let pad_x = padding_x_px(style);
    let plan = table_column_plan(tree, measure, viewport_width, node);
    let gaps_total = plan.col_gap * plan.max_cols.saturating_sub(1) as f32;
    let mut width = pad_x * 2.0
        + plan.sec_pad_x * 2.0
        + plan.row_pad_x * 2.0
        + plan.basis.iter().sum::<f32>()
        + gaps_total;
    if let Some(max) = max_width_px(style) {
        width = width.min(max);
    }
    width
}

/// A `Table`'s min-content (narrowest-without-dropping-below-any-column's-
/// own-floor) width — the shrink-floor analogue of [`table_natural_width`],
/// same reason.
fn table_min_content_width(
    tree: &AppTree,
    measure: &dyn LeafMeasure,
    viewport_width: f32,
    node: &Node,
) -> f32 {
    let style = &node.resolved;
    let pad_x = padding_x_px(style);
    let plan = table_column_plan(tree, measure, viewport_width, node);
    let floor = table_column_floor(tree, measure, viewport_width, &plan);
    let gaps_total = plan.col_gap * plan.max_cols.saturating_sub(1) as f32;
    pad_x * 2.0
        + plan.sec_pad_x * 2.0
        + plan.row_pad_x * 2.0
        + floor.iter().sum::<f32>()
        + gaps_total
}

#[allow(clippy::too_many_arguments)] // same shape, and same reason, as `layout_container`'s matching allow right above.
fn layout_table(
    tree: &AppTree,
    measure: &dyn LeafMeasure,
    viewport_width: f32,
    node: &Node,
    avail_width: f32,
    avail_height: Option<f32>,
    force_width: bool,
    force_height: bool,
) -> ComputedNode {
    let style = &node.resolved;
    let pad_x = padding_x_px(style);
    let pad_y = padding_y_px(style);

    let (box_width, plan, budget) = table_box_and_budget(
        tree,
        measure,
        viewport_width,
        node,
        avail_width,
        force_width,
    );
    let explicit = explicit_height_px(style);
    let definite_target = if force_height {
        avail_height
    } else {
        explicit.or(if style.height_auto {
            None
        } else {
            avail_height
        })
    };

    let col_widths = resolve_table_column_widths(tree, measure, viewport_width, &plan, budget);
    let col_gap = plan.col_gap;
    if plan.automatic.is_none() && !measure.is_character_grid() {
        let rows = plan.section_rows.iter().flat_map(|(_, rows)| rows);
        for &(cell, ..) in rows.flat_map(|row| &row.cells) {
            table_box::note_held_width(tree, cell);
        }
    }

    // A browser's table is wider than its box rather than narrower than its
    // columns.
    let mut box_width = box_width;
    if plan.automatic.is_some() {
        let needed = col_widths.iter().sum::<f32>()
            + col_gap * col_widths.len().saturating_sub(1) as f32
            + (pad_x + plan.sec_pad_x + plan.row_pad_x) * 2.0;
        if needed > box_width + WIDTH_RECOVERY_EPSILON_PX {
            box_width = needed;
        }
    }
    let inner_width = (box_width - pad_x * 2.0).max(0.0);

    let mut children: Vec<(NodeId, Point, ComputedNode)> =
        Vec::with_capacity(plan.section_rows.len());
    let mut cursor_y = pad_y;
    let section_gap = gap_px(&style.at_viewport(viewport_width), Direction::Column);
    // A character grid has no lines, no least height and no middle.
    let grid = measure.is_character_grid();
    let row_counts: Vec<(NodeId, usize)> = plan
        .section_rows
        .iter()
        .map(|(id, rows)| (*id, rows.len()))
        .collect();
    let lines = if grid {
        Vec::new()
    } else {
        table_box::lines(tree, &row_counts)
    };
    if !grid {
        let rows = plan.section_rows.iter().flat_map(|(_, rows)| rows);
        table_box::note_lines(tree, node.id, rows.map(|row| row.id), &lines);
    }
    // As in a browser, the table also holds the outer half of its outer lines.
    let outer = |line: Option<&table_box::Line>| line.map_or(0.0, |line| line.width / 2.0);
    cursor_y += outer(lines.first());
    let mut edges = lines.windows(2);
    for (idx, (sec_id, rows)) in plan.section_rows.into_iter().enumerate() {
        if idx > 0 && section_gap > 0.0 {
            cursor_y += section_gap;
        }
        let sec_style = &tree.get(sec_id).expect("section must exist").resolved;
        let sec_pad_y = padding_y_px(sec_style);
        let row_gap_y = gap_px(&sec_style.at_viewport(viewport_width), Direction::Column);

        let mut row_children: Vec<(NodeId, Point, ComputedNode)> = Vec::with_capacity(rows.len());
        let mut row_cursor_y = sec_pad_y;
        for (row_idx, row) in rows.iter().enumerate() {
            if row_idx > 0 && row_gap_y > 0.0 {
                row_cursor_y += row_gap_y;
            }
            let row_style = &tree.get(row.id).expect("row must exist").resolved;
            let row_pad_y = padding_y_px(row_style);

            let mut cell_children: Vec<(NodeId, Point, ComputedNode)> =
                Vec::with_capacity(row.cells.len());
            // #274 review round 5: start from the shared `plan.row_pad_x`
            // (the max across every row), not this row's own padding —
            // see the `budget` comment above for why the two must agree.
            let mut cursor_x = plan.row_pad_x;
            let mut row_content_height = 0.0_f32;
            let (line_above, line_below) = edges.next().map_or((0.0, 0.0), |edge| {
                (edge[0].width / 2.0, edge[1].width / 2.0)
            });
            for (j, &(cell_id, first, span)) in row.cells.iter().enumerate() {
                // #274 review round 4's P2: the gap used *here* must be
                // the same shared `col_gap` the budget above negotiated
                // columns against — a row with its own, different `gap-*`
                // class must not quietly shift its own cells relative to
                // every other row's, the same reason each row no longer
                // reads its own padding for the column *budget* either.
                if j > 0 && col_gap > 0.0 {
                    cursor_x += col_gap;
                }
                let columns = col_widths.get(first..first + span);
                let w = columns.map_or(0.0, |widths| widths.iter().sum::<f32>())
                    + col_gap * (span - 1) as f32;
                let computed =
                    layout_subtree_forced_width(tree, measure, viewport_width, cell_id, w, None);
                let mut height = computed.size.height + line_above + line_below;
                if !grid {
                    height = height.max(table_box::least_height(tree, cell_id));
                }
                row_content_height = row_content_height.max(height);
                cell_children.push((cell_id, Point::new(cursor_x, row_pad_y), computed));
                cursor_x += w;
            }

            let row_width = col_widths.iter().sum::<f32>()
                + col_gap * col_widths.len().saturating_sub(1) as f32
                + plan.row_pad_x * 2.0;
            // #274 review round 6: a `TableRow`'s own explicit `h-*` was
            // never consulted at all here — only its *content*'s height
            // fed `row_height`, the same "own size" field every other
            // container (`layout_container`'s `own_height`) already
            // resolves as `explicit_height_px(style).unwrap_or(content)`.
            // An `h-16` row rendered at its content's own (much smaller)
            // height instead of the full 64px the class asked for.
            let row_height =
                explicit_height_px(row_style).unwrap_or(row_content_height + row_pad_y * 2.0);
            if !grid {
                let height = (row_height - row_pad_y * 2.0).max(0.0);
                for (cell_id, _, computed) in &mut cell_children {
                    stretch_cell(
                        tree,
                        measure,
                        viewport_width,
                        *cell_id,
                        computed,
                        height,
                        (line_above, line_below),
                    );
                    let rtl = tree.direction(*cell_id) == mikui_runtime::Direction::Rtl;
                    let align = table_box::cell_align(tree, *cell_id);
                    align_controls(tree, viewport_width, *cell_id, computed, align, rtl);
                }
            }
            row_children.push((
                row.id,
                Point::new(0.0, row_cursor_y),
                ComputedNode {
                    size: Size::new(row_width, row_height),
                    children: cell_children,
                    text_content_width: None,
                    text_wrap_width: None,
                    custom_content_offset: None,
                },
            ));
            row_cursor_y += row_height;
        }

        // #274 review round 5: the same shared-vs-own distinction above
        // applies to a section's own horizontal padding too — a header
        // with `px-*` and a body without it would otherwise misalign
        // their columns exactly the way a padded row did against an
        // unpadded one.
        let section_width = (inner_width - plan.sec_pad_x * 2.0).max(0.0);
        // #274 review round 6: the same explicit-height gap fixed on
        // `TableRow` above applies to `TableSection` one level up too —
        // not separately reported, but the identical defect.
        let section_height = explicit_height_px(sec_style).unwrap_or(row_cursor_y + sec_pad_y);
        children.push((
            sec_id,
            Point::new(plan.sec_pad_x, cursor_y),
            ComputedNode {
                size: Size::new(section_width, section_height),
                children: row_children,
                text_content_width: None,
                text_wrap_width: None,
                custom_content_offset: None,
            },
        ));
        cursor_y += section_height;
    }

    cursor_y += outer(lines.last());

    for (_, origin, _) in children.iter_mut() {
        origin.x += pad_x;
    }

    if let Some(id) = plan.caption {
        table_box::note_caption(tree, viewport_width, id, style);
        let mut computed =
            layout_subtree_forced_width(tree, measure, viewport_width, id, box_width, None);
        let rtl = tree.direction(id) == mikui_runtime::Direction::Rtl;
        let align = table_box::cell_align(tree, id);
        align_controls(tree, viewport_width, id, &mut computed, align, rtl);
        let own = &tree.get(id).expect("caption must exist").resolved;
        let own = own.at_viewport(viewport_width);
        let above = own
            .margin_top
            .map_or(CAPTION_MARGIN.top, |_| margin_top_px(&own));
        cursor_y += pad_y + above;
        let height = computed.size.height;
        // First, as in the tree, though it is shown last.
        children.insert(0, (id, Point::new(0.0, cursor_y), computed));
        cursor_y += height + margin_bottom_px(&own) - pad_y;
    }

    let content_height = cursor_y - pad_y;
    let own_height = definite_target.unwrap_or(content_height + pad_y * 2.0);

    ComputedNode {
        size: Size::new(box_width, own_height),
        children,
        text_content_width: None,
        text_wrap_width: None,
        custom_content_offset: None,
    }
}

/// Move a cell's inline controls to the side its text is aligned to, as a
/// browser places inline content. A flex row keeps its own arrangement.
fn align_controls(
    tree: &AppTree,
    viewport_width: f32,
    id: NodeId,
    computed: &mut ComputedNode,
    align: Option<table_box::Align>,
    rtl: bool,
) {
    let Some(node) = tree.get(id) else {
        return;
    };
    let style = node.resolved.at_viewport(viewport_width);
    let menu = is_trigger_wrapper(tree, node);
    if style.flex && !menu && !matches!(node.kind, NodeKind::TableCell(_)) {
        return;
    }
    let arranged = style.flex && !menu;
    // Offsets are logical here; the sides are physical.
    let share = match align {
        Some(table_box::Align::Center) => 0.5,
        Some(table_box::Align::Right) if !rtl => 1.0,
        Some(table_box::Align::Left) if rtl => 1.0,
        _ => 0.0,
    };
    let padding = own_padding(tree, node, &style, 0.0, f32::INFINITY);
    let inner = computed.size.width - padding.start - padding.end;
    for (child_id, at, child) in &mut computed.children {
        let Some(child_node) = tree.get(*child_id) else {
            continue;
        };
        let inline = match &child_node.kind {
            NodeKind::Button(_) => true,
            NodeKind::Custom { type_name, .. } => matches!(
                type_name.as_str(),
                "badge" | "checkbox" | "switch" | "toggle" | "toggle_button" | "kbd" | "kbd_group"
            ),
            NodeKind::View(_) => {
                let align =
                    table_box::align_of(&child_node.resolved.at_viewport(viewport_width)).or(align);
                align_controls(tree, viewport_width, *child_id, child, align, rtl);
                false
            }
            _ => false,
        };
        // A menu centres its trigger, which a browser places as inline content.
        if inline && !arranged && (share > 0.0 || menu) && inner > child.size.width {
            at.x = padding.start + (inner - child.size.width) * share;
        }
    }
}

/// The box a menu or a popover puts around its trigger.
fn is_trigger_wrapper(tree: &AppTree, node: &Node) -> bool {
    node.resolved.flex_column
        && node.resolved.items_center
        && node.children.first().is_some_and(|&first| {
            tree.presentation::<ElementAttributes>(first)
                .is_some_and(|attributes| {
                    attributes
                        .0
                        .iter()
                        .any(|(name, value)| *name == "data-slot" && value.ends_with("-trigger"))
                })
        })
}

/// Make a cell as high as its row and stand its content in the middle, inside
/// its padding and its share of the lines.
fn stretch_cell(
    tree: &AppTree,
    measure: &dyn LeafMeasure,
    viewport_width: f32,
    id: NodeId,
    cell: &mut ComputedNode,
    height: f32,
    (line_above, line_below): (f32, f32),
) {
    let Some(node) = tree.get(id) else {
        return;
    };
    let style = node.resolved.at_viewport(viewport_width);
    let inner = (height - line_above - line_below).max(0.0);
    let taller = inner > cell.size.height;
    let fills = table_box::fills_own_height(&style)
        || node.children.iter().any(|&child| {
            is_full_height(tree, viewport_width, child)
                || view_geometry::for_node(tree, child).fill
                || tree.get(child).is_some_and(|child| {
                    child.resolved.flex_grow
                        || child.resolved.mt_auto
                        || class_has_token(child, "h-full")
                })
        });
    if fills && taller {
        *cell = layout_subtree_inner(
            tree,
            measure,
            viewport_width,
            id,
            cell.size.width,
            Some(inner),
            true,
            true,
        );
    }
    // A `flex-col` cell is a flex box, whose content starts at its top.
    let centred = !fills && !style.flex_column;
    let mut shift = line_above;
    if centred {
        let bottom = cell
            .children
            .iter()
            .map(|(_, at, child)| at.y + child.size.height)
            .reduce(f32::max);
        if let Some(bottom) = bottom {
            let padding = own_padding(tree, node, &style, 0.0, f32::INFINITY);
            shift += ((inner - padding.bottom - bottom) / 2.0).max(0.0);
        }
    }
    for (_, at, _) in &mut cell.children {
        at.y += shift;
    }
    cell.size.height = height;
}

/// One visible child's precomputed box-model inputs, shared by the row and
/// column arrangement passes.
#[derive(Clone, Copy)]
struct ChildPlan {
    id: NodeId,
    is_view: bool,
    /// `true` only for a `ScrollArea` child with no `shrink-0` class (#328,
    /// #374): its shrink floor is zero rather than its own natural height
    /// on the column axis — see `layout_column_children`'s `min_heights`
    /// computation — or its own min-content width on the row axis (#338)
    /// — see `layout_row_children`'s `min_basis` computation.
    /// `ResolvedStyle::shrink_0` opts a `ScrollArea` out of this — see
    /// `shrink_0` below for what floor it gets instead.
    shrink_to_zero: bool,
    /// `ResolvedStyle::shrink_0` (#374 review round 3), carried separately
    /// from `shrink_to_zero` (which is simply `!shrink_0` for a
    /// `ScrollArea`, always `false` for anything else): the column axis's
    /// "never shrinks below natural size" floor falls out for free once
    /// `shrink_to_zero` is `false` (a plain `View`/`Card` already behaves
    /// that way), but the row axis's otherwise-`false` floor is
    /// `min_content_width` (#338) — correct for an ordinary flex item's
    /// real-CSS `min-width: auto`, but not what `flex-shrink: 0` means. A
    /// `shrink-0` `ScrollArea` needs its own distinct floor there (its
    /// natural basis width, matching the column axis), so
    /// `layout_row_children`'s `line_min` computation checks this flag
    /// ahead of `shrink_to_zero` rather than folding it into that one bool.
    shrink_0: bool,
    /// A leaf that takes its allotted width, so a row may also shrink it and
    /// cap it, as it does a container.
    allotted: bool,
    grow: u16,
    mt_auto: bool,
    mx_auto: bool,
}

fn plan_children(
    tree: &AppTree,
    measure: &dyn LeafMeasure,
    viewport_width: f32,
    node: &Node,
) -> Vec<ChildPlan> {
    visible_children(tree, measure, viewport_width, node)
        .into_iter()
        .map(|id| {
            let child = tree.get(id).expect("visible child must exist");
            let style = &child.resolved;
            let attachment_item = node.class.conversation() == Some(Slot::AttachmentGroup);
            let attachment_content = child.class.conversation() == Some(Slot::AttachmentContent);
            ChildPlan {
                id,
                is_view: is_container(child, measure),
                allotted: takes_allotted_width(child, &style.at_viewport(viewport_width), measure),
                shrink_to_zero: (attachment_content
                    || is_scroll_area(tree, id)
                    || tree.presentation::<geometry::ShrinkToFit>(id).is_some())
                    && !style.shrink_0,
                // As `.separator` in the DOM stylesheet.
                shrink_0: style.shrink_0
                    || upright_separator(child, measure).is_some()
                    || attachment_item
                    || matches!(
                        child.class.conversation(),
                        Some(Slot::AttachmentMedia { .. } | Slot::AttachmentActions)
                    ),
                grow: {
                    let geometry = view_geometry::for_node(tree, id);
                    if geometry.fill {
                        geometry.grow.unwrap_or(1)
                    } else if tree
                        .presentation::<geometry::FillFrom>(id)
                        .is_some_and(|fill| viewport_width >= fill.0)
                    {
                        1
                    } else {
                        u16::from(style.flex_grow)
                    }
                },
                mt_auto: style.mt_auto,
                mx_auto: style.mx_auto,
            }
        })
        .collect()
}

/// A [`geometry::FullHeight`] view whose own classes name no height.
fn is_full_height(tree: &AppTree, viewport_width: f32, id: NodeId) -> bool {
    tree.presentation::<geometry::FullHeight>(id).is_some()
        && tree.get(id).is_some_and(|node| {
            explicit_height_px(&node.resolved.at_viewport(viewport_width)).is_none()
        })
}

/// Distribute `free` pixels of main-axis space across `basis`, growing
/// (positive `free`) or shrinking (negative `free`) in place. Growth splits
/// by each child’s grow weight, never raising `basis[i]` above the
/// matching `max[i]` — the row (width) axis's `max-w-*` clamp (#380 review
/// follow-up; the column/height axis has no max-height scale, so its caller
/// passes `f32::INFINITY` for every child, making this a no-op there).
/// Shrink splits proportionally to basis size across `View` children only
/// (see the module docs' shrink tolerance), never reducing `basis[i]` below
/// the matching `min[i]` — CSS's "automatic minimum size" floor. A plain
/// `View`/`Card` column child is called with its own natural (pre-shrink)
/// height as its `min`, so it never shrinks at all on the column (height)
/// axis — matching real CSS, where block height has no narrower
/// "min-content" than the content's own height. A plain `View`/`Card` row
/// child is likewise called with its own min-content width (#338,
/// `min_content_width`) as its `min` — the narrowest it can get without
/// compressing its widest unbreakable content run (e.g. a long word)
/// further. A container designed to absorb overflow itself (e.g. a
/// `ScrollArea`, #328) instead passes `0.0` on either axis. Once every
/// shrinkable child has bottomed out at its own `min`, any further overflow
/// is left unresolved — the caller sees it in the gap between the returned
/// consumed amount and `free`, and that gap becomes genuine visible overflow
/// rather than overlap.
///
/// Both directions iterate the same way: each round splits the *remaining*
/// free space by basis (shrink) or weight (grow) across children that
/// still have room, clamps any child that would cross its floor/ceiling, and
/// feeds whatever that clamping couldn't place into the next round across
/// the children still with room. This is the standard CSS flex algorithm's
/// clamping loop, simplified for this engine's single-pass-per-line usage
/// (shrink weights follow basis size). Growth clamped by `max` and redistributed to the
/// remaining growers this way is what keeps a `flex-1 max-w-*` sibling's
/// unused space from becoming a dead gap next to it (#380 review
/// follow-up) — the caller's own positioning pass trusts `basis` as each
/// child's true final size, so a child frozen at its `max` here must never
/// be revisited.
///
/// Returns how much of `free` was actually consumed by grow/shrink — for
/// shrink, this can be smaller in magnitude than `free` once every child
/// bottoms out at its `min` before absorbing all of it; for grow, smaller
/// than `free` once every grower bottoms out at its `max` first.
fn distribute_main_axis(
    children: &[ChildPlan],
    basis: &mut [f32],
    min: &[f32],
    max: &[f32],
    free: f32,
) -> f32 {
    if free > 0.0 {
        let growers: Vec<usize> = children
            .iter()
            .enumerate()
            .filter(|(_, c)| c.grow > 0)
            .map(|(i, _)| i)
            .collect();
        if growers.is_empty() {
            return 0.0;
        }
        let mut remaining = free;
        let mut consumed = 0.0_f32;
        loop {
            let active: Vec<usize> = growers
                .iter()
                .copied()
                .filter(|&i| basis[i] < max[i] - f32::EPSILON)
                .collect();
            if active.is_empty() || remaining <= 0.0 {
                break;
            }
            let total: f32 = active.iter().map(|&i| f32::from(children[i].grow)).sum();
            let unit = remaining / total;
            let mut used_this_round = 0.0_f32;
            let mut any_clamped = false;
            for &i in &active {
                let available = max[i] - basis[i];
                let share = unit * f32::from(children[i].grow);
                let growth = share.min(available);
                basis[i] += growth;
                used_this_round += growth;
                if growth + f32::EPSILON < share {
                    any_clamped = true;
                }
            }
            consumed += used_this_round;
            remaining -= used_this_round;
            if !any_clamped || used_this_round <= f32::EPSILON {
                break;
            }
        }
        consumed
    } else if free < 0.0 {
        let shrinkable: Vec<usize> = children
            .iter()
            .enumerate()
            .filter(|(_, c)| c.is_view || c.allotted)
            .map(|(i, _)| i)
            .collect();
        if shrinkable.is_empty() {
            return 0.0;
        }
        let mut remaining = -free;
        let mut consumed = 0.0_f32;
        loop {
            let active: Vec<usize> = shrinkable
                .iter()
                .copied()
                .filter(|&i| basis[i] > min[i] + f32::EPSILON)
                .collect();
            if active.is_empty() || remaining <= 0.0 {
                break;
            }
            let active_total: f32 = active.iter().map(|&i| basis[i]).sum();
            if active_total <= 0.0 {
                break;
            }
            let mut used_this_round = 0.0_f32;
            let mut any_clamped = false;
            for &i in &active {
                let ratio = basis[i] / active_total;
                let desired = remaining * ratio;
                let available = basis[i] - min[i];
                let reduction = desired.min(available);
                basis[i] -= reduction;
                used_this_round += reduction;
                if reduction + f32::EPSILON < desired {
                    any_clamped = true;
                }
            }
            consumed += used_this_round;
            remaining -= used_this_round;
            if !any_clamped || used_this_round <= f32::EPSILON {
                break;
            }
        }
        -consumed
    } else {
        0.0
    }
}

fn layout_column_children(
    tree: &AppTree,
    measure: &dyn LeafMeasure,
    viewport_width: f32,
    node: &Node,
    inner_width: f32,
    budget: Option<f32>,
    overlay: Option<NodeId>,
) -> (Vec<(NodeId, Point, ComputedNode)>, Size) {
    let style = &node.resolved;
    let gap = tree
        .presentation::<geometry::Spacing>(node.id)
        .map(|spacing| spacing.at(viewport_width).gap)
        .unwrap_or_else(|| {
            view_geometry::for_node(tree, node.id).gap.map_or_else(
                || column_gap_px(&style.at_viewport(viewport_width)),
                |px| px as f32,
            )
        });
    let align_mode = align(style);
    let mut plans = plan_children(tree, measure, viewport_width, node);
    if let Some(overlay) = overlay {
        plans.retain(|plan| plan.id != overlay);
    }
    plans.retain(|plan| {
        tree.presentation::<geometry::CornerPinned>(plan.id)
            .is_none()
    });
    // It starts from its content and takes what is left.
    if !matches!(node.kind, NodeKind::Root) {
        for plan in &mut plans {
            if is_full_height(tree, viewport_width, plan.id) {
                plan.grow = plan.grow.max(1);
            }
        }
    }

    if plans.is_empty() {
        return (Vec::new(), Size::new(inner_width, 0.0));
    }

    // Basis pass: each child's cross-axis (width) slot per `align`, then its
    // natural (auto) height at that width.
    let child_widths: Vec<(f32, bool)> = plans
        .iter()
        .map(|p| {
            let child = tree.get(p.id).expect("visible child");
            let stretch = matches!(&child.kind, NodeKind::View(v) if v.aspect_ratio.is_some())
                || view_geometry::for_node(tree, p.id).full_width
                || class_has_token(child, "w-full")
                || fills_as_table(child, viewport_width, measure);
            let resolved = child.resolved.at_viewport(viewport_width);
            // As wide as its content, also past the column's width.
            if class_has_token(child, "w-max") {
                let cap = container_cap(tree, p.id, &resolved).unwrap_or(f32::INFINITY);
                let content = natural_width(tree, measure, viewport_width, p.id);
                return (content.min(cap), true);
            }
            // `w-full` already fills the column for containers.
            let shared = (p.allotted && !has_width_property(&child.kind))
                || (p.is_view && partial_share(&resolved));
            let share = shared
                .then(|| asked_width(child, &resolved, inner_width, measure))
                .flatten();
            if let Some(fit) = tree.presentation::<mikui_runtime::view_geometry::FitContent>(p.id) {
                let cap = inner_width * f32::from(fit.max_percent.min(100)) / 100.;
                let preferred = explicit_width_px(&resolved).or(share).unwrap_or_else(|| {
                    if stretch {
                        inner_width
                    } else {
                        natural_width(tree, measure, viewport_width, p.id)
                    }
                });
                return (preferred.min(cap), true);
            }
            if tree.presentation::<geometry::ContentWidth>(p.id).is_some() {
                let cap = container_cap(tree, p.id, &resolved).unwrap_or(f32::INFINITY);
                let content = natural_width(tree, measure, viewport_width, p.id);
                return (content.min(cap).min(inner_width), true);
            }
            if let Some(share) = share {
                let cap = container_cap(tree, p.id, &resolved);
                return (cap.map_or(share, |max| share.min(max)), true);
            }
            if stretch {
                return (inner_width, false);
            }
            let limit = match child.class.conversation() {
                Some(Slot::Bubble(variant, _)) if variant != BubbleVariant::Ghost => {
                    inner_width * 0.8
                }
                Some(
                    Slot::MessageHeader
                    | Slot::MessageFooter
                    | Slot::Bubble(..)
                    | Slot::BubbleContent(_)
                    | Slot::BubbleReactions(..)
                    | Slot::Attachment(..)
                    | Slot::AttachmentTrigger,
                ) => inner_width,
                _ if align_mode == Align::Center => inner_width,
                _ => return (inner_width, false),
            };
            (
                natural_width(tree, measure, viewport_width, p.id).min(limit),
                false,
            )
        })
        .collect();
    // FitContent resolves the final cross-axis width, including its cap.
    // Preserve it when computing descendants and when heights change.
    let layout_child = |id, (width, force_width), height: Option<f32>| {
        layout_subtree_inner(
            tree,
            measure,
            viewport_width,
            id,
            width,
            height,
            force_width,
            height.is_some(),
        )
    };
    let mut computed: Vec<ComputedNode> = plans
        .iter()
        .zip(&child_widths)
        .map(|(p, &width)| layout_child(p.id, width, None))
        .collect();

    if let ([_, _], [body, decoration], Some(edge)) = (
        node.children.as_slice(),
        plans.as_slice(),
        tree.presentation::<mikui_runtime::view_geometry::EdgeOverlay>(node.id),
    ) {
        let mut computed = computed.into_iter();
        let body_layout = computed.next().unwrap();
        let decoration_layout = computed.next().unwrap();
        let height = body_layout.size.height;
        let space = (inner_width - decoration_layout.size.width).max(0.);
        let inset = edge.inset.clamp(0., space);
        let x = if tree
            .presentation::<mikui_runtime::view_geometry::CenterInline>(decoration.id)
            .is_some()
        {
            space / 2.
        } else if edge.inline_end {
            space - inset
        } else {
            inset
        };
        let y = if edge.block_start {
            -edge.outside * decoration_layout.size.height
        } else {
            height - (1. - edge.outside) * decoration_layout.size.height
        };
        return (
            vec![
                (body.id, Point::new(0., 0.), body_layout),
                (decoration.id, Point::new(x, y), decoration_layout),
            ],
            Size::new(inner_width, height),
        );
    }

    let margins: Vec<(f32, f32)> = plans
        .iter()
        .map(|p| {
            let s = &tree.get(p.id).expect("visible child must exist").resolved;
            (margin_top_px(s), margin_bottom_px(s))
        })
        .collect();

    let mut heights: Vec<f32> = computed.iter().map(|c| c.size.height).collect();
    let margin_sum: f32 = margins.iter().map(|(t, b)| t + b).sum();
    let gaps_total = gap * (plans.len().saturating_sub(1)) as f32;
    let basis_total = heights.iter().sum::<f32>() + margin_sum + gaps_total;

    let mut leftover = 0.0_f32;
    if let Some(budget) = budget {
        let free = budget - basis_total;
        // A column's main axis is height, and block height has no
        // narrower "min-content" than a child's own natural height (see
        // this function's module docs and `distribute_main_axis`'s doc
        // comment) — so a plain `View`/`Card` child's floor is the natural
        // height the basis pass above already computed for it, and in
        // practice it never actually shrinks; any shortfall becomes
        // visible overflow past this container's own (budget-clamped) box
        // instead. A `ScrollArea` child (#328) is the one exception — its
        // whole purpose is absorbing overflow its box can't fit, so its
        // floor is zero, same as CSS's `min-height: auto` resolving to
        // zero for a scroll container.
        let min_heights: Vec<f32> = plans
            .iter()
            .zip(&heights)
            .map(|(p, &h)| if p.shrink_to_zero { 0.0 } else { h })
            .collect();
        // A capped vertical separator leaves the rest to the others. A
        // container's `max-h-*` is no growth ceiling here.
        let max_heights: Vec<f32> = plans
            .iter()
            .map(|p| {
                let child = tree.get(p.id).expect("visible child");
                separator_cap(child, viewport_width, measure)
            })
            .collect();
        let consumed = distribute_main_axis(&plans, &mut heights, &min_heights, &max_heights, free);
        leftover = free - consumed;

        // Re-resolve any child whose height actually changed, so nested
        // content (e.g. a `flex-1` descendant) sees its real final height.
        //
        // `heights[i]` is this column's own authoritative decision for
        // the child's final main-size (grown or shrunk by
        // `distribute_main_axis` above) — it must win outright over
        // whatever the child's own internal precedence (an explicit
        // `h-*` always wins there by default, since from a single call's
        // perspective it has no way to distinguish "an ambient budget the
        // parent merely offers" from "the parent's flex algorithm already
        // decided this exact size") would otherwise report — not just for
        // the child's own box, but for whatever budget that box in turn
        // hands its own descendants (#341). A `ScrollArea.h-16` shrunk to
        // 36px by the column above (because a sibling needed the rest of
        // the viewport) must
        // actually resolve its own box, and any `flex-1` descendant
        // inside it, against 36px — re-deriving only the outer box's
        // `.size.height` left a `flex-1` child inside still sized against
        // the original 64px budget, overflowing past the corrected outer
        // box. This is a no-op for every other case: a plain `View`/
        // `Card` never reaches this branch at all (its floor is already
        // its own natural height, so `heights[i]` never actually changes
        // for it), and ordinary growth with no explicit height already
        // has the child agree with `heights[i]` on its own.
        for (i, (plan, &width)) in plans.iter().zip(&child_widths).enumerate() {
            if (heights[i] - computed[i].size.height).abs() > f32::EPSILON {
                computed[i] = layout_child(plan.id, width, Some(heights[i]));
            }
        }
    }

    // `mt-auto`: flex-grow (above) is resolved first; `mt-auto` only ever
    // sees whatever positive free space growth left behind.
    let mut leading_offset = 0.0_f32;
    let mut extra_gap = 0.0_f32;
    let mut auto_margin_before: Vec<f32> = vec![0.0; plans.len()];
    if leftover > 0.0 {
        if let Some(i) = plans.iter().position(|p| p.mt_auto) {
            auto_margin_before[i] = leftover;
        } else {
            match justify(style) {
                Justify::Start => {}
                Justify::Center => leading_offset = leftover / 2.0,
                Justify::Between if plans.len() > 1 => {
                    extra_gap = leftover / (plans.len() - 1) as f32;
                }
                Justify::Between => {}
                Justify::Around => {
                    let n = plans.len() as f32;
                    leading_offset = leftover / (2.0 * n);
                    extra_gap = leftover / n;
                }
                Justify::Evenly => {
                    let denom = plans.len() as f32 + 1.0;
                    leading_offset = leftover / denom;
                    extra_gap = leftover / denom;
                }
            }
        }
    }

    let mut out = Vec::with_capacity(plans.len());
    let mut cursor_y = leading_offset;
    for (i, plan) in plans.iter().enumerate() {
        cursor_y += auto_margin_before[i] + margins[i].0;
        let fit = tree.presentation::<mikui_runtime::view_geometry::FitContent>(plan.id);
        let x = match align_mode {
            _ if fit.is_some_and(|fit| fit.inline_end) => {
                (inner_width - computed[i].size.width).max(0.)
            }
            _ if fit.is_some() => 0.,
            _ if end_aligned(tree, node, tree.get(plan.id).unwrap()) => {
                (inner_width - computed[i].size.width).max(0.0)
            }
            Align::Stretch if plan.mx_auto && computed[i].size.width < inner_width => {
                (inner_width - computed[i].size.width) / 2.0
            }
            Align::Stretch => 0.0,
            Align::Center => (inner_width - computed[i].size.width) / 2.0,
        };
        let child = std::mem::replace(&mut computed[i], ComputedNode::leaf(Size::ZERO));
        let h = child.size.height;
        out.push((plan.id, Point::new(x, cursor_y), child));
        cursor_y += h + margins[i].1;
        if i + 1 < plans.len() {
            cursor_y += gap + extra_gap;
        }
    }

    // Reserve real space for badges on both sides, without reordering
    // the accessible content or letting a badge cover the next message.
    if matches!(node.class.conversation(), Some(Slot::Bubble(..))) {
        if let [(_, body_pos, _), (id, badge_pos, badge)] = out.as_mut_slice() {
            if matches!(
                tree.get(*id).unwrap().class.conversation(),
                Some(Slot::BubbleReactions(ReactionSide::Top, _))
            ) {
                body_pos.y += badge.size.height + gap;
                badge_pos.y = 0.0;
            }
        }
    }
    for child in visible_children(tree, measure, viewport_width, node) {
        let Some(&pinned) = tree.presentation::<geometry::CornerPinned>(child) else {
            continue;
        };
        let width = natural_width(tree, measure, viewport_width, child);
        let computed =
            layout_subtree_forced_width(tree, measure, viewport_width, child, width, None);
        let x = inner_width - pinned.end - computed.size.width;
        out.push((child, Point::new(x, pinned.top), computed));
    }
    (out, Size::new(inner_width, cursor_y))
}

/// Divide the room of the line's [`geometry::EqualShare`] children among them.
/// A child whose content is wider than its share keeps that width, and the
/// others share what is left.
fn share_equally(
    tree: &AppTree,
    measure: &dyn LeafMeasure,
    viewport_width: f32,
    plans: &[ChildPlan],
    widths: &mut [f32],
) {
    let mut open: Vec<usize> = (0..plans.len())
        .filter(|&i| {
            tree.presentation::<geometry::EqualShare>(plans[i].id)
                .is_some()
        })
        .collect();
    let mut room: f32 = open.iter().map(|&i| widths[i]).sum();
    let content = |i: usize| natural_width(tree, measure, viewport_width, plans[i].id);
    while !open.is_empty() {
        let share = room / open.len() as f32;
        let (wide, rest): (Vec<usize>, Vec<usize>) =
            open.iter().partition(|&&i| content(i) > share);
        if wide.is_empty() {
            for i in rest {
                widths[i] = share;
            }
            return;
        }
        for i in wide {
            widths[i] = content(i);
            room -= widths[i];
        }
        open = rest;
    }
}

fn layout_row_children(
    tree: &AppTree,
    measure: &dyn LeafMeasure,
    viewport_width: f32,
    node: &Node,
    inner_width: f32,
    cross_override: Option<f32>,
    row_cap: f32,
) -> (Vec<(NodeId, Point, ComputedNode)>, Size) {
    let style = &node.resolved;
    let geometry = view_geometry::for_node(tree, node.id);
    let gap = geometry.gap.map_or_else(
        || gap_px(&style.at_viewport(viewport_width), Direction::Row),
        |px| px as f32,
    );
    let align_mode = align(style);
    let plans = plan_children(tree, measure, viewport_width, node);

    if plans.is_empty() {
        return (Vec::new(), Size::new(inner_width, 0.0));
    }

    let basis: Vec<f32> = plans
        .iter()
        .map(|p| {
            if view_geometry::for_node(tree, p.id).fill {
                return 0.0;
            }
            let child = tree.get(p.id).expect("visible child");
            if matches!(&child.kind, NodeKind::View(v) if v.aspect_ratio.is_some()) {
                // Radix's wrapper has width:100%, including as a row item.
                return inner_width;
            }
            // `flex-1` starts a skeleton from nothing, whatever its width.
            if p.grow > 0 && p.allotted && is_skeleton(child) {
                return 0.0;
            }
            let resolved = child.resolved.at_viewport(viewport_width);
            // Only a container or a leaf that takes its slot starts from a
            // share of the row; `w-full` on any other leaf keeps its content.
            // A `shrink-0` table keeps its content rather than push the others out.
            let table = !p.shrink_0 && fills_as_table(child, viewport_width, measure);
            let shared = p.grow == 0
                && (p.allotted || table || (p.is_view && resolved.width_fraction.is_some()));
            if let Some(share) = shared
                .then(|| {
                    asked_width(child, &resolved, inner_width, measure)
                        .or(table.then_some(inner_width))
                })
                .flatten()
            {
                let cap = container_cap(tree, p.id, &resolved);
                return cap.map_or(share, |max| share.min(max));
            }
            let width = natural_width(tree, measure, viewport_width, p.id);
            // Ordinary leaves are atomic in this flex engine. Bound the
            // breakable marker and wrapped control before line packing.
            match child.class.conversation() {
                Some(Slot::AttachmentContent) => 0.0,
                Some(Slot::MarkerIcon) => 16.0,
                Some(Slot::MarkerContent) if plans.len() > 1 => {
                    width.min((inner_width - gap - 16.0).max(0.0))
                }
                Some(Slot::Bubble(variant, _)) if variant != BubbleVariant::Ghost => {
                    width.min(inner_width * 0.8)
                }
                Some(_) => width.min(inner_width),
                None => width,
            }
        })
        .collect();

    // Bucket into lines. `flex-wrap` only applies in Row direction (see
    // module docs); without it every child is one line regardless of
    // overflow, matching ordinary `flex-nowrap` overflow behaviour.
    let mut lines: Vec<Vec<usize>> = Vec::new();
    if style.flex_wrap || matches!(node.class.conversation(), Some(Slot::Attachment(..))) {
        let mut current: Vec<usize> = Vec::new();
        let mut current_width = 0.0_f32;
        for (i, &w) in basis.iter().enumerate() {
            let next_width = if current.is_empty() {
                w
            } else {
                current_width + gap + w
            };
            // Shares that add up to the line must not wrap on rounding.
            if !current.is_empty() && next_width > inner_width + WRAP_EPSILON_PX {
                lines.push(std::mem::take(&mut current));
                current_width = w;
            } else {
                current_width = next_width;
            }
            current.push(i);
        }
        if !current.is_empty() {
            lines.push(current);
        }
    } else {
        lines.push((0..plans.len()).collect());
    }

    let mut out = Vec::with_capacity(plans.len());
    let mut line_top = 0.0_f32;
    for (line_idx, line) in lines.iter().enumerate() {
        let mut line_basis: Vec<f32> = line.iter().map(|&i| basis[i]).collect();
        let line_plans: Vec<ChildPlan> = line.iter().map(|&i| plans[i]).collect();
        let gaps_total = gap * (line.len().saturating_sub(1)) as f32;
        let total: f32 = line_basis.iter().sum::<f32>() + gaps_total;
        let free = inner_width - total;
        // Row (width) shrink floor (#338): a plain `View`/`Card` child
        // never shrinks narrower than its own min-content width — the
        // width its widest unbreakable content run (e.g. a long word)
        // still needs — same exception for a `ScrollArea` child (floor
        // `0.0`, it exists to absorb overflow rather than protect a
        // minimum size) as the column (height) axis already has in
        // `layout_column_children`. A `shrink-0` `ScrollArea` (#374
        // review round 3) is the one case neither of those floors fits:
        // real CSS `flex-shrink: 0` never shrinks at all, so its floor
        // must be its own natural basis width (`line_basis[idx]`, still
        // unmodified here — this runs before `distribute_main_axis`
        // mutates it), the same never-shrinks floor the column axis
        // already gives it — not `min_content_width`, which would still
        // let it compress down to its narrowest unbreakable word.
        // `min_content_width` is a full recursive subtree walk (one
        // `measure_text` call per word), so it's computed only when this
        // line is actually shrinking (`distribute_main_axis`'s grow/no-op
        // branches never read `min` at all) rather than unconditionally
        // like `basis` above, which every line needs just to know whether
        // `free` is negative.
        let line_min: Vec<f32> = if free < 0.0 {
            line.iter()
                .enumerate()
                .map(|(idx, &i)| {
                    let p = &plans[i];
                    if p.shrink_0 {
                        line_basis[idx]
                    } else if p.shrink_to_zero
                        || (p.allotted
                            && tree.get(p.id).is_some_and(|child| {
                                share_is_custom(child, viewport_width)
                                    || (p.grow > 0 && is_skeleton(child))
                            }))
                    {
                        // A percentage-sized replaced box has no content floor.
                        0.0
                    } else {
                        let min = min_content_width(tree, measure, viewport_width, p.id);
                        // As in CSS, an image's floor is no wider than its share.
                        let shared_image = p.allotted
                            && tree
                                .get(p.id)
                                .is_some_and(|child| matches!(child.kind, NodeKind::Image(_)));
                        if shared_image {
                            min.min(line_basis[idx])
                        } else {
                            min
                        }
                    }
                })
                .collect()
        } else {
            vec![0.0_f32; line.len()]
        };
        // `max-w-*` (#380 review follow-up): a growing child's own
        // ceiling, so `distribute_main_axis` can redistribute whatever
        // growth it can't use to the remaining growers instead of leaving
        // a dead gap next to it once `layout_container`'s own clamp (below)
        // shrinks its rendered box back down after the fact. Unset for a
        // child with no `max-w-*` class, or irrelevant when this line is
        // shrinking rather than growing. Gated on `is_container` the same
        // way `column_child_min_width_contribution` is — `max-w-*` only
        // ever clamps a View/Card/ScrollArea/Root box in `layout_container`,
        // never a leaf's own measured size, so a `flex-1 max-w-*` leaf must
        // still grow to its full share.
        let line_max: Vec<f32> = line
            .iter()
            .map(|&i| {
                let plan = &plans[i];
                if !plan.is_view && !plan.allotted {
                    return f32::INFINITY;
                }
                let style = &tree
                    .get(plan.id)
                    .expect("visible child must exist")
                    .resolved;
                container_cap(tree, plan.id, style).unwrap_or(f32::INFINITY)
            })
            .collect();
        distribute_main_axis(&line_plans, &mut line_basis, &line_min, &line_max, free);
        share_equally(tree, measure, viewport_width, &line_plans, &mut line_basis);

        let mut line_computed: Vec<ComputedNode> = line_plans
            .iter()
            .zip(&line_basis)
            .map(|(p, &w)| {
                layout_subtree_forced_width(tree, measure, viewport_width, p.id, w, None)
            })
            .collect();

        let natural_line_height = line_computed
            .iter()
            .map(|c| c.size.height)
            .fold(0.0_f32, f32::max);
        let line_height = if lines.len() == 1 {
            cross_override.unwrap_or(natural_line_height)
        } else {
            natural_line_height
        };

        // Cross-axis stretch: only a `View`/`Root` child is re-measured at
        // the line's cross size (see the module docs' stretch tolerance).
        if align_mode == Align::Stretch && !class_has_token(node, "items-start") {
            for (idx, p) in line_plans.iter().enumerate() {
                if p.is_view && (line_height - line_computed[idx].size.height).abs() > f32::EPSILON
                {
                    line_computed[idx] = layout_subtree_forced_width(
                        tree,
                        measure,
                        viewport_width,
                        p.id,
                        line_basis[idx],
                        Some(line_height),
                    );
                }
            }
        }

        if let Some(cross) = cross_override.filter(|_| lines.len() == 1) {
            for (idx, p) in line_plans.iter().enumerate() {
                let own = line_computed[idx].size.height;
                if own < cross && is_full_height(tree, viewport_width, p.id) {
                    line_computed[idx] = layout_subtree_forced_width(
                        tree,
                        measure,
                        viewport_width,
                        p.id,
                        line_basis[idx],
                        Some(cross),
                    );
                }
            }
        }

        // Vertical separators get the height the others gave the line, within
        // the row's cap and their own.
        let separator_line = line_height.min(row_cap);
        let fills = |id| {
            let child = tree.get(id).expect("visible child");
            fills_line(child, &child.resolved.at_viewport(viewport_width), measure)
        };
        for (p, computed) in line_plans.iter().zip(&mut line_computed) {
            if fills(p.id) {
                let child = tree.get(p.id).expect("visible child");
                let cap = separator_cap(child, viewport_width, measure);
                computed.size.height = separator_line.min(cap);
            }
        }

        let packed_width: f32 = line_basis.iter().sum::<f32>() + gaps_total;
        let remaining = inner_width - packed_width;
        let (leading_x, extra_gap) = match justify(style) {
            Justify::Start => (0.0, 0.0),
            Justify::Center => (remaining.max(0.0) / 2.0, 0.0),
            Justify::Between if line.len() > 1 => {
                (0.0, remaining.max(0.0) / (line.len() - 1) as f32)
            }
            Justify::Between => (0.0, 0.0),
            Justify::Around => {
                let n = line.len() as f32;
                let space = remaining.max(0.0);
                (space / (2.0 * n), space / n)
            }
            Justify::Evenly => {
                let denom = line.len() as f32 + 1.0;
                let gap = remaining.max(0.0) / denom;
                (gap, gap)
            }
        };

        let end = tree.presentation::<mikui_runtime::view_geometry::JustifyEnd>(node.id);
        let mut cursor_x = if end.is_some() {
            remaining.max(0.0)
        } else {
            leading_x
        };
        for (idx, p) in line_plans.iter().enumerate() {
            let w = line_basis[idx];
            let child = std::mem::replace(&mut line_computed[idx], ComputedNode::leaf(Size::ZERO));
            let h = child.size.height;
            // `align-self: stretch` starts a vertical separator at the top, also
            // one that its own height or cap keeps shorter than the row.
            let upright = tree.get(p.id).expect("visible child");
            let y = match align_mode {
                Align::Stretch => 0.0,
                Align::Center if upright_separator(upright, measure) == Some(true) => 0.0,
                Align::Center => (line_height - h) / 2.0,
            };
            let x = if tree
                .presentation::<mikui_runtime::view_geometry::ReverseRow>(node.id)
                .is_some()
            {
                (inner_width - cursor_x - w).max(0.0)
            } else {
                cursor_x
            };
            let y = if tree.get(p.id).unwrap().class.conversation() == Some(Slot::MessageAvatar) {
                let has_footer = node
                    .children
                    .last()
                    .and_then(|id| tree.get(*id))
                    .and_then(|body| body.children.last())
                    .and_then(|id| tree.get(*id))
                    .is_some_and(|n| n.class.conversation() == Some(Slot::MessageFooter));
                (line_height - h - if has_footer { 32.0 } else { 0.0 }).max(0.0)
            } else {
                y
            };
            out.push((p.id, Point::new(x, line_top + y), child));
            cursor_x += w + gap + extra_gap;
        }

        line_top += line_height;
        if line_idx + 1 < lines.len() {
            line_top += gap;
        }
    }

    (out, Size::new(inner_width, line_top))
}

#[path = "flex_view_geometry.rs"]
mod view_geometry;
