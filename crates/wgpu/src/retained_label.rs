//! Opt-in retained Label/Text projections within #823's paint bounds.
//!
//! The root entry admits one plain Text leaf. The native app host also
//! admits one ordinary column View with nested column Views and plain Text
//! leaves. Both use a complete surface scene with the same system, DPR=1,
//! and no hinting or clip.
//! On refusal, the host uses its full ordinary measurement and paint path.

#[cfg(all(feature = "winit", not(target_arch = "wasm32")))]
use std::collections::HashMap;
use std::sync::Arc;

use mikui_core::error::MikuiError;
#[cfg(all(feature = "winit", not(target_arch = "wasm32")))]
use mikui_layout::{flex::column_gap_px, LayoutResult};
use mikui_runtime::{AppTree, Node, NodeId, NodeKind, ResolvedStyle, TextProps};
use mikui_text::shaping::opentype::bidi::ParagraphDirection;
use mikui_text::{CompositeTextSystem, FontId, HintingMode, LayoutSpec, TextSystem};

use crate::bidi_text::{prepare_bidi_text, GuardedBidiText};
use crate::walker::{
    leading_none_line_height_px, text_font_size_px, walk_app_tree_with_snapshot,
    walk_prepared_labels, PreparedLabel, WalkOptions, WalkOutput, WalkSnapshot,
};
#[cfg(all(feature = "winit", not(target_arch = "wasm32")))]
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
    let Some(shaped) = prepare_label(text, &label_spec(node, text), system, candidates, direction)
    else {
        return fallback();
    };
    let prepared = [(node.id, prepared_label(&shaped))].into();
    let (walk, snapshot) = walk_prepared_labels(tree, registry, options, &prepared)?;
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

fn label_spec(node: &Node, text: &TextProps) -> LayoutSpec {
    let size = text_font_size_px(text.variant, &node.resolved);
    LayoutSpec {
        font_size_px: size,
        line_height_px: leading_none_line_height_px(size, &node.resolved),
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
#[cfg(all(feature = "winit", not(target_arch = "wasm32")))]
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
#[cfg(all(feature = "winit", not(target_arch = "wasm32")))]
#[derive(Clone)]
pub struct RetainedViewLabels {
    pub system: Arc<CompositeTextSystem>,
    pub candidates: Vec<FontId>,
    pub direction: ParagraphDirection,
    pub scope: RootLabelScope,
}

#[cfg(all(feature = "winit", not(target_arch = "wasm32")))]
pub(crate) struct ViewLabelRequest {
    pub node: Option<NodeId>,
    pub labels: RetainedViewLabels,
}

#[cfg(all(feature = "winit", not(target_arch = "wasm32")))]
pub(crate) struct ViewLabelFrame {
    pub walk: WalkOutput,
    pub snapshot: WalkSnapshot,
    pub shaped: Vec<(NodeId, GuardedBidiText)>,
}

#[cfg(all(feature = "winit", not(target_arch = "wasm32")))]
impl ViewLabelRequest {
    pub(crate) fn try_walk(
        &self,
        tree: &AppTree,
        registry: &WgpuRendererRegistry,
        options: &WalkOptions<'_>,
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
                let spec = label_spec(node, text);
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
        let (walk, snapshot) = walk_prepared_labels(tree, registry, options, &prepared).ok()?;

        // Check the final paint stream against the guard before publishing
        // either the scene or the ordered source maps.
        let mut paint = walk.scene.primitives.iter().peekable();
        let mut selected = shaped.iter().peekable();
        for (node, _) in leaves {
            let id = node.id;
            if selected.peek().is_some_and(|(node, _)| *node == id) {
                let (_, shape) = selected.next()?;
                let Some(Primitive::PositionedText { color, .. }) = paint.peek() else {
                    return None;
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
                let isolated = shape.scene(origin, options.viewport, *color).ok()?;
                let span = &isolated.primitives;
                if !line_fits(&snapshot, id, shape) || !paint.by_ref().take(span.len()).eq(span) {
                    return None;
                }
            } else if !matches!(paint.next(), Some(Primitive::Text(_))) {
                return None;
            }
        }
        if paint.next().is_some() {
            return None;
        }
        Some(ViewLabelFrame {
            walk,
            snapshot,
            shaped,
        })
    }
}

#[cfg(all(feature = "winit", not(target_arch = "wasm32")))]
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

#[cfg(all(feature = "winit", not(target_arch = "wasm32")))]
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

#[cfg(all(feature = "winit", not(target_arch = "wasm32")))]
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
    let mut cursor_y = 0.0;
    for (index, &id) in view.children.iter().enumerate() {
        let node = tree.get(id)?;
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
        cursor_y += height;
        if index + 1 < view.children.len() {
            cursor_y += gap;
        }
    }
    Some(cursor_y + view_pad_y * 2.0)
}

#[cfg(all(test, feature = "slug", feature = "winit", not(target_arch = "wasm32")))]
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
        let frame = request.try_walk(tree, &registry, &options).unwrap();
        assert_eq!(RETAINED_LABEL_WALKS.get(), 1);

        let selected: Vec<_> = frame
            .shaped
            .iter()
            .map(|(id, shape)| {
                assert_eq!(shape.layout().source(), "office");
                *id
            })
            .collect();
        assert_eq!(selected, view.children[..8]);
        let shaped_runs: usize = frame
            .shaped
            .iter()
            .map(|(_, shape)| shape.paint_runs().len())
            .sum();
        let (positioned, fallback) = frame.walk.scene.primitives.split_at(shaped_runs);
        assert!(positioned
            .iter()
            .all(|p| matches!(p, Primitive::PositionedText { .. })));
        assert_eq!(fallback, &ordinary.scene.primitives[8..]);
        for &id in &view.children {
            assert_eq!(frame.snapshot.layout.get(id), baseline.layout.get(id));
            assert_eq!(
                frame.snapshot.layout.text_content_width_px(id),
                baseline.layout.text_content_width_px(id),
            );
        }
    }
}
