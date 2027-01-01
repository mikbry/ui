//! Selectable text in a window: the one place that shapes it, for painting its
//! highlight and for finding the text and offset under a point.
//!
//! The walk gets a [`TextSelectionFrame`] from the window. It paints every text
//! that takes part in selection from positioned runs, whether it is selected or
//! not, so nothing moves when a selection starts.

use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;
use std::sync::Arc;

use mikui_core::components::popover::Popovers;
use mikui_core::interaction::InteractionState;
use mikui_core::text_selection::TextPosition;
use mikui_runtime::{AppTree, NodeId, NodeKind};
use mikui_text::{FontId, LayoutRun, LayoutSpec, TextSystem};

use crate::bridge::WgpuRenderCtx;
use crate::rich_text::{PreparedRichText, TextFaces};
use crate::tessellation::{line_budget, map_align};
use crate::text_selection::{source_clusters, SourceCluster, TextLines};
use crate::types::{Color, CornerRadii, FontWeight, Point, Primitive, Quad, Rect, Size, TextAlign};
use crate::walker::HitTestEntry;

/// The glyphs a prepared label paints, and what they were measured from.
pub(crate) struct PreparedRuns {
    pub measured: Vec<LayoutRun>,
    pub paint: Vec<LayoutRun>,
    pub clusters: Vec<SourceCluster>,
}

/// How one selectable text is laid out. Everything the layout depends on but
/// the source, which is read from the tree.
#[derive(Clone)]
pub(crate) struct TextBox {
    /// The content box of the text, where its runs start.
    pub rect: Rect,
    pub font_size: f32,
    pub line_height: f32,
    pub align: TextAlign,
    pub weight: FontWeight,
    pub base_direction: crate::types::BaseDirection,
    pub faces: TextFaces,
    /// A text with no underline or shimmer: it is laid out as its plain
    /// primitive would be drawn.
    pub plain: bool,
    pub prepared: Option<Arc<PreparedRuns>>,
}

/// The runs of a selectable text, and what its geometry needs besides them.
/// The geometry is built only when it is asked for: a text that is neither
/// selected nor pointed at has no use for it.
pub(crate) struct Shaped {
    pub runs: Vec<LayoutRun>,
    clusters: Option<Arc<[mikui_text::TextCluster]>>,
    /// Of rich text, whose lines differ in height.
    line_boxes: Vec<(f32, f32, f32)>,
    prepared: Option<Arc<PreparedRuns>>,
    line_height: f32,
}

impl Shaped {
    /// Where the characters of `node`'s source are.
    pub(crate) fn lines(&self, tree: &AppTree, node: NodeId) -> TextLines {
        let source = match tree.rich_text(node) {
            Some(rich) => rich.as_str(),
            None => content(tree, node),
        };
        if let Some(prepared) = &self.prepared {
            return TextLines::with_clusters(
                source,
                &prepared.measured,
                self.line_height,
                &prepared.clusters,
            );
        }
        let lines = match &self.clusters {
            Some(clusters) => {
                let clusters = source_clusters(clusters);
                TextLines::with_clusters(source, &self.runs, self.line_height, &clusters)
            }
            None => TextLines::new(source, &self.runs, self.line_height),
        };
        lines.with_line_boxes(&self.line_boxes)
    }
}

fn content(tree: &AppTree, node: NodeId) -> &str {
    match tree.get(node).map(|node| &node.kind) {
        Some(NodeKind::Text(text)) => &text.content,
        _ => "",
    }
}

impl TextBox {
    fn spec(&self, font_id: FontId, line_height: f32) -> LayoutSpec {
        LayoutSpec {
            font_id,
            font_size_px: self.font_size,
            line_height_px: line_height,
            align: map_align(self.align),
            max_lines: Some(line_budget(self.rect.size.height, line_height)),
            base_direction: self.base_direction,
            ..LayoutSpec::default()
        }
    }

    /// The runs painted for the text of `node`, relative to the origin of
    /// [`Self::rect`]. Painting and hit testing both use it.
    pub(crate) fn shape(&self, tree: &AppTree, node: NodeId, system: &dyn TextSystem) -> Shaped {
        let shaped = |runs, clusters, line_boxes| Shaped {
            runs,
            clusters,
            line_boxes,
            prepared: self.prepared.clone(),
            line_height: self.line_height,
        };
        if let Some(prepared) = &self.prepared {
            return shaped(prepared.paint.clone(), None, Vec::new());
        }
        if let Some(rich) = tree.rich_text(node) {
            let layout = PreparedRichText::new(
                rich,
                system,
                self.faces,
                self.weight,
                self.font_size,
                self.line_height,
            )
            .layout(Some(self.rect.size.width), self.align);
            return shaped(layout.runs, layout.clusters, layout.line_boxes);
        }
        let content = content(tree, node);
        let (mut runs, clusters) = if self.plain {
            self.plain_runs(content, system)
        } else {
            let font = self.faces.for_weight(self.weight).unwrap_or(FontId::BITMAP);
            let spec = self.spec(font, self.line_height);
            system.layout_with_clusters(content, &spec, Some(self.rect.size.width))
        };
        // Positioned runs do not carry their source. Keep the character the
        // bitmap fallback draws when an outline cannot be extracted.
        let chars: Vec<char> = content.chars().collect();
        for run in &mut runs {
            if run.render_class == mikui_text::TextRenderClass::Slug {
                for glyph in &mut run.glyphs {
                    if glyph.fallback_char.is_none() {
                        glyph.fallback_char = chars.get(glyph.cluster as usize).copied();
                    }
                }
            }
        }
        shaped(runs, clusters, Vec::new())
    }

    /// The runs a plain text primitive of this box is drawn from: those of the
    /// registered face where the render pass would use it, else the bitmap ones.
    fn plain_runs(&self, content: &str, system: &dyn TextSystem) -> ClusteredRuns {
        let line_height = self.line_height.max(1.0);
        let width = Some(self.rect.size.width);
        #[cfg(feature = "slug")]
        if let Some(font) = self.faces.for_weight(self.weight) {
            use mikui_text::TextRenderClass;

            let spec = self.spec(font, line_height);
            let (runs, clusters) = system.layout_with_clusters(content, &spec, width);
            if crate::slug_text::draws_outlines(&runs, self.rect.size.width, system) {
                let runs = runs
                    .into_iter()
                    .flat_map(|run| match run.render_class {
                        TextRenderClass::Bitmap => {
                            crate::slug_text::bitmap_runs(&run, self.rect.size.width, system)
                        }
                        _ => vec![run],
                    })
                    .collect();
                return (runs, clusters);
            }
        }
        let spec = self.spec(FontId::BITMAP, line_height);
        system.layout_with_clusters(content, &spec, width)
    }
}

type ClusteredRuns = (Vec<LayoutRun>, Option<Arc<[mikui_text::TextCluster]>>);

/// The entry that records where a selectable text was painted. It travels with
/// the hit entries, so it gets the clips and transforms they get, and is taken
/// out of them when the walk ends. No control has a box of negative height.
fn text_entry(node: NodeId, rect: Rect) -> HitTestEntry {
    HitTestEntry {
        node,
        rect,
        action: None,
        disabled: false,
        corner_radii: CornerRadii::all(0.0),
        clip_rect: None,
        rounded_clip: None,
        value_rect: Some(Rect::new(Point::new(0.0, 0.0), Size::new(0.0, -1.0))),
        transform: None,
    }
}

fn is_text_entry(hit: &HitTestEntry) -> bool {
    hit.value_rect.is_some_and(|rect| rect.size.height < 0.0)
}

/// A selectable text being painted.
pub(crate) struct Painting {
    node: NodeId,
    rect: Rect,
    shape: TextBox,
    shaped: Shaped,
    /// Built when something of the text is selected.
    lines: Option<TextLines>,
    range: Option<Range<usize>>,
    color: Color,
    first: usize,
}

/// What the walk records of a selectable text.
#[derive(Clone)]
#[cfg_attr(
    not(all(native_shell, feature = "opentype-shaping")),
    allow(dead_code, reason = "only retained view labels read these")
)]
pub(crate) struct Painted {
    pub shape: TextBox,
    /// Its primitives in the scene of the last walk that painted it.
    pub primitives: Range<usize>,
    /// The color of its unselected glyphs.
    pub color: Color,
}

/// Paint the highlight of a selectable text, under what follows.
pub(super) fn highlight(
    frame: &TextSelectionFrame,
    ctx: &mut WgpuRenderCtx<'_>,
    node: NodeId,
    rect: Rect,
    shape: TextBox,
    color: Color,
) -> Painting {
    let first = ctx.scene.primitives.len();
    let shaped = shape.shape(ctx.tree, node, ctx.text_system);
    let range = frame.ranges.get(&node).cloned();
    let lines = range.is_some().then(|| shaped.lines(ctx.tree, node));
    if let (Some(range), Some(lines)) = (&range, &lines) {
        for area in lines.highlight(range.clone()) {
            ctx.scene.quad(Quad {
                rect: Rect::new(
                    Point::new(
                        shape.rect.origin.x + area.origin.x,
                        shape.rect.origin.y + area.origin.y,
                    ),
                    area.size,
                ),
                fill: ctx.theme.tokens.input_selection_fill,
                corner_radii: CornerRadii::all(0.0),
                stroke: None,
            });
        }
    }
    Painting {
        node,
        rect,
        shape,
        shaped,
        lines,
        range,
        color,
        first,
    }
}

impl Painting {
    /// Push the glyphs, those of the selection in its text color. A run that
    /// is partly selected is split; no glyph moves or is painted twice.
    pub(super) fn glyphs(&self, ctx: &mut WgpuRenderCtx<'_>) {
        let origin = self.shape.rect.origin;
        let selected_color = ctx.theme.tokens.primary_foreground;
        let mut push = |run: LayoutRun, selected: bool| {
            ctx.scene.primitives.push(Primitive::PositionedText {
                run: Arc::new(run),
                origin,
                color: if selected { selected_color } else { self.color },
            });
        };
        for run in &self.shaped.runs {
            let selected = |glyph: &mikui_text::LayoutGlyph| {
                let selection = self.range.as_ref().zip(self.lines.as_ref());
                selection.is_some_and(|(range, lines)| {
                    lines.selects(run.line_y_baseline_px, glyph.cluster, range)
                })
            };
            let mut groups = run
                .glyphs
                .chunk_by(|a, b| selected(a) == selected(b))
                .peekable();
            let Some(first) = groups.next() else {
                push(run.clone(), false);
                continue;
            };
            if groups.peek().is_none() {
                push(run.clone(), selected(&first[0]));
                continue;
            }
            for group in std::iter::once(first).chain(groups) {
                let mut part = run.clone();
                part.glyphs = group.to_vec();
                push(part, selected(&group[0]));
            }
        }
    }

    /// Color the parts of the underlines from `start` that lie in the
    /// highlight as the selected text is, without moving them.
    pub(super) fn underlines(&self, ctx: &mut WgpuRenderCtx<'_>, start: usize) {
        let (Some(range), Some(text)) = (&self.range, &self.lines) else {
            return;
        };
        let origin = self.shape.rect.origin;
        let areas = text.highlight(range.clone());
        let selected_color = ctx.theme.tokens.primary_foreground;
        let lines = ctx.scene.primitives.split_off(start);
        for line in lines {
            let Primitive::Quad(line) = line else {
                ctx.scene.primitives.push(line);
                continue;
            };
            let (top, left, right) = (
                line.rect.origin.y,
                line.rect.origin.x,
                line.rect.width_end(),
            );
            // The line box that holds the underline, or the nearest one above.
            let below = areas
                .iter()
                .map(|area| origin.y + area.origin.y)
                .filter(|&y| y <= top)
                .fold(f32::NEG_INFINITY, f32::max);
            let mut cuts: Vec<(f32, f32)> = areas
                .iter()
                .filter(|area| origin.y + area.origin.y == below)
                .filter(|area| top < origin.y + area.height_end() + line.rect.size.height * 2.0)
                .map(|area| {
                    (
                        (origin.x + area.origin.x).max(left),
                        (origin.x + area.width_end()).min(right),
                    )
                })
                .filter(|(a, b)| b > a)
                .collect();
            cuts.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut at = left;
            let mut part = |from: f32, to: f32, fill: Color| {
                if to > from {
                    ctx.scene.quad(Quad {
                        rect: Rect::new(
                            Point::new(from, top),
                            Size::new(to - from, line.rect.size.height),
                        ),
                        fill,
                        ..line
                    });
                }
            };
            for (from, to) in cuts {
                part(at, from, line.fill);
                part(from, to, selected_color);
                at = to;
            }
            part(at, right, line.fill);
        }
    }

    /// Record where the text is, for hit testing.
    pub(super) fn finish(self, frame: &TextSelectionFrame, ctx: &mut WgpuRenderCtx<'_>) {
        ctx.hits.push(text_entry(self.node, self.rect));
        frame.record(
            self.node,
            Painted {
                shape: self.shape,
                primitives: self.first..ctx.scene.primitives.len(),
                color: self.color,
            },
        );
    }
}

/// The selectable text of one window: what the next walk highlights, and where
/// the last walk painted each selectable text.
#[derive(Default)]
pub(crate) struct TextSelectionFrame {
    /// Holds the selection of the window while a walk runs.
    state: InteractionState,
    ranges: HashMap<NodeId, Range<usize>>,
    /// A value for each node on a path to a selected text, itself included.
    keys: HashMap<NodeId, u64>,
    /// The texts of the last walk, painted or served from the walk cache.
    painted: RefCell<HashMap<NodeId, Painted>>,
    /// Their nodes in paint order, to cut out those of a subtree.
    order: RefCell<Vec<NodeId>>,
    /// In paint order, each with the number of hit entries painted before it.
    texts: Vec<(HitTestEntry, usize)>,
    by_node: HashMap<NodeId, usize>,
    /// Whether the last press on selectable text came after the last move of
    /// the focus. A press can leave the focus where it is.
    pub(crate) press_after_focus: bool,
}

impl TextSelectionFrame {
    /// The focus moved, or was asked to move to the node that has it.
    #[cfg_attr(not(native_shell), allow(dead_code, reason = "no window to focus"))]
    pub(crate) fn focus_moved(&mut self) {
        self.press_after_focus = false;
    }

    /// Take the selection from the window's state for a walk.
    #[cfg_attr(not(native_shell), allow(dead_code, reason = "no window to lend it"))]
    pub(crate) fn lend(&mut self, window: &mut InteractionState) {
        self.state.text_selection = window.text_selection.take();
    }

    #[cfg_attr(not(native_shell), allow(dead_code, reason = "no window to lend it"))]
    pub(crate) fn give_back(&mut self, window: &mut InteractionState) {
        window.text_selection = self.state.text_selection.take();
        window.viewport_width = self.state.viewport_width;
        window.open_popovers.clone_from(&self.state.open_popovers);
    }

    /// Bring the selection up to date with the tree as it is laid out, and
    /// find what this walk highlights.
    pub(super) fn prepare(&mut self, tree: &AppTree, width: f32, popovers: Option<&Popovers>) {
        self.state.viewport_width = Some(width);
        self.state.open_popovers = popovers
            .into_iter()
            .flat_map(Popovers::panels)
            .map(|parts| parts.panel)
            .collect();
        self.state.refresh_text_selection(tree);
        self.ranges = self.state.selected_ranges(tree).collect();
        self.keys.clear();
        for (&node, range) in &self.ranges {
            let mut hasher = DefaultHasher::new();
            (node, range.start, range.end).hash(&mut hasher);
            let value = hasher.finish();
            let mut next = Some(node);
            while let Some(id) = next {
                let key = self.keys.entry(id).or_default();
                // Never zero, which stands for no selection below.
                *key = key.wrapping_add(value).max(1);
                next = tree.get(id).and_then(|node| node.parent);
            }
        }
        self.painted.get_mut().clear();
        self.order.get_mut().clear();
    }

    fn record(&self, node: NodeId, painted: Painted) {
        self.painted.borrow_mut().insert(node, painted);
        self.order.borrow_mut().push(node);
    }

    /// Whether the last walk painted any selectable text.
    #[cfg_attr(not(native_shell), allow(dead_code, reason = "no window reads it"))]
    pub(crate) fn has_texts(&self) -> bool {
        !self.order.borrow().is_empty()
    }

    /// How many texts the walk has recorded so far.
    pub(super) fn mark(&self) -> usize {
        self.order.borrow().len()
    }

    /// The records of the texts since `mark`, for the walk cache to keep.
    pub(super) fn since(&self, mark: usize) -> Vec<(NodeId, Painted)> {
        let painted = self.painted.borrow();
        self.order.borrow()[mark..]
            .iter()
            .filter_map(|node| Some((*node, painted.get(node)?.clone())))
            .collect()
    }

    /// Record again the texts of a subtree the walk cache serves. Their
    /// primitive ranges are those of the walk that painted them.
    pub(super) fn replay(&self, texts: &[(NodeId, Painted)]) {
        for (node, painted) in texts {
            self.record(*node, painted.clone());
        }
    }

    /// What a cached subtree of `node` must have been painted with.
    pub(super) fn key(&self, node: NodeId) -> u64 {
        self.keys.get(&node).copied().unwrap_or(0)
    }

    /// Take the entries of selectable texts out of the hit entries of a walk.
    pub(super) fn take_texts(&mut self, hits: &mut Vec<HitTestEntry>) {
        self.texts.clear();
        self.by_node.clear();
        let mut kept = 0;
        hits.retain(|hit| {
            if is_text_entry(hit) {
                self.by_node.insert(hit.node, self.texts.len());
                self.texts.push((hit.clone(), kept));
                false
            } else {
                // A row's area is not one of the hits that stay.
                kept += usize::from(!super::row_areas::is_entry(hit));
                true
            }
        });
    }

    #[cfg(all(native_shell, feature = "opentype-shaping"))]
    pub(crate) fn painted(&self) -> std::cell::Ref<'_, HashMap<NodeId, Painted>> {
        self.painted.borrow()
    }

    /// The topmost selectable text under `point` and, in its source, the start
    /// of the character there.
    /// `hits` are the other hit entries of the same walk, and what the window
    /// painted over it since. A text under one of them is not found, unless the
    /// entry is of a node around the text.
    #[cfg_attr(not(native_shell), allow(dead_code, reason = "no window reads it"))]
    pub(crate) fn text_at(
        &self,
        tree: &AppTree,
        system: &dyn TextSystem,
        hits: &[HitTestEntry],
        point: Point,
    ) -> Option<(NodeId, usize)> {
        let ((entry, below), local) =
            self.texts.iter().rev().find_map(|text| {
                Some((text, crate::pointer::entry_local_cursor(&text.0, point)?))
            })?;
        let covered = hits.iter().skip(*below).any(|hit| {
            crate::pointer::entry_local_cursor(hit, point).is_some()
                && !is_around(tree, hit.node, entry.node)
        });
        tree.get(entry.node)?;
        if covered {
            return None;
        }
        let painted = self.painted.borrow();
        let shape = &painted.get(&entry.node)?.shape;
        let offset = shape
            .shape(tree, entry.node, system)
            .lines(tree, entry.node)
            .offset_under(Point::new(
                local.x - shape.rect.origin.x,
                local.y - shape.rect.origin.y,
            ));
        Some((entry.node, offset))
    }

    /// The position in `container` nearest to `point`, for a drag. In the
    /// topmost of its texts that are under the point, if any. Else above the
    /// container it is the start of its first mounted text and below it the end
    /// of its last, and otherwise it is in the nearest visible text, by the
    /// vertical distance and then the horizontal one. Only that text is laid
    /// out.
    /// `bounds` is the rectangle of the container.
    #[cfg_attr(not(native_shell), allow(dead_code, reason = "no window reads it"))]
    pub(crate) fn position_in(
        &self,
        tree: &AppTree,
        system: &dyn TextSystem,
        container: NodeId,
        bounds: Option<Rect>,
        point: Point,
    ) -> Option<TextPosition> {
        let texts = self.state.selectable_texts(tree, container);
        let entries = || {
            texts
                .iter()
                .filter_map(|node| self.by_node.get(node).map(|&at| &self.texts[at].0))
        };
        // In paint order, the last one is on top.
        let under = entries()
            .filter(|entry| crate::pointer::entry_local_cursor(entry, point).is_some())
            .max_by_key(|entry| self.by_node.get(&entry.node));
        let entry = match under {
            Some(entry) => entry,
            None => {
                if let Some(bounds) = bounds {
                    // A transformed container moves with its texts.
                    let transform = entries().next().and_then(|entry| entry.transform);
                    let bounds = visible(bounds, transform, None);
                    if point.y < bounds.origin.y {
                        return TextPosition::at(tree, container, *texts.first()?, 0);
                    }
                    if point.y > bounds.height_end() {
                        return TextPosition::at(tree, container, *texts.last()?, usize::MAX);
                    }
                }
                let away = |at: f32, from: f32, to: f32| (from - at).max(at - to).max(0.0);
                entries()
                    .filter_map(|entry| {
                        let area = visible(entry.rect, entry.transform, entry.clip_rect);
                        (area.size.width > 0.0 && area.size.height > 0.0).then(|| {
                            let distance = (
                                away(point.y, area.origin.y, area.height_end()),
                                away(point.x, area.origin.x, area.width_end()),
                            );
                            (entry, distance)
                        })
                    })
                    .min_by(|(_, a), (_, b)| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)))?
                    .0
            }
        };
        let local = match entry.transform {
            Some(transform) => transform.inverse()?.apply(point),
            None => point,
        };
        let painted = self.painted.borrow();
        let shape = &painted.get(&entry.node)?.shape;
        let offset = shape
            .shape(tree, entry.node, system)
            .lines(tree, entry.node)
            .offset_near(Point::new(
                local.x - shape.rect.origin.x,
                local.y - shape.rect.origin.y,
            ));
        TextPosition::at(tree, container, entry.node, offset)
    }
}

/// Whether `outer` is `node` or an ancestor of it.
#[cfg_attr(not(native_shell), allow(dead_code, reason = "no window reads it"))]
fn is_around(tree: &AppTree, outer: NodeId, node: NodeId) -> bool {
    let mut next = Some(node);
    while let Some(id) = next {
        if id == outer {
            return true;
        }
        next = tree.get(id).and_then(|node| node.parent);
    }
    false
}

/// The screen rectangle that holds what shows of `rect`.
#[cfg_attr(not(native_shell), allow(dead_code, reason = "no window reads it"))]
fn visible(rect: Rect, transform: Option<crate::types::Affine2>, clip: Option<Rect>) -> Rect {
    let rect = transform.map_or(rect, |transform| {
        let corners = [
            rect.origin,
            Point::new(rect.width_end(), rect.origin.y),
            Point::new(rect.origin.x, rect.height_end()),
            Point::new(rect.width_end(), rect.height_end()),
        ]
        .map(|corner| transform.apply(corner));
        let low = corners
            .iter()
            .fold(corners[0], |a, b| Point::new(a.x.min(b.x), a.y.min(b.y)));
        let high = corners
            .iter()
            .fold(corners[0], |a, b| Point::new(a.x.max(b.x), a.y.max(b.y)));
        Rect::new(low, Size::new(high.x - low.x, high.y - low.y))
    });
    clip.map_or(rect, |clip| clip.intersect(rect))
}

#[cfg(test)]
mod tests;
