//! Opt-in retained Label/Text projections within #823's paint bounds.
//!
//! The root entry admits one plain Text leaf. The native app host also
//! admits one ordinary column View with nested column Views and plain Text
//! leaves. Both use a complete surface scene with the same system, DPR=1,
//! and no hinting or clip.
//! On refusal, the host uses its full ordinary measurement and paint path.

#[cfg(native_shell)]
use std::collections::HashMap;
use std::sync::Arc;

use mikui_core::error::MikuiError;
#[cfg(native_shell)]
use mikui_layout::{
    flex::{add_field_margins, column_gap_px},
    LayoutResult,
};
use mikui_runtime::{AppTree, Node, NodeId, NodeKind, ResolvedStyle, TextProps};
use mikui_text::shaping::opentype::bidi::ParagraphDirection;
use mikui_text::{CompositeTextSystem, FontId, HintingMode, LayoutSpec, TextSystem};

use crate::bidi_text::{prepare_bidi_text, GuardedBidiText};
#[cfg(native_shell)]
use crate::walker::selection::TextSelectionFrame;
use crate::walker::{
    resolved_line_height_px, text_font_size_px, walk_app_tree_with_snapshot, walk_prepared_labels,
    PreparedLabel, WalkOptions, WalkOutput, WalkSnapshot,
};
#[cfg(native_shell)]
use crate::Color;
#[cfg(native_shell)]
use crate::{walker::WgpuLeafMeasure, Point, Size};
use crate::{Primitive, Rect, WgpuRendererRegistry};

/// Actual surface paint policy. Any non-default policy selects complete fallback.
#[derive(Clone, Copy, Debug)]
pub struct RootLabelScope {
    pub device_pixel_ratio: f32,
    pub hinting: HintingMode,
    pub clip: Option<Rect>,
}

impl Default for RootLabelScope {
    fn default() -> Self {
        Self {
            device_pixel_ratio: 1.0,
            hinting: HintingMode::None,
            clip: None,
        }
    }
}

/// Geometry, source mapping and accessibility layout from the same walk.
/// `shaped == None` means the complete ordinary projection was selected.
pub struct RootLabelOutput {
    pub walk: WalkOutput,
    pub snapshot: WalkSnapshot,
    pub shaped: Option<GuardedBidiText>,
}

/// Explicit opt-in; ordinary `walk_app_tree` and default widgets are unchanged.
/// Candidates select a single face for the whole original source. Font size
/// and leading come from the normal Text variant/classes, not a second style.
/// A finite fitting content width admits an unwrapped line; insufficient width
/// or final outline room reruns the whole ordinary layout and paint.
pub fn walk_root_label(
    tree: &AppTree,
    registry: &WgpuRendererRegistry,
    options: &WalkOptions<'_>,
    system: Arc<CompositeTextSystem>,
    candidates: &[FontId],
    direction: ParagraphDirection,
    scope: RootLabelScope,
) -> Result<RootLabelOutput, MikuiError> {
    let fallback = || {
        let (walk, snapshot) = walk_app_tree_with_snapshot(tree, registry, options)?;
        Ok(RootLabelOutput {
            walk,
            snapshot,
            shaped: None,
        })
    };
    if !scope.admits(options, &system) {
        return fallback();
    }
    let Some(root) = tree.get(tree.root()) else {
        return fallback();
    };
    if !matches!(root.kind, NodeKind::Root)
        || root.children.len() != 1
        || !root.transform.is_identity()
        || root.resolved != Default::default()
    {
        return fallback();
    }
    let Some(node) = tree.get(root.children[0]) else {
        return fallback();
    };
    let Some(text) = plain_text(tree, node) else {
        return fallback();
    };
    let Some(shaped) = prepare_label(
        text,
        &label_spec(tree, node, text),
        system,
        candidates,
        direction,
    ) else {
        return fallback();
    };
    let prepared = [(node.id, prepared_label(&shaped))].into();
    let (walk, snapshot) = walk_prepared_labels(tree, registry, options, &prepared, None)?;
    let Some(Primitive::PositionedText { origin, color, .. }) = walk.scene.primitives.first()
    else {
        return fallback();
    };
    if !line_fits(&snapshot, node.id, &shaped) {
        return fallback();
    }
    let Ok(isolated) = shaped.scene(*origin, options.viewport, *color) else {
        return fallback();
    };
    // Prove the complete ordinary paint stream is exactly the guarded root
    // scene, including origins and runs. Extra scopes/chrome never escape.
    if walk.scene != isolated {
        return fallback();
    }
    Ok(RootLabelOutput {
        walk,
        snapshot,
        shaped: Some(shaped),
    })
}

impl RootLabelScope {
    fn admits(self, options: &WalkOptions<'_>, system: &CompositeTextSystem) -> bool {
        // Compare data addresses because the same concrete object can have
        // different trait-object vtables in different codegen units.
        self.device_pixel_ratio == 1.0
            && self.hinting == HintingMode::None
            && self.clip.is_none()
            && std::ptr::addr_eq(options.text_system, system as &dyn TextSystem)
    }
}

fn plain_text<'a>(tree: &AppTree, node: &'a Node) -> Option<&'a TextProps> {
    let NodeKind::Text(text) = &node.kind else {
        return None;
    };
    let style = &node.resolved;
    let supported = ResolvedStyle {
        text_size: style.text_size,
        leading_none: style.leading_none,
        leading: style.leading,
        foreground: style.foreground,
        padding: style.padding,
        padding_x: style.padding_x,
        padding_y: style.padding_y,
        ..Default::default()
    };
    (node.children.is_empty()
        && node.transform.is_identity()
        && tree.rich_text(node.id).is_none()
        && supported == *style)
        .then_some(text)
}

fn label_spec(tree: &AppTree, node: &Node, text: &TextProps) -> LayoutSpec {
    let size = text_font_size_px(text.variant, &node.resolved);
    LayoutSpec {
        font_size_px: size,
        line_height_px: resolved_line_height_px(
            size,
            &node.resolved,
            tree.presentation::<mikui_style::element::Paragraph>(node.id),
        ),
        ..Default::default()
    }
}

fn prepare_label(
    text: &TextProps,
    spec: &LayoutSpec,
    system: Arc<CompositeTextSystem>,
    candidates: &[FontId],
    direction: ParagraphDirection,
) -> Option<GuardedBidiText> {
    prepare_bidi_text(
        system,
        &text.content,
        spec,
        None,
        None,
        candidates,
        direction,
    )
    .ok()
}

fn prepared_label(shaped: &GuardedBidiText) -> PreparedLabel<'_> {
    PreparedLabel {
        measured: shaped.layout().measured(),
        layout: shaped.layout(),
        paint_runs: shaped.paint_runs(),
    }
}

fn line_fits(snapshot: &WalkSnapshot, node: NodeId, shaped: &GuardedBidiText) -> bool {
    snapshot
        .layout
        .text_content_width_px(node)
        .is_some_and(|width| width_fits(width, shaped))
}

fn width_fits(width: f32, shaped: &GuardedBidiText) -> bool {
    // Recovery slack for legacy wrapping cannot authorize actual overflow.
    width.is_finite()
        && width - mikui_layout::WIDTH_RECOVERY_EPSILON_PX
            >= shaped.layout().measured().logical_width_px
}

/// Opt in one ordinary Label/Text descendant of an ordinary column View through
/// [`crate::WgpuApp::set_retained_view_label`]. The host draws the complete
/// scene at DPR=1 with the same text system and without hinting, external
/// clipping, transforms, or opacity. Changing the scope requires a new
/// request before the next host frame.
#[cfg(native_shell)]
#[derive(Clone)]
pub struct RetainedViewLabel {
    pub node: NodeId,
    pub system: Arc<CompositeTextSystem>,
    pub candidates: Vec<FontId>,
    pub direction: ParagraphDirection,
    pub scope: RootLabelScope,
}

/// Opt in all eligible Label/Text descendants of an ordinary column View
/// through [`crate::WgpuApp::set_retained_view_labels`].
///
/// The host surface and tree restrictions are those of [`RetainedViewLabel`].
/// Transparent nested column Views may contain more Views and plain Text leaves.
/// Each leaf tries the same ordered face candidates and uses the nearest
/// explicit Direction scope, falling back to the requested paragraph direction
/// independently. A plain leaf whose source, outlines or final bounds refuse
/// shaping uses ordinary measurement and paint in the same frame.
#[cfg(native_shell)]
#[derive(Clone)]
pub struct RetainedViewLabels {
    pub system: Arc<CompositeTextSystem>,
    pub candidates: Vec<FontId>,
    pub direction: ParagraphDirection,
    pub scope: RootLabelScope,
}

#[cfg(native_shell)]
pub(crate) struct ViewLabelRequest {
    pub node: Option<NodeId>,
    pub labels: RetainedViewLabels,
}

#[cfg(native_shell)]
pub(crate) struct ViewLabelFrame {
    pub walk: WalkOutput,
    pub snapshot: WalkSnapshot,
    pub shaped: Vec<(NodeId, GuardedBidiText)>,
}

#[cfg(native_shell)]
impl ViewLabelRequest {
    pub(crate) fn try_walk(
        &self,
        tree: &AppTree,
        registry: &WgpuRendererRegistry,
        options: &WalkOptions<'_>,
        selection: &mut TextSelectionFrame,
    ) -> Option<ViewLabelFrame> {
        let labels = &self.labels;
        if !labels.scope.admits(options, &labels.system) || tree.has_windowed_rows() {
            return None;
        }
        let root = tree.get(tree.root())?;
        let &[view_id] = root.children.as_slice() else {
            return None;
        };
        if !matches!(root.kind, NodeKind::Root)
            || !root.transform.is_identity()
            || root.resolved != ResolvedStyle::default()
        {
            return None;
        }
        let view = tree.get(view_id)?;
        // Validate the entire topology before preparing any leaf.
        let mut leaves = Vec::new();
        collect_view_labels(tree, view, &mut leaves)?;
        // Include the local base direction when sharing preparation
        // for identical source and metrics, while checking each origin.
        let mut prepared_sources = HashMap::new();
        let mut candidates: HashMap<_, _> = leaves
            .iter()
            .filter_map(|&(node, text)| {
                if self.node.is_some_and(|id| id != node.id) {
                    return None;
                }
                let spec = label_spec(tree, node, text);
                let scope = tree.direction_scope(node.id);
                let key = (
                    scope,
                    text.content.as_str(),
                    spec.font_size_px.to_bits(),
                    spec.line_height_px.to_bits(),
                );
                let shape = prepared_sources.entry(key).or_insert_with(|| {
                    prepare_label(
                        text,
                        &spec,
                        labels.system.clone(),
                        &labels.candidates,
                        match scope {
                            Some(mikui_runtime::Direction::Rtl) => ParagraphDirection::Rtl,
                            Some(mikui_runtime::Direction::Ltr) => ParagraphDirection::Ltr,
                            None => labels.direction,
                        },
                    )
                });
                Some((node.id, shape.as_ref()?.clone()))
            })
            .collect();
        if candidates.is_empty() {
            return None;
        }

        // Offered widths and fallback heights come from ordinary layout.
        // Settle leaves in paint order, propagating each column's final
        // height before checking the next sibling's ink at its new origin.
        let ordinary = mikui_layout::compute_layout(
            tree,
            mikui_layout::Size::new(options.viewport.width, options.viewport.height),
            &WgpuLeafMeasure::for_walk(options),
        );
        let mut shaped = Vec::new();
        settle_view_labels(
            tree,
            view,
            ordinary.get(view_id)?.origin.y,
            &ordinary,
            options.viewport,
            &mut candidates,
            &mut shaped,
        )?;
        if shaped.is_empty() {
            return None;
        }

        let prepared = shaped
            .iter()
            .map(|(id, shape)| (*id, prepared_label(shape)))
            .collect();
        let (walk, snapshot) =
            walk_prepared_labels(tree, registry, options, &prepared, Some(&mut *selection)).ok()?;

        // Check the final paint stream against the guard before publishing
        // either the scene or the ordered source maps.
        // A selectable leaf is painted from runs, over its highlight and with
        // its runs split where the selection ends: compare what it paints
        // without the selection.
        let selectable = selection.painted();
        let primitives = &walk.scene.primitives;
        let mut at = 0;
        let mut selected = shaped.iter().peekable();
        for (node, _) in leaves {
            let id = node.id;
            let span = match selectable.get(&id) {
                Some(painted) if painted.primitives.start == at => Some(painted),
                Some(_) => return None,
                None => None,
            };
            if selected.peek().is_some_and(|(node, _)| *node == id) {
                let (_, shape) = selected.next()?;
                let color = match span {
                    Some(painted) => painted.color,
                    None => match primitives.get(at)? {
                        Primitive::PositionedText { color, .. } => *color,
                        _ => return None,
                    },
                };
                let rect = snapshot.layout.get(id)?;
                let (pad_x, pad_y) = mikui_layout::leaf_padding_px(&node.resolved);
                let origin = label_origin(
                    &snapshot.layout,
                    id,
                    rect.origin.x + pad_x,
                    rect.origin.y + pad_y,
                    shape,
                )?;
                let isolated = shape.scene(origin, options.viewport, color).ok()?;
                let expected = &isolated.primitives;
                let same = match span {
                    Some(painted) => {
                        let painted = primitives.get(painted.primitives.clone())?;
                        unselected(painted, color) == unselected(expected, color)
                    }
                    None => primitives.get(at..at + expected.len()) == Some(expected),
                };
                if !line_fits(&snapshot, id, shape) || !same {
                    return None;
                }
                at = span.map_or(at + expected.len(), |painted| painted.primitives.end);
            } else if let Some(painted) = span {
                at = painted.primitives.end;
            } else if matches!(primitives.get(at), Some(Primitive::Text(_))) {
                at += 1;
            } else {
                return None;
            }
        }
        if at != primitives.len() {
            return None;
        }
        drop(selectable);
        Some(ViewLabelFrame {
            walk,
            snapshot,
            shaped,
        })
    }
}

/// The positioned runs of `primitives` in one color and not split, without the
/// highlight under them.
#[cfg(native_shell)]
fn unselected(primitives: &[Primitive], color: Color) -> Vec<Primitive> {
    let mut joined: Vec<Primitive> = Vec::new();
    for primitive in primitives {
        let Primitive::PositionedText { run, origin, .. } = primitive else {
            continue;
        };
        if let Some(Primitive::PositionedText {
            run: last,
            origin: last_origin,
            ..
        }) = joined.last_mut()
        {
            let mut rest = (**run).clone();
            rest.glyphs.clone_from(&last.glyphs);
            if last_origin == origin && rest == **last {
                Arc::make_mut(last).glyphs.extend_from_slice(&run.glyphs);
                continue;
            }
        }
        joined.push(Primitive::PositionedText {
            run: run.clone(),
            origin: *origin,
            color,
        });
    }
    joined
}

#[cfg(native_shell)]
fn collect_view_labels<'a>(
    tree: &'a AppTree,
    view: &'a Node,
    leaves: &mut Vec<(&'a Node, &'a TextProps)>,
) -> Option<()> {
    let NodeKind::View(props) = &view.kind else {
        return None;
    };
    let style = &view.resolved;
    let supported = ResolvedStyle {
        flex: style.flex,
        flex_column: style.flex_column,
        gap: style.gap,
        foreground: style.foreground,
        padding: style.padding,
        padding_x: style.padding_x,
        padding_y: style.padding_y,
        ..Default::default()
    };
    if props.aspect_ratio.is_some()
        || !view.transform.is_identity()
        || (style.flex && !style.flex_column)
        || supported != *style
    {
        return None;
    }
    for &id in &view.children {
        let node = tree.get(id)?;
        if let Some(text) = plain_text(tree, node) {
            leaves.push((node, text));
        } else {
            collect_view_labels(tree, node, leaves)?;
        }
    }
    Some(())
}

#[cfg(native_shell)]
fn label_origin(
    layout: &LayoutResult,
    id: NodeId,
    x: f32,
    y: f32,
    shape: &GuardedBidiText,
) -> Option<Point> {
    let offset = if layout.is_rtl(id) {
        crate::walker::label_start_offset(
            layout.text_content_width_px(id)?,
            shape.layout().measured().logical_width_px,
        )
    } else {
        0.0
    };
    Some(Point::new(x + offset, y))
}

#[cfg(native_shell)]
fn settle_view_labels(
    tree: &AppTree,
    view: &Node,
    view_y: f32,
    ordinary: &LayoutResult,
    viewport: Size,
    candidates: &mut HashMap<NodeId, GuardedBidiText>,
    shaped: &mut Vec<(NodeId, GuardedBidiText)>,
) -> Option<f32> {
    let (_, view_pad_y) = mikui_layout::leaf_padding_px(&view.resolved);
    let gap = column_gap_px(&view.resolved);
    let mut margins = vec![(0.0, 0.0); view.children.len()];
    add_field_margins(tree, view.id, gap, &mut margins, |i| view.children[i]);
    let mut cursor_y = 0.0;
    for (index, &id) in view.children.iter().enumerate() {
        let node = tree.get(id)?;
        cursor_y += margins[index].0;
        // Match the layout engine's relative padding and absolute origin
        // additions so nested offsets use the same floating-point geometry.
        let node_y = view_y + (cursor_y + view_pad_y);
        let height = if matches!(node.kind, NodeKind::View(_)) {
            settle_view_labels(tree, node, node_y, ordinary, viewport, candidates, shaped)?
        } else {
            let rect = ordinary.get(id)?;
            let width = ordinary.text_content_width_px(id)?;
            let (pad_x, pad_y) = mikui_layout::leaf_padding_px(&node.resolved);
            if let Some(shape) = candidates.remove(&id).filter(|shape| {
                width_fits(width, shape)
                    && label_origin(ordinary, id, rect.origin.x + pad_x, node_y + pad_y, shape)
                        .is_some_and(|origin| shape.ink_fits(origin, viewport))
            }) {
                let height = shape.layout().measured().block_height_px + pad_y * 2.0;
                shaped.push((id, shape));
                height
            } else {
                rect.size.height
            }
        };
        cursor_y += height + margins[index].1;
        if index + 1 < view.children.len() {
            cursor_y += gap;
        }
    }
    Some(cursor_y + view_pad_y * 2.0)
}

#[cfg(all(test, feature = "slug", winit_shell, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use crate::{components::BlendSpace, theme::WgpuTheme, walker::RETAINED_LABEL_WALKS, Size};
    use mikui_core::components::{Label, Mikui, View};

    #[test]
    fn a_thousand_labels_share_one_scene_walk() {
        let mut system = CompositeTextSystem::new();
        let face = system
            .register_sfnt_face(
                Arc::from(
                    include_bytes!("../../text/tests/fixtures/lato/Lato-Regular.ttf").as_slice(),
                ),
                0,
            )
            .unwrap();
        let system = Arc::new(system);
        let view = (0..1024).fold(View::new().class("p-2"), |view, _| {
            view.child(Label::new("office"))
        });
        let app = Mikui::new().child(view);
        let tree = app.tree();
        let view = tree
            .get(tree.get(tree.root()).unwrap().children[0])
            .unwrap();
        let request = ViewLabelRequest {
            node: None,
            labels: RetainedViewLabels {
                system: system.clone(),
                candidates: vec![face],
                direction: ParagraphDirection::Auto,
                scope: RootLabelScope::default(),
            },
        };
        let scroll_offsets = Default::default();
        let options = WalkOptions {
            viewport: Size::new(512.0, 192.0),
            theme: WgpuTheme::light(),
            text_system: &*system,
            slug_font_id: None,
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            caret_visible: true,
            focus_ring_fade_delta: 1.0,
            scroll_offsets: &scroll_offsets,
            hovered_node: None,
            armed_node: None,
            focused_node: None,
            root_backdrop: None,
            blend_space: BlendSpace::SrgbDirect,
        };
        let registry = WgpuRendererRegistry::with_defaults();
        let (ordinary, baseline) = walk_app_tree_with_snapshot(tree, &registry, &options).unwrap();
        RETAINED_LABEL_WALKS.set(0);
        let frame = request
            .try_walk(tree, &registry, &options, &mut Default::default())
            .unwrap();
        assert_eq!(RETAINED_LABEL_WALKS.get(), 1);

        let selected: Vec<_> = frame
            .shaped
            .iter()
            .map(|(id, shape)| {
                assert_eq!(shape.layout().source(), "office");
                *id
            })
            .collect();
        assert_eq!(selected, view.children[..9]);
        let shaped_runs: usize = frame
            .shaped
            .iter()
            .map(|(_, shape)| shape.paint_runs().len())
            .sum();
        let (positioned, fallback) = frame.walk.scene.primitives.split_at(shaped_runs);
        assert!(positioned
            .iter()
            .all(|p| matches!(p, Primitive::PositionedText { .. })));
        assert_eq!(fallback, &ordinary.scene.primitives[9..]);
        for &id in &view.children {
            assert_eq!(frame.snapshot.layout.get(id), baseline.layout.get(id));
            assert_eq!(
                frame.snapshot.layout.text_content_width_px(id),
                baseline.layout.text_content_width_px(id),
            );
        }
    }

    /// One leaf is painted from prepared runs and one is not; both are
    /// selectable, and part of each is selected.
    #[cfg(feature = "slug")]
    #[test]
    fn selected_labels_keep_the_retained_route() {
        use mikui_core::interaction::InteractionState;
        use mikui_core::text_selection::TextPosition;

        let mut system = CompositeTextSystem::new();
        let face = system
            .register_sfnt_face(
                Arc::from(
                    include_bytes!("../../text/tests/fixtures/lato/Lato-Regular.ttf").as_slice(),
                ),
                0,
            )
            .unwrap();
        let arabic = system
            .register_sfnt_face(
                Arc::from(
                    include_bytes!("../../text/tests/fixtures/amiri/Amiri-Regular.ttf").as_slice(),
                ),
                0,
            )
            .unwrap();
        let system = Arc::new(system);
        let view = View::new()
            .class("p-2")
            .selectable(true)
            .child(Label::new("office"))
            .child(Label::new("\u{65e5}\u{672c} fallback"))
            .child(Label::new("affine"))
            .child(Label::new("\u{645}\u{631}\u{62d}\u{628}\u{627}"));
        let mut app = Mikui::new().child(view);
        let tree = app.tree_mut();
        let container = tree.get(tree.root()).unwrap().children[0];
        let leaves = tree.get(container).unwrap().children.clone();
        let request = ViewLabelRequest {
            node: None,
            labels: RetainedViewLabels {
                system: system.clone(),
                candidates: vec![face, arabic],
                direction: ParagraphDirection::Auto,
                scope: RootLabelScope::default(),
            },
        };
        let scroll_offsets = Default::default();
        let options = WalkOptions {
            viewport: Size::new(512.0, 192.0),
            theme: WgpuTheme::light(),
            text_system: &*system,
            slug_font_id: None,
            slug_font_id_bold: None,
            slug_font_id_medium: None,
            caret_visible: true,
            focus_ring_fade_delta: 1.0,
            scroll_offsets: &scroll_offsets,
            hovered_node: None,
            armed_node: None,
            focused_node: None,
            root_backdrop: None,
            blend_space: BlendSpace::SrgbDirect,
        };
        let registry = WgpuRendererRegistry::with_defaults();
        let mut selection = TextSelectionFrame::default();
        let resting = request
            .try_walk(tree, &registry, &options, &mut selection)
            .unwrap();
        assert_eq!(resting.shaped.len(), 3);
        let fill = options.theme.tokens.input_selection_fill;
        // Every positioned glyph and where it is, however the runs are split.
        let placed = |frame: &ViewLabelFrame| {
            let mut placed = Vec::new();
            for primitive in &frame.walk.scene.primitives {
                if let Primitive::PositionedText { run, origin, .. } = primitive {
                    for glyph in &run.glyphs {
                        placed.push((
                            glyph.glyph_id,
                            glyph.cluster,
                            origin.x + run.origin_x_px + glyph.x_px,
                            origin.y + run.origin_y_px + glyph.y_px,
                        ));
                    }
                }
            }
            placed
        };
        let highlights = |frame: &ViewLabelFrame| {
            let primitives = &frame.walk.scene.primitives;
            primitives
                .iter()
                .filter(|p| matches!(p, Primitive::Quad(q) if q.fill == fill))
                .count()
        };

        let mut state = InteractionState::default();
        let at = |node, offset| TextPosition::at(tree, container, node, offset).unwrap();
        // The last text is right to left; two of its letters are selected.
        let (from, to) = (at(leaves[0], 2), at(leaves[3], 4));
        assert!(state.set_text_selection(tree, container, from, to));
        selection.lend(&mut state);
        let selected = request
            .try_walk(tree, &registry, &options, &mut selection)
            .unwrap();
        assert_eq!(selected.shaped.len(), 3);
        assert_eq!(highlights(&selected), 4);
        assert_eq!(placed(&selected), placed(&resting));

        // A leaf that stops being selectable between two frames.
        selection.give_back(&mut state);
        assert!(tree.set_selectable(leaves[0], Some(false)));
        selection.lend(&mut state);
        let narrowed = request
            .try_walk(tree, &registry, &options, &mut selection)
            .unwrap();
        assert_eq!(narrowed.shaped.len(), 3);
        assert_eq!(placed(&narrowed), placed(&resting));

        // The same frame and one walk cache: a walk that lays the right to
        // left text out itself, the retained walk, then the first again,
        // served from the cache. The offset under a point follows the glyphs
        // of the latest walk.
        let mut cache = crate::walker::WalkCache::new();
        let mut ordinary = |tree: &mut mikui_runtime::AppTree,
                            selection: &mut TextSelectionFrame| {
            crate::walker::walk_app_tree_windowed_with_snapshot(
                tree,
                &registry,
                &options,
                Some(&mut cache),
                false,
                crate::walker::WalkPaint {
                    selection: Some(selection),
                    ..Default::default()
                },
                None,
            )
            .unwrap()
        };
        tree.clear_dirty();
        let (first, _) = ordinary(tree, &mut selection);
        let rtl = leaves[3];
        let left_of = |layout: &mikui_layout::LayoutResult| {
            let rect = layout.get(rtl).unwrap();
            Point::new(rect.origin.x + 1.0, rect.origin.y + rect.size.height / 2.0)
        };
        let prepared = request
            .try_walk(tree, &registry, &options, &mut selection)
            .unwrap();
        let point = left_of(&prepared.snapshot.layout);
        let under =
            |tree: &mikui_runtime::AppTree, selection: &TextSelectionFrame, walk: &WalkOutput| {
                selection.text_at(tree, &*system, &walk.hit_tests, point)
            };
        // Right to left: the last character of the text is at the left.
        assert_eq!(under(tree, &selection, &prepared.walk), Some((rtl, 8)));
        let (cached, stats) = ordinary(tree, &mut selection);
        assert!(stats.reused > 0);
        assert_eq!(cached.scene, first.scene);
        assert_eq!(under(tree, &selection, &cached), Some((rtl, 0)));
    }
}
